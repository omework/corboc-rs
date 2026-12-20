//! Reachable-path worklist over ownership primitives, independent of AST syntax.
use super::*;
use crate::body_typer::BodyKey;
use crate::symbol::SymbolId;
use crate::{
    ast::{NodeId, ScopeId},
    types::{ParameterContract, TypeId},
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SlotId(pub usize);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(pub usize);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Projection {
    Static(Component),
    Saved(NodeId),
}
#[derive(Clone, Debug, PartialEq, Eq)]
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
pub struct FlowState {
    /// A finite witness of primitive effects, excluded from convergence facts.
    pub trace: EffectTrace,
    /// Origin and binding depth; these operands never enter the owner maps.
    pub constants: BTreeMap<SlotId, (ConstantValue, usize)>,
    pub path: PathState,
    pub bindings: BTreeMap<SlotId, LabelId>,
    pub selections: BTreeMap<NodeId, SelectionId>,
    pub projections: BTreeMap<NodeId, Component>,
    pub captured_regions: BTreeMap<NodeId, (Region, OwnershipPosition)>,
    pub inputs: Vec<AddressId>,
    pub writes: BTreeSet<InputRegion>,
    pub reads: BTreeSet<InputRegion>,
    /// Two-bit abstract domain: 1 = false, 2 = true. Missing means either.
    pub booleans: BTreeMap<AddressId, u8>,
    pub constant_fields: BTreeMap<AddressId, BTreeMap<usize, ConstantValue>>,
    /// Ordered effects on this path. Excluded from convergence equivalence:
    /// history is evidence, not a mutable ownership fact.
    pub history: Vec<Action>,
}
impl FlowState {
    pub fn new(path: PathState) -> Self {
        Self {
            trace: EffectTrace::default(),
            constants: BTreeMap::new(),
            path,
            bindings: BTreeMap::new(),
            selections: BTreeMap::new(),
            projections: BTreeMap::new(),
            captured_regions: BTreeMap::new(),
            inputs: vec![],
            writes: BTreeSet::new(),
            reads: BTreeSet::new(),
            booleans: BTreeMap::new(),
            constant_fields: BTreeMap::new(),
            history: vec![],
        }
    }
    pub fn region(&self, place: &Place) -> Result<Region, ValidationError> {
        if let Some((constant, _)) = self.constants.get(&place.slot) {
            return Err(ValidationError::ConstantReadOnly(*constant));
        }
        let label = *self.bindings.get(&place.slot).ok_or_else(|| {
            ValidationError::ImplementationGap(format!("unbound ownership slot {:?}", place.slot))
        })?;
        let path = place
            .path
            .iter()
            .map(|projection| match projection {
                Projection::Static(component) => Ok(*component),
                Projection::Saved(node) => self
                    .projections
                    .get(node)
                    .copied()
                    .or_else(|| self.selections.get(node).copied().map(Component::Selected))
                    .ok_or_else(|| {
                        ValidationError::ImplementationGap(format!(
                            "missing saved selection {}",
                            node.index()
                        ))
                    }),
            })
            .collect::<Result<_, _>>()?;
        Ok(Region { label, path })
    }

    fn prune_bindings(&mut self) {
        self.bindings
            .retain(|_, label| self.path.lookup(*label).is_some());
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowStep {
    pub block: BlockId,
    /// Exact successor taken by a CFG edge, after its constraints and unwind.
    /// Instruction/exit rows and contract-only replay have no successor.
    pub successor: Option<BlockId>,
    pub before: FlowState,
    pub after: FlowState,
    pub actions: Vec<(NodeId, Action)>,
    pub instruction: Option<usize>,
    pub context: Option<BodyKey>,
    /// Saved lexical invocation path, outermost first; no reanalysis is needed
    /// to distinguish repeated helper uses at different call sites.
    pub calls: Vec<NodeId>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowExit {
    pub block: BlockId,
    pub state: FlowState,
    pub value: Option<SlotId>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SuspensionProof {
    pub node: NodeId,
    pub state: FlowState,
    pub destruction: Vec<(FlowState, Vec<Action>)>,
}
/// An incoming state discharged by an already visited alpha-equivalent state.
/// Kept for storage proofs: fresh allocation origins are not convergence facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowConvergence {
    pub block: BlockId,
    pub instruction: usize,
    pub state: FlowState,
    /// Address correspondence established by the successful canonical equality.
    pub aliases: Vec<(AddressId, AddressId)>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FlowResult {
    pub convergences: Vec<FlowConvergence>,
    pub prefixes: Vec<FlowState>,
    pub exits: Vec<FlowExit>,
    pub steps: Vec<FlowStep>,
    pub visited_states: usize,
    pub suspensions: Vec<SuspensionProof>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowError {
    pub block: BlockId,
    pub node: Option<NodeId>,
    pub error: ValidationError,
}

enum Constraint {
    Alternative(Place, SymbolId, bool),
    Boolean(Place, bool),
}

fn stored_sequence_lengths(
    state: &PathState,
    ids: &OwnershipIdentities,
    types: &crate::types::TypeTable,
) -> BTreeMap<AddressId, usize> {
    fn visit(
        tree: &OwnershipTree,
        ids: &OwnershipIdentities,
        types: &crate::types::TypeTable,
        out: &mut BTreeMap<AddressId, usize>,
    ) {
        if tree.initialization() == Initialization::Ended
            || tree.availability() == Availability::Transferred
        {
            return;
        }
        if ids
            .address(tree.address())
            .is_some_and(|a| matches!(types.get(a.ty), Some(crate::types::Type::Sequence(_))))
        {
            let count = tree
                .sequence_contents()
                .map(|c| c.inserted().len())
                .unwrap_or(0);
            out.entry(tree.address())
                .and_modify(|previous| *previous = (*previous).max(count))
                .or_insert(count);
        }
        for (&component, child) in tree.children() {
            if let Component::Alternative(tag, _) = component {
                if tree.alternatives().is_some_and(|tags| !tags.contains(&tag)) {
                    continue;
                }
            }
            visit(child, ids, types, out);
        }
    }
    let mut result = BTreeMap::new();
    for owner in super::boundary::effective_owners(state) {
        visit(owner.tree(), ids, types, &mut result);
    }
    result
}

fn cyclic_block(graph: &FlowGraph, target: BlockId) -> bool {
    fn next(terminator: &Terminator) -> Vec<BlockId> {
        match terminator {
            Terminator::Jump(edge) => vec![edge.target],
            Terminator::Branch {
                truth: Truth::True,
                yes,
                ..
            } => vec![yes.target],
            Terminator::Branch {
                truth: Truth::False,
                no,
                ..
            } => vec![no.target],
            Terminator::Branch { yes, no, .. }
            | Terminator::TestAlternative { yes, no, .. }
            | Terminator::TestBoolean { yes, no, .. }
            | Terminator::TestEqual { yes, no, .. } => vec![yes.target, no.target],
            Terminator::Choice(edges) => edges.iter().map(|e| e.target).collect(),
            Terminator::Exit { .. } | Terminator::Halt => vec![],
        }
    }
    let mut pending = next(&graph.blocks[target.0].terminator);
    let mut seen = BTreeSet::new();
    while let Some(block) = pending.pop() {
        if block == target {
            return true;
        }
        if seen.insert(block) {
            if let Some(block) = graph.blocks.get(block.0) {
                pending.extend(next(&block.terminator));
            }
        }
    }
    false
}

pub struct FlowRunner<'a> {
    pub engine: Engine<'a>,
    pub max_states: usize,
    pub(super) effects: Option<&'a EffectTable>,
    pub(super) call_stack: Vec<BodyKey>,
    pub(super) suspension_base: Option<usize>,
    pub(super) cleanup_observations: Vec<FlowStep>,
}
impl<'a> FlowRunner<'a> {
    pub fn new(engine: Engine<'a>) -> Self {
        Self {
            engine,
            max_states: 4096,
            effects: None,
            call_stack: vec![],
            suspension_base: None,
            cleanup_observations: vec![],
        }
    }

    pub fn with_effects(mut self, effects: &'a EffectTable) -> Self {
        self.effects = Some(effects);
        self
    }

    /// All reachable states must pass. Equivalent live ownership graphs converge
    /// modulo fresh identities; resource exhaustion is an explicit failed proof.
    pub fn run(&mut self, graph: &FlowGraph, seed: FlowState) -> Result<FlowResult, FlowError> {
        let checkpoint = self.engine.ids.checkpoint();
        let observed = self.cleanup_observations.len();
        match self.run_inner(graph, seed) {
            Ok(result) => Ok(result),
            Err(error) => {
                self.engine.ids.rollback(checkpoint);
                self.cleanup_observations.truncate(observed);
                Err(error)
            }
        }
    }

    fn run_inner(&mut self, graph: &FlowGraph, seed: FlowState) -> Result<FlowResult, FlowError> {
        let mut pending = VecDeque::from([(graph.entry, 0usize, seed)]);
        let mut seen: std::collections::HashMap<(BlockId, usize, String), Vec<AddressId>> =
            std::collections::HashMap::new();
        let mut result = FlowResult::default();
        // Exact stored-item mirrors are a finite-prefix representation. Detect
        // persistent growth at a cyclic construction/call point before it can
        // expand to the generic state budget. This is an unsupported proof
        // representation, not a new ownership rule or iteration-count bound.
        let mut sequence_prefixes = std::collections::HashMap::new();
        while let Some((id, index, state)) = pending.pop_front() {
            let fail = |node, error| FlowError {
                block: id,
                node,
                error,
            };
            let block = graph.blocks.get(id.0).ok_or_else(|| {
                fail(
                    None,
                    ValidationError::ImplementationGap("invalid ownership graph successor".into()),
                )
            })?;
            if block.instructions.get(index).is_some_and(|located| {
                matches!(
                    located.instruction,
                    FlowInstruction::AppendSequence { .. } | FlowInstruction::Invoke { .. }
                )
            }) {
                for (address, count) in
                    stored_sequence_lengths(&state.path, self.engine.ids, self.engine.types)
                {
                    let previous = sequence_prefixes
                        .entry((id, index, address))
                        .or_insert(count);
                    if count > *previous && cyclic_block(graph, id) {
                        return Err(fail(block.instructions.get(index).map(|i| i.node),
                            ValidationError::ImplementationGap("repeated sequence insertion requires a finite contents summary; no proof published".into())));
                    }
                    *previous = (*previous).min(count);
                }
            }
            let description =
                super::canonical::describe(&state, self.engine.ids).map_err(|e| fail(None, e))?;
            let key = (id, index, description.key);
            if let Some(previous) = seen.get(&key) {
                result.convergences.push(FlowConvergence {
                    block: id,
                    instruction: index,
                    state,
                    aliases: description
                        .addresses
                        .into_iter()
                        .zip(previous.iter().copied())
                        .collect(),
                });
                continue;
            }
            seen.insert(key, description.addresses);
            if seen.len() > self.max_states {
                return Err(fail(
                    None,
                    ValidationError::ImplementationGap(
                        "ownership state convergence limit exceeded; no proof published".into(),
                    ),
                ));
            }
            if index == 0 {
                result.visited_states += 1;
            }
            let before = state.clone();
            if let Some(located) = block.instructions.get(index) {
                if let FlowInstruction::Invoke {
                    callee,
                    arguments,
                    descriptor,
                    output,
                    cleanup,
                } = &located.instruction
                {
                    result.prefixes.push(state.clone());
                    let invocations = self
                        .explore(&state, |runner, state| {
                            runner.invoke(
                                state,
                                located.node,
                                callee,
                                arguments,
                                descriptor.as_ref(),
                                *output,
                                cleanup,
                            )
                        })
                        .map_err(|e| fail(Some(located.node), e))?;
                    for (_, invocation) in invocations {
                        result.prefixes.extend(invocation.prefixes);
                        result.steps.extend(invocation.steps);
                        result.suspensions.extend(invocation.suspensions);
                        for (mut next, actions) in invocation.outcomes {
                            self.record_effects(&mut next, &actions);
                            result.steps.append(&mut self.cleanup_observations);
                            result.steps.push(FlowStep {
                                successor: None,
                                block: id,
                                before: before.clone(),
                                after: next.clone(),
                                actions: actions.into_iter().map(|a| (located.node, a)).collect(),
                                instruction: Some(index),
                                context: None,
                                calls: vec![],
                            });
                            pending.push_back((id, index + 1, next));
                        }
                    }
                } else {
                    if matches!(located.instruction, FlowInstruction::Suspend) {
                        result.suspensions.push(
                            self.check_suspension(&state, located.node)
                                .map_err(|e| fail(Some(located.node), e))?,
                        );
                    }
                    let mut prefix = state.clone();
                    prefix
                        .trace
                        .steps
                        .push(TraceStep::Instruction(located.clone()));
                    result.prefixes.push(prefix);
                    let outcomes = self
                        .explore(&state, |runner, state| {
                            let actions = runner.execute(state, &located.instruction)?;
                            state
                                .trace
                                .steps
                                .push(TraceStep::Instruction(located.clone()));
                            Ok(actions)
                        })
                        .map_err(|e| fail(Some(located.node), e))?;
                    for (mut state, actions) in outcomes {
                        self.record_effects(&mut state, &actions);
                        result.steps.append(&mut self.cleanup_observations);
                        result.steps.push(FlowStep {
                            successor: None,
                            block: id,
                            before: before.clone(),
                            after: state.clone(),
                            actions: actions.into_iter().map(|a| (located.node, a)).collect(),
                            instruction: Some(index),
                            context: None,
                            calls: vec![],
                        });
                        pending.push_back((id, index + 1, state));
                    }
                }
                continue;
            }
            let edges = match &block.terminator {
                Terminator::Jump(edge) => vec![(edge.clone(), None)],
                Terminator::Branch { truth, yes, no } => match truth {
                    Truth::True => vec![(yes.clone(), None)],
                    Truth::False => vec![(no.clone(), None)],
                    Truth::Unknown => vec![(yes.clone(), None), (no.clone(), None)],
                },
                Terminator::Choice(edges) => edges.iter().cloned().map(|e| (e, None)).collect(),
                Terminator::TestAlternative {
                    source,
                    alternative,
                    yes,
                    no,
                } => vec![
                    (
                        yes.clone(),
                        Some(Constraint::Alternative(source.clone(), *alternative, true)),
                    ),
                    (
                        no.clone(),
                        Some(Constraint::Alternative(source.clone(), *alternative, false)),
                    ),
                ],
                Terminator::TestBoolean { source, yes, no } => vec![
                    (yes.clone(), Some(Constraint::Boolean(source.clone(), true))),
                    (no.clone(), Some(Constraint::Boolean(source.clone(), false))),
                ],
                Terminator::TestEqual { yes, no, .. } => {
                    vec![(yes.clone(), None), (no.clone(), None)]
                }
                Terminator::Exit { unwind, value } => {
                    let mut prefix = state.clone();
                    prefix.trace.steps.push(TraceStep::Exit {
                        unwind: *unwind,
                        value: *value,
                    });
                    result.prefixes.push(prefix);
                    let outcomes = self
                        .explore(&state, |runner, state| {
                            let mut actions = vec![];
                            for _ in 0..*unwind {
                                actions.extend(runner.leave_scope(state, *value)?);
                            }
                            state.trace.steps.push(TraceStep::Exit {
                                unwind: *unwind,
                                value: *value,
                            });
                            Ok(actions)
                        })
                        .map_err(|e| fail(None, e))?;
                    for (mut state, actions) in outcomes {
                        self.record_effects(&mut state, &actions);
                        result.steps.append(&mut self.cleanup_observations);
                        result.steps.push(FlowStep {
                            successor: None,
                            block: id,
                            before: before.clone(),
                            after: state.clone(),
                            actions: actions.into_iter().map(|a| (NodeId::new(0), a)).collect(),
                            instruction: None,
                            context: None,
                            calls: vec![],
                        });
                        result.exits.push(FlowExit {
                            block: id,
                            state,
                            value: *value,
                        });
                    }
                    continue;
                }
                Terminator::Halt => {
                    result.prefixes.push(state.clone());
                    result.steps.append(&mut self.cleanup_observations);
                    result.steps.push(FlowStep {
                        successor: None,
                        block: id,
                        before,
                        after: state,
                        actions: vec![],
                        instruction: None,
                        context: None,
                        calls: vec![],
                    });
                    continue;
                }
            };
            for (edge, constraint) in edges {
                let mut next = state.clone();
                let mut actions = vec![];
                if let Some(Constraint::Alternative(source, alternative, included)) = &constraint {
                    let place = source.clone();
                    let source = next.region(&source).map_err(|e| fail(None, e))?;
                    let (_, tree) = self
                        .engine
                        .resolve(&next.path, &source, false)
                        .map_err(|e| fail(None, e))?;
                    let mut allowed = self.engine.variant_tags(tree).map_err(|e| fail(None, e))?;
                    allowed.retain(|tag| (*tag == *alternative) == *included);
                    match self.engine.apply(
                        &mut next.path,
                        &Operation::RestrictAlternatives {
                            source: source.clone(),
                            allowed,
                        },
                    ) {
                        Err(ValidationError::ImpossibleAlternative) => continue,
                        Err(error) => return Err(fail(None, error)),
                        Ok(transition) => actions.extend(transition.actions),
                    }
                    next.trace
                        .steps
                        .push(TraceStep::Instruction(LocatedInstruction {
                            node: NodeId::new(0),
                            instruction: FlowInstruction::RestrictAlternatives {
                                source: place,
                                allowed: self
                                    .engine
                                    .variant_tags(
                                        self.engine
                                            .resolve(&next.path, &source, false)
                                            .map_err(|e| fail(None, e))?
                                            .1,
                                    )
                                    .map_err(|e| fail(None, e))?,
                            },
                        }));
                }
                if let Some(Constraint::Boolean(source, value)) = constraint {
                    if !matches!(
                        next.operand(&source).map_err(|e| fail(None, e))?,
                        Operand::Constant(_)
                    ) {
                        let source = next.region(&source).map_err(|e| fail(None, e))?;
                        let (_, tree) = self
                            .engine
                            .resolve(&next.path, &source, false)
                            .map_err(|e| fail(None, e))?;
                        let address = tree.address();
                        let allowed = if value { 2 } else { 1 };
                        if next.booleans.get(&address).copied().unwrap_or(3) & allowed == 0 {
                            continue;
                        }
                        next.booleans.insert(address, allowed);
                    }
                }
                let initial_actions = actions;
                let outcomes = self
                    .explore(&next, |runner, next| {
                        let mut actions = initial_actions.clone();
                        for _ in 0..edge.unwind {
                            actions.extend(runner.leave_scope(next, edge.carry)?);
                        }
                        if edge.unwind > 0 {
                            next.trace.steps.push(TraceStep::Unwind {
                                block: id,
                                unwind: edge.unwind,
                                carry: edge.carry,
                            });
                        }
                        Ok(actions)
                    })
                    .map_err(|e| fail(None, e))?;
                for (mut next, actions) in outcomes {
                    self.record_effects(&mut next, &actions);
                    result.steps.append(&mut self.cleanup_observations);
                    result.steps.push(FlowStep {
                        successor: Some(edge.target),
                        block: id,
                        before: before.clone(),
                        after: next.clone(),
                        actions: actions.into_iter().map(|a| (NodeId::new(0), a)).collect(),
                        instruction: None,
                        context: None,
                        calls: vec![],
                    });
                    pending.push_back((edge.target, 0, next));
                }
            }
        }
        Ok(result)
    }

    fn bind(
        &mut self,
        state: &mut FlowState,
        slot: SlotId,
        origin: LabelOrigin,
        value: &ValueInit,
    ) -> Result<Vec<Action>, ValidationError> {
        if state.bindings.contains_key(&slot) || state.constants.contains_key(&slot) {
            return Err(ValidationError::ImplementationGap(
                "ownership slot must end before rebinding".into(),
            ));
        }
        let constant = match value {
            ValueInit::Constant(value) => Some(*value),
            ValueInit::Move(place) | ValueInit::Acquire { source: place, .. } => {
                match state.operand(place)? {
                    Operand::Constant(c) => Some(c),
                    _ => None,
                }
            }
            _ => None,
        };
        if let Some(constant) = constant {
            self.engine.check_constant(constant)?;
            if let ValueInit::Acquire { contract, .. } = value {
                self.engine
                    .check_constant_acquisition(constant, *contract)?;
            }
            state.bind_constant(slot, constant);
            if let ValueInit::Move(place) = value {
                state.constants.remove(&place.slot);
            }
            return Ok(vec![]);
        }
        let destination = self.engine.ids.fresh_label(origin);
        let operation = match value {
            ValueInit::Constant(_) => unreachable!(),
            ValueInit::Materialize { source, shape } => Operation::Materialize {
                source: *source,
                destination,
                shape: shape.clone(),
            },
            ValueInit::Fresh(shape) | ValueInit::Boolean(shape, _) => Operation::Create {
                destination,
                shape: shape.clone(),
            },
            ValueInit::Copy(place) => match state.operand(place)? {
                Operand::Owned(source) => Operation::Copy {
                    source,
                    destination,
                },
                Operand::Constant(source) => {
                    self.engine
                        .check_constant_assignment(source, AssignmentEffect::Definitive)?;
                    Operation::Materialize {
                        source,
                        destination,
                        shape: ValueShape::leaf(source.ty),
                    }
                }
            },
            ValueInit::Move(place) => Operation::Move {
                source: state.region(place)?,
                destination,
            },
            ValueInit::Acquire { source, contract } => Operation::Transfer {
                source: state.region(source)?,
                destination,
                contract: *contract,
            },
            ValueInit::View {
                source,
                shape,
                read,
            } => Operation::AcquireView {
                source: state.region(source)?,
                destination,
                shape: shape.clone(),
                read: *read,
            },
            ValueInit::Aggregate { ty, components } => Operation::Compose {
                destination,
                ty: *ty,
                components: components
                    .iter()
                    .map(|(c, p)| Ok((*c, state.region(p)?)))
                    .collect::<Result<_, ValidationError>>()?,
            },
        };
        let fact = match value {
            ValueInit::Boolean(_, v) => Some(if *v { 2 } else { 1 }),
            ValueInit::Copy(place) => match state.operand(place)? {
                Operand::Owned(r) => {
                    let (_, t) = self.engine.resolve(&state.path, &r, false)?;
                    state.booleans.get(&t.address()).copied()
                }
                Operand::Constant(_) => None,
            },
            _ => None,
        };
        let result = self.engine.apply(&mut state.path, &operation)?;
        if let (Some(fact), Some(position)) = (fact, &result.value) {
            state.booleans.insert(position.address, fact);
        }
        state.bindings.insert(slot, destination);
        Ok(result.actions)
    }

    pub(super) fn execute(
        &mut self,
        state: &mut FlowState,
        instruction: &FlowInstruction,
    ) -> Result<Vec<Action>, ValidationError> {
        let operation = match instruction {
            FlowInstruction::CaptureRegion { source, selection } => {
                let region = state.region(source)?;
                let (position, _) = self.engine.selection_parent(&state.path, &region)?;
                state
                    .captured_regions
                    .insert(*selection, (region, position));
                return Ok(vec![]);
            }
            FlowInstruction::SequenceIndex {
                source,
                index,
                known_index,
                selection,
                shape,
            } => {
                let (region, captured) =
                    state.captured_regions.remove(selection).ok_or_else(|| {
                        ValidationError::ImplementationGap(
                            "missing captured indexing receiver".into(),
                        )
                    })?;
                if state.region(source)? != region
                    || self.engine.selection_parent(&state.path, &region)?.0 != captured
                {
                    return Err(ValidationError::Inactive(region));
                }
                let operand = state.operand(index)?;
                let mut actions = self
                    .engine
                    .apply(
                        &mut state.path,
                        &Operation::AccessOperand {
                            source: operand,
                            write: false,
                        },
                    )?
                    .actions;
                let token = self.engine.ids.fresh_selection(*selection);
                let selected = self.engine.apply(
                    &mut state.path,
                    &Operation::SelectElement {
                        source: region,
                        index: *known_index,
                        selection: token,
                        shape: shape.clone(),
                    },
                )?;
                state.projections.insert(
                    *selection,
                    *selected.value.as_ref().unwrap().path.last().unwrap(),
                );
                actions.extend(selected.actions);
                return Ok(actions);
            }
            FlowInstruction::AddressOf {
                source,
                output,
                origin,
                shape,
            } => {
                let operand = state.operand(source)?;
                let mut actions = self
                    .engine
                    .apply(
                        &mut state.path,
                        &Operation::AccessOperand {
                            source: operand,
                            write: false,
                        },
                    )?
                    .actions;
                if !matches!(
                    self.engine.types.get(shape.ty),
                    Some(crate::types::Type::NativeAddress)
                ) {
                    return Err(ValidationError::ImplementationGap(
                        "address output needs native address type".into(),
                    ));
                }
                actions.extend(self.bind(
                    state,
                    *output,
                    *origin,
                    &ValueInit::Fresh(shape.clone()),
                )?);
                return Ok(actions);
            }
            FlowInstruction::OpaqueEffect { operands } => {
                let mut actions = vec![];
                for source in operands {
                    let operand = state.operand(source)?;
                    actions.extend(
                        self.engine
                            .apply(
                                &mut state.path,
                                &Operation::AccessOperand {
                                    source: operand,
                                    write: false,
                                },
                            )?
                            .actions,
                    );
                }
                state.booleans.clear();
                for (parameter, address) in state.inputs.iter().enumerate() {
                    if state
                        .path
                        .stack(*address)
                        .and_then(|v| v.stack.active())
                        .is_some_and(|o| !o.tree().is_read())
                    {
                        state.writes.insert(InputRegion {
                            parameter,
                            path: vec![],
                        });
                    }
                }
                return Ok(actions);
            }
            FlowInstruction::Compute {
                output,
                origin,
                computation,
            } => {
                if !self.engine.is_scalar(computation.shape.ty) {
                    return Err(ValidationError::NotScalar(computation.shape.ty));
                }
                let mut actions = vec![];
                for (operand, expected) in
                    computation.operands.iter().zip(computation.operand_types)
                {
                    if !self.engine.is_scalar(expected) {
                        return Err(ValidationError::NotScalar(expected));
                    }
                    if let ScalarOperand::Place(place) = operand {
                        match state.operand(place)? {
                            Operand::Owned(source) => {
                                let actual = self
                                    .engine
                                    .type_of(self.engine.resolve(&state.path, &source, false)?.1)?;
                                if actual != expected {
                                    return Err(ValidationError::TypeMismatch { expected, actual });
                                }
                                actions.extend(
                                    self.engine
                                        .apply(
                                            &mut state.path,
                                            &Operation::Access {
                                                source,
                                                write: false,
                                            },
                                        )?
                                        .actions,
                                );
                            }
                            Operand::Constant(value) => {
                                self.engine.check_constant(value)?;
                                if value.ty != expected {
                                    return Err(ValidationError::TypeMismatch {
                                        expected,
                                        actual: value.ty,
                                    });
                                }
                            }
                        }
                    }
                }
                actions.extend(self.bind(
                    state,
                    *output,
                    *origin,
                    &ValueInit::Fresh(computation.shape.clone()),
                )?);
                return Ok(actions);
            }
            FlowInstruction::Capture {
                ty,
                operands,
                output,
                origin,
            } => return self.capture_operands(state, *ty, operands, *output, *origin),
            FlowInstruction::OpenCapture {
                source,
                outputs,
                origin,
            } => return self.open_capture(state, source, outputs, *origin),
            FlowInstruction::Suspend => return Ok(vec![]),
            FlowInstruction::BeginInitialization(source) => Operation::BeginInitialization {
                source: state.region(source)?,
            },
            FlowInstruction::CompleteInitialization(source) => Operation::CompleteInitialization {
                source: state.region(source)?,
            },
            FlowInstruction::CheckTemporarySource(source) => Operation::CheckTemporarySource {
                source: match state.operand(source)? {
                    Operand::Owned(r) => r,
                    Operand::Constant(c) => return Err(ValidationError::ConstantAssignment(c)),
                },
            },
            FlowInstruction::Reserve {
                slot,
                origin,
                shape,
            } => {
                if state.bindings.contains_key(slot) {
                    return Err(super::lowering::gap("reservation slot is already bound"));
                }
                let destination = self.engine.ids.fresh_label(*origin);
                let result = self.engine.apply(
                    &mut state.path,
                    &Operation::Reserve {
                        destination,
                        shape: shape.clone(),
                    },
                )?;
                state.bindings.insert(*slot, destination);
                return Ok(result.actions);
            }
            FlowInstruction::Assign {
                target,
                source,
                effect,
                acquired,
            } => {
                let target = state.region(target)?;
                let target = if *acquired {
                    AssignmentTarget::Acquired(target)
                } else {
                    AssignmentTarget::Position(target)
                };
                let source = match state.operand(source)? {
                    Operand::Owned(r) => r,
                    Operand::Constant(c) => {
                        self.engine.check_constant_assignment(c, *effect)?;
                        let temporary = self
                            .engine
                            .ids
                            .fresh_label(LabelOrigin::Temporary(NodeId::new(0)));
                        let mut actions = self
                            .engine
                            .apply(
                                &mut state.path,
                                &Operation::Materialize {
                                    source: c,
                                    destination: temporary,
                                    shape: ValueShape::leaf(c.ty),
                                },
                            )?
                            .actions;
                        let assigned = self.engine.apply(
                            &mut state.path,
                            &Operation::Assign {
                                target,
                                source: Region::whole(temporary),
                                effect: *effect,
                            },
                        )?;
                        if let Some(tree) =
                            assigned.value.as_ref().and_then(|p| state.path.position(p))
                        {
                            // Constant evaluation has supplied no content fact;
                            // replacing a known boolean must forget its old value.
                            state.booleans.remove(&tree.address());
                        }
                        actions.extend(assigned.actions);
                        actions.extend(
                            self.engine
                                .apply(
                                    &mut state.path,
                                    &Operation::Finalize {
                                        source: Region::whole(temporary),
                                    },
                                )?
                                .actions,
                        );
                        return Ok(actions);
                    }
                };
                let fact = self
                    .engine
                    .resolve(&state.path, &source, false)
                    .ok()
                    .and_then(|(_, t)| state.booleans.get(&t.address()).copied());
                let result = self.engine.apply(
                    &mut state.path,
                    &Operation::Assign {
                        target,
                        source,
                        effect: *effect,
                    },
                )?;
                if *effect == AssignmentEffect::Definitive {
                    if let Some(tree) = result.value.as_ref().and_then(|p| state.path.position(p)) {
                        if let Some(fact) = fact {
                            state.booleans.insert(tree.address(), fact);
                        } else {
                            state.booleans.remove(&tree.address());
                        }
                    }
                }
                return Ok(result.actions);
            }
            FlowInstruction::Unpack { source, components } => {
                let mut destinations = BTreeMap::new();
                let mut bindings = vec![];
                for &(component, slot, origin) in components {
                    if state.bindings.contains_key(&slot) {
                        return Err(super::lowering::gap("unpack destination is live"));
                    }
                    let label = self.engine.ids.fresh_label(origin);
                    destinations.insert(component, label);
                    bindings.push((slot, label));
                }
                let source = state.region(source)?;
                let result = self.engine.apply(
                    &mut state.path,
                    &Operation::Unpack {
                        source,
                        destinations,
                    },
                )?;
                state.bindings.extend(bindings);
                state.prune_bindings();
                return Ok(result.actions);
            }
            FlowInstruction::Bind {
                slot,
                origin,
                value,
            } => return self.bind(state, *slot, *origin, value),
            FlowInstruction::Rebind {
                slot,
                origin,
                value,
            } => {
                let region = state.region(&Place::whole(*slot))?;
                let activation = state
                    .path
                    .lookup(region.label)
                    .and_then(|v| v.owners)
                    .and_then(|v| v.stack.active())
                    .and_then(|o| o.activation())
                    .ok_or(ValidationError::UnresolvedExit)?;
                let mut actions = self
                    .engine
                    .apply(&mut state.path, &Operation::Finalize { source: region })?
                    .actions;
                state.bindings.remove(slot);
                actions.extend(self.bind(state, *slot, *origin, value)?);
                if activation != state.path.current_activation() {
                    let source = state.region(&Place::whole(*slot))?;
                    actions.extend(
                        self.engine
                            .apply(&mut state.path, &Operation::Relocate { source, activation })?
                            .actions,
                    );
                }
                return Ok(actions);
            }
            FlowInstruction::Access { source, write } => Operation::AccessOperand {
                source: state.operand(source)?,
                write: *write,
            },
            FlowInstruction::Write { target, source } => {
                let target = state.region(target)?;
                let source = state.region(source)?;
                let (_, t) = self.engine.resolve(&state.path, &target, false)?;
                let address = t.address();
                let (_, t) = self.engine.resolve(&state.path, &source, false)?;
                let fact = state.booleans.get(&t.address()).copied();
                let result = self
                    .engine
                    .apply(&mut state.path, &Operation::Write { target, source })?;
                if let Some(fact) = fact {
                    state.booleans.insert(address, fact);
                } else {
                    state.booleans.remove(&address);
                }
                return Ok(result.actions);
            }
            FlowInstruction::Replace { target, source } => Operation::Replace {
                target: state.region(target)?,
                source: state.region(source)?,
            },
            FlowInstruction::Expand { source, shape } => Operation::Expand {
                source: state.region(source)?,
                shape: shape.clone(),
            },
            FlowInstruction::RestrictAlternatives { source, allowed } => {
                Operation::RestrictAlternatives {
                    source: state.region(source)?,
                    allowed: allowed.clone(),
                }
            }
            FlowInstruction::Finish { slots, survivors } => {
                let ending = Self::ending_owners(state, slots);
                let survivors = survivors
                    .iter()
                    .map(|p| state.region(p))
                    .collect::<Result<Vec<_>, _>>()?;
                let mut actions = self
                    .engine
                    .finish_positions(&mut state.path, &ending, &survivors)?
                    .actions;
                for slot in slots {
                    state.bindings.remove(slot);
                    state.constants.remove(slot);
                }
                actions.extend(
                    self.engine
                        .apply(&mut state.path, &Operation::PruneSelections)?
                        .actions,
                );
                return Ok(actions);
            }
            FlowInstruction::Invoke { .. } => {
                return Err(ValidationError::ImplementationGap(
                    "invocation must execute through the effect-program dispatcher".into(),
                ));
            }
            FlowInstruction::Finalize(source) => {
                if state.constants.remove(&source.slot).is_some() {
                    return Ok(vec![]);
                }
                let region = state.region(source)?;
                let actions = self
                    .engine
                    .apply(&mut state.path, &Operation::Finalize { source: region })?
                    .actions;
                state.bindings.remove(&source.slot);
                return Ok(actions);
            }
            FlowInstruction::AppendSequence {
                sequence,
                item,
                selection,
            } => {
                let sequence = state.region(sequence)?;
                let item = state.region(item)?;
                let selection = self.engine.ids.fresh_selection(*selection);
                return Ok(self
                    .engine
                    .apply(
                        &mut state.path,
                        &Operation::AppendSequence {
                            sequence,
                            item,
                            selection,
                        },
                    )?
                    .actions);
            }
            FlowInstruction::ByteRange {
                source,
                interval,
                output,
                origin,
                ty,
                ..
            } => {
                let source = state.region(source)?;
                let selection = self.engine.ids.fresh_selection(match origin {
                    LabelOrigin::Temporary(n) => *n,
                    LabelOrigin::Binding(s) => self.engine.symbols.symbol(*s).unwrap().declaration,
                });
                let selected = if let Some(interval) = interval {
                    self.engine.apply(
                        &mut state.path,
                        &Operation::SelectInterval {
                            source: source.clone(),
                            interval: *interval,
                            selection,
                        },
                    )?
                } else {
                    self.engine.apply(
                        &mut state.path,
                        &Operation::SelectDynamicInterval {
                            source: source.clone(),
                            selection,
                        },
                    )?
                };
                let position = selected.value.as_ref().unwrap();
                if self
                    .engine
                    .ids
                    .address(state.path.position(position).unwrap().address())
                    .unwrap()
                    .ty
                    != *ty
                {
                    return Err(ValidationError::InvalidType(*ty));
                }
                let label = self.engine.ids.fresh_label(*origin);
                let acquired = self.engine.apply(
                    &mut state.path,
                    &Operation::Transfer {
                        source: Region {
                            label: source.label,
                            path: position.path.clone(),
                        },
                        destination: label,
                        contract: ParameterContract {
                            retain: false,
                            read: false,
                            send: false,
                        },
                    },
                )?;
                state.bindings.insert(*output, label);
                return Ok(selected
                    .actions
                    .into_iter()
                    .chain(acquired.actions)
                    .collect());
            }
            FlowInstruction::Select {
                source,
                selection,
                shape,
            } => {
                let source = state.region(source)?;
                let token = self.engine.ids.fresh_selection(*selection);
                let result = self.engine.apply(
                    &mut state.path,
                    &Operation::Select {
                        source,
                        selection: token,
                        shape: shape.clone(),
                    },
                )?;
                state.selections.insert(*selection, token);
                return Ok(result.actions);
            }
            FlowInstruction::EnterScope(scope) => Operation::EnterScope(*scope),
            FlowInstruction::LeaveScope { carry } => return self.leave_scope(state, *carry),
        };
        Ok(self.engine.apply(&mut state.path, &operation)?.actions)
    }

    pub(super) fn leave_scope(
        &mut self,
        state: &mut FlowState,
        carry: Option<SlotId>,
    ) -> Result<Vec<Action>, ValidationError> {
        let mut survivors = vec![];
        let mut carried = None;
        let constant = carry.and_then(|slot| state.constants.get(&slot).map(|(c, _)| (slot, *c)));
        if let Some(slot) = carry {
            if constant.is_none() {
                let source = state.region(&Place::whole(slot))?;
                let origin = self
                    .engine
                    .ids
                    .label_origin(source.label)
                    .ok_or(StateError::InvalidLabel(source.label))?;
                let destination = self.engine.ids.fresh_label(origin);
                survivors.push(Survivor {
                    source,
                    destination,
                });
                carried = Some((slot, destination));
            }
        }
        let effect = self.engine.exit_scope(&mut state.path, &survivors)?;
        if let Some((slot, label)) = carried {
            state.bindings.insert(slot, label);
        }
        state.prune_bindings();
        let depth = state.path.scopes().len();
        state.constants.retain(|_, (_, level)| *level <= depth);
        if let Some((slot, value)) = constant {
            state.bind_constant(slot, value);
        }
        Ok(effect.actions)
    }

    pub(super) fn ending_owners(state: &FlowState, slots: &[SlotId]) -> Vec<OwnerId> {
        slots
            .iter()
            .filter_map(|slot| {
                let label = state.bindings.get(slot)?;
                let view = state.path.lookup(*label)?.owners?;
                view.stack
                    .entries()
                    .iter()
                    .find(|owner| owner.label() == *label)
                    .map(Owner::id)
            })
            .collect()
    }

    pub(super) fn record_effects(&self, state: &mut FlowState, actions: &[Action]) {
        state.history.extend_from_slice(actions);
        for action in actions.iter().filter(|a| {
            matches!(
                a.kind,
                ActionKind::Read
                    | ActionKind::Mutate
                    | ActionKind::Acquire
                    | ActionKind::Retain
                    | ActionKind::Rebind
                    | ActionKind::FinalizeElements
            )
        }) {
            let mut input = None;
            let mut root = action.position.clone();
            root.path.clear();
            if let Some(tree) = state.path.position(&root) {
                let end = action
                    .position
                    .path
                    .len()
                    .saturating_sub(usize::from(action.kind == ActionKind::Rebind));
                for depth in (0..=end).rev() {
                    if let Some(node) = tree.at(&action.position.path[..depth]) {
                        if let Some(parameter) =
                            state.inputs.iter().position(|a| *a == node.address())
                        {
                            input = Some(InputRegion {
                                parameter,
                                path: action.position.path[depth..].to_vec(),
                            });
                            break;
                        }
                    }
                }
            }
            if input.is_none() && action.kind != ActionKind::Rebind {
                let mut address = action.region;
                let mut path = vec![];
                loop {
                    if let Some(parameter) = state.inputs.iter().position(|a| *a == address) {
                        path.reverse();
                        input = Some(InputRegion { parameter, path });
                        break;
                    }
                    let Some((parent, component)) =
                        self.engine.ids.address(address).and_then(|a| a.parent)
                    else {
                        break;
                    };
                    address = parent;
                    path.push(component);
                }
            }
            if let Some(mut region) = input {
                if let Some(i) = region.path.iter().position(|c| {
                    matches!(
                        c,
                        Component::Selected(_) | Component::Element(_) | Component::Interval(..)
                    )
                }) {
                    region.path.truncate(i);
                }
                state.reads.insert(region.clone());
                let element_mutation = action.kind == ActionKind::FinalizeElements
                    && matches!(self.engine.types.get(action.ty),Some(crate::types::Type::Sequence(element)) if self.effects.and_then(|effects|effects.finalizer(*element)).is_some_and(|f|f.mutates));
                if matches!(action.kind, ActionKind::Mutate | ActionKind::Rebind)
                    || element_mutation
                {
                    state.writes.insert(region);
                }
            }
        }
    }
}
