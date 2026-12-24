//! Exact requests into the saved execution state. An address mapping alone
//! never authorizes use of a masked, absent or conditionally bound place.
use super::*;
use crate::{
    ownership::{
        BindingState, BlockId, ByteRange, GuardId, OwnershipPosition, Place, ResourceCondition,
        SavedSlotValue, SelectionRegion, StoragePointId,
    },
    symbol::SymbolId,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingSide {
    Before,
    After,
}

/// One visit of an execution coordinate. Repeated visits and invocations
/// share code, but can have different storage. The visit is local to this
/// coordinate, so unrelated instructions do not renumber it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MemoryLocation {
    pub body: BodyKey,
    pub block: BlockId,
    /// None selects the terminator, including a return or unwinding edge.
    pub instruction: Option<usize>,
    pub calls: Vec<NodeId>,
    pub cancellation: Option<NodeId>,
    pub visit: usize,
}

impl MemoryLocation {
    pub(crate) fn visit(
        source: &crate::ownership::EvolvingFlowPoint,
        counts: &mut HashMap<Self, usize>,
    ) -> Self {
        let mut location = Self {
            body: source.body.clone(),
            block: source.block,
            instruction: source.instruction,
            calls: source.calls.clone(),
            cancellation: match source.mode {
                crate::ownership::EvolvingFlowMode::Running => None,
                crate::ownership::EvolvingFlowMode::Cancellation(node) => Some(node),
            },
            visit: 0,
        };
        let count = counts.entry(location.clone()).or_insert(0);
        location.visit = *count;
        *count += 1;
        location
    }
}

/// A borrowed query into an already planned body. No slot lists, histories
/// of accessible bytes or per-point copies of the binding state.
pub struct BindingLookup<'a> {
    program: &'a crate::Program,
    plan: &'a BodyMemoryPlan,
    flow: &'a BodyFlow,
    table: &'a AddressTable,
    execution: &'a ExecutionFlow,
}

impl crate::Program {
    pub fn bindings(&self, key: &BodyKey) -> Option<BindingLookup<'_>> {
        let memory = self.memory()?;
        Some(BindingLookup {
            program: self,
            plan: memory.body(key)?,
            flow: memory.flow.bodies.get(key)?,
            table: memory.addresses.body(key)?,
            execution: &memory.flow,
        })
    }
}

fn invalid(_: impl std::fmt::Debug) -> AddressError {
    AddressError::ConflictingBinding
}

impl<'a> BindingLookup<'a> {
    pub fn locations(&self) -> impl ExactSizeIterator<Item = &MemoryLocation> {
        self.plan.visit_index.keys()
    }
    pub fn node_places(&self, location: &MemoryLocation, node: NodeId) -> &[Place] {
        if !self.plan.visit_index.contains_key(location) {
            return &[];
        }
        self.execution
            .code
            .places
            .get(&location.body)
            .and_then(|p| p.get(&node))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub fn resolve_symbol(
        &self,
        symbol: SymbolId,
        location: &MemoryLocation,
        side: BindingSide,
    ) -> Result<&'a BoundedAddress, AddressError> {
        let node = self
            .program
            .symbols()
            .symbol(symbol)
            .ok_or(AddressError::UnknownAddress)?
            .declaration;
        self.resolve_node(location, side, node)
    }

    pub fn resolve_node(
        &self,
        location: &MemoryLocation,
        side: BindingSide,
        node: NodeId,
    ) -> Result<&'a BoundedAddress, AddressError> {
        let [place] = self.node_places(location, node) else {
            return Err(AddressError::UnknownAddress);
        };
        self.resolve(location, side, place)
    }

    /// The exact path matters. A whole value can be unavailable while a
    /// particular field still has a live binding. Never fall back to a parent.
    pub fn resolve(
        &self,
        location: &MemoryLocation,
        side: BindingSide,
        place: &Place,
    ) -> Result<&'a BoundedAddress, AddressError> {
        self.lookup(location, side, place, None)
    }

    /// Check just the requested half-open byte interval of a sequence.
    /// Runtime extents are checked against the initialized binding at access.
    pub fn range(
        &self,
        location: &MemoryLocation,
        side: BindingSide,
        place: &Place,
        bounds: ByteRange,
    ) -> Result<BoundedRegion, AddressError> {
        if bounds.start > bounds.end {
            return Err(AddressError::InvalidSize);
        }
        let address = self.lookup(location, side, place, Some(bounds))?;
        self.table
            .check(address.id, bounds.start, bounds.len(), 1)?;
        Ok(BoundedRegion {
            address: address.id,
            bounds,
            instance: None,
        })
    }

    fn lookup(
        &self,
        location: &MemoryLocation,
        side: BindingSide,
        place: &Place,
        bounds: Option<ByteRange>,
    ) -> Result<&'a BoundedAddress, AddressError> {
        let index = *self
            .plan
            .visit_index
            .get(location)
            .ok_or(AddressError::UnknownAddress)?;
        let visit = &self.flow.updates.visits[index];
        let before = [(visit.source.when, visit.before)];
        let points = match side {
            BindingSide::Before => before.as_slice(),
            BindingSide::After => &visit.endings,
        };
        let state = &self.flow.bindings;
        let mut selected = None;
        for &(when, point) in points {
            let at = Point { state, point, when };
            let premise = state.point_condition(point, when).map_err(invalid)?;
            if !state
                .guards
                .all_compatible(premise.terms())
                .map_err(invalid)?
            {
                continue;
            }
            let mut found = Vec::new();
            for binding in state
                .place_at(state.points[point.ordinal()].namespace, place, point, when)
                .map_err(invalid)?
            {
                let SavedSlotValue::Owned(position) = binding.value else {
                    continue;
                };
                for (under, &storage) in state
                    .storage
                    .at(&state.guards, &position, point, when)
                    .map_err(invalid)?
                {
                    let Some(condition) = binding
                        .condition
                        .and(&state.guards, under)
                        .map_err(invalid)?
                    else {
                        continue;
                    };
                    let address = self.table.value(storage).ok_or(AddressError::Unavailable)?;
                    let address = if let Some(bytes) = bounds {
                        let (data, cell) = self
                            .table
                            .sequence_data(address.id)
                            .ok_or(AddressError::UnknownAddress)?;
                        at.check_range(
                            &self.execution.identities,
                            &position,
                            &condition,
                            bytes,
                            cell,
                        )?;
                        self.table.get(data).ok_or(AddressError::UnknownAddress)?
                    } else {
                        at.require(&position, &condition)?;
                        address
                    };
                    if selected.replace(address).is_some_and(|old| old != address) {
                        return Err(AddressError::ConflictingBinding);
                    }
                    found.push(condition.terms().to_vec());
                }
            }
            // One successful branch cannot supply the address of an absent
            // binding on another branch.
            if !state
                .guards
                .all_imply_any_terms(premise.terms(), &found)
                .map_err(invalid)?
            {
                return Err(AddressError::Unavailable);
            }
        }
        selected.ok_or(AddressError::Unavailable)
    }
}

struct Point<'a> {
    state: &'a BindingState<'static>,
    point: StoragePointId,
    when: GuardId,
}
impl Point<'_> {
    fn require(
        &self,
        position: &OwnershipPosition,
        condition: &ResourceCondition,
    ) -> Result<(), AddressError> {
        let s = self.state;
        let available = s
            .available
            .at(&s.guards, position, self.point, self.when)
            .map_err(invalid)?;
        let guards = available.iter().map(|(g, _)| *g).collect::<Vec<_>>();
        if !condition.covered_by(&s.guards, &guards).map_err(invalid)? {
            return Err(AddressError::Unavailable);
        }
        Ok(())
    }

    fn check_range(
        &self,
        ids: &crate::ownership::OwnershipIdentities,
        position: &OwnershipPosition,
        condition: &ResourceCondition,
        bytes: ByteRange,
        cell: Layout,
    ) -> Result<(), AddressError> {
        let s = self.state;
        let g = &s.guards;
        // A live descriptor may have individual elements out on loan.
        for column in [&s.active, &s.initialized] {
            let present = column
                .at(g, position, self.point, self.when)
                .map_err(invalid)?;
            let guards = present.iter().map(|(g, _)| *g).collect::<Vec<_>>();
            if !condition.covered_by(g, &guards).map_err(invalid)? {
                return Err(AddressError::Unavailable);
            }
        }
        let mut bounds_guards = vec![];
        for (under, extent) in s
            .bounds
            .at(g, position, self.point, self.when)
            .map_err(invalid)?
        {
            let Some(reach) = condition.and(g, under).map_err(invalid)? else {
                continue;
            };
            bounds_guards.push(under);
            if let Some(range) = extent.bounds.known() {
                if bytes.end > range.len() {
                    return Err(AddressError::OutOfBounds);
                }
            } else {
                for (known, length) in s
                    .lengths
                    .at(g, position, self.point, self.when)
                    .map_err(invalid)?
                {
                    if let Some(items) = length
                        && reach.and(g, known).map_err(invalid)?.is_some()
                        && bytes.end > items.checked_mul(cell.size).ok_or(AddressError::Overflow)?
                    {
                        return Err(AddressError::OutOfBounds);
                    }
                }
            }
        }
        if !condition.covered_by(g, &bounds_guards).map_err(invalid)? {
            return Err(AddressError::Unavailable);
        }
        if bytes.is_empty() {
            return Ok(());
        }
        for child in s.descendants.get(position).into_iter().flatten() {
            if child.path.len() != position.path.len() + 1 {
                continue;
            }
            let component = *child.path.last().unwrap();
            let Some(selection) = ids.component_selection(component) else {
                continue;
            };
            let span = match selection {
                SelectionRegion::Bytes(range) => range,
                SelectionRegion::Element(Some(i)) => {
                    let start = i.checked_mul(cell.size).ok_or(AddressError::Overflow)?;
                    Some(ByteRange {
                        start,
                        end: start.checked_add(cell.size).ok_or(AddressError::Overflow)?,
                    })
                }
                _ => None,
            };
            if span.is_some_and(|r| !r.overlaps(bytes)) {
                continue;
            }
            for (present, _) in s
                .children
                .at(g, &(position.clone(), component), self.point, self.when)
                .map_err(invalid)?
            {
                if let Some(reach) = condition.and(g, present).map_err(invalid)? {
                    self.require(child, &reach)?;
                }
            }
        }
        Ok(())
    }
}

/// One requested span. Binding freezes the reservation token so later reuse
/// of the same numerical address cannot revive it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundedRegion {
    address: MemoryAddressId,
    bounds: ByteRange,
    instance: Option<VirtualAddress>,
}
impl BoundedRegion {
    pub fn address(&self) -> MemoryAddressId {
        self.address
    }
    pub fn bounds(&self) -> ByteRange {
        self.bounds
    }
    pub fn narrow(&self, bounds: ByteRange) -> Result<Self, AddressError> {
        if !self.bounds.contains(bounds) {
            return Err(AddressError::OutOfBounds);
        }
        Ok(Self {
            bounds,
            ..self.clone()
        })
    }
    pub fn bind(
        &self,
        table: &AddressTable,
        bindings: &AddressBindings,
        cursor: &CursorModel,
    ) -> Result<Self, AddressError> {
        let actual = bindings.resolve(table, self.address, cursor)?;
        if let Some(saved) = self.instance
            && (saved.instance() != actual.instance() || saved.start() != actual.start())
        {
            return Err(AddressError::ConflictingBinding);
        }
        cursor.derive_address(actual, self.bounds.start, self.bounds.len(), 1)?;
        Ok(Self {
            instance: Some(actual),
            ..self.clone()
        })
    }
    pub fn access(
        &self,
        table: &AddressTable,
        bindings: &AddressBindings,
        cursor: &mut CursorModel,
        alignment: u64,
    ) -> Result<u64, AddressError> {
        if self.instance.is_none() {
            return Err(AddressError::Unbound);
        }
        self.bind(table, bindings, cursor)?;
        table.check(
            self.address,
            self.bounds.start,
            self.bounds.len(),
            alignment,
        )?;
        bindings.access(
            table,
            self.address,
            cursor,
            self.bounds.start,
            self.bounds.len(),
            alignment,
        )
    }
}
