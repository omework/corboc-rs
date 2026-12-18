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
mod constants;
pub use constants::{LayoutConstant, LayoutConstantTable};
pub use layout::{Abi, EnumLayout, FieldLayout, Layout, LayoutKind, LayoutTable, TypeLayout};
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
    RecursiveLayout(TypeId),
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
        if let MemoryErrorKind::RecursiveLayout(ty) = self.kind {
            return write!(
                f,
                "{}:{}: memory planning: recursive stored type {ty:?} has no finite compile-time size; indirection must be explicit",
                self.span.line, self.span.column
            );
        }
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
    Attached {
        requirement: ReservationId,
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
    /// A body-local ordinary reservation requirement supplied by its caller.
    /// Its holder is recorded separately, so successive values using the same
    /// mutable component link still have distinct storage identities.
    Attached(ReservationId),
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
    Linked { source: Box<SiteKey> },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reservation {
    pub id: ReservationId,
    pub site: SiteId,
    pub witness: AddressId,
    pub address: MemoryAddressId,
    pub kind: ReservationKind,
    pub calls: Vec<NodeId>,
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
    LinkedComponent {
        parent: AddressId,
        component: Component,
    },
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
    pub constants: LayoutConstantTable,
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

/// Translate an already resolved storage place through a caller-supplied ABI
/// mapping. Attached requirements are distinct bases; their holders are metadata.
fn remap_storage(
    place: &StoragePlace,
    bases: &BTreeMap<StorageBase, StoragePlace>,
) -> Result<StoragePlace, AddressError> {
    let mut result = bases
        .get(&place.base)
        .cloned()
        .ok_or(AddressError::Unbound)?;
    result.offset = result
        .offset
        .checked_add(place.offset)
        .ok_or(AddressError::Overflow)?;
    Ok(result)
}
fn attachment_root(reservations: &[Reservation], place: &StoragePlace) -> Option<StorageBase> {
    let mut place = place;
    let mut seen = BTreeSet::new();
    while let StorageBase::Attached(id) = place.base {
        if !seen.insert(id) {
            return None;
        }
        place = reservations.get(id.0)?.holder.as_ref()?;
    }
    Some(place.base.clone())
}
fn same_requirement(
    caller: &BodyMemoryPlan,
    supplied: &Reservation,
    callee: &BodyMemoryPlan,
    required: &Reservation,
    calls: &[NodeId],
) -> bool {
    if matches!(required.kind, ReservationKind::Backing { .. }) {
        return matches!(supplied.kind, ReservationKind::Backing { .. });
    }
    let source = |plan: &BodyMemoryPlan, r: &Reservation| match &r.kind {
        ReservationKind::Linked { source } => (**source).clone(),
        _ => plan.sites[r.site.0].key.clone(),
    };
    source(caller, supplied) == source(callee, required)
        && supplied
            .calls
            .iter()
            .copied()
            .eq(calls.iter().chain(&required.calls).copied())
}

#[cfg(test)]
mod address_tests;
#[cfg(test)]
mod fallback_tests;
#[cfg(test)]
mod page_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod constant_tests;
