//! Reachable-path worklist over ownership primitives, independent of AST syntax.
use super::*;
use crate::body_typer::BodyKey;
use crate::symbol::SymbolId;
use crate::{
    ast::{NodeId, ScopeId},
    types::{ParameterContract, TypeId},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SlotId(pub usize);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(pub usize);

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Projection {
    Static(Component),
    Saved(NodeId),
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Place {
    pub slot: SlotId,
    pub path: Vec<Projection>,
}
impl Place {
    pub fn whole(slot: SlotId) -> Self {
        Self { slot, path: vec![] }
    }
    pub fn component(&self, component: Component) -> Self {
        let mut place = self.clone();
        place.path.push(Projection::Static(component));
        place
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValueInit {
    Constant(ConstantValue),
    Materialize {
        source: ConstantValue,
        shape: ValueShape,
    },
    Fresh(ValueShape),
    Boolean(ValueShape, bool),
    Copy(Place),
    Move(Place),
    Acquire {
        source: Place,
        contract: ParameterContract,
    },
    View {
        source: Place,
        shape: ValueShape,
        read: bool,
    },
    Aggregate {
        ty: TypeId,
        components: BTreeMap<Component, Place>,
    },
}

/// A typed primitive operand already evaluated before this computation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScalarOperand {
    Place(Place),
    Bits(u64),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScalarComputation {
    pub operator: crate::ast::BinaryOperatorKind,
    pub operands: [ScalarOperand; 2],
    pub operand_types: [TypeId; 2],
    pub shape: ValueShape,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FlowInstruction {
    /// Record the creator activation after a construction returns to its caller.
    Limit(Place),
    /// Install a receipt on its definitive typed binding. No target bytes move.
    BindAddress {
        binding: Place,
        receipt: Place,
    },
    /// Acquire the live target, preserving its bounded origin.
    ValueOf {
        binding: Place,
        output: SlotId,
        origin: LabelOrigin,
        shape: ValueShape,
    },
    FinishProjection(Place),
    CaptureRegion {
        source: Place,
        selection: NodeId,
    },
    SequenceIndex {
        source: Place,
        index: Place,
        known_index: Option<u64>,
        selection: NodeId,
        shape: ValueShape,
    },
    /// Form a raw address without reading or relocating its payload.
    AddressOf {
        source: Place,
        output: SlotId,
        origin: LabelOrigin,
        shape: ValueShape,
    },
    /// Trusted external content effects. Ownership/initialization relationships
    /// remain the declared contract; scalar facts cannot cross this barrier.
    OpaqueEffect {
        operands: Vec<Place>,
    },
    Compute {
        output: SlotId,
        origin: LabelOrigin,
        computation: ScalarComputation,
    },
    ByteRange {
        source: Place,
        interval: Option<ByteRange>,
        endpoints: Option<[Place; 2]>,
        output: SlotId,
        origin: LabelOrigin,
        ty: TypeId,
    },
    SequenceQuery {
        source: Place,
        kind: crate::types::SequenceQueryKind,
        output: SlotId,
        origin: LabelOrigin,
        shape: ValueShape,
    },
    AppendSequence {
        sequence: Place,
        item: Place,
        selection: NodeId,
    },
    /// Compose stored operands using common ownership trees; immutable constants
    /// remain value operands without fictitious ownership addresses.
    Capture {
        ty: TypeId,
        operands: Vec<Place>,
        output: SlotId,
        origin: LabelOrigin,
    },
    OpenCapture {
        source: Place,
        outputs: Vec<SlotId>,
        origin: LabelOrigin,
    },
    /// A checkpoint preserves the running state and validates its destruction.
    Suspend,

    BeginInitialization(Place),
    CompleteInitialization(Place),
    Reserve {
        slot: SlotId,
        origin: LabelOrigin,
        shape: ValueShape,
    },
    Assign {
        target: Place,
        source: Place,
        effect: AssignmentEffect,
        acquired: bool,
    },
    CheckTemporarySource(Place),
    Bind {
        slot: SlotId,
        origin: LabelOrigin,
        value: ValueInit,
    },
    Rebind {
        slot: SlotId,
        origin: LabelOrigin,
        value: ValueInit,
    },
    Access {
        source: Place,
        write: bool,
    },
    Write {
        target: Place,
        source: Place,
    },
    Replace {
        target: Place,
        source: Place,
    },
    Expand {
        source: Place,
        shape: ValueShape,
    },
    Unpack {
        source: Place,
        components: Vec<(Component, SlotId, LabelOrigin)>,
    },
    /// Saved boolean branch assumption. The graph's original branch executes
    /// the predicate; contract application keeps this condition with its effects.
    RestrictBoolean {
        source: Place,
        value: bool,
    },
    RestrictAlternatives {
        source: Place,
        allowed: BTreeSet<SymbolId>,
    },
    Finish {
        slots: Vec<SlotId>,
        survivors: Vec<Place>,
    },
    Invoke {
        callee: BodyKey,
        arguments: Vec<Place>,
        descriptor: Option<Place>,
        output: SlotId,
        cleanup: Vec<SlotId>,
    },
    Finalize(Place),
    Select {
        source: Place,
        selection: NodeId,
        shape: ValueShape,
    },
    EnterScope(ScopeId),
    LeaveScope {
        carry: Option<SlotId>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocatedInstruction {
    pub node: NodeId,
    pub instruction: FlowInstruction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Truth {
    True,
    False,
    Unknown,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edge {
    pub target: BlockId,
    pub unwind: usize,
    pub carry: Option<SlotId>,
}
impl Edge {
    pub fn direct(target: BlockId) -> Self {
        Self {
            target,
            unwind: 0,
            carry: None,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Terminator {
    Jump(Edge),
    Branch {
        truth: Truth,
        yes: Edge,
        no: Edge,
    },
    Choice(Vec<Edge>),
    TestAlternative {
        source: Place,
        alternative: SymbolId,
        yes: Edge,
        no: Edge,
    },
    TestBoolean {
        source: Place,
        yes: Edge,
        no: Edge,
    },
    /// Equality against an immutable typed operand. The node references saved
    /// numeric/character data; it is never evaluated by the ownership engine.
    TestEqual {
        source: Place,
        operand: NodeId,
        negative: bool,
        yes: Edge,
        no: Edge,
    },
    Exit {
        unwind: usize,
        value: Option<SlotId>,
    },
    Halt,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowBlock {
    pub instructions: Vec<LocatedInstruction>,
    pub terminator: Terminator,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowGraph {
    pub entry: BlockId,
    pub blocks: Vec<FlowBlock>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InputRegion {
    pub parameter: usize,
    pub path: Vec<Component>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowError {
    pub block: BlockId,
    pub node: Option<NodeId>,
    pub error: ValidationError,
}

#[cfg(test)]
include!("legacy_flow.rs");
