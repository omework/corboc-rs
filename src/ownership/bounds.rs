//! Byte extents attached to existing typed ownership positions. None is a saved
//! runtime extent requiring a checked access, never unlimited permission.
use super::AddressId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ByteRange {
    pub start: u64,
    pub end: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoundsError {
    Reversed,
    OutOfBounds,
    Overflow,
}
impl ByteRange {
    pub fn new(start: u64, end: u64) -> Result<Self, BoundsError> {
        if start > end {
            Err(BoundsError::Reversed)
        } else {
            Ok(Self { start, end })
        }
    }
    pub fn len(self) -> u64 {
        self.end - self.start
    }
    pub fn is_empty(self) -> bool {
        self.start == self.end
    }
    pub fn contains(self, other: Self) -> bool {
        self.start <= self.end
            && other.start <= other.end
            && self.start <= other.start
            && other.end <= self.end
    }
    pub fn overlaps(self, other: Self) -> bool {
        !self.is_empty() && !other.is_empty() && self.start < other.end && other.start < self.end
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddressExtent {
    pub start: u64,
    pub end: Option<u64>,
}
impl AddressExtent {
    pub fn known(self) -> Option<ByteRange> {
        Some(ByteRange {
            start: self.start,
            end: self.end?,
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PositionBounds {
    pub storage: AddressId,
    pub address_range: AddressExtent,
    pub bounds: AddressExtent,
    /// A derived position has no authorization to initialize adjacent capacity.
    pub derived: bool,
}
impl PositionBounds {
    pub(super) fn unknown(storage: AddressId) -> Self {
        Self {
            storage,
            address_range: AddressExtent {
                start: 0,
                end: None,
            },
            bounds: AddressExtent {
                start: 0,
                end: None,
            },
            derived: false,
        }
    }
    pub fn narrow(self, relative: ByteRange) -> Result<Self, BoundsError> {
        ByteRange::new(relative.start, relative.end)?;
        if let Some(end) = self.bounds.end {
            let extent = end
                .checked_sub(self.bounds.start)
                .ok_or(BoundsError::Reversed)?;
            if relative.end > extent {
                return Err(BoundsError::OutOfBounds);
            }
        }
        let start = self
            .bounds
            .start
            .checked_add(relative.start)
            .ok_or(BoundsError::Overflow)?;
        let end = self
            .bounds
            .start
            .checked_add(relative.end)
            .ok_or(BoundsError::Overflow)?;
        Ok(Self {
            bounds: AddressExtent {
                start,
                end: Some(end),
            },
            derived: true,
            ..self
        })
    }
    pub fn update(self, bounds: ByteRange) -> Result<Self, BoundsError> {
        ByteRange::new(bounds.start, bounds.end)?;
        let permitted = if self.derived {
            self.bounds
        } else {
            self.address_range
        };
        // An unknown runtime extent is not an unlimited grant. Bind checked
        // extent evidence before publishing a numeric permission update.
        let end = permitted.end.ok_or(BoundsError::OutOfBounds)?;
        if bounds.start < permitted.start || bounds.end > end {
            return Err(BoundsError::OutOfBounds);
        }
        Ok(Self {
            bounds: AddressExtent {
                start: bounds.start,
                end: Some(bounds.end),
            },
            ..self
        })
    }
}
