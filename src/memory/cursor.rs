use super::Layout;
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct InstanceId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct MarkId(pub u64);
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelError {
    InvalidLayout,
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
    rewind: u64,
    live: bool,
}
/// Numeric reference executor for the emitted bump-reserve/release/reset contract.
/// It allocates no user bytes and is not the eventual runtime allocator.
#[derive(Clone, Debug)]
pub struct CursorModel {
    pub cursor: u64,
    pub capacity: u64,
    next: u64,
    slots: BTreeMap<InstanceId, Slot>,
    stack: Vec<InstanceId>,
    marks: Vec<(MarkId, u64)>,
}
impl CursorModel {
    pub fn new(capacity: u64) -> Self {
        Self {
            cursor: 0,
            capacity,
            next: 0,
            slots: BTreeMap::new(),
            stack: vec![],
            marks: vec![],
        }
    }
    pub fn enter(&mut self) -> MarkId {
        let mark = MarkId(self.next);
        self.next += 1;
        self.marks.push((mark, self.cursor));
        mark
    }
    pub fn reserve(&mut self, layout: Layout) -> Result<InstanceId, ModelError> {
        Layout::new(layout.size, layout.align).map_err(|_| ModelError::InvalidLayout)?;
        let start =
            Layout::align_up(self.cursor, layout.align).map_err(|_| ModelError::Overflow)?;
        let end = start
            .checked_add(layout.charge())
            .ok_or(ModelError::Overflow)?;
        if end > self.capacity {
            return Err(ModelError::Capacity);
        }
        let id = InstanceId(self.next);
        self.next += 1;
        self.slots.insert(
            id,
            Slot {
                start,
                end,
                rewind: self.cursor,
                live: true,
            },
        );
        self.stack.push(id);
        self.cursor = end;
        Ok(id)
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
        let slot = self
            .slots
            .get(&id)
            .filter(|s| s.live)
            .ok_or(ModelError::UnknownInstance)?;
        let start = slot.start.checked_add(offset).ok_or(ModelError::Overflow)?;
        if start % layout.align != 0
            || start
                .checked_add(layout.charge())
                .ok_or(ModelError::Overflow)?
                > slot.end
        {
            return Err(ModelError::InvalidProjection);
        }
        Ok(start)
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
