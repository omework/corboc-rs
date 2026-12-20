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

mod bounds;
pub use bounds::{AddressExtent, BoundsError, ByteRange, PositionBounds};

mod analysis;
mod assignment;
pub use assignment::{AssignmentEffect, AssignmentTarget};
mod boundary;
mod canonical;
mod cleanup;
mod constants;
pub use constants::{ConstantOrigin, ConstantValue, Operand};
mod deferred;
mod effects;
mod finalizers;
mod recursive;
pub use finalizers::FinalizationContract;
pub use recursive::{EffectContract, EffectTrace, TraceStep};
mod lowering;
pub use analysis::{OwnershipAnalyzer, OwnershipError};
mod regions;
mod sequences;
mod shapes;
pub use effects::{BodyOwnership, CallableEffects, EffectParameter, EffectTable, OwnershipInfo};
pub use shapes::{ShapeBuilder, ShapeTable};
mod flow;
pub use flow::{
    BlockId, Edge, FlowBlock, FlowConvergence, FlowError, FlowExit, FlowGraph, FlowInstruction,
    FlowResult, FlowRunner, FlowState, FlowStep, InputRegion, LocatedInstruction, Place,
    Projection, ScalarComputation, ScalarOperand, SlotId, SuspensionProof, Terminator, Truth,
    ValueInit,
};
mod engine;
pub use boundary::{BoundaryEffect, Survivor};
mod identities;
mod state;
mod tree;
pub use engine::{Action, ActionKind, Engine, Operation, Region, Transition, ValidationError};

pub use identities::{
    Address, AddressId, Component, LabelId, LabelOrigin, OwnerId, OwnershipIdentities, SelectionId,
    SelectionRegion,
};
pub use state::{
    ActivationId, LabelView, Owner, OwnerStack, PathState, RestitutionObligation, ScopeFrame,
    ScopeOwnership, StackView,
};
pub use tree::{
    Availability, Initialization, OwnershipPosition, OwnershipTree, PositionState, Possession,
    RestitutionTarget, SequenceContents, StoredElement, ValueShape,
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
