use super::{AddressError, AddressSize, Layout, RegionCapacity, Reservation, VirtualAddress};
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicU64, Ordering},
};
// Tokens from independent datastacks (or divergent model snapshots) must not
// accidentally identify another live allocation at the same numeric offset.
static NEXT_INSTANCE: AtomicU64 = AtomicU64::new(0);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct InstanceId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct MarkId(pub u64);
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelError {
    InvalidPageSize,
    InvalidLayout,
    InvalidSize,
    Overflow,
    Capacity,
    UnknownInstance,
    UnknownMark,
    LiveReset,
    ScopeOrder,
    InvalidProjection,
}
#[derive(Clone, Debug)]
struct Slot {
    start: u64,
    end: u64,
    usable_end: u64,
    forbidden_tail: u64,
    rewind: u64,
    live: bool,
}
/// Numeric reference executor for the emitted bump-reserve/release/reset contract.
/// It allocates no user bytes. The native execution counterpart lives in stdlib/native/runtime/.
#[derive(Clone, Debug)]
pub struct CursorModel {
    pub cursor: u64,
    pub capacity: u64,
    next: u64,
    slots: BTreeMap<InstanceId, Slot>,
    stack: Vec<InstanceId>,
    marks: Vec<(MarkId, u64)>,
    pages: super::pages::Pages,
}
impl CursorModel {
    pub fn new(capacity: u64) -> Self {
        // A numeric default, not a query of the host OS's page size.
        Self::with_page_size(capacity, 4096).expect("valid numeric page size")
    }
    pub fn with_page_size(capacity: u64, page_size: u64) -> Result<Self, ModelError> {
        Ok(Self {
            cursor: 0,
            capacity,
            next: 0,
            slots: BTreeMap::new(),
            stack: vec![],
            marks: vec![],
            pages: super::pages::Pages::new(page_size)?,
        })
    }
    pub fn page_size(&self) -> u64 {
        self.pages.size()
    }
    /// Backed whole-page spans; these do not grant byte access or initialize data.
    pub fn committed_ranges(&self) -> &[std::ops::Range<u64>] {
        self.pages.ranges()
    }
    pub fn committed_bytes(&self) -> u64 {
        self.pages.bytes()
    }
    /// Return backing for the complete dead suffix only, leaving the virtual
    /// reservation, cursor, identities and all live storage unchanged.
    pub fn reclaim_pages(&mut self) -> u64 {
        let live_end = self
            .slots
            .values()
            .filter(|s| s.live)
            .map(|s| s.end)
            .max()
            .unwrap_or(0);
        self.pages
            .decommit_whole(self.cursor.max(live_end)..u64::MAX)
    }
    pub fn enter(&mut self) -> MarkId {
        let mark = MarkId(self.next);
        self.next += 1;
        self.marks.push((mark, self.cursor));
        mark
    }
    pub fn reserve(&mut self, layout: Layout) -> Result<InstanceId, ModelError> {
        Layout::new(layout.size, layout.align).map_err(|_| ModelError::InvalidLayout)?;
        self.reserve_guarded(layout.size, layout.align, 0)
    }
    pub fn reserve_guarded(
        &mut self,
        size: u64,
        align: u64,
        tail: u64,
    ) -> Result<InstanceId, ModelError> {
        let start = Layout::align_up(self.cursor, align).map_err(|_| ModelError::InvalidLayout)?;
        let usable_end = start.checked_add(size).ok_or(ModelError::Overflow)?;
        let charged = size.checked_add(tail).ok_or(ModelError::Overflow)?.max(1);
        let end = start.checked_add(charged).ok_or(ModelError::Overflow)?;
        if end > self.capacity {
            return Err(ModelError::Capacity);
        }
        let id = InstanceId(
            NEXT_INSTANCE
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
                .map_err(|_| ModelError::Overflow)?,
        );
        // Reused virtual storage may still have backing from an older value.
        // Whole guard pages must not remain committed in the new reservation.
        if tail > 0 {
            self.pages.decommit_whole(usable_end..end);
        }
        self.slots.insert(
            id,
            Slot {
                start,
                end,
                usable_end,
                forbidden_tail: tail,
                rewind: self.cursor,
                live: true,
            },
        );
        self.stack.push(id);
        self.cursor = end;
        Ok(id)
    }
    pub fn reserve_record(
        &mut self,
        record: &Reservation,
        inherited_size: Option<u64>,
    ) -> Result<InstanceId, ModelError> {
        let size = if let Some(n) = record.size.fixed() {
            if inherited_size.is_some_and(|given| given != n) {
                return Err(ModelError::InvalidSize);
            }
            n
        } else {
            inherited_size
                .or_else(|| match &record.size {
                    AddressSize::Capacity(RegionCapacity::Inherited { fallback: Some(s) }) => {
                        Some(s.bytes)
                    }
                    _ => None,
                })
                .ok_or(ModelError::InvalidSize)?
        };
        let charged = Layout::align_up(
            size.checked_add(record.forbidden_tail)
                .ok_or(ModelError::Overflow)?,
            record.alignment,
        )
        .map_err(|_| ModelError::InvalidLayout)?;
        self.reserve_guarded(size, record.alignment, charged - size)
    }
    pub fn bounded_address(&self, id: InstanceId) -> Result<VirtualAddress, AddressError> {
        let slot = self
            .slots
            .get(&id)
            .filter(|s| s.live)
            .ok_or(AddressError::DeadAllocation)?;
        Ok(VirtualAddress {
            instance: id,
            start: slot.start,
            size: slot.usable_end - slot.start,
        })
    }
    /// Pure bounds/alignment/liveness check, including for address derivation.
    pub fn check_address(
        &self,
        address: VirtualAddress,
        offset: u64,
        size: u64,
        align: u64,
    ) -> Result<u64, AddressError> {
        let slot = self
            .slots
            .get(&address.instance)
            .filter(|s| s.live)
            .ok_or(AddressError::DeadAllocation)?;
        let end = offset.checked_add(size).ok_or(AddressError::Overflow)?;
        if end > address.size {
            return Err(AddressError::OutOfBounds);
        }
        let start = address
            .start
            .checked_add(offset)
            .ok_or(AddressError::Overflow)?;
        let view_end = address
            .start
            .checked_add(address.size)
            .ok_or(AddressError::Overflow)?;
        if address.start < slot.start || view_end > slot.usable_end {
            return Err(AddressError::OutOfBounds);
        }
        if align == 0 || !align.is_power_of_two() || start % align != 0 {
            return Err(AddressError::Misaligned);
        }
        Ok(start)
    }
    /// Materialize only pages needed by this checked byte span. Returns newly
    /// committed bytes; it neither moves the cursor nor constructs any value.
    pub fn commit_address(
        &mut self,
        address: VirtualAddress,
        offset: u64,
        size: u64,
        align: u64,
    ) -> Result<u64, AddressError> {
        let start = self.check_address(address, offset, size, align)?;
        self.pages
            .commit(start..start.checked_add(size).ok_or(AddressError::Overflow)?)
    }
    /// Actual modeled access demands page backing after validating the full span.
    pub fn access_address(
        &mut self,
        address: VirtualAddress,
        offset: u64,
        size: u64,
        align: u64,
    ) -> Result<u64, AddressError> {
        let start = self.check_address(address, offset, size, align)?;
        self.pages
            .commit(start..start.checked_add(size).ok_or(AddressError::Overflow)?)?;
        Ok(start)
    }
    pub fn require_committed_address(
        &self,
        address: VirtualAddress,
        offset: u64,
        size: u64,
        align: u64,
    ) -> Result<(), AddressError> {
        let start = self.check_address(address, offset, size, align)?;
        if !self
            .pages
            .contains(start..start.checked_add(size).ok_or(AddressError::Overflow)?)
        {
            return Err(AddressError::Uncommitted);
        }
        Ok(())
    }
    pub fn require_tail(&self, address: VirtualAddress, minimum: u64) -> Result<(), AddressError> {
        let slot = self
            .slots
            .get(&address.instance)
            .filter(|s| s.live)
            .ok_or(AddressError::DeadAllocation)?;
        if address.start != slot.start
            || address.size != slot.usable_end - slot.start
            || slot.forbidden_tail < minimum
        {
            return Err(AddressError::InvalidSize);
        }
        Ok(())
    }
    pub fn derive_address(
        &self,
        parent: VirtualAddress,
        offset: u64,
        size: u64,
        align: u64,
    ) -> Result<VirtualAddress, AddressError> {
        let start = self.check_address(parent, offset, size, align)?;
        Ok(VirtualAddress {
            instance: parent.instance,
            start,
            size,
        })
    }
    /// Charged interval includes alignment-independent payload and forbidden tail.
    pub fn reserved_bounds(&self, id: InstanceId) -> Result<std::ops::Range<u64>, ModelError> {
        let slot = self
            .slots
            .get(&id)
            .filter(|s| s.live)
            .ok_or(ModelError::UnknownInstance)?;
        Ok(slot.start..slot.end)
    }
    pub fn address(&self, id: InstanceId) -> Result<u64, ModelError> {
        self.slots
            .get(&id)
            .filter(|s| s.live)
            .map(|s| s.start)
            .ok_or(ModelError::UnknownInstance)
    }
    pub fn project(&self, id: InstanceId, offset: u64, layout: Layout) -> Result<u64, ModelError> {
        Layout::new(layout.size, layout.align).map_err(|_| ModelError::InvalidLayout)?;
        let parent = self
            .bounded_address(id)
            .map_err(|_| ModelError::UnknownInstance)?;
        self.check_address(parent, offset, layout.charge(), layout.align)
            .map_err(|error| match error {
                AddressError::Overflow => ModelError::Overflow,
                _ => ModelError::InvalidProjection,
            })
    }

    pub fn release(&mut self, id: InstanceId) -> Result<(), ModelError> {
        let slot = self
            .slots
            .get_mut(&id)
            .filter(|s| s.live)
            .ok_or(ModelError::UnknownInstance)?;
        slot.live = false;
        while let Some(last) = self.stack.last().copied() {
            let s = &self.slots[&last];
            if s.live
                || self
                    .marks
                    .last()
                    .is_some_and(|(_, start)| s.rewind < *start)
            {
                break;
            }
            self.cursor = s.rewind;
            self.stack.pop();
        }
        Ok(())
    }
    pub fn reset(&mut self, mark: MarkId) -> Result<(), ModelError> {
        let Some(&(top, start)) = self.marks.last() else {
            return Err(ModelError::UnknownMark);
        };
        if top != mark {
            return Err(ModelError::ScopeOrder);
        }
        if self.slots.values().any(|s| s.live && s.start >= start) {
            return Err(ModelError::LiveReset);
        }
        self.stack.retain(|id| self.slots[id].start < start);
        self.cursor = start;
        self.marks.pop();
        Ok(())
    }
}
