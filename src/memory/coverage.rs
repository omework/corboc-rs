//! Flat physical coverage from guarded binding state at flow locations. These are
//! access resources, not another ownership/initialization/restitution validator.
mod bindings;
use super::*;
use crate::ownership::{
    BindingState, BlockId, BodyPlaces, ByteRange, CoverageLength, CoveragePieceKind, GuardProof,
    GuardedCoverageHole, OwnershipPosition, Place, Projection, ResourceCondition, SelectionRegion,
    SlotId, StoragePointId,
};
use crate::timing::addresses::{AddressProfile, Phase};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BoundedRegion {
    pub path: Vec<Component>,
    pub address: MemoryAddressId,
    pub bounds: ByteRange,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PositionCoverage {
    pub position: OwnershipPosition,
    pub ty: TypeId,
    pub regions: Vec<BoundedRegion>,
    // Runtime views freeze existing reservation identities. Static address IDs
    // alone must not reactivate old coverage after an allocator reuses bytes.
    pub(crate) instances: BTreeMap<MemoryAddressId, VirtualAddress>,
}
impl PositionCoverage {
    /// A request cannot bridge a hole, change its typed identity, or acquire a
    /// sibling merely because it shares a reservation. No mutation on failure.
    pub fn narrow(&self, regions: Vec<BoundedRegion>) -> Result<Self, AddressError> {
        for region in &regions {
            self.permits(region)?;
        }
        Ok(Self {
            position: self.position.clone(),
            ty: self.ty,
            regions,
            instances: self.instances.clone(),
        })
    }
    pub fn bind(
        &self,
        table: &AddressTable,
        bindings: &AddressBindings,
        cursor: &CursorModel,
    ) -> Result<Self, AddressError> {
        let mut instances = BTreeMap::new();
        for region in &self.regions {
            let view = bindings.resolve(table, region.address, cursor)?;
            if !self.instances.is_empty() {
                self.check_instance(region.address, view)?;
            }
            cursor.derive_address(view, region.bounds.start, region.bounds.len(), 1)?;
            instances.insert(region.address, view);
        }
        Ok(Self {
            instances,
            ..self.clone()
        })
    }
    pub(crate) fn check_instance(
        &self,
        address: MemoryAddressId,
        actual: VirtualAddress,
    ) -> Result<(), AddressError> {
        let saved = self.instances.get(&address).ok_or(AddressError::Unbound)?;
        if saved.instance() != actual.instance() || saved.start() != actual.start() {
            return Err(AddressError::ConflictingBinding);
        }
        Ok(())
    }
    pub fn permits(&self, requested: &BoundedRegion) -> Result<(), AddressError> {
        ByteRange::new(requested.bounds.start, requested.bounds.end)
            .map_err(|_| AddressError::InvalidSize)?;
        let mut allowed = self
            .regions
            .iter()
            .filter(|r| r.path == requested.path && r.address == requested.address)
            .map(|r| r.bounds)
            .collect::<Vec<_>>();
        allowed.sort();
        let mut end = requested.bounds.start;
        let mut started = false;
        for range in allowed {
            if !started {
                if range.start <= end && end <= range.end {
                    started = true;
                    end = range.end;
                } else {
                    continue;
                }
            } else if range.start <= end {
                end = end.max(range.end);
            } else {
                break;
            }
            if requested.bounds.end <= end {
                return Ok(());
            }
        }
        Err(AddressError::OutOfBounds)
    }
    pub fn check(
        &self,
        table: &AddressTable,
        requested: &BoundedRegion,
        alignment: u64,
    ) -> Result<BoundsProof, AddressError> {
        self.permits(requested)?;
        let checked = table.check(
            requested.address,
            requested.bounds.start,
            requested.bounds.len(),
            alignment,
        )?;
        // Alternative selectors retain their runtime presence requirement.
        Ok(
            if requested
                .path
                .iter()
                .any(|c| matches!(c, Component::Alternative(..) | Component::Selected(_)))
            {
                BoundsProof::RuntimeCheck
            } else {
                checked
            },
        )
    }
}

/// Numeric endpoints remain unresolved until the actual initialized backing is
/// bound. Unknown does not mean zero length or unlimited permission.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RegionTemplate {
    pub path: Vec<Component>,
    pub address: MemoryAddressId,
    pub start: u64,
    pub end: Option<u64>,
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PositionCoverageTemplate {
    pub position: OwnershipPosition,
    pub ty: TypeId,
    pub regions: Vec<RegionTemplate>,
}
impl PositionCoverageTemplate {
    pub fn known(&self, table: &AddressTable) -> Result<PositionCoverage, AddressError> {
        let mut regions = vec![];
        for r in &self.regions {
            let end = r.end.ok_or(AddressError::Unbound)?;
            let bounds = ByteRange::new(r.start, end).map_err(|_| AddressError::InvalidSize)?;
            table.check(r.address, r.start, bounds.len(), 1)?;
            regions.push(BoundedRegion {
                path: r.path.clone(),
                address: r.address,
                bounds,
            });
        }
        Ok(PositionCoverage {
            position: self.position.clone(),
            ty: self.ty,
            regions,
            instances: BTreeMap::new(),
        })
    }
    /// Resolve saved recipes only. This does not read payload or commit pages.
    pub fn resolve(
        &self,
        table: &AddressTable,
        bindings: &AddressBindings,
        cursor: &CursorModel,
    ) -> Result<PositionCoverage, AddressError> {
        let mut regions = vec![];
        for r in &self.regions {
            let actual = bindings.resolve(table, r.address, cursor)?;
            let end = r.end.unwrap_or(actual.size());
            let bounds = ByteRange::new(r.start, end).map_err(|_| AddressError::InvalidSize)?;
            cursor.derive_address(actual, r.start, bounds.len(), 1)?;
            regions.push(BoundedRegion {
                path: r.path.clone(),
                address: r.address,
                bounds,
            });
        }
        PositionCoverage {
            position: self.position.clone(),
            ty: self.ty,
            regions,
            instances: BTreeMap::new(),
        }
        .bind(table, bindings, cursor)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverageSide {
    Before,
    After,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct CoverageMember<T> {
    value: T,
    condition: ResourceCondition,
    points: crate::ownership::PointMembership,
}
/// Exact component geometry with its independent conditional holes. The
/// legacy `at` convenience query returns only coverage valid on every arm;
/// this column retains the full proof without enumerating hole combinations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionalCoverageRegion {
    pub position: OwnershipPosition,
    pub ty: TypeId,
    pub region: RegionTemplate,
    pub holes: Vec<GuardedCoverageHole>,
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CoverageTable {
    guards: Option<GuardProof>,
    places: HashMap<BodyKey, Arc<BodyPlaces>>,
    selections: HashMap<NodeId, Vec<CoverageMember<Component>>>,
    /// Prefix to indices in the existing region column. Region values,
    /// conditions and location memberships are never copied into this index.
    components: HashMap<SlotId, HashMap<Vec<Component>, Vec<usize>>>,
    conditional: BTreeMap<SlotId, Vec<CoverageMember<ConditionalCoverageRegion>>>,
    roots: BTreeMap<SlotId, Vec<CoverageMember<(OwnershipPosition, TypeId)>>>,
    regions: BTreeMap<SlotId, Vec<CoverageMember<RegionTemplate>>>,
    locations: Vec<MemoryLocation>,
    index: HashMap<MemoryLocation, [usize; 2]>,
    names: BTreeMap<
        crate::symbol::SymbolId,
        Vec<(
            Result<AddressId, AddressError>,
            crate::ownership::PointMembership,
        )>,
    >,
}
impl CoverageTable {
    pub fn slots(&self) -> impl Iterator<Item = SlotId> + '_ {
        self.roots.keys().copied()
    }

    pub fn locations(&self) -> impl ExactSizeIterator<Item = &MemoryLocation> {
        self.locations.iter()
    }

    pub(super) fn symbol(
        &self,
        symbol: crate::symbol::SymbolId,
        location: &MemoryLocation,
        side: CoverageSide,
    ) -> Result<AddressId, AddressError> {
        let point = self
            .point(location, side)
            .ok_or(AddressError::UnknownAddress)?;
        let mut selected = None;
        for (binding, visits) in self.names.get(&symbol).into_iter().flatten() {
            if visits.contains(point) {
                let address = binding.clone()?;
                if selected.is_some_and(|prior| prior != address) {
                    return Err(AddressError::Unbound);
                }
                selected = Some(address);
            }
        }
        selected.ok_or(AddressError::UnknownAddress)
    }

    fn point(&self, location: &MemoryLocation, side: CoverageSide) -> Option<usize> {
        Some(self.index.get(location)?[usize::from(side == CoverageSide::After)])
    }

    /// Resolve one requested physical permission from saved geometry columns.
    /// This does not reconstruct a scope, owner stack or ownership checkpoint.
    pub fn at(
        &self,
        location: &MemoryLocation,
        side: CoverageSide,
        slot: SlotId,
    ) -> Option<PositionCoverageTemplate> {
        self.component_at(location, side, slot, &[])
    }

    /// The lowering's slot and projections, scoped to this concrete body.
    /// These identify operands, including ones no longer available.
    pub fn node_places(&self, location: &MemoryLocation, node: NodeId) -> &[Place] {
        if !self.index.contains_key(location) {
            return &[];
        }
        self.places
            .get(&location.body)
            .and_then(|places| places.get(&node))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// Select only the regions of this occurrence. Multiple lowered places
    /// or differing guarded index selections have no single answer. A saved
    /// selection must cover the entire root reach before it can be used.
    pub fn at_node(
        &self,
        location: &MemoryLocation,
        side: CoverageSide,
        node: NodeId,
    ) -> Option<PositionCoverageTemplate> {
        let [place] = self.node_places(location, node) else {
            return None;
        };
        let point = self.point(location, side)?;
        let mut path = Vec::with_capacity(place.path.len());
        for projection in &place.path {
            path.push(match *projection {
                Projection::Static(component) => component,
                Projection::Saved(id) => {
                    let mut selected = None;
                    let mut conditions = Vec::new();
                    for entry in self
                        .selections
                        .get(&id)?
                        .iter()
                        .filter(|r| r.points.contains(point))
                    {
                        if selected.is_some_and(|prior| prior != entry.value) {
                            return None;
                        }
                        selected = Some(entry.value);
                        conditions.push(entry.condition.terms().to_vec());
                    }
                    let guards = self.guards.as_ref()?;
                    for root in self
                        .roots
                        .get(&place.slot)?
                        .iter()
                        .filter(|r| r.points.contains(point))
                    {
                        if !guards
                            .all_imply_any_terms(root.condition.terms(), &conditions)
                            .ok()?
                        {
                            return None;
                        }
                    }
                    selected?
                }
            });
        }
        self.component_at(location, side, place.slot, &path)
    }

    /// Keep the containing position and full typed paths. An empty set of
    /// regions grants no bytes, even if a sibling or the parent is present.
    pub fn component_at(
        &self,
        location: &MemoryLocation,
        side: CoverageSide,
        slot: SlotId,
        path: &[Component],
    ) -> Option<PositionCoverageTemplate> {
        let point = self.point(location, side)?;
        let roots: Vec<_> = self
            .roots
            .get(&slot)?
            .iter()
            .filter(|r| r.points.contains(point))
            .collect();
        let root = &roots.first()?.value;
        if roots.iter().any(|r| &r.value != root) {
            return None;
        }
        let proof = self.guards.as_ref()?;
        let mut regions = vec![];
        let column = self
            .regions
            .get(&slot)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let candidates: Vec<_> = if path.is_empty() {
            column.iter().filter(|r| r.points.contains(point)).collect()
        } else {
            self.components
                .get(&slot)
                .and_then(|paths| paths.get(path))
                .into_iter()
                .flatten()
                .map(|&index| &column[index])
                .filter(|r| r.points.contains(point))
                .collect()
        };
        for candidate in &candidates {
            if regions.contains(&candidate.value) {
                continue;
            }
            let conditions = candidates
                .iter()
                .filter(|r| r.value == candidate.value)
                .map(|r| r.condition.terms().to_vec())
                .collect::<Vec<_>>();
            if roots.iter().all(|r| {
                proof
                    .all_imply_any_terms(r.condition.terms(), &conditions)
                    .unwrap_or(false)
            }) {
                regions.push(candidate.value.clone());
            }
        }
        Some(PositionCoverageTemplate {
            position: root.0.clone(),
            ty: root.1,
            regions,
        })
    }
    pub fn iter(&self) -> impl Iterator<Item = PositionCoverageTemplate> + '_ {
        self.locations().flat_map(move |location| {
            [CoverageSide::Before, CoverageSide::After]
                .into_iter()
                .flat_map(move |side| {
                    self.roots
                        .keys()
                        .filter_map(move |&slot| self.at(location, side, slot))
                })
        })
    }
    pub fn conditional_regions(
        &self,
        location: &MemoryLocation,
        side: CoverageSide,
        slot: SlotId,
    ) -> impl Iterator<Item = (&ResourceCondition, &ConditionalCoverageRegion)> {
        let point = self.point(location, side);
        self.conditional
            .get(&slot)
            .into_iter()
            .flatten()
            .filter(move |r| point.is_some_and(|point| r.points.contains(point)))
            .map(|r| (&r.condition, &r.value))
    }
    fn add<T: PartialEq>(
        column: &mut Vec<CoverageMember<T>>,
        value: T,
        condition: ResourceCondition,
        point: usize,
    ) {
        let index = column
            .iter()
            .position(|old| old.value == value && old.condition == condition)
            .unwrap_or_else(|| {
                let index = column.len();
                column.push(CoverageMember {
                    value,
                    condition,
                    points: Default::default(),
                });
                index
            });
        column[index].points.add(point);
    }
    pub(super) fn build(
        info: &ExecutionFlow,
        layouts: &LayoutTable,
        types: &crate::types::TypeTable,
        plan: &BodyMemoryPlan,
        addresses: &mut AddressTable,
        timings: &AddressProfile,
    ) -> Result<Self, MemoryErrorKind> {
        let body = info
            .bodies
            .get(&plan.key)
            .ok_or_else(|| MemoryErrorKind::MissingEvidence("missing coverage flow".into()))?;
        let mut builder = Builder {
            timings,
            layouts,
            types,
            addresses,
            table: Self {
                guards: Some(body.bindings.guards.clone()),
                ..Self::default()
            },
        };
        let mut bindings = timings.measure(Phase::BindingIndex, || {
            bindings::Bindings::new(&body.bindings)
        });
        let mut counts = HashMap::new();
        let mut previous = None;
        let mut next = 0;
        for step in &body.updates.visits {
            let location = MemoryLocation::visit(&step.source, &mut counts);
            if let Some(places) = info.code.places.get(&location.body) {
                builder
                    .table
                    .places
                    .entry(location.body.clone())
                    .or_insert_with(|| Arc::clone(places));
            }
            // Along an uninterrupted basic block the state at the end of one
            // instruction is already the state at entry to its successor.
            // A join, a suspension, a change of guard or an intervening event
            // breaks that continuity. Keep every visit addressable separately.
            let entry = &body.bindings.points[step.before.ordinal()];
            let shared = previous.and_then(|(end, membership): (StoragePointId, usize)| {
                let prior = &body.bindings.points[end.ordinal()];
                (end.ordinal() + 1 == step.before.ordinal()
                    && prior.source.body == entry.source.body
                    && prior.source.calls == entry.source.calls
                    && prior.source.block == entry.source.block
                    && prior.source.instruction?.checked_add(1) == entry.source.instruction
                    && entry.source.instruction.is_some()
                    && prior.namespace == entry.namespace
                    && prior.source.activation == entry.source.activation
                    && prior.source.when == entry.source.when
                    && prior.runtime
                    && entry.runtime
                    && prior.source.mode == crate::ownership::EvolvingFlowMode::Running
                    && prior.source.mode == entry.source.mode)
                    .then_some(membership)
            });
            let before = if let Some(at) = shared {
                at
            } else {
                let at = next;
                next += 1;
                builder.state(
                    &mut bindings,
                    &body.bindings,
                    &info.identities,
                    step.before,
                    at,
                )?;
                at
            };
            let after = next;
            next += 1;
            for &(_, point) in &step.endings {
                builder.state(
                    &mut bindings,
                    &body.bindings,
                    &info.identities,
                    point,
                    after,
                )?;
            }
            previous = match step.endings.as_slice() {
                [(_, point)] if step.instruction.is_some() => Some((*point, after)),
                _ => None,
            };
            builder
                .table
                .index
                .insert(location.clone(), [before, after]);
            builder.table.locations.push(location);
        }
        for (&slot, column) in &builder.table.regions {
            for (index, row) in column.iter().enumerate() {
                for length in 1..=row.value.path.len() {
                    builder
                        .table
                        .components
                        .entry(slot)
                        .or_default()
                        .entry(row.value.path[..length].to_vec())
                        .or_default()
                        .push(index);
                }
            }
        }
        Ok(builder.table)
    }
}
struct Builder<'a> {
    timings: &'a AddressProfile,
    layouts: &'a LayoutTable,
    types: &'a crate::types::TypeTable,
    addresses: &'a mut AddressTable,
    table: CoverageTable,
}
impl Builder<'_> {
    fn state(
        &mut self,
        cursor: &mut bindings::Bindings,
        bindings: &BindingState<'_>,
        ids: &crate::ownership::OwnershipIdentities,
        point: StoragePointId,
        membership: usize,
    ) -> Result<(), MemoryErrorKind> {
        let _geometry = self.timings.start(Phase::Geometry);
        cursor.seek(bindings, point);
        let saved = &bindings.points[point.ordinal()];
        for &node in cursor.projections(saved.namespace) {
            let when = saved.source.when;
            let invalid = |e| MemoryErrorKind::MissingEvidence(format!("invalid selection: {e:?}"));
            for (under, &selection) in bindings
                .projections
                .at(&bindings.guards, &(saved.namespace, node), point, when)
                .map_err(invalid)?
            {
                if let Some(condition) = bindings
                    .point_condition(point, when)
                    .map_err(invalid)?
                    .and(&bindings.guards, under)
                    .map_err(invalid)?
                {
                    CoverageTable::add(
                        self.table.selections.entry(node).or_default(),
                        selection,
                        condition,
                        membership,
                    );
                }
            }
        }
        let mut slots = bindings
            .slots
            .position_slots(bindings.points[point.ordinal()].namespace, point);
        while let Some(slot) = self.timings.measure(Phase::SlotScan, || slots.next()) {
            for binding in cursor.get(bindings, slot, ids, self.types, self.timings)? {
                self.publish(binding, membership)?;
            }
        }
        Ok(())
    }

    fn publish(
        &mut self,
        resolved: &bindings::Binding,
        membership: usize,
    ) -> Result<(), MemoryErrorKind> {
        let coverage = &resolved.operand;
        let slot = coverage.slot;
        let root = &coverage.root.value;
        CoverageTable::add(
            self.table.roots.entry(slot).or_default(),
            (root.position.clone(), root.ty),
            coverage.root.condition.clone(),
            membership,
        );
        if let Some(symbol) = resolved.symbol {
            let names = self.table.names.entry(symbol).or_default();
            for binding in &resolved.storage {
                let index = names
                    .iter()
                    .position(|(existing, _)| existing == binding)
                    .unwrap_or_else(|| {
                        let index = names.len();
                        names.push((binding.clone(), Default::default()));
                        index
                    });
                names[index].1.add(membership);
            }
        }
        for fact in &coverage.pieces {
            let _regions = self.timings.start(Phase::Regions);
            let piece = &fact.value;
            let mut regions = vec![];
            let layout = self
                .layouts
                .get(piece.ty)
                .ok_or(MemoryErrorKind::MissingLayout(piece.ty))?;
            match &piece.kind {
                CoveragePieceKind::Leaf => {
                    let address = if let Some(address) = self.addresses.value(piece.storage) {
                        address.id
                    } else if layout.layout.size == 0 {
                        let address = self
                            .addresses
                            .declare(
                                StoragePlace {
                                    base: StorageBase::Vacant,
                                    offset: 0,
                                },
                                AddressSize::Known(0),
                                layout.layout.align,
                            )
                            .map_err(|_| MemoryErrorKind::InvalidLayout)?;
                        self.addresses.bind_value(piece.storage, address);
                        address
                    } else {
                        continue;
                    };
                    regions.push(RegionTemplate {
                        path: piece.path.clone(),
                        address,
                        start: 0,
                        end: Some(layout.layout.size),
                    });
                }
                CoveragePieceKind::Tag => {
                    let enumeration = layout.enumeration.as_ref().ok_or_else(|| {
                        MemoryErrorKind::MissingEvidence(
                            "missing saved enum coverage layout".into(),
                        )
                    })?;
                    if let Some(address) = self.addresses.value(piece.storage).map(|a| a.id) {
                        regions.push(RegionTemplate {
                            path: piece.path.clone(),
                            address,
                            start: enumeration.tag_offset,
                            end: Some(
                                enumeration
                                    .tag_offset
                                    .checked_add(enumeration.tag_layout.size)
                                    .ok_or(MemoryErrorKind::Overflow)?,
                            ),
                        });
                    }
                }
                CoveragePieceKind::Sequence(length) => {
                    let cell = match self.types.get(piece.ty) {
                        Some(crate::types::Type::Sequence(element)) => {
                            super::regions::sequence_cell_layout(
                                *element,
                                self.layouts,
                                self.types,
                            )?
                        }
                        Some(crate::types::Type::Builtin(crate::ast::BuiltinTypeKind::Str)) => {
                            Layout { size: 1, align: 1 }
                        }
                        _ => {
                            return Err(MemoryErrorKind::MissingEvidence(
                                "sequence coverage has no saved sequence type".into(),
                            ));
                        }
                    };
                    let Some(descriptor) = self.addresses.value(piece.storage).map(|a| a.id) else {
                        continue;
                    };
                    let address = self.addresses.sequence_data_address(descriptor, cell);
                    let length = match length {
                        CoverageLength::Bytes(bytes) => Some(*bytes),
                        CoverageLength::Items(items) => Some(
                            items
                                .checked_mul(cell.size)
                                .ok_or(MemoryErrorKind::Overflow)?,
                        ),
                        CoverageLength::Initialized => None,
                    };
                    CoverageTable::add(
                        self.table.conditional.entry(slot).or_default(),
                        ConditionalCoverageRegion {
                            position: root.position.clone(),
                            ty: root.ty,
                            region: RegionTemplate {
                                path: piece.path.clone(),
                                address,
                                start: 0,
                                end: length,
                            },
                            holes: coverage
                                .holes
                                .iter()
                                .filter(|h| {
                                    h.hole.path == piece.path && h.hole.descriptor == piece.storage
                                })
                                .cloned()
                                .collect(),
                        },
                        fact.condition.clone(),
                        membership,
                    );
                    let mut holes = vec![];
                    let mut unknown = false;
                    for saved in coverage
                        .holes
                        .iter()
                        .filter(|h| h.hole.path == piece.path && h.hole.descriptor == piece.storage)
                    {
                        let hole = &saved.hole;
                        match hole.coordinates {
                            Some(SelectionRegion::Bytes(Some(range))) => {
                                if !range.is_empty() {
                                    holes.push(range);
                                }
                            }
                            Some(SelectionRegion::Element(Some(index))) => {
                                let start = index
                                    .checked_mul(cell.size)
                                    .ok_or(MemoryErrorKind::Overflow)?;
                                holes.push(ByteRange {
                                    start,
                                    end: start
                                        .checked_add(cell.size)
                                        .ok_or(MemoryErrorKind::Overflow)?,
                                });
                            }
                            _ => {
                                unknown = true;
                                break;
                            }
                        }
                    }
                    if unknown {
                        continue;
                    }
                    holes.sort();
                    let mut start = 0;
                    for hole in holes {
                        if hole.start > start {
                            regions.push(RegionTemplate {
                                path: piece.path.clone(),
                                address,
                                start,
                                end: Some(hole.start),
                            });
                        }
                        start = start.max(hole.end);
                    }
                    if length.is_none_or(|end| start < end) || (start == 0 && length == Some(0)) {
                        regions.push(RegionTemplate {
                            path: piece.path.clone(),
                            address,
                            start,
                            end: length,
                        });
                    }
                }
            }
            for region in regions {
                if !matches!(piece.kind, CoveragePieceKind::Sequence(_)) {
                    CoverageTable::add(
                        self.table.conditional.entry(slot).or_default(),
                        ConditionalCoverageRegion {
                            position: root.position.clone(),
                            ty: root.ty,
                            region: region.clone(),
                            holes: vec![],
                        },
                        fact.condition.clone(),
                        membership,
                    );
                }
                CoverageTable::add(
                    self.table.regions.entry(slot).or_default(),
                    region,
                    fact.condition.clone(),
                    membership,
                );
            }
        }
        Ok(())
    }
}
