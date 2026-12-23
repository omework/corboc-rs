//! Flat physical coverage published from saved ownership witnesses. These are
//! access resources, not another ownership/initialization/restitution validator.
use super::*;
use crate::ownership::{
    ByteRange, GuardedBodyProof, GuardedCoverageHole, GuardProof, ResourceCondition, CoverageLength, CoveragePieceKind, OwnershipPosition,
    SelectionRegion, SlotId, StoragePointId,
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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CoverageTable {
    guards: Option<GuardProof>,
    conditional: BTreeMap<SlotId, Vec<CoverageMember<ConditionalCoverageRegion>>>,
    roots: BTreeMap<SlotId, Vec<CoverageMember<(OwnershipPosition, TypeId)>>>,
    regions: BTreeMap<SlotId, Vec<CoverageMember<RegionTemplate>>>,
    step_count: usize,
}
impl CoverageTable {
    /// Resolve one requested physical permission from saved geometry columns.
    /// This does not reconstruct a scope, owner stack or ownership checkpoint.
    pub fn at(
        &self,
        step: usize,
        side: CoverageSide,
        slot: SlotId,
    ) -> Option<PositionCoverageTemplate> {
        if step >= self.step_count {
            return None;
        }
        let point = step * 2 + usize::from(side == CoverageSide::After);
        let roots: Vec<_> = self.roots.get(&slot)?.iter().filter(|r| r.points.contains(point)).collect();
        let root = &roots.first()?.value;
        if roots.iter().any(|r| &r.value != root) { return None; }
        let proof = self.guards.as_ref()?;
        let mut regions = vec![];
        let candidates: Vec<_> = self.regions.get(&slot).into_iter().flatten().filter(|r| r.points.contains(point)).collect();
        for candidate in &candidates {
            if regions.contains(&candidate.value) { continue; }
            let conditions = candidates.iter().filter(|r| r.value == candidate.value).map(|r| r.condition.terms().to_vec()).collect::<Vec<_>>();
            if roots.iter().all(|r| proof.all_imply_any_terms(r.condition.terms(), &conditions).unwrap_or(false)) { regions.push(candidate.value.clone()); }
        }
        Some(PositionCoverageTemplate {
            position: root.0.clone(),
            ty: root.1,
            regions,
        })
    }
    pub fn iter(&self) -> impl Iterator<Item = PositionCoverageTemplate> + '_ {
        (0..self.step_count).flat_map(move |step| {
            [CoverageSide::Before, CoverageSide::After]
                .into_iter()
                .flat_map(move |side| {
                    self.roots
                        .keys()
                        .filter_map(move |&slot| self.at(step, side, slot))
                })
        })
    }
    pub fn conditional_regions(&self, step: usize, side: CoverageSide, slot: SlotId) -> impl Iterator<Item=(&ResourceCondition, &ConditionalCoverageRegion)> {
        let point = step * 2 + usize::from(side == CoverageSide::After);
        self.conditional.get(&slot).into_iter().flatten().filter(move |r| r.points.contains(point)).map(|r| (&r.condition, &r.value))
    }
    fn add<T: PartialEq>(column: &mut Vec<CoverageMember<T>>, value: T, condition: ResourceCondition, point: usize) {
        let index = column.iter().position(|old| old.value == value && old.condition == condition).unwrap_or_else(|| {
            let index = column.len(); column.push(CoverageMember { value, condition, points: Default::default() }); index
        });
        column[index].points.add(point);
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
            layouts,
            types,
            addresses,
            table: Self { guards: Some(body.proof.resources.guards.clone()), ..Self::default() },
        };
        for (index, step) in body.proof.steps.iter().enumerate() {
            builder.state(&body.proof, info.identities(), step.before, index * 2)?;
            for &(_, point) in &step.endings { builder.state(&body.proof, info.identities(), point, index * 2 + 1)?; }
            builder.table.step_count += 1;
        }
        Ok(builder.table)
    }
}
struct Builder<'a> {
    layouts: &'a LayoutTable,
    types: &'a crate::types::TypeTable,
    addresses: &'a mut AddressTable,
    table: CoverageTable,
}
impl Builder<'_> {
    fn state(
        &mut self,
        proof: &GuardedBodyProof,
        ids: &crate::ownership::OwnershipIdentities,
        point: StoragePointId,
        membership: usize,
    ) -> Result<(), MemoryErrorKind> {
        for coverage in proof.coverage_at(point, ids, self.types).map_err(|e| MemoryErrorKind::MissingEvidence(format!("invalid saved coverage: {e:?}")))? {
            let slot = coverage.slot;
            let root = &coverage.root.value;
            CoverageTable::add(self.table.roots.entry(slot).or_default(), (root.position.clone(), root.ty), coverage.root.condition.clone(), membership);
            for fact in &coverage.pieces {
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
                        let Some(descriptor) = self.addresses.value(piece.storage).map(|a| a.id)
                        else {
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
                        CoverageTable::add(self.table.conditional.entry(slot).or_default(), ConditionalCoverageRegion {
                            position: root.position.clone(), ty: root.ty,
                            region: RegionTemplate { path: piece.path.clone(), address, start: 0, end: length },
                            holes: coverage.holes.iter().filter(|h| h.hole.path == piece.path && h.hole.descriptor == piece.storage).cloned().collect(),
                        }, fact.condition.clone(), membership);
                        let mut holes = vec![];
                        let mut unknown = false;
                        for saved in coverage.holes.iter().filter(|h| h.hole.path == piece.path && h.hole.descriptor == piece.storage) {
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
                        if length.is_none_or(|end| start < end) || (start == 0 && length == Some(0))
                        {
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
                        CoverageTable::add(self.table.conditional.entry(slot).or_default(), ConditionalCoverageRegion { position: root.position.clone(), ty: root.ty, region: region.clone(), holes: vec![] }, fact.condition.clone(), membership);
                    }
                    CoverageTable::add(self.table.regions.entry(slot).or_default(), region, fact.condition.clone(), membership);
                }
            }
        }
        Ok(())
    }
}
