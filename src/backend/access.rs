//! Backend representation contracts, not a second alias/ownership validator.
use super::*;
use crate::types::ParameterContract;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Acquisition {
    pub slot: SlotId,
    pub kind: ValueKind,
    pub contract: ParameterContract,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessContract {
    /// Existing initialized ordinary parameter possessions, valid for this body.
    pub acquisitions: Vec<Acquisition>,
}
