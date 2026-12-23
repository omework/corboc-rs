//! Ownership state, shared validated transitions, boundary resolution and
//! typed-program validation. This module never invokes earlier compiler passes.
//! Lowering compiles typed ASTs once; effect application uses saved primitives.
//! Maps belong to scope frames, while one identity allocator serves all paths.
//!
//! Construct state from existing compilation data without invoking any pass:
//!
//! ```
//! use corboc_rs::{Program, symbol::SymbolId, types::TypeId};
//! use corboc_rs::ownership::{
//!     LabelOrigin, OwnerStack, OwnershipIdentities, PathState, StateError, ValueShape,
//! };
//!
//! fn seed_leaf(program: &Program, symbol: SymbolId, ty: TypeId)
//!     -> Result<(OwnershipIdentities, PathState), StateError>
//! {
//!     let mut ids = OwnershipIdentities::new();
//!     let mut path = PathState::new(program.symbols());
//!     let label = ids.fresh_label(LabelOrigin::Binding(symbol));
//!     let tree = ids.tree(&ValueShape::leaf(ty));
//!     let address = tree.address();
//!     let owner = ids.owner(path.current_scope(), label, tree)?;
//!     let mut stack = OwnerStack::new(address);
//!     stack.push(owner)?;
//!     path.current_mut().bind(label, address)?;
//!     path.current_mut().set_stack(address, stack)?;
//!     Ok((ids, path))
//! }
//! ```

mod rhs_mutation;
mod scope_mutation;
use rhs_mutation::BodyRhsMutations;
pub use rhs_mutation::PreparedRhsMutation;
pub use scope_mutation::{
    OwnershipBindingState, OwnershipScopeMutation, RhsMutationInput, UnresolvedOwnershipMutation,
};

pub(crate) mod execution;
pub use execution::DescriptorLifetime;
mod evolving;
pub use evolving::{
    AssignmentEvent, CancellationEvent, EncounteredBinding, EndingInstructionEvent,
    EvaluatedReceiver, EvolvingAction, EvolvingAssignment, EvolvingBodyEntry, EvolvingCallEntry,
    EvolvingCallReturn, EvolvingCancellation, EvolvingEndingInstruction, EvolvingError,
    EvolvingFinalization, EvolvingInsertion, EvolvingInstruction, EvolvingOperation,
    EvolvingPositionFacts, EvolvingResourceProof, EvolvingResourcePublisher, EvolvingScopeState,
    EvolvingSettlement, EvolvingTransition, EvolvingUnpack, FinalizationEvent,
    GuardedResourcePoint, InsertionEvent, InstructionCursor, InstructionEvent, InstructionRequest,
    OperationEvent, ResourceChange, ResourceCondition, SavedPredecessor, SavedResourceValue,
    SavedScope, SavedSlotPhase, SavedSlotValue, ScopeSettlement, SettlementEvent, SlotValue,
    StackRegion, StructuralField, StructuralValue, UnpackEvent, ValuePredicateOrigin,
    ValuePredicateSource, ValueTest,
};
pub use evolving::{BindingState, BoundaryEquation, BoundaryRelation};

mod conditional_stack;
pub use conditional_stack::{ConditionalStacks, ConditionalTop, StackError, StackId};

mod guard;
pub use guard::{
    ConditionalFact, GuardArena, GuardDecision, GuardError, GuardId, GuardProof, PredicateId,
};

#[cfg(test)]
mod boolean_snapshots;
#[cfg(test)]
pub use boolean_snapshots::BooleanSnapshots;
mod can_be;
pub use can_be::{CanBe, ChoiceCondition, ChoiceDomain, ChoiceId, ConditionalError};
#[cfg(test)]
mod conditional;
#[cfg(test)]
use conditional::ConditionalStates;
mod callback_resources;
mod compact;
mod metadata;
pub use callback_resources::{CallbackKind, CallbackMode, CallbackPlan, CallbackResource};
mod coverage_evidence;
#[cfg(test)]
mod proof_stream;
pub use guarded_operands::RestitutionWitness;
mod guarded_coverage;
mod guarded_proof;
#[cfg(test)]
mod guarded_lifetimes;
pub use guarded_coverage::{GuardedCoverageHole, GuardedCoverageOperand};
mod guarded_operands;
pub use guarded_operands::{
    GuardedInvocationResource, GuardedViewResource, RegionalAction, SavedRestitution,
};
mod guarded_storage;
pub use guarded_storage::GuardedStorage;
mod guarded_resources;
pub use guarded_proof::{
    GuardedAssignmentResource, GuardedBodyProof, GuardedCallResource,
    GuardedCleanupResource, GuardedProofEvent, GuardedProofRecorder, GuardedProofStep,
    GuardedSuspension, GuardedWitness, SavedOwnershipAction,
};
mod membership_index;
mod resources;
pub use guarded_resources::{GuardedResourceColumns, GuardedResourceError};
mod storage_evidence;
pub use compact::{AccessEffects, ProofOperation, Shared};
#[cfg(test)]
pub use compact::{CurrentOwnership, EffectWitness, OwnershipCheckpoint};
#[cfg(test)]
pub use coverage_evidence::CoverageEvidence;
pub use coverage_evidence::{
    CoverageHole, CoverageLength, CoveragePiece, CoveragePieceKind, CoverageRoot,
    NameAddressResource,
};
pub use metadata::{MetadataMode, MetadataResource, MetadataSelection, MetadataValue};
pub use resources::{EntryResources, InsertionResource};
#[cfg(test)]
pub use resources::{AssignmentResource, StepResources};
pub use storage_evidence::{
    PointMembership, StorageEvidence, StorageExit, StorageLifetime, StoragePointId,
    StorageSuspension, StorageTransition,
};
mod bounds;
pub use bounds::{AddressExtent, BoundsError, ByteRange, PositionBounds};

mod analysis;
mod call_proof_binding;
mod contract_schedule;
mod level_workers;
mod levels;
pub use call_proof_binding::{
    ActualInputPredicate, BoundValue, CallProofBinding, FormalToActualBinding,
    InputPredicateBinding, InputPredicateKind, InputRegionBinding, OutputOrigin,
    OutputRegionBinding, ProofEventRef, ResolvedCallProofBinding,
};
pub use levels::{CallableDependency, CallableLevels, LevelError};
mod return_contract;
mod state_function;
pub use return_contract::{ReturnContractProof, ReturnOriginSource, ReturnOriginWitness};
pub use state_function::{
    ParameterExit, SimpleStateFunction, StateEntry, StateEntryValue, ValidatedStateFunction,
};
mod assignment;
pub use assignment::{AssignmentEffect, AssignmentTarget};
mod boundary;
#[cfg(test)]
mod canonical;
#[cfg(test)]
mod cleanup;
mod constants;
pub use constants::{ConstantOrigin, ConstantValue, Operand};
#[cfg(test)]
mod deferred;
mod effects;
pub(crate) use effects::BodyPlaces;
mod finalizers;
mod recursive;
mod recursive_interface;
mod recursive_model;
pub use recursive_model::{
    ContractFixedPoint, ContractModels, ContractSimulation, GuardedContractModel,
};
mod scalar_coverage;
pub use finalizers::FinalizationContract;
pub use recursive::{BoundaryRequirements, EffectContract};
#[cfg(test)]
pub use recursive::{EffectTrace, ReturningEffect, TraceStep};
pub use scalar_coverage::ScalarPrefixCoverage;
mod lowering;
pub use analysis::{OwnershipAnalyzer, OwnershipError, StateOwnershipValidation};
mod regions;
#[cfg(test)]
mod sequences;
mod shapes;
pub use effects::{BodyOwnership, CallableEffects, EffectParameter, EffectTable, OwnershipInfo};
pub use shapes::{ShapeBuilder, ShapeTable};
mod history;
pub use history::{ProofLog, ProofLogIter};
mod evolving_flow;
mod flow;
mod flow_schedule;
pub use evolving_flow::{
    EvolvingFlowEvent, EvolvingFlowMode, EvolvingFlowPoint, EvolvingFlowProof, EvolvingFlowRunner,
    GuardedLoopClosure, GuardedReturn, StateBodyValidation,
};
pub use flow::{
    BlockId, Edge, FlowBlock, FlowError, FlowGraph, FlowInstruction, InputRegion,
    LocatedInstruction, Place, Projection, ScalarComputation, ScalarOperand, SlotId, Terminator,
    Truth, ValueInit,
};
#[cfg(test)]
pub use flow::{
    EffectPrefix, FlowConvergence, FlowExit, FlowResult, FlowRunner, FlowState, FlowStep,
    LifetimeEvidence, SuspensionProof,
};
pub use flow_schedule::{FlowAgenda, FlowLocation};
mod engine;
pub use boundary::{BoundaryEffect, Survivor};
mod identities;
mod state;
mod transactions;
mod tree;
pub use engine::{Action, ActionKind, Engine, Operation, Region, Transition, ValidationError};

pub use identities::{
    Address, AddressId, Component, IdentityImportError, IdentityNamespace, LabelId, LabelOrigin,
    OwnerId, OwnershipIdentities, SelectionId, SelectionRegion,
};
pub use state::{
    ActivationId, LabelView, Owner, OwnerStack, PathState, RestitutionObligation, ScopeFrame,
    ScopeOwnership, StackView,
};
pub use tree::{
    Availability, Initialization, OwnershipPosition, OwnershipTree, PositionFacts, PositionState,
    Possession, RestitutionTarget, SequenceContents, StoredElement, ValueShape,
};

use crate::{ast::ScopeId, types::TypeId};
use std::fmt;

/// Malformed state construction, distinct from language validation errors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StateError {
    InvalidAddress(AddressId),
    InvalidLabel(LabelId),
    InvalidScope(ScopeId),
    NotChildScope {
        scope: ScopeId,
        parent: ScopeId,
    },
    ConflictingProjectionType {
        existing: TypeId,
        requested: TypeId,
    },
    MissingStack(AddressId),
    StackAddressMismatch {
        expected: AddressId,
        actual: AddressId,
    },
    LabelAlreadyBound(LabelId),
    DuplicateOwner(OwnerId),
    UnknownPath(Vec<Component>),
}

impl fmt::Display for StateError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAddress(id) => write!(out, "unknown ownership address {}", id.index()),
            Self::InvalidLabel(id) => write!(out, "unknown ownership label {}", id.index()),
            Self::InvalidScope(id) => write!(out, "unknown semantic scope {}", id.index()),
            Self::NotChildScope { scope, parent } => write!(
                out,
                "scope {} is not a child of active scope {}",
                scope.index(),
                parent.index()
            ),
            Self::ConflictingProjectionType {
                existing,
                requested,
            } => write!(
                out,
                "component already has type {}, requested {}",
                existing.index(),
                requested.index()
            ),
            Self::MissingStack(id) => write!(out, "no ownership view for address {}", id.index()),
            Self::StackAddressMismatch { expected, actual } => write!(
                out,
                "stack for address {} contains owner of address {}",
                expected.index(),
                actual.index()
            ),
            Self::LabelAlreadyBound(id) => {
                write!(out, "ownership label {} already bound", id.index())
            }
            Self::DuplicateOwner(id) => write!(out, "duplicate owner {} in stack", id.index()),
            Self::UnknownPath(path) => write!(out, "unknown ownership component path {path:?}"),
        }
    }
}

impl std::error::Error for StateError {}

#[cfg(test)]
mod integration_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod validation_tests;
