//! Physical storage planning over saved layouts and validated ownership evidence.
//! No parser, resolver, inference or ownership validator is invoked by this pass.
pub(crate) mod ownership_consumers;
mod ownership_metadata;
pub use ownership_consumers::MemoryOwnership;
mod address;
mod coverage;
mod guarded_lifetimes;
mod storage_evidence;
pub use guarded_lifetimes::GuardedLifetimes;
pub use storage_evidence::{MemoryPointId, PhysicalLifetimes};

pub use coverage::{
    BoundedRegion, CoverageSide, CoverageTable, PositionCoverage, PositionCoverageTemplate,
    RegionTemplate,
};
mod cursor;
mod pages;
pub use address::{
    AddressBindings, AddressError, AddressLocation, AddressResource, AddressSize, AddressTable,
    BoundedAddress, BoundsProof, MemoryAddressId, VirtualAddress,
};
mod layout;
mod planner;
mod scope_mutation;
pub use scope_mutation::{MemoryInput, MemoryScopeMutation, UnresolvedMemoryMutation};
mod regions;
#[cfg(test)]
mod sequence_tests;
pub use cursor::{CursorModel, InstanceId, MarkId, ModelError};
mod constants;
pub use constants::{LayoutConstant, LayoutConstantTable};
pub use layout::{
    Abi, EnumLayout, FieldLayout, Layout, LayoutKind, LayoutTable, SequenceCellLayout, TypeLayout,
};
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
    CallDestination,
    DeferredResult,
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
    /// Storage initialized at a checked component-binding point, rather than
    /// an independent reservation. The binding supplies its bounded cell view.
    Component {
        point: (crate::ownership::BlockId, usize),
    },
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
    /// A projected binding whose parent is a physical ABI place, allowing the
    /// saved recipe to cross bodies without a foreign ownership witness ID.
    Component(Box<StoragePlace>, TypeId, Component),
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
    /// A returned construction whose original source identifies an ABI slot.
    Returned {
        source: Box<SiteKey>,
    },
    /// Uninitialized caller-supplied output storage, never an ownership value.
    CallDestination,
    Backing {
        descriptor: AddressId,
    },
    Linked {
        source: Box<SiteKey>,
    },
    /// Uninitialized output storage belonging to a deferred activation.
    DeferredResult {
        descriptor: AddressId,
    },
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
    /// A later physical lifetime holder, distinct from the creation-time link.
    pub retainer: Option<StoragePlace>,
    pub scope: Option<ScopeInstance>,
    pub place: StoragePlace,
    pub point: ReservationPoint,
    pub direct: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlacementReason {
    RepeatedCallSlot {
        representative: AddressId,
    },
    ResultDestination,
    /// Existing storage remains needed by an outgoing component binding.
    RetainedReservation {
        holder: AddressId,
    },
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
    pub before: MemoryPointId,
    pub after: MemoryPointId,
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
pub struct AllocationContext {
    pub block: Option<CapacitySetting>,
    pub global: Option<CapacitySetting>,
}
impl Default for AllocationContext {
    fn default() -> Self {
        Self {
            block: None,
            global: None,
        }
    }
}
/// A finite shared-slot proof over one saved callable CFG. Row indices refer
/// to ownership().body(site.body).proof, never to a caller's replay ordinals.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepeatReuseProof {
    pub site: SiteKey,
    pub storage: BTreeSet<AddressId>,
    pub constructions: Vec<usize>,
    pub reentries: Vec<usize>,
    /// Indices into GuardedBodyProof::loop_closures, with complete resource equations.
    pub loop_equations: Vec<usize>,
}

/// A saved append witness. Scalar initialization copies into a fresh bounded
/// component; composites bind existing storage without relocation. This record
/// contains no second ownership tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SequenceInsertion {
    /// Original resource conjunction; independent receiver/item alternatives
    /// remain correlated through later physical and executable consumers.
    pub condition: crate::ownership::ResourceCondition,
    pub proof_step: usize,
    pub context: BodyKey,
    pub calls: Vec<NodeId>,
    pub node: NodeId,
    pub point: (crate::ownership::BlockId, usize),
    pub sequence: AddressId,
    pub source: AddressId,
    pub item: AddressId,
    pub copy: bool,
    pub component: Component,
    pub cell: Layout,
    pub field: Option<FieldLayout>,
}

/// A distinct returned identity and the exact exits which can select it.
/// The place can also be an existing input or projection. Only independently
/// supplied destinations participate in conditional reclamation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReturnCandidate {
    pub value: AddressId,
    pub storage: StoragePlace,
    /// Indices into the body's saved storage exits, including repeated uses.
    pub exits: Vec<usize>,
}

/// One alternative at a concrete terminator. Witnesses select storage, never
/// a second evaluation of a branch predicate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExitMemoryPlan {
    pub witness: usize,
    pub selected: Option<StoragePlace>,
}

/// Instructions point into the shared evidence and site tables. A proof row
/// may represent an alternative to another row at the same coordinate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstructionMemoryPlan {
    pub steps: Vec<usize>,
    /// CallStorage indices for this exact invocation coordinate.
    pub calls: Vec<usize>,
    /// Executable local roots. The instruction, its cleanup and all binding
    /// observations occur between these two lists.
    pub reserve: Vec<ReservationId>,
    pub release: Vec<ReservationId>,
    pub sites: Vec<SiteId>,
    /// A completed AST mutation for a binding, write, value or lexical entry.
    pub mutation: Option<MemoryScopeMutation>,
    /// Local roots that may be retired once the call returns its actual binding.
    pub result_slots: Vec<ReservationId>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockMemoryPlan {
    /// An execution may revisit this block. Storage used across the back-edge
    /// requires a finite reuse proof before it can share one reservation.
    pub repeated: bool,
    pub instructions: Vec<InstructionMemoryPlan>,
    pub terminator: InstructionMemoryPlan,
    pub exits: Vec<ExitMemoryPlan>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BodyMemoryPlan {
    /// Same indices as the saved flow graph. No duplicate graph or unrolled loops.
    pub blocks: Vec<BlockMemoryPlan>,
    pub candidates: Vec<ReturnCandidate>,
    /// Map proof alternatives at one site to their shared physical resource.
    pub roots: Vec<ReservationId>,
    pub key: BodyKey,
    pub sites: Vec<AllocationSite>,
    pub repeat_reuse: Vec<RepeatReuseProof>,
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
    pub suspension_points: Vec<MemoryPointId>,
    pub cancellations: Vec<CancellationPlan>,
    pub regions: Vec<BackingRegion>,
    pub sequence_insertions: Vec<SequenceInsertion>,
    pub owned_bindings: Vec<OwnedReservationBinding>,
    /// Creation dependencies for independent auxiliary resources. Their saved
    /// scope/result lifetime is separate from the creating root's release.
    pub reservation_dependencies: BTreeMap<ReservationId, ReservationId>,
    pub allocation_contexts: BTreeMap<AddressId, CapacitySetting>,
    /// Saved active allocation policy at executable finalization boundaries.
    pub finalization_contexts:
        BTreeMap<(crate::ownership::BlockId, Option<usize>), AllocationContext>,
    pub deferred_results: Vec<DeferredResult>,
    /// Physical liveness already established from the saved ownership proof.
    pub storage: PhysicalLifetimes,
    pub deferred_invocations: Vec<DeferredInvocation>,
    /// Original call boundaries and storage supplied before execution. These
    /// destinations remain distinct from the actual selected output bindings.
    pub calls: Vec<CallStorage>,
    /// Additional ABI links to existing storage; these do not change its lifetime.
    pub supplied_bindings: BTreeMap<ReservationId, Vec<StoragePlace>>,
    pub origins: BTreeMap<AddressId, StorageOrigin>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeferredResult {
    /// Owned captured-input identities saved at descriptor construction. Constant
    /// operands have no ownership/address entry. Alternatives retain their IDs.
    pub inputs: BTreeMap<usize, BTreeSet<AddressId>>,
    pub created: bool,
    pub site: SiteId,
    pub descriptors: Vec<AddressId>,
    pub holder: StoragePlace,
    pub body: BodyKey,
    pub output: TypeId,
    pub reservation: Option<ReservationId>,
    pub result: StoragePlace,
    pub outputs: BTreeSet<AddressId>,
    /// Physical slots for fresh callee results, keyed in the producer's
    /// namespace. A single caller result can select several of these at runtime.
    pub supplied_returns: BTreeMap<AddressId, StoragePlace>,
}

impl DeferredResult {
    /// A forwarding factory can return a descriptor it didn't construct.
    /// Its linked result still records the original producer and invocation path.
    fn producer_path(&self, parent: &BodyMemoryPlan) -> Option<Vec<NodeId>> {
        if let Some(id) = self.reservation {
            let slot = parent.reservations.get(id.0)?;
            let source = match &slot.kind {
                ReservationKind::Linked { source } | ReservationKind::Returned { source } => {
                    source.as_ref()
                }
                _ => &parent.sites.get(slot.site.0)?.key,
            };
            return Some(slot.calls.iter().copied().chain([source.node]).collect());
        }
        let origin = parent.origins.get(self.descriptors.first()?)?;
        Some(
            origin
                .calls
                .iter()
                .copied()
                .chain([origin.site.node])
                .collect(),
        )
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeferredInvocation {
    pub node: NodeId,
    pub context: BodyKey,
    pub calls: Vec<NodeId>,
    pub point: (crate::ownership::BlockId, usize),
    pub descriptor: AddressId,
    pub output: AddressId,
    pub fresh: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallStorage {
    pub node: NodeId,
    pub point: (crate::ownership::BlockId, usize),
    pub callee: BodyKey,
    pub output: Option<AddressId>,
    pub inputs: Vec<BTreeSet<AddressId>>,
    pub destination: Option<StoragePlace>,
    pub scopes: Vec<ScopeInstance>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageOrigin {
    pub site: SiteKey,
    pub calls: Vec<NodeId>,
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
    pub(crate) prepared: MemoryOwnership,
    pub target: Target,
    pub layouts: LayoutTable,
    pub constants: LayoutConstantTable,
    pub policies: AllocationPolicies,
    pub addresses: AddressResource,
    pub(crate) bodies: HashMap<BodyKey, BodyMemoryPlan>,
}
impl MemoryInfo {
    pub(crate) fn inspection(&self) -> impl std::fmt::Debug + '_ {
        struct View<'a>(&'a MemoryInfo);
        impl std::fmt::Debug for View<'_> {
            fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                let x = self.0;
                out.debug_struct("MemoryOutput")
                    .field("upstream", &"ownership output")
                    .field("target", &x.target)
                    .field("layouts", &x.layouts)
                    .field("constants", &x.constants)
                    .field("policies", &x.policies)
                    .field("addresses", &x.addresses)
                    .field("bodies", &x.bodies)
                    .finish()
            }
        }
        View(self)
    }
    pub fn body(&self, key: &BodyKey) -> Option<&BodyMemoryPlan> {
        self.bodies.get(key)
    }
    pub fn bodies(&self) -> impl ExactSizeIterator<Item = &BodyMemoryPlan> {
        self.bodies.values()
    }
    pub fn prepared_ownership(&self) -> &MemoryOwnership { &self.prepared }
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
    let mut result = if let Some(mapped) = bases.get(&place.base) {
        mapped.clone()
    } else if let StorageBase::Component(parent, ty, component) = &place.base {
        StoragePlace {
            base: StorageBase::Component(Box::new(remap_storage(parent, bases)?), *ty, *component),
            offset: 0,
        }
    } else {
        return Err(AddressError::Unbound);
    };
    result.offset = result
        .offset
        .checked_add(place.offset)
        .ok_or(AddressError::Overflow)?;
    Ok(result)
}
fn attachment_root(reservations: &[Reservation], place: &StoragePlace) -> Option<StorageBase> {
    let mut place = place;
    let mut seen = BTreeSet::new();
    loop {
        match &place.base {
            StorageBase::Attached(id) => {
                if !seen.insert(*id) {
                    return None;
                }
                let reservation = reservations.get(id.0)?;
                place = reservation
                    .retainer
                    .as_ref()
                    .or(reservation.holder.as_ref())?;
            }
            StorageBase::Component(parent, ..) => place = parent,
            _ => break,
        }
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
        ReservationKind::Linked { source } | ReservationKind::Returned { source } => {
            (**source).clone()
        }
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
mod deferred_tests;
#[cfg(test)]
mod fallback_tests;
#[cfg(test)]
mod page_tests;
#[cfg(test)]
mod result_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod constant_tests;

#[cfg(test)]
mod coverage_tests;
#[cfg(test)]
mod error_enum_tests;
