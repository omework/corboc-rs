//! Symbolic storage updates for one AST occurrence. Node IDs are lookup keys
//! within an evaluation. A second call or loop iteration can give the same site
//! a different address. Physical placements and runtime events stay in the plan.
use super::AllocationKind;
use crate::ast::{NodeId, Span};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemoryScopeMutation {
    /// Preserve order. A missing input anywhere blocks the entire group.
    Batch(Vec<Self>),
    /// Use the block's introduced scope and save the current cursor on entry.
    /// The selected flow exit determines finalization and the eventual reset.
    EnterScope { scope_node_id: NodeId },
    /// Require storage at the resolved destination. A caller-supplied slot or
    /// inline field can satisfy this request without another cursor advance.
    /// Layout, alignment and bounds come from the concrete invocation.
    Reserve {
        value_node_id: NodeId,
        kind: AllocationKind,
    },
    /// Mark construction complete, independently of reservation. A source
    /// identifies a scalar copy or materialization, not a storage alias.
    SetInitialized {
        value_node_id: NodeId,
        source_node_id: Option<NodeId>,
    },
    /// Associate a label with the evaluated value's existing bounded storage.
    /// No payload relocation, widening, new allocation or release is implied.
    SetBinding {
        binding_node_id: NodeId,
        value_node_id: NodeId,
    },
    /// A concrete prerequisite from indexing, typing, ownership or flow.
    Unresolved(UnresolvedMemoryMutation),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnresolvedMemoryMutation {
    pub node_id: Option<NodeId>,
    pub span: Span,
    pub input: MemoryInput,
}

/// Which saved information completes an occurrence. The state should never
/// interpret source syntax, guess a size, or run a previous compiler stage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemoryInput {
    IndexedOccurrence,
    /// Only = and := can introduce a local binding.
    InitializationOperator,
    /// The concrete RHS disposition selects independent storage or rebinding.
    /// A replacement also needs the old occupant's validated ending actions.
    Rhs {
        source: NodeId,
        destination: NodeId,
    },
    /// The scalar source is known. The destination may be an uninitialized
    /// inline field or an existing initialized position with the same address.
    Destination {
        source: NodeId,
        destination: NodeId,
    },
    /// Project the evaluated value onto the ordered destination bindings.
    TupleBindings,
    /// Existing address, immutable operand or materialized callable.
    ValueOrigin,
    /// Exact selected subregions or the bound method's descriptor.
    Selection,
    /// Invocation-specific result destination, input bindings and reservations.
    Call {
        callee: NodeId,
    },
    /// Evaluated tuple components and their validated storage relationships.
    Components,
    Captures,
    /// Bind an incoming self or selected partial receiver.
    Receiver,
    SelectedPayload,
    IterationBinding,
    /// The selected control-flow edge supplies the crossed scopes and which
    /// reservations survive. Return values retain their evaluated identity.
    Exit {
        value: Option<NodeId>,
    },
    /// The suffix may branch before producing a value or leaving its scope.
    Question,
    /// Existing result binding, live frame storage and cancellation evidence.
    Suspension,
    NativeAccess,
    TemporaryEnd,
}

impl MemoryScopeMutation {
    /// Check the entire symbolic batch before applying any update. This only
    /// detects missing inputs. Physical placement still requires a valid plan.
    pub fn ensure_resolved(&self) -> Result<(), &UnresolvedMemoryMutation> {
        match self {
            Self::Batch(items) => items.iter().try_for_each(Self::ensure_resolved),
            Self::Unresolved(request) => Err(request),
            _ => Ok(()),
        }
    }
}
