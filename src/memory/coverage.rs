//! Flat physical coverage published from saved ownership witnesses. These are
//! access resources, not another ownership/initialization/restitution validator.
use super::*;
use crate::ownership::{
    Availability, ByteRange, FlowState, Initialization, OwnershipPosition, OwnershipTree,
    SelectionRegion, SlotId,
};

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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct CoverageStep {
    before: BTreeMap<SlotId, usize>,
    after: BTreeMap<SlotId, usize>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CoverageTable {
    entries: Vec<PositionCoverageTemplate>,
    steps: Vec<CoverageStep>,
}
impl CoverageTable {
    pub fn at(
        &self,
        step: usize,
        side: CoverageSide,
        slot: SlotId,
    ) -> Option<&PositionCoverageTemplate> {
        let row = self.steps.get(step)?;
        let id = match side {
            CoverageSide::Before => row.before.get(&slot),
            CoverageSide::After => row.after.get(&slot),
        }?;
        self.entries.get(*id)
    }
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &PositionCoverageTemplate> {
        self.entries.iter()
    }
    pub(super) fn build(
        info: &OwnershipInfo,
        layouts: &LayoutTable,
        types: &crate::types::TypeTable,
        plan: &BodyMemoryPlan,
        addresses: &mut AddressTable,
    ) -> Result<Self, MemoryErrorKind> {
        let body = info.body(&plan.key).ok_or_else(|| {
            MemoryErrorKind::MissingEvidence("missing coverage ownership proof".into())
        })?;
        let mut builder = Builder {
            info,
            layouts,
            types,
            addresses,
            intern: HashMap::new(),
            table: Self::default(),
        };
        for step in &body.proof.steps {
            let before = builder.state(&step.before)?;
            let after = builder.state(&step.after)?;
            builder.table.steps.push(CoverageStep { before, after });
        }
        Ok(builder.table)
    }
}
struct Builder<'a> {
    info: &'a OwnershipInfo,
    layouts: &'a LayoutTable,
    types: &'a crate::types::TypeTable,
    addresses: &'a mut AddressTable,
    intern: HashMap<PositionCoverageTemplate, usize>,
    table: CoverageTable,
}
impl Builder<'_> {
    fn state(&mut self, state: &FlowState) -> Result<BTreeMap<SlotId, usize>, MemoryErrorKind> {
        let mut result = BTreeMap::new();
        for (&slot, &label) in &state.bindings {
            let Some(owner) = state
                .path
                .lookup(label)
                .and_then(|v| v.owners)
                .and_then(|v| v.stack.active())
                .filter(|o| o.label() == label)
            else {
                continue;
            };
            let ty = self
                .info
                .identities()
                .address(owner.tree().address())
                .ok_or_else(|| MemoryErrorKind::MissingEvidence("missing coverage type".into()))?
                .ty;
            let mut regions = vec![];
            self.tree(owner.tree(), &mut vec![], &mut regions)?;
            let template = PositionCoverageTemplate {
                position: owner.position(),
                ty,
                regions,
            };
            let id = if let Some(id) = self.intern.get(&template) {
                *id
            } else {
                let id = self.table.entries.len();
                self.intern.insert(template.clone(), id);
                self.table.entries.push(template);
                id
            };
            result.insert(slot, id);
        }
        Ok(result)
    }
    fn tree(
        &mut self,
        tree: &OwnershipTree,
        path: &mut Vec<Component>,
        out: &mut Vec<RegionTemplate>,
    ) -> Result<(), MemoryErrorKind> {
        if tree.initialization() == Initialization::Ended
            || tree.availability() == Availability::Transferred
        {
            return Ok(());
        }
        let ty = self
            .info
            .identities()
            .address(tree.address())
            .ok_or_else(|| {
                MemoryErrorKind::MissingEvidence("missing component coverage type".into())
            })?
            .ty;
        let layout = self
            .layouts
            .get(ty)
            .ok_or(MemoryErrorKind::MissingLayout(ty))?;
        let sequence_cell = match self.types.get(ty) {
            Some(crate::types::Type::Sequence(element)) => Some(
                super::regions::sequence_cell_layout(*element, self.layouts, self.types)?,
            ),
            Some(crate::types::Type::Builtin(crate::ast::BuiltinTypeKind::Str)) => {
                Some(Layout { size: 1, align: 1 })
            }
            _ => None,
        };
        if let Some(cell) = sequence_cell {
            if tree.initialization() != Initialization::Initialized {
                return Ok(());
            }
            let Some(descriptor) = self.addresses.value(tree.address()).map(|r| r.id) else {
                return Ok(());
            };
            let data = self.addresses.sequence_data_address(descriptor, cell);
            let bounds = tree.bounds();
            let length = if let Some(range) = bounds.bounds.known() {
                Some(range.len())
            } else {
                tree.initialized_elements()
                    .map(|n| n.checked_mul(cell.size).ok_or(MemoryErrorKind::Overflow))
                    .transpose()?
            };
            let mut holes = vec![];
            for (component, child) in tree.children() {
                if child.availability() == Availability::Available {
                    continue;
                }
                match component {
                    Component::Interval(range, _) => {
                        // Component endpoints are relative to this position;
                        // the backing binding already supplies its absolute start.
                        let start = range.start;
                        let end = range.end;
                        if start != end {
                            holes.push(ByteRange { start, end });
                        }
                    }
                    Component::Index(index) => {
                        let start = index
                            .checked_mul(cell.size)
                            .ok_or(MemoryErrorKind::Overflow)?;
                        let end = start
                            .checked_add(cell.size)
                            .ok_or(MemoryErrorKind::Overflow)?;
                        holes.push(ByteRange { start, end });
                    }
                    Component::Selected(selection) | Component::Element(selection) => {
                        match self.info.identities().selection_region(*selection) {
                            Some(SelectionRegion::Element(Some(index))) => {
                                let start = index
                                    .checked_mul(cell.size)
                                    .ok_or(MemoryErrorKind::Overflow)?;
                                let end = start
                                    .checked_add(cell.size)
                                    .ok_or(MemoryErrorKind::Overflow)?;
                                holes.push(ByteRange { start, end });
                            }
                            Some(SelectionRegion::Bytes(Some(range))) => {
                                if !range.is_empty() {
                                    holes.push(range);
                                }
                            }
                            // No numeric complement without evaluated bounds.
                            _ => return Ok(()),
                        }
                    }
                    _ => {}
                }
            }
            holes.sort();
            let mut start = 0;
            for hole in holes {
                if hole.start > start {
                    out.push(RegionTemplate {
                        path: path.clone(),
                        address: data,
                        start,
                        end: Some(hole.start),
                    });
                }
                start = start.max(hole.end);
            }
            if length.is_none_or(|end| start < end) || (start == 0 && length == Some(0)) {
                out.push(RegionTemplate {
                    path: path.clone(),
                    address: data,
                    start,
                    end: length,
                });
            }
            // Inserted payloads can remain in independent stable reservations.
            // Cell coverage alone does not describe those linked possessions.
            if let Some(contents) = tree.sequence_contents() {
                for stored in contents.inserted() {
                    if let Some(child) = tree.children().get(&stored.component) {
                        path.push(stored.component);
                        self.tree(child, path, out)?;
                        path.pop();
                    }
                }
            }
            return Ok(());
        }
        if let Some(enumeration) = &layout.enumeration {
            if tree.initialization() == Initialization::Initialized {
                if let Some(address) = self.addresses.value(tree.address()).map(|r| r.id) {
                    out.push(RegionTemplate {
                        path: path.clone(),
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
        }
        if !tree.children().is_empty() {
            for (&component, child) in tree.children() {
                if let Component::Alternative(tag, _) = component {
                    if tree.alternatives().is_some_and(|tags| !tags.contains(&tag)) {
                        continue;
                    }
                }
                path.push(component);
                self.tree(child, path, out)?;
                path.pop();
            }
        } else if tree.initialization() == Initialization::Initialized
            && layout.enumeration.is_none()
        {
            let address = if let Some(a) = self.addresses.value(tree.address()) {
                a.id
            } else if layout.layout.size == 0 {
                let a = self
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
                self.addresses.bind_value(tree.address(), a);
                a
            } else {
                return Ok(());
            };
            out.push(RegionTemplate {
                path: path.clone(),
                address,
                start: 0,
                end: Some(layout.layout.size),
            });
        }
        Ok(())
    }
}
