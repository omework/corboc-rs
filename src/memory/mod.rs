//! Physical storage planning over saved layouts and validated ownership evidence.
//! No parser, resolver, inference or ownership validator is invoked by this pass.
mod address;
mod cursor;
mod pages;
pub use address::{
    AddressBindings, AddressError, AddressLocation, AddressResource, AddressSize, AddressTable,
    BoundedAddress, BoundsProof, MemoryAddressId, VirtualAddress,
};
mod layout;
mod planner;
mod regions;
pub use cursor::{CursorModel, InstanceId, MarkId, ModelError};
pub use layout::{Abi, FieldLayout, Layout, LayoutKind, LayoutTable, TypeLayout};
pub use planner::MemoryPlanner;
pub use regions::{
    AllocationPolicies, BackingRegion, CapacitySetting, GlobalConfiguration, RegionCapacity,
    SequenceBounds, SequenceBoundsError,
};

use crate::{
    ast::{NodeId, ScopeId, Span},
    body_typer::BodyKey,
    ownership::{ActionKind, ActivationId, AddressId, Component, LabelOrigin, OwnershipInfo},
    program::Target,
    types::TypeId,
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt,
    sync::Arc,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemoryErrorKind {
    OwnershipRequired,
    TargetRequired,
    MissingLayout(TypeId),
    InvalidLayout,
    Overflow,
    MissingEvidence(String),
    IncompatiblePlacement(String),
    UnresolvedEscape(AddressId),
    ConflictingDestination(AddressId),
    RepeatedEscape(AddressId),
    UnsupportedResource(NodeId),
    InvalidConfiguration(String),
    RegionCapacityRequired(NodeId),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryError {
    pub body: Option<BodyKey>,
    pub node: NodeId,
    pub span: Span,
    pub kind: MemoryErrorKind,
}
impl fmt::Display for MemoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}: memory planning: {:?}",
            self.span.line, self.span.column, self.kind
        )
    }
}
impl std::error::Error for MemoryError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SiteId(pub usize);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ReservationId(pub usize);
/// Static source identity; each runtime visit allocates a fresh dynamic instance.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SiteKey {
    pub body: BodyKey,
    pub node: NodeId,
    pub origin: LabelOrigin,
    pub ty: TypeId,
    pub kind: AllocationKind,
    pub slot: Option<crate::ownership::SlotId>,
    pub path: Vec<Component>,
    pub point: Option<(crate::ownership::BlockId, usize)>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AllocationKind {
    Reserve,
    Create,
    Copy,
    Materialize,
    CallResult,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ScopeInstance {
    pub scope: ScopeId,
    pub activation: ActivationId,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReservationPoint {
    AtConstruction,
    BeforeSite(SiteId),
    ScopeEntry(ScopeId),
    CallerResult,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SitePlacement {
    Datastack {
        scope: ScopeId,
        point: ReservationPoint,
    },
    Result {
        offset: u64,
    },
    StateFrame {
        offset: u64,
    },
    Inline {
        container: SiteId,
        offset: u64,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AllocationSite {
    pub id: SiteId,
    pub key: SiteKey,
    pub layout: Layout,
    pub reservation: ReservationPoint,
    pub repeated: bool,
    pub placements: Vec<SitePlacement>,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum StorageBase {
    Reservation(ReservationId),
    Input(usize),
    Result,
    Projection(AddressId, Component),
    StateFrame,
    Vacant,
    /// An ordinary owned reservation supplied with this holder's address.
    Attached(Box<StoragePlace>),
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct StoragePlace {
    pub base: StorageBase,
    pub offset: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReservationKind {
    Value,
    Backing { descriptor: AddressId },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reservation {
    pub id: ReservationId,
    pub site: SiteId,
    pub witness: AddressId,
    pub address: MemoryAddressId,
    pub kind: ReservationKind,
    /// Full charged interval, including a forbidden tail. None is caller-sized.
    pub layout: Option<Layout>,
    pub size: AddressSize,
    pub alignment: u64,
    pub forbidden_tail: u64,
    pub owner: Option<ReservationId>,
    /// Storage position holding the reference to this ordinary reservation.
    pub holder: Option<StoragePlace>,
    pub scope: Option<ScopeInstance>,
    pub place: StoragePlace,
    pub point: ReservationPoint,
    pub direct: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlacementReason {
    ResultDestination,
    InlineComponent {
        parent: AddressId,
        component: Component,
    },
    EnclosingScope,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    pub address: AddressId,
    pub before: StoragePlace,
    pub after: StoragePlace,
    pub reason: PlacementReason,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemoryEvent {
    Enter(ScopeInstance),
    Pin(AddressId),
    Unpin(AddressId),
    Reserve(ReservationId),
    /// Original action order/source remains in the immutable ownership resource.
    OwnershipAction {
        step: usize,
        action: usize,
    },
    CancellationAction {
        suspension: usize,
        outcome: usize,
        action: usize,
    },
    BindComponent {
        parent: AddressId,
        component: Component,
        target: StoragePlace,
    },
    Release(ReservationId),
    Reset {
        scope: ScopeInstance,
        dead: Vec<ReservationId>,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepPlan {
    pub proof_step: usize,
    pub events: Vec<MemoryEvent>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeRange {
    pub instance: ScopeInstance,
    pub start_mark: ScopeId,
    pub top: CursorBoundary,
    pub exits: Vec<usize>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorBoundary {
    CurrentTop,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BodyMemoryPlan {
    pub key: BodyKey,
    pub sites: Vec<AllocationSite>,
    pub reservations: Vec<Reservation>,
    pub addresses: BTreeMap<AddressId, StoragePlace>,
    pub scopes: Vec<ScopeRange>,
    pub frame: Option<FrameLayout>,
    pub entry: Vec<MemoryEvent>,
    pub steps: Vec<StepPlan>,
    pub placements: Vec<Placement>,
    /// External result references keep their saved restitution origin/storage.
    pub returned: BTreeMap<AddressId, StoragePlace>,
    pub suspension_live: Vec<BTreeSet<StoragePlace>>,
    pub cancellations: Vec<CancellationPlan>,
    pub regions: Vec<BackingRegion>,
    pub owned_bindings: Vec<OwnedReservationBinding>,
    pub allocation_contexts: BTreeMap<AddressId, CapacitySetting>,
}
impl BodyMemoryPlan {
    pub fn place(&self, address: AddressId) -> Option<&StoragePlace> {
        self.addresses.get(&address)
    }
}
/// Instantiation of an ordinary owner-attached reservation requirement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnedReservationBinding {
    pub owner: AddressId,
    pub holder: StoragePlace,
    pub body: BodyKey,
    pub requirement: ReservationId,
    pub reservation: ReservationId,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameLayout {
    pub layout: Layout,
    pub fields: BTreeMap<NodeId, FieldLayout>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CancellationPlan {
    pub suspension: usize,
    pub outcome: usize,
    pub events: Vec<MemoryEvent>,
}
#[derive(Debug)]
pub struct MemoryInfo {
    pub(crate) ownership: Arc<OwnershipInfo>,
    pub target: Target,
    pub layouts: LayoutTable,
    pub policies: AllocationPolicies,
    pub addresses: AddressResource,
    pub(crate) bodies: HashMap<BodyKey, BodyMemoryPlan>,
}
impl MemoryInfo {
    pub fn body(&self, key: &BodyKey) -> Option<&BodyMemoryPlan> {
        self.bodies.get(key)
    }
    pub fn bodies(&self) -> impl ExactSizeIterator<Item = &BodyMemoryPlan> {
        self.bodies.values()
    }
    pub fn ownership(&self) -> &OwnershipInfo {
        &self.ownership
    }
}

#[cfg(test)]
mod address_tests;
#[cfg(test)]
mod page_tests;
#[cfg(test)]
mod tests;
