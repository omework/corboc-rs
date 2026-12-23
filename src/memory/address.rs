//! Compiler-owned bounded storage identities. Source code uses resolved names;
//! numerical virtual bases are supplied only by runtime reservation bindings.
use super::*;
use crate::{
    ownership::{EvolvingResourceProof, StoragePointId},
    symbol::SymbolId,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MemoryAddressId(pub usize);
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddressSize {
    Known(u64),
    Capacity(RegionCapacity),
}
impl AddressSize {
    pub fn fixed(&self) -> Option<u64> {
        match self {
            Self::Known(n) => Some(*n),
            Self::Capacity(RegionCapacity::Fixed(s)) => Some(s.bytes),
            _ => None,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddressLocation {
    Storage(StoragePlace),
    Derived {
        parent: MemoryAddressId,
        offset: u64,
    },
    /// Initialized sequence payload; binding is separate from descriptor bytes
    /// and fixed-capacity reservation. No payload reads occur on resolution.
    SequenceData {
        descriptor: MemoryAddressId,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundedAddress {
    pub id: MemoryAddressId,
    pub location: AddressLocation,
    pub size: AddressSize,
    pub alignment: u64,
    pub reservation: Option<ReservationId>,
    pub requires_runtime_check: bool,
    pub forbidden_tail: u64,
}
impl BoundedAddress {
    pub fn bounds(&self) -> Option<std::ops::Range<u64>> {
        let start = match &self.location {
            AddressLocation::Storage(p) => p.offset,
            AddressLocation::Derived { offset, .. } => *offset,
            AddressLocation::SequenceData { .. } => 0,
        };
        Some(start..start.checked_add(self.size.fixed()?)?)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddressError {
    UnknownAddress,
    Unbound,
    Unavailable,
    OutOfBounds,
    Misaligned,
    Overflow,
    InvalidSize,
    DeadAllocation,
    Uncommitted,
    ConflictingBinding,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoundsProof {
    Proven,
    RuntimeCheck,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddressTable {
    entries: Vec<BoundedAddress>,
    values: BTreeMap<AddressId, MemoryAddressId>,
    dependencies: Vec<(MemoryAddressId, MemoryAddressId)>,
    coverage: CoverageTable,
    sequence_data: BTreeMap<MemoryAddressId, (MemoryAddressId, Layout)>,
}
impl AddressTable {
    pub fn coverage(&self) -> &CoverageTable {
        &self.coverage
    }
    pub(super) fn bind_value(&mut self, value: AddressId, address: MemoryAddressId) {
        self.values.insert(value, address);
    }
    pub fn sequence_data(&self, descriptor: MemoryAddressId) -> Option<(MemoryAddressId, Layout)> {
        self.sequence_data.get(&descriptor).copied()
    }
    pub(super) fn sequence_data_address(
        &mut self,
        descriptor: MemoryAddressId,
        cell: Layout,
    ) -> MemoryAddressId {
        if let Some((id, _)) = self.sequence_data.get(&descriptor) {
            return *id;
        }
        let id = MemoryAddressId(self.entries.len());
        self.entries.push(BoundedAddress {
            id,
            location: AddressLocation::SequenceData { descriptor },
            size: AddressSize::Capacity(RegionCapacity::Inherited { fallback: None }),
            alignment: cell.align,
            reservation: None,
            requires_runtime_check: true,
            forbidden_tail: 0,
        });
        self.sequence_data.insert(descriptor, (id, cell));
        id
    }
    pub fn declare(
        &mut self,
        place: StoragePlace,
        size: AddressSize,
        alignment: u64,
    ) -> Result<MemoryAddressId, AddressError> {
        if alignment == 0 || !alignment.is_power_of_two() {
            return Err(AddressError::Misaligned);
        }
        if let Some(size) = size.fixed() {
            place
                .offset
                .checked_add(size)
                .ok_or(AddressError::Overflow)?;
        }
        let id = MemoryAddressId(self.entries.len());
        self.entries.push(BoundedAddress {
            id,
            location: AddressLocation::Storage(place),
            size,
            alignment,
            reservation: None,
            requires_runtime_check: false,
            forbidden_tail: 0,
        });
        Ok(id)
    }
    pub fn get(&self, id: MemoryAddressId) -> Option<&BoundedAddress> {
        self.entries.get(id.0)
    }
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &BoundedAddress> {
        self.entries.iter()
    }
    pub fn value(&self, id: AddressId) -> Option<&BoundedAddress> {
        self.get(*self.values.get(&id)?)
    }
    pub fn dependencies(&self) -> &[(MemoryAddressId, MemoryAddressId)] {
        &self.dependencies
    }
    pub fn check(
        &self,
        id: MemoryAddressId,
        offset: u64,
        size: u64,
        alignment: u64,
    ) -> Result<BoundsProof, AddressError> {
        let address = self.get(id).ok_or(AddressError::UnknownAddress)?;
        if alignment == 0 || !alignment.is_power_of_two() {
            return Err(AddressError::Misaligned);
        }
        let end = offset.checked_add(size).ok_or(AddressError::Overflow)?;
        if address.size.fixed().is_some_and(|bound| end > bound) {
            return Err(AddressError::OutOfBounds);
        }
        if address.alignment >= alignment && offset % alignment != 0 {
            return Err(AddressError::Misaligned);
        }
        Ok(
            if address.size.fixed().is_some()
                && address.alignment >= alignment
                && !address.requires_runtime_check
            {
                BoundsProof::Proven
            } else {
                BoundsProof::RuntimeCheck
            },
        )
    }
    pub fn derive(
        &mut self,
        parent: MemoryAddressId,
        offset: u64,
        size: u64,
        alignment: u64,
    ) -> Result<MemoryAddressId, AddressError> {
        let proof = self.check(parent, offset, size, alignment)?;
        let id = MemoryAddressId(self.entries.len());
        self.entries.push(BoundedAddress {
            id,
            location: AddressLocation::Derived { parent, offset },
            size: AddressSize::Known(size),
            alignment,
            reservation: None,
            requires_runtime_check: proof == BoundsProof::RuntimeCheck,
            forbidden_tail: 0,
        });
        Ok(id)
    }
    /// Lookup uses saved symbol/owner facts. It never runs name or ownership resolution.
    pub fn resolve_symbol(
        &self,
        symbol: SymbolId,
        evidence: &EvolvingResourceProof,
        point: StoragePointId,
    ) -> Result<&BoundedAddress, AddressError> {
        let when = evidence.guards.truth();
        let context = evidence.point_condition(point, when).map_err(|_| AddressError::UnknownAddress)?;
        let positions = evidence.named_positions.get(&symbol).ok_or(AddressError::UnknownAddress)?;
        let mut selected = None;
        for position in positions {
            for (under, &address) in evidence.storage.at(&evidence.guards, position, point, when).map_err(|_| AddressError::UnknownAddress)? {
                let Some(condition) = context.and(&evidence.guards, under).map_err(|_| AddressError::UnknownAddress)? else { continue; };
                let available = evidence.available.at(&evidence.guards, position, point, when).map_err(|_| AddressError::UnknownAddress)?.into_iter().map(|(g,_)| g).collect::<Vec<_>>();
                if !condition.covered_by(&evidence.guards, &available).map_err(|_| AddressError::UnknownAddress)? { return Err(AddressError::Unavailable); }
                let actual = self.value(address).ok_or(AddressError::UnknownAddress)?;
                if selected.is_some_and(|prior: &BoundedAddress| prior.id != actual.id) { return Err(AddressError::Unbound); }
                selected = Some(actual);
            }
        }
        selected.ok_or(AddressError::UnknownAddress)
    }

    pub(super) fn build(
        info: &crate::ownership::OwnershipInfo,
        layouts: &LayoutTable,
        plan: &BodyMemoryPlan,
        types: &crate::types::TypeTable,
    ) -> Result<Self, MemoryErrorKind> {
        let mut table = Self::default();
        for r in &plan.reservations {
            let id = MemoryAddressId(table.entries.len());
            debug_assert_eq!(id, r.address);
            table.entries.push(BoundedAddress {
                id,
                location: AddressLocation::Storage(r.place.clone()),
                size: r.size.clone(),
                alignment: r.alignment,
                reservation: Some(r.id),
                requires_runtime_check: matches!(r.place.base, StorageBase::Projection(..)),
                forbidden_tail: r.forbidden_tail,
            });
        }
        for (&value, place) in &plan.addresses {
            if place.base == StorageBase::Vacant {
                continue;
            }
            let ty = info
                .identities()
                .address(value)
                .ok_or_else(|| MemoryErrorKind::MissingEvidence("missing address type".into()))?
                .ty;
            let layout = layouts
                .get(ty)
                .ok_or(MemoryErrorKind::MissingLayout(ty))?
                .layout;
            let id = if let Some(r) = plan
                .reservations
                .iter()
                .find(|r| r.kind == ReservationKind::Value && r.witness == value)
            {
                r.address
            } else {
                let id = MemoryAddressId(table.entries.len());
                table.entries.push(BoundedAddress {
                    id,
                    location: AddressLocation::Storage(place.clone()),
                    size: AddressSize::Known(layout.size),
                    alignment: layout.align,
                    reservation: None,
                    requires_runtime_check: matches!(place.base, StorageBase::Projection(..)),
                    forbidden_tail: 0,
                });
                id
            };
            table.values.insert(value, id);
        }
        for allocation in &plan.reservations {
            if let Some(owner) = allocation.owner {
                table
                    .dependencies
                    .push((plan.reservations[owner.0].address, allocation.address));
            }
        }
        for region in &plan.regions {
            let backing = plan.reservations[region.reservation.0].address;
            for descriptor in &region.descriptors {
                if let Some(&owner) = table.values.get(descriptor) {
                    table.dependencies.push((owner, backing));
                }
            }
        }
        for address in &table.entries {
            let AddressLocation::Storage(place) = &address.location else {
                continue;
            };
            let available = match place.base {
                StorageBase::Reservation(id) => {
                    plan.reservations.get(id.0).and_then(|r| r.size.fixed())
                }
                StorageBase::Attached(id) => {
                    plan.reservations.get(id.0).and_then(|r| r.size.fixed())
                }
                StorageBase::StateFrame => plan.frame.as_ref().map(|f| f.layout.size),
                _ => None,
            };
            if let (Some(size), Some(bound)) = (address.size.fixed(), available) {
                if place.offset.checked_add(size).is_none_or(|end| end > bound) {
                    return Err(MemoryErrorKind::IncompatiblePlacement(
                        "bounded address exceeds its containing reservation".into(),
                    ));
                }
            }
        }
        table.coverage = CoverageTable::build(info, layouts, types, plan, &mut table)?;
        Ok(table)
    }
}
#[derive(Clone, Debug, Default)]
pub struct AddressResource {
    bodies: HashMap<BodyKey, AddressTable>,
}
impl AddressResource {
    pub fn body(&self, key: &BodyKey) -> Option<&AddressTable> {
        self.bodies.get(key)
    }
    pub(super) fn build(
        info: &crate::ownership::OwnershipInfo,
        layouts: &LayoutTable,
        bodies: &HashMap<BodyKey, BodyMemoryPlan>,
        types: &crate::types::TypeTable,
    ) -> Result<Self, MemoryErrorKind> {
        let mut result = Self::default();
        for (key, plan) in bodies {
            result.bodies.insert(
                key.clone(),
                AddressTable::build(info, layouts, plan, types)?,
            );
        }
        Ok(result)
    }
}

/// A compiler/runtime token for a narrowed view of one live reservation.
/// Fields are private so deriving an address cannot forge wider bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VirtualAddress {
    pub(super) instance: InstanceId,
    pub(super) start: u64,
    pub(super) size: u64,
}
impl VirtualAddress {
    pub fn instance(&self) -> InstanceId {
        self.instance
    }
    pub fn start(&self) -> u64 {
        self.start
    }
    pub fn size(&self) -> u64 {
        self.size
    }
    pub fn bounds(&self) -> std::ops::Range<u64> {
        self.start..self.start + self.size
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddressBindings {
    bases: BTreeMap<StorageBase, VirtualAddress>,
    sequence_views: BTreeMap<MemoryAddressId, VirtualAddress>,
}
impl AddressBindings {
    pub fn bind(&mut self, base: StorageBase, address: VirtualAddress) {
        self.bases.insert(base, address);
    }
    pub fn bind_sequence_data(
        &mut self,
        table: &AddressTable,
        descriptor: MemoryAddressId,
        backing: VirtualAddress,
        initialized: u64,
        cursor: &CursorModel,
    ) -> Result<(), AddressError> {
        let (_, cell) = table
            .sequence_data(descriptor)
            .ok_or(AddressError::UnknownAddress)?;
        let size = initialized
            .checked_mul(cell.size)
            .ok_or(AddressError::Overflow)?;
        let view = cursor.derive_address(backing, 0, size, cell.align)?;
        self.sequence_views.insert(descriptor, view);
        Ok(())
    }
    pub fn access_coverage(
        &self,
        table: &AddressTable,
        coverage: &PositionCoverage,
        region: &BoundedRegion,
        cursor: &mut CursorModel,
        alignment: u64,
    ) -> Result<u64, AddressError> {
        coverage.check(table, region, alignment)?;
        coverage.check_instance(region.address, self.resolve(table, region.address, cursor)?)?;
        self.access(
            table,
            region.address,
            cursor,
            region.bounds.start,
            region.bounds.len(),
            alignment,
        )
    }
    pub fn resolve(
        &self,
        table: &AddressTable,
        id: MemoryAddressId,
        cursor: &CursorModel,
    ) -> Result<VirtualAddress, AddressError> {
        let address = table.get(id).ok_or(AddressError::UnknownAddress)?;
        let (base, offset) = match &address.location {
            AddressLocation::Derived { parent, offset } => {
                (self.resolve(table, *parent, cursor)?, *offset)
            }
            AddressLocation::SequenceData { descriptor } => (
                *self
                    .sequence_views
                    .get(descriptor)
                    .ok_or(AddressError::Unbound)?,
                0,
            ),
            AddressLocation::Storage(place) => (
                *self.bases.get(&place.base).ok_or(AddressError::Unbound)?,
                place.offset,
            ),
        };
        let size = address.size.fixed().unwrap_or(
            base.size
                .checked_sub(offset)
                .ok_or(AddressError::OutOfBounds)?,
        );
        let resolved = cursor.derive_address(base, offset, size, address.alignment)?;
        if address.forbidden_tail > 0 {
            cursor.require_tail(resolved, address.forbidden_tail)?;
        }
        Ok(resolved)
    }
    pub fn access(
        &self,
        table: &AddressTable,
        id: MemoryAddressId,
        cursor: &mut CursorModel,
        offset: u64,
        size: u64,
        alignment: u64,
    ) -> Result<u64, AddressError> {
        cursor.access_address(self.resolve(table, id, cursor)?, offset, size, alignment)
    }
}

impl AddressBindings {
    /// Forward existing bounded reservations into a stored activation's ABI.
    /// No bytes move and no allocation is repeated by the callee.
    pub fn forward_owned(
        &self,
        caller: &BodyMemoryPlan,
        caller_addresses: &AddressTable,
        binding: &OwnedReservationBinding,
        callee: &BodyMemoryPlan,
        callee_addresses: &AddressTable,
        cursor: &CursorModel,
        target: &mut AddressBindings,
    ) -> Result<(), AddressError> {
        if binding.body != callee.key {
            return Err(AddressError::Unbound);
        }
        caller
            .reservations
            .get(binding.reservation.0)
            .ok_or(AddressError::UnknownAddress)?;
        callee
            .reservations
            .get(binding.requirement.0)
            .ok_or(AddressError::UnknownAddress)?;
        let owner = caller_addresses
            .value(binding.owner)
            .ok_or(AddressError::UnknownAddress)?;
        let AddressLocation::Storage(owner_place) = &owner.location else {
            return Err(AddressError::Unbound);
        };
        let frame = self.resolve(caller_addresses, owner.id, cursor)?;
        let layout = callee.frame.as_ref().ok_or(AddressError::Unbound)?.layout;
        let frame = cursor.derive_address(frame, 0, layout.size, layout.align)?;
        let calls = Self::creation_calls(caller, binding.owner)?;
        let mut draft = target.clone();
        self.forward_root(
            caller,
            caller_addresses,
            callee,
            callee_addresses,
            StorageBase::StateFrame,
            owner_place,
            frame,
            &calls,
            cursor,
            &mut draft,
        )?;
        *target = draft;
        Ok(())
    }
}

impl AddressBindings {
    /// Supply ordinary result storage and all linked owned reservations. The
    /// recipient only receives bounded views of the caller's existing bytes.
    pub fn forward_result(
        &self,
        caller: &BodyMemoryPlan,
        caller_addresses: &AddressTable,
        result: AddressId,
        callee: &BodyMemoryPlan,
        callee_addresses: &AddressTable,
        cursor: &CursorModel,
        target: &mut AddressBindings,
    ) -> Result<(), AddressError> {
        let value = caller_addresses
            .value(result)
            .ok_or(AddressError::UnknownAddress)?;
        let AddressLocation::Storage(actual_place) = &value.location else {
            return Err(AddressError::Unbound);
        };
        let call = caller
            .calls
            .iter()
            .find(|c| c.callee == callee.key && c.output == Some(result));
        let result_place = call
            .and_then(|c| c.destination.as_ref())
            .unwrap_or(actual_place);
        let result_address = if result_place == actual_place {
            self.resolve(caller_addresses, value.id, cursor)?
        } else {
            let base = *self
                .bases
                .get(&result_place.base)
                .ok_or(AddressError::Unbound)?;
            cursor.derive_address(
                base,
                result_place.offset,
                value.size.fixed().ok_or(AddressError::Unbound)?,
                value.alignment,
            )?
        };
        let calls = if let Some(call) = call {
            vec![call.node]
        } else {
            let r = caller
                .reservations
                .iter()
                .find(|r| r.witness == result)
                .ok_or(AddressError::UnknownAddress)?;
            r.calls
                .iter()
                .copied()
                .chain(std::iter::once(caller.sites[r.site.0].key.node))
                .collect()
        };
        let mut draft = target.clone();
        self.forward_root(
            caller,
            caller_addresses,
            callee,
            callee_addresses,
            StorageBase::Result,
            result_place,
            result_address,
            &calls,
            cursor,
            &mut draft,
        )?;
        for value in callee.returned.keys() {
            if let Some(address) = callee_addresses.value(*value) {
                if matches!(
                    &address.location,
                    AddressLocation::Storage(StoragePlace {
                        base: StorageBase::Result,
                        ..
                    })
                ) {
                    draft.resolve(callee_addresses, address.id, cursor)?;
                }
            }
        }
        *target = draft;
        Ok(())
    }
}

impl AddressBindings {
    /// Supply linked requirements rooted in a resolved input or other external
    /// bounded value. All storage and provenance come from the saved plans.
    pub fn forward_external(
        &self,
        caller: &BodyMemoryPlan,
        caller_addresses: &AddressTable,
        actual: AddressId,
        invocation: NodeId,
        root: StorageBase,
        callee: &BodyMemoryPlan,
        callee_addresses: &AddressTable,
        cursor: &CursorModel,
        target: &mut AddressBindings,
    ) -> Result<(), AddressError> {
        let value = caller_addresses
            .value(actual)
            .ok_or(AddressError::UnknownAddress)?;
        let AddressLocation::Storage(place) = &value.location else {
            return Err(AddressError::Unbound);
        };
        let address = self.resolve(caller_addresses, value.id, cursor)?;
        let mut draft = target.clone();
        self.forward_root(
            caller,
            caller_addresses,
            callee,
            callee_addresses,
            root,
            place,
            address,
            &[invocation],
            cursor,
            &mut draft,
        )?;
        *target = draft;
        Ok(())
    }
    fn forward_root(
        &self,
        caller: &BodyMemoryPlan,
        caller_addresses: &AddressTable,
        callee: &BodyMemoryPlan,
        callee_addresses: &AddressTable,
        root: StorageBase,
        actual: &StoragePlace,
        address: VirtualAddress,
        calls: &[NodeId],
        cursor: &CursorModel,
        target: &mut AddressBindings,
    ) -> Result<(), AddressError> {
        self.forward_roots(
            caller,
            caller_addresses,
            callee,
            callee_addresses,
            &[(root, actual.clone(), address)],
            &BTreeMap::new(),
            calls,
            cursor,
            target,
        )
    }
    fn forward_roots(
        &self,
        caller: &BodyMemoryPlan,
        caller_addresses: &AddressTable,
        callee: &BodyMemoryPlan,
        callee_addresses: &AddressTable,
        roots: &[(StorageBase, StoragePlace, VirtualAddress)],
        selected: &BTreeMap<StorageBase, StoragePlace>,
        calls: &[NodeId],
        cursor: &CursorModel,
        target: &mut AddressBindings,
    ) -> Result<(), AddressError> {
        let mut mapped = BTreeMap::new();
        let mut supplied_views: Vec<(StorageBase, StoragePlace, VirtualAddress)> = vec![];
        for (root, link, address) in roots {
            // Structural containment follows the selected physical candidate.
            // Attachment lookup still follows the descriptor link.
            let place = selected.get(root).unwrap_or(link);
            for (other_root, other_place, other) in &supplied_views {
                let overlap = (other.instance == address.instance && other.start == address.start)
                    || (other.start < address.start + address.size
                        && address.start < other.start + other.size);
                // A captured input may be physically contained in its own stored
                // frame. This saved structural relationship is not an independent
                // result buffer alias. Preserve the matching bounded derivation.
                let containment = match (root, other_root) {
                    (StorageBase::Input(_), StorageBase::StateFrame) => {
                        address.start >= other.start
                            && address.start + address.size <= other.start + other.size
                    }
                    (StorageBase::StateFrame, StorageBase::Input(_)) => {
                        other.start >= address.start
                            && other.start + other.size <= address.start + address.size
                    }
                    _ => false,
                } && place.base == other_place.base
                    && address.instance == other.instance
                    && address.start.checked_sub(place.offset)
                        == other.start.checked_sub(other_place.offset);
                if overlap && !containment {
                    return Err(AddressError::ConflictingBinding);
                }
            }
            supplied_views.push((root.clone(), place.clone(), *address));
            mapped.insert(root.clone(), link.clone());
            target.bind(root.clone(), *address);
        }
        let mut pending: Vec<_> = callee
            .reservations
            .iter()
            .filter(|r| {
                matches!(r.place.base, StorageBase::Attached(id) if id == r.id)
                    && r.place.offset == 0
                    && attachment_root(&callee.reservations, &r.place)
                        .is_some_and(|root| mapped.contains_key(&root))
            })
            .collect();
        while !pending.is_empty() {
            let before = pending.len();
            for requirement in pending.clone() {
                let holder = requirement.holder.as_ref().ok_or(AddressError::Unbound)?;
                let actual_holder = match remap_storage(holder, &mapped) {
                    Ok(place) => place,
                    Err(AddressError::Unbound) => continue,
                    Err(e) => return Err(e),
                };
                let mut candidates = caller.reservations.iter().filter(|r| {
                    (r.holder.as_ref() == Some(&actual_holder)
                        || caller
                            .supplied_bindings
                            .get(&r.id)
                            .is_some_and(|links| links.contains(&actual_holder)))
                        && same_requirement(caller, r, callee, requirement, calls)
                });
                let supplied = candidates.next().ok_or(AddressError::Unbound)?;
                if candidates.next().is_some() {
                    return Err(AddressError::Unbound);
                }
                let supplied_address = self.resolve(caller_addresses, supplied.address, cursor)?;
                if supplied_views.iter().any(|(_, _, other)| {
                    (other.start < supplied_address.start + supplied_address.size
                        && supplied_address.start < other.start + other.size)
                        || (other.instance == supplied_address.instance
                            && other.start == supplied_address.start)
                }) {
                    return Err(AddressError::ConflictingBinding);
                }
                supplied_views.push((
                    requirement.place.base.clone(),
                    supplied.place.clone(),
                    supplied_address,
                ));
                target.bind(requirement.place.base.clone(), supplied_address);
                target.resolve(callee_addresses, requirement.address, cursor)?;
                mapped.insert(requirement.place.base.clone(), supplied.place.clone());
                pending.retain(|r| r.id != requirement.id);
            }
            if pending.len() == before {
                return Err(AddressError::Unbound);
            }
        }
        Ok(())
    }
    fn creation_calls(
        plan: &BodyMemoryPlan,
        value: AddressId,
    ) -> Result<Vec<NodeId>, AddressError> {
        let origin = plan
            .origins
            .get(&value)
            .ok_or(AddressError::UnknownAddress)?;
        Ok(origin
            .calls
            .iter()
            .copied()
            .chain(std::iter::once(origin.site.node))
            .collect())
    }
}

impl AddressBindings {
    /// Activate a stored body using its already reserved frame and output, plus
    /// every linked requirement. No reservation, payload commitment or value
    /// relocation occurs. Publish all roots together because a result may retain
    /// a reservation whose creation link belongs to the stored frame.
    pub fn forward_deferred(
        &self,
        caller: &BodyMemoryPlan,
        caller_addresses: &AddressTable,
        binding: &DeferredResult,
        callee: &BodyMemoryPlan,
        callee_addresses: &AddressTable,
        cursor: &CursorModel,
        target: &mut AddressBindings,
    ) -> Result<(), AddressError> {
        if binding.body != callee.key {
            return Err(AddressError::Unbound);
        }
        let owner = *binding.descriptors.first().ok_or(AddressError::Unbound)?;
        let frame_value = caller_addresses
            .value(owner)
            .ok_or(AddressError::UnknownAddress)?;
        let frame = self.resolve(caller_addresses, frame_value.id, cursor)?;
        let layout = callee.frame.as_ref().ok_or(AddressError::Unbound)?.layout;
        let frame = cursor.derive_address(frame, 0, layout.size, layout.align)?;
        let mut roots = vec![(StorageBase::StateFrame, binding.holder.clone(), frame)];
        if let Some(id) = binding.reservation {
            let record = caller
                .reservations
                .get(id.0)
                .ok_or(AddressError::UnknownAddress)?;
            let output = self.resolve(caller_addresses, record.address, cursor)?;
            roots.push((StorageBase::Result, binding.result.clone(), output));
        }
        let mut selections = BTreeMap::new();
        for (&index, values) in &binding.inputs {
            let mut candidates = vec![];
            for value in values {
                let address = caller_addresses
                    .value(*value)
                    .ok_or(AddressError::UnknownAddress)?;
                let AddressLocation::Storage(place) = &address.location else {
                    return Err(AddressError::Unbound);
                };
                candidates.push((
                    place.clone(),
                    self.resolve(caller_addresses, address.id, cursor)?,
                ));
            }
            candidates.dedup();
            if let Some(first) = candidates.first() {
                let (place, address) = if candidates.iter().all(|c| c == first) {
                    first.clone()
                } else {
                    let projection = StorageBase::Component(
                        Box::new(binding.holder.clone()),
                        caller.sites[binding.site.0].key.ty,
                        Component::Index(index as u64),
                    );
                    let selected = *self.bases.get(&projection).ok_or(AddressError::Unbound)?;
                    let mut matches = candidates
                        .iter()
                        .filter(|(_, address)| *address == selected);
                    let (actual, _) = matches.next().ok_or(AddressError::ConflictingBinding)?;
                    if matches.all(|(other, _)| other == actual) {
                        selections.insert(StorageBase::Input(index), actual.clone());
                    }
                    (
                        StoragePlace {
                            base: projection,
                            offset: 0,
                        },
                        selected,
                    )
                };
                roots.push((StorageBase::Input(index), place, address));
            }
        }
        let calls = binding.producer_path(caller).ok_or(AddressError::Unbound)?;
        let mut draft = target.clone();
        self.forward_roots(
            caller,
            caller_addresses,
            callee,
            callee_addresses,
            &roots,
            &selections,
            &calls,
            cursor,
            &mut draft,
        )?;
        for (&value, place) in &binding.supplied_returns {
            let resource = callee_addresses
                .value(value)
                .ok_or(AddressError::UnknownAddress)?;
            let delivered = draft.resolve(callee_addresses, resource.id, cursor)?;
            let base = *self.bases.get(&place.base).ok_or(AddressError::Unbound)?;
            let expected = cursor.derive_address(
                base,
                place.offset,
                resource.size.fixed().ok_or(AddressError::Unbound)?,
                resource.alignment,
            )?;
            if delivered != expected {
                return Err(AddressError::ConflictingBinding);
            }
        }
        *target = draft;
        Ok(())
    }
}
