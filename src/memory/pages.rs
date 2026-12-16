//! Sparse page backing for the numeric datastack. These ranges describe page
//! commitment, not byte access permissions or initialized values.
use super::{AddressError, Layout, ModelError};
use std::ops::Range;

#[derive(Clone, Debug)]
pub(super) struct Pages {
    size: u64,
    committed: Vec<Range<u64>>,
}

impl Pages {
    pub fn new(size: u64) -> Result<Self, ModelError> {
        if size == 0 || !size.is_power_of_two() {
            return Err(ModelError::InvalidPageSize);
        }
        Ok(Self {
            size,
            committed: vec![],
        })
    }
    pub fn size(&self) -> u64 {
        self.size
    }
    pub fn ranges(&self) -> &[Range<u64>] {
        &self.committed
    }
    pub fn bytes(&self) -> u64 {
        self.committed.iter().map(|r| r.end - r.start).sum()
    }
    pub fn contains(&self, range: Range<u64>) -> bool {
        range.is_empty()
            || self
                .committed
                .iter()
                .any(|r| r.start <= range.start && range.end <= r.end)
    }
    /// Round only the requested span. Never commit the prefix leading to it:
    /// another reservation's unused payload or guard may occupy that prefix.
    pub fn commit(&mut self, range: Range<u64>) -> Result<u64, AddressError> {
        if range.is_empty() {
            return Ok(0);
        }
        let mut added = (range.start & !(self.size - 1))
            ..Layout::align_up(range.end, self.size).map_err(|_| AddressError::Overflow)?;
        let before = self.bytes();
        let mut merged = Vec::with_capacity(self.committed.len() + 1);
        let mut inserted = false;
        for r in &self.committed {
            if r.end < added.start {
                merged.push(r.clone());
            } else if added.end < r.start {
                if !inserted {
                    merged.push(added.clone());
                    inserted = true;
                }
                merged.push(r.clone());
            } else {
                added.start = added.start.min(r.start);
                added.end = added.end.max(r.end);
            }
        }
        if !inserted {
            merged.push(added);
        }
        self.committed = merged;
        Ok(self.bytes() - before)
    }
    /// Forget only whole pages contained in the interval. Partial boundary pages
    /// may contain live payload; their forbidden bytes stay protected by bounds.
    pub fn decommit_whole(&mut self, range: Range<u64>) -> u64 {
        let Ok(start) = Layout::align_up(range.start, self.size) else {
            return 0;
        };
        let end = range.end & !(self.size - 1);
        if start >= end {
            return 0;
        }
        let before = self.bytes();
        let mut kept = vec![];
        for r in &self.committed {
            if r.end <= start || r.start >= end {
                kept.push(r.clone());
                continue;
            }
            if r.start < start {
                kept.push(r.start..start);
            }
            if r.end > end {
                kept.push(end..r.end);
            }
        }
        self.committed = kept;
        before - self.bytes()
    }
}
