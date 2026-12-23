//! Context-free AST ownership deltas. NodeIds are lookup keys in the active
//! ownership scope, not global value identities or physical addresses. Resolve
//! incoming value/predecessor keys before changing bindings. Output binding keys
//! identify records established by the batch. Commit all changes atomically.
//! This vocabulary describes record changes; it contains no assignment opcode.
//!
//! This is an incremental producer interface. Unresolved facts are explicit and
//! must be supplied by the upper stage from saved semantic resources. These
//! records do not replace the existing validator or establish successful proofs.

use super::Initialization;
use crate::ast::{NodeId, Span};

/// Binding lifecycle, independent of masking. A live binding may be masked by a
/// later owner; availability is still derived from the conditional owner stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnershipBindingState {
    /// The binding refers to a value under its existing ownership relationships.
    Live,
    /// Definitive handoff ended this binding; later restoration cannot revive it.
    Consumed,
    /// Ordinary lifetime completion, distinct from definitive consumption.
    Ended,
}

/// A deferred occurrence with enough provenance to resolve or diagnose it without
/// reparsing source. An absent NodeId requires indexing and regenerating the delta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RhsMutationInput {
    /// Evaluated source expression, resolved by the upper stage's saved typing.
    pub source: NodeId,
    /// Receiving source binding/place, not a guessed numerical owner identity.
    pub receiver: NodeId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnresolvedOwnershipMutation {
    /// Occurrence in the owning Program; None requires indexing before retrying.
    pub node_id: Option<NodeId>,
    /// Original source range, retained even when the occurrence is not indexed.
    pub span: Span,
    /// The concrete missing input, for example the saved type of an assignment's
    /// right operand. The state must reject this marker, not interpret the text.
    pub reason: &'static str,
    /// Structured RHS operands when only its saved type/disposition is missing.
    /// Other requests retain their own responsible flow/contract preparation.
    pub rhs: Option<RhsMutationInput>,
}

/// Direct updates produced by AST components. Engine::apply_scope_mutation
/// checks and atomically applies prepared fields and owner-stack edits to the
/// evolving state. This vocabulary does not itself resolve a missing operand,
/// schedule child evaluation or establish successful whole-body validation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnershipScopeMutation {
    /// Keep operation order and atomicity. A deferred child blocks the whole batch.
    Batch(Vec<Self>),
    /// Select the entered lexical scope using its block node's saved scope link.
    /// This describes entry only; flow/finalization remain responsible for exits.
    SetCurrentScope {
        /// Block occurrence whose saved introduced-scope link identifies entry.
        scope_node_id: NodeId,
    },
    /// Establish a fresh value identity for this evaluation, with the type/shape
    /// already registered for the node by the responsible stage.
    CreateValue {
        /// Creation site resolved to a fresh identity for this evaluation.
        value_node_id: NodeId,
        /// Initial compiler/local binding for the new value.
        owner_binding_node_id: NodeId,
    },
    /// Establish an independent scalar value using an already evaluated source.
    /// Typed preparation selected this update; the state does not choose between
    /// copying and handing off an assignment. The source remains an active owner.
    CreateValueFrom {
        value_node_id: NodeId,
        owner_binding_node_id: NodeId,
        source_value_node_id: NodeId,
    },
    /// Attach an existing resolved value to a binding. Preserve its storage,
    /// restrictions and contained restitution relationships.
    SetBinding {
        /// Receiving binding key in the active scope/activation.
        binding_node_id: NodeId,
        /// Source value lookup key; existing storage and obligations are preserved.
        value_node_id: NodeId,
        /// Binding lifecycle only; it is not an independent masking permission.
        state: OwnershipBindingState,
    },
    SetBindingState {
        /// Existing binding whose lifecycle field changes.
        binding_node_id: NodeId,
        /// Distinguish ordinary completion from definitive consumption.
        state: OwnershipBindingState,
    },
    /// End the prepared value record without inventing a new storage identity.
    /// Ordinary destruction/cleanup preconditions must already be discharged.
    SetValueInitialization {
        /// Prepared value whose initialization/lifetime field changes.
        value_node_id: NodeId,
        /// Shared initialization state; it grants no access by itself.
        initialization: Initialization,
    },
    /// Record a known Boolean result already decoded by the AST builder. This
    /// retains branch facts without asking ownership to evaluate source text.
    SetBooleanValue {
        /// Value lookup key in this scope's existing predicate domain.
        value_node_id: NodeId,
        /// Builder-decoded truth, requiring no source evaluation here.
        value: bool,
    },
    /// Copy the already prepared optional Boolean fact. This shares its immutable
    /// predicate equation, never the source value's storage or read restriction.
    SetBooleanValueFrom {
        /// Independent result or updated content version receiving the fact.
        value_node_id: NodeId,
        /// Current source value; its predicate snapshot remains immutable.
        source_value_node_id: NodeId,
    },
    /// Add read to the new holder without clearing inherited/type-level
    /// restrictions or granting shared access.
    SetReadRestriction {
        /// Newly established holder whose read contract is strengthened.
        binding_node_id: NodeId,
    },
    /// Change the selected top only. The expected owner is a transaction
    /// precondition; predecessors and contained obligations remain intact.
    ReplaceTopOwner {
        /// Source-expression key identifying the actual value/selected position.
        value_node_id: NodeId,
        /// Input owner that must still be the selected top.
        expected_binding_node_id: NodeId,
        /// Receiving binding; predecessor and contained links remain intact.
        replacement_binding_node_id: NodeId,
    },
    /// Replace a definitively held source top with a non-restituting owner.
    /// Unlike transporting a produced receipt, this requires retain eligibility.
    /// Outstanding obligations in contained values remain intact.
    ReplaceDefinitiveTopOwner {
        value_node_id: NodeId,
        expected_binding_node_id: NodeId,
        replacement_binding_node_id: NodeId,
    },
    /// Add a temporary owner and its exact predecessor. Masking follows from the
    /// new top; it is not also stored as an independent availability flag.
    PushOwner {
        /// Prepared whole/partial input, retaining its exact coverage.
        value_node_id: NodeId,
        /// New temporary holder at the selected stack top.
        owner_binding_node_id: NodeId,
        /// Exact predecessor binding, not a parent span or an independent union.
        restitution_binding_node_id: NodeId,
        /// Additional read contract; false does not remove inherited restrictions.
        read: bool,
    },
    /// Remove exactly the expected selected top. Predecessors remain intact;
    /// this update cannot authorize dropping an outstanding restitution link.
    PopOwner {
        /// Value/region lookup key whose selected stack is updated.
        value_node_id: NodeId,
        /// Holder that must actually occupy the selected top.
        expected_binding_node_id: NodeId,
    },
    /// An upper-stage prerequisite, never a successful no-op or a state opcode.
    Unresolved(UnresolvedOwnershipMutation),
}

impl OwnershipScopeMutation {
    /// Refuse a partly prepared batch before any update is applied. This checks
    /// preparation only; it proves no access, restitution or cleanup invariant.
    pub fn ensure_resolved(&self) -> Result<(), &UnresolvedOwnershipMutation> {
        match self {
            Self::Unresolved(pending) => Err(pending),
            Self::Batch(updates) => {
                for update in updates {
                    update.ensure_resolved()?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}
