//! Compiler-owned bounded storage identities. Source code uses resolved names;
//! numerical virtual bases are supplied only by runtime reservation bindings.
use super::*;
use crate::{
    ownership::{Availability, FlowState},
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
}
impl AddressTable {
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
        state: &FlowState,
        ids: &crate::ownership::OwnershipIdentities,
    ) -> Result<&BoundedAddress, AddressError> {
        for &label in state.bindings.values().rev() {
            if ids.label_origin(label) != Some(LabelOrigin::Binding(symbol)) {
                continue;
            }
            let view = state.path.lookup(label).ok_or(AddressError::Unavailable)?;
            let owner = view
                .owners
                .and_then(|v| v.stack.active())
                .ok_or(AddressError::Unavailable)?;
            if owner.label() != label || owner.tree().availability() == Availability::Transferred {
                return Err(AddressError::Unavailable);
            }
            return self
                .value(owner.tree().address())
                .ok_or(AddressError::UnknownAddress);
        }
        Err(AddressError::UnknownAddress)
    }
    pub(super) fn build(
        info: &crate::ownership::OwnershipInfo,
        layouts: &LayoutTable,
        plan: &BodyMemoryPlan,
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
                requires_runtime_check: false,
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
                    requires_runtime_check: false,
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
    ) -> Result<Self, MemoryErrorKind> {
        let mut result = Self::default();
        for (key, plan) in bodies {
            result
                .bodies
                .insert(key.clone(), AddressTable::build(info, layouts, plan)?);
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
}
impl AddressBindings {
    pub fn bind(&mut self, base: StorageBase, address: VirtualAddress) {
        self.bases.insert(base, address);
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
        let source = caller
            .reservations
            .get(binding.reservation.0)
            .ok_or(AddressError::UnknownAddress)?;
        let required = callee
            .reservations
            .get(binding.requirement.0)
            .ok_or(AddressError::UnknownAddress)?;
        let owner = caller_addresses
            .value(binding.owner)
            .ok_or(AddressError::UnknownAddress)?;
        let frame = self.resolve(caller_addresses, owner.id, cursor)?;
        let frame_size = callee
            .frame
            .as_ref()
            .ok_or(AddressError::Unbound)?
            .layout
            .size;
        let frame = cursor.derive_address(
            frame,
            0,
            frame_size,
            callee.frame.as_ref().unwrap().layout.align,
        )?;
        let supplied = self.resolve(caller_addresses, source.address, cursor)?;
        let mut draft = target.clone();
        draft.bind(StorageBase::StateFrame, frame);
        draft.bind(required.place.base.clone(), supplied);
        draft.resolve(callee_addresses, required.address, cursor)?;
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
        let AddressLocation::Storage(result_place) = &value.location else {
            return Err(AddressError::Unbound);
        };
        let result_address = self.resolve(caller_addresses, value.id, cursor)?;
        let mut draft = target.clone();
        draft.bind(StorageBase::Result, result_address);
        for requirement in &callee.reservations {
            let StorageBase::Attached(holder) = &requirement.place.base else {
                continue;
            };
            if holder.base != StorageBase::Result {
                continue;
            }
            let mut actual_holder = result_place.clone();
            actual_holder.offset = actual_holder
                .offset
                .checked_add(holder.offset)
                .ok_or(AddressError::Overflow)?;
            let supplied = caller
                .reservations
                .iter()
                .find(|r| r.holder.as_ref() == Some(&actual_holder))
                .ok_or(AddressError::Unbound)?;
            let address = self.resolve(caller_addresses, supplied.address, cursor)?;
            draft.bind(requirement.place.base.clone(), address);
            draft.resolve(callee_addresses, requirement.address, cursor)?;
        }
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
