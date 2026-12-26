// Finite test oracle; never compiled into the compiler.
/// Mutable work item. Current facts, summarized effects and proof evidence have
/// separate owners; publishing a checkpoint never retains the work item's past.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowState {
    pub facts: CurrentOwnership,
    pub effects: AccessEffects,
    pub evidence: EffectWitness,
}
impl std::ops::Deref for FlowState {
    type Target = CurrentOwnership;
    fn deref(&self) -> &CurrentOwnership {
        &self.facts
    }
}
impl std::ops::DerefMut for FlowState {
    fn deref_mut(&mut self) -> &mut CurrentOwnership {
        &mut self.facts
    }
}
impl FlowState {
    pub fn new(path: PathState) -> Self {
        Self {
            facts: CurrentOwnership {
                constants: Default::default(),
                path,
                bindings: Default::default(),
                selections: Default::default(),
                projections: Default::default(),
                captured_regions: Default::default(),
                inputs: Default::default(),
                booleans: Default::default(),
                boolean_snapshots: Default::default(),
                constant_fields: Default::default(),
                open_captures: Default::default(),
            },
            effects: Default::default(),
            evidence: Default::default(),
        }
    }
    pub fn checkpoint(&self) -> OwnershipCheckpoint {
        OwnershipCheckpoint {
            facts: self.facts.clone(),
            effects: self.effects.clone(),
        }
    }
    pub(super) fn call_requirements(&self) -> Option<std::sync::Arc<EffectTrace>> {
        match self.evidence.trace.steps.last() {
            Some(TraceStep::Call { body, .. }) => Some(body.clone()),
            _ => None,
        }
    }
    pub(super) fn record_trace(&mut self, step: TraceStep) {
        self.trace_metadata(&step);
        self.evidence.trace.steps.push(step);
    }
    pub(super) fn record_trace_shared(&mut self, step: &TraceStep, prefix: ProofLog<TraceStep>) {
        self.trace_metadata(step);
        self.evidence.trace.steps = prefix;
    }
    fn trace_metadata(&mut self, step: &TraceStep) {
        match step {
            TraceStep::Instruction(i) => {
                if let FlowInstruction::OpenCapture { source, .. } = &i.instruction {
                    self.open_captures.insert(i.node, source.clone());
                }
            }
            TraceStep::Call { node, .. } => {
                self.open_captures.remove(node);
            }
            _ => {}
        }
    }

    fn prune_bindings(&mut self) {
        self.facts
            .bindings
            .retain(|_, label| self.facts.path.lookup(*label).is_some());
    }
}

impl CurrentOwnership {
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowStep {
    pub resources: StepResources,
    pub block: BlockId,
    /// Exact successor taken by a CFG edge, after its constraints and unwind.
    /// Instruction/exit rows and contract-only replay have no successor.
    pub successor: Option<BlockId>,
    pub operation: Option<ProofOperation>,
    /// Exact selected callee requirement/construction witness at this boundary.
    /// Kept separately from current facts and never a cumulative caller trace.
    pub call_requirements: Option<std::sync::Arc<EffectTrace>>,
    pub actions: Vec<(NodeId, Action)>,
    pub instruction: Option<usize>,
    pub context: Option<BodyKey>,
    /// Saved lexical invocation path, outermost first; no reanalysis is needed
    /// to distinguish repeated helper uses at different call sites.
    pub calls: Vec<NodeId>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowExit {
    pub evidence: EffectWitness,
    pub block: BlockId,
    pub state: OwnershipCheckpoint,
    pub value: Option<SlotId>,
}
/// A checked requirement path; no cumulative action history or mutable state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectPrefix {
    pub effects: AccessEffects,
    pub trace: EffectTrace,
}
impl FlowState {
    pub(super) fn prefix(&self) -> EffectPrefix {
        EffectPrefix {
            effects: self.effects.clone(),
            trace: self.evidence.trace.clone(),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SuspensionProof {
    pub node: NodeId,
    pub state: OwnershipCheckpoint,
    pub destruction: Vec<(OwnershipCheckpoint, Vec<Action>)>,
}
/// An incoming state discharged by an already visited alpha-equivalent state.
/// Kept for storage proofs: fresh allocation origins are not convergence facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowConvergence {
    pub block: BlockId,
    pub instruction: usize,
    pub point: StoragePointId,
    /// Address correspondence established by the successful canonical equality.
    pub aliases: Vec<(AddressId, AddressId)>,
}
/// CFG-indexed lifetime and execution evidence, independent of effect paths.
/// Static row indices remain stable for memory and backend witnesses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LifetimeEvidence {
    pub convergences: Vec<FlowConvergence>,
    pub steps: Vec<FlowStep>,
    pub suspensions: Vec<SuspensionProof>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FlowResult {
    pub(super) stream: super::proof_stream::ProofStream,
    pub storage: StorageEvidence,
    pub entry: EntryResources,
    pub metadata: BTreeMap<(BlockId, Option<usize>), Vec<MetadataResource>>,
    pub callbacks: BTreeMap<(BlockId, Option<usize>), CallbackPlan>,
    pub cancellation_callbacks: BTreeMap<NodeId, CallbackPlan>,
    pub lifetimes: LifetimeEvidence,
    pub prefixes: Vec<EffectPrefix>,
    pub exits: Vec<FlowExit>,
    pub visited_states: usize,
}
impl std::ops::Deref for FlowResult {
    type Target = LifetimeEvidence;
    fn deref(&self) -> &LifetimeEvidence {
        &self.lifetimes
    }
}
impl std::ops::DerefMut for FlowResult {
    fn deref_mut(&mut self) -> &mut LifetimeEvidence {
        &mut self.lifetimes
    }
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
    pub(super) stream: super::proof_stream::ProofStream,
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
            stream: Default::default(),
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
            Ok(result) => {
                self.engine.ids.commit(checkpoint);
                Ok(result)
            }
            Err(error) => {
                self.engine.ids.rollback(checkpoint);
                self.cleanup_observations.truncate(observed);
                Err(error)
            }
        }
    }

    fn run_inner(&mut self, graph: &FlowGraph, seed: FlowState) -> Result<FlowResult, FlowError> {
        let entry = EntryResources::resolve(&seed);
        if self.stream.0.borrow().entry.is_none() {
            self.stream.0.borrow_mut().entry = Some(entry.clone());
        }
        let mut pending = std::collections::VecDeque::from([(graph.entry, 0, seed)]);
        let mut seen: std::collections::HashMap<(BlockId, usize, String), Vec<AddressId>> =
            std::collections::HashMap::new();
        let mut result = FlowResult {
            stream: self.stream.clone(),
            entry,
            ..FlowResult::default()
        };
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
                    stored_sequence_lengths(&state.facts.path, self.engine.ids, self.engine.types)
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
                super::canonical::describe_current(&state.facts, &state.effects, self.engine.ids)
                    .map_err(|e| fail(None, e))?;
            let key = (id, index, description.key);
            if let Some(previous) = seen.get(&key) {
                result.convergences.push(FlowConvergence {
                    block: id,
                    instruction: index,
                    point: self.stream.0.borrow_mut().observe(
                        &state.facts,
                        self.engine.ids,
                        self.engine.types,
                    ),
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
            let input_operation = block.instructions.get(index).map(|located| {
                if matches!(located.instruction, FlowInstruction::Invoke { .. }) {
                    ProofOperation::Call {
                        node: located.node,
                        instruction: located.instruction.clone(),
                    }
                } else {
                    ProofOperation::Instruction(located.clone())
                }
            });
            let prepared = super::resources::PreparedStep::new(
                &state.facts,
                input_operation.as_ref(),
                self.engine.ids,
                self.engine.types,
                &self.stream,
            );
            if let Some(located) = block.instructions.get(index) {
                if let FlowInstruction::Invoke {
                    callee,
                    arguments,
                    descriptor,
                    output,
                    cleanup,
                } = &located.instruction
                {
                    result.prefixes.push(state.prefix());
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
                            self.publish_cleanup(&mut result);
                            result.steps.push(
                                FlowStep {
                                    resources: StepResources::default(),
                                    successor: None,
                                    block: id,
                                    operation: next
                                        .evidence
                                        .trace
                                        .steps
                                        .last()
                                        .map(ProofOperation::from),
                                    call_requirements: next.call_requirements(),
                                    actions: actions
                                        .into_iter()
                                        .map(|a| (located.node, a))
                                        .collect(),
                                    instruction: Some(index),
                                    context: None,
                                    calls: vec![],
                                }
                                .complete_resources(
                                    &prepared,
                                    &next.facts,
                                    self.engine.ids,
                                    self.engine.types,
                                    &self.stream,
                                    self.effects,
                                ),
                            );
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
                    let mut prefix = state.prefix();
                    prefix
                        .trace
                        .steps
                        .push(TraceStep::Instruction(located.clone()));
                    result.prefixes.push(prefix);
                    let outcomes = self
                        .explore(&state, |runner, state| {
                            let actions = runner.execute(state, &located.instruction)?;
                            state.record_trace(TraceStep::Instruction(located.clone()));
                            Ok(actions)
                        })
                        .map_err(|e| fail(Some(located.node), e))?;
                    for (mut state, actions) in outcomes {
                        self.record_effects(&mut state, &actions);
                        self.publish_cleanup(&mut result);
                        result.steps.push(
                            FlowStep {
                                resources: StepResources::default(),
                                successor: None,
                                block: id,
                                operation: state
                                    .evidence
                                    .trace
                                    .steps
                                    .last()
                                    .map(ProofOperation::from),
                                call_requirements: state.call_requirements(),
                                actions: actions.into_iter().map(|a| (located.node, a)).collect(),
                                instruction: Some(index),
                                context: None,
                                calls: vec![],
                            }
                            .complete_resources(
                                &prepared,
                                &state.facts,
                                self.engine.ids,
                                self.engine.types,
                                &self.stream,
                                self.effects,
                            ),
                        );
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
                    let mut prefix = state.prefix();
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
                            state.record_trace(TraceStep::Exit {
                                unwind: *unwind,
                                value: *value,
                            });
                            Ok(actions)
                        })
                        .map_err(|e| fail(None, e))?;
                    for (mut state, actions) in outcomes {
                        self.record_effects(&mut state, &actions);
                        self.publish_cleanup(&mut result);
                        result.steps.push(
                            FlowStep {
                                resources: StepResources::default(),
                                successor: None,
                                block: id,
                                operation: state
                                    .evidence
                                    .trace
                                    .steps
                                    .last()
                                    .map(ProofOperation::from),
                                call_requirements: state.call_requirements(),
                                actions: actions.into_iter().map(|a| (NodeId::new(0), a)).collect(),
                                instruction: None,
                                context: None,
                                calls: vec![],
                            }
                            .complete_resources(
                                &prepared,
                                &state.facts,
                                self.engine.ids,
                                self.engine.types,
                                &self.stream,
                                self.effects,
                            ),
                        );
                        result.exits.push(FlowExit {
                            block: id,
                            state: state.checkpoint(),
                            evidence: state.evidence,
                            value: *value,
                        });
                    }
                    continue;
                }
                Terminator::Halt => {
                    result.prefixes.push(state.prefix());
                    self.publish_cleanup(&mut result);
                    result.steps.push(
                        FlowStep {
                            resources: StepResources::default(),
                            successor: None,
                            block: id,
                            operation: state.evidence.trace.steps.last().map(ProofOperation::from),
                            call_requirements: state.call_requirements(),
                            actions: vec![],
                            instruction: None,
                            context: None,
                            calls: vec![],
                        }
                        .complete_resources(
                            &prepared,
                            &state.facts,
                            self.engine.ids,
                            self.engine.types,
                            &self.stream,
                            self.effects,
                        ),
                    );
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
                        .resolve(&next.facts.path, &source, false)
                        .map_err(|e| fail(None, e))?;
                    let mut allowed = self.engine.variant_tags(tree).map_err(|e| fail(None, e))?;
                    allowed.retain(|tag| (*tag == *alternative) == *included);
                    match self.engine.apply(
                        &mut next.facts.path,
                        &Operation::RestrictAlternatives {
                            source: source.clone(),
                            allowed,
                        },
                    ) {
                        Err(ValidationError::ImpossibleAlternative) => continue,
                        Err(error) => return Err(fail(None, error)),
                        Ok(transition) => actions.extend(transition.actions),
                    }
                    next.record_trace(TraceStep::Instruction(LocatedInstruction {
                        node: NodeId::new(0),
                        instruction: FlowInstruction::RestrictAlternatives {
                            source: place,
                            allowed: self
                                .engine
                                .variant_tags(
                                    self.engine
                                        .resolve(&next.facts.path, &source, false)
                                        .map_err(|e| fail(None, e))?
                                        .1,
                                )
                                .map_err(|e| fail(None, e))?,
                        },
                    }));
                }
                if let Some(Constraint::Boolean(source, value)) = constraint {
                    let instruction = FlowInstruction::RestrictBoolean { source, value };
                    match self.execute(&mut next, &instruction) {
                        Err(ValidationError::ImpossibleAlternative) => continue,
                        Err(error) => return Err(fail(None, error)),
                        Ok(extra) => actions.extend(extra),
                    }
                    next.record_trace(TraceStep::Instruction(LocatedInstruction {
                        node: NodeId::new(0),
                        instruction,
                    }));
                }
                let initial_actions = actions;
                let outcomes = self
                    .explore(&next, |runner, next| {
                        let mut actions = initial_actions.clone();
                        for _ in 0..edge.unwind {
                            actions.extend(runner.leave_scope(next, edge.carry)?);
                        }
                        if edge.unwind > 0 {
                            next.record_trace(TraceStep::Unwind {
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
                    self.publish_cleanup(&mut result);
                    result.steps.push(
                        FlowStep {
                            resources: StepResources::default(),
                            successor: Some(edge.target),
                            block: id,
                            operation: next.evidence.trace.steps.last().map(ProofOperation::from),
                            call_requirements: next.call_requirements(),
                            actions: actions.into_iter().map(|a| (NodeId::new(0), a)).collect(),
                            instruction: None,
                            context: None,
                            calls: vec![],
                        }
                        .complete_resources(
                            &prepared,
                            &next.facts,
                            self.engine.ids,
                            self.engine.types,
                            &self.stream,
                            self.effects,
                        ),
                    );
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
        if state.facts.bindings.contains_key(&slot) || state.facts.constants.contains_key(&slot) {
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
                state.facts.constants.remove(&place.slot);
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
                    let (_, t) = self.engine.resolve(&state.facts.path, &r, false)?;
                    state.facts.booleans.get(&t.address()).copied()
                }
                Operand::Constant(_) => None,
            },
            _ => None,
        };
        let result = self.apply_primitive(state, &operation)?;
        if let (Some(fact), Some(position)) = (fact, &result.value) {
            state.facts.booleans.insert(position.address, fact);
        }
        state.facts.bindings.insert(slot, destination);
        Ok(result.actions)
    }

    /// Scalar value facts follow storage effects, including possibly overlapping
    /// sequence views. Reuse saved region coordinates; unrelated facts survive.
    fn invalidate_projected_facts(
        &self,
        state: &mut FlowState,
        position: &OwnershipPosition,
    ) -> Result<(), ValidationError> {
        let mut parent = position.clone();
        let Some(component) = parent.path.pop() else {
            return Ok(());
        };
        let Some(tree) = state.facts.path.position(&parent) else {
            return Ok(());
        };
        if !matches!(
            self.engine.types.get(self.engine.type_of(tree)?),
            Some(crate::types::Type::Sequence(_))
        ) {
            return Ok(());
        }
        let addresses: Vec<_> = tree
            .children()
            .iter()
            .filter(|(candidate, _)| {
                **candidate == component
                    || self
                        .engine
                        .check_region_pair(tree, component, **candidate)
                        .is_err()
            })
            .flat_map(|(_, node)| node.nodes().map(|n| n.address()))
            .collect();
        let current = state
            .facts
            .path
            .position(position)
            .map(OwnershipTree::address);
        for address in addresses {
            if Some(address) == current {
                continue;
            }
            state.facts.booleans.remove(&address);
            state.facts.boolean_snapshots.forget(address);
        }
        Ok(())
    }

    fn apply_primitive(
        &mut self,
        state: &mut FlowState,
        operation: &Operation,
    ) -> Result<Transition, ValidationError> {
        let transition = self.engine.apply(&mut state.facts.path, operation)?;
        record_boolean_effects(state, &transition.actions, self.engine.types);
        Ok(transition)
    }

    pub(super) fn execute(
        &mut self,
        state: &mut FlowState,
        instruction: &FlowInstruction,
    ) -> Result<Vec<Action>, ValidationError> {
        let operation = match instruction {
            FlowInstruction::Limit(_)
            | FlowInstruction::BindAddress { .. }
            | FlowInstruction::ValueOf { .. } => {
                return Err(ValidationError::ImplementationGap(
                    "scoped bindings require evolving states".into(),
                ));
            }
            FlowInstruction::SequenceQuery {
                source,
                output,
                origin,
                shape,
                ..
            } => {
                let region = state.region(source)?;
                let mut actions = self
                    .apply_primitive(
                        state,
                        &Operation::Access {
                            source: region,
                            write: false,
                        },
                    )?
                    .actions;
                let label = self.engine.ids.fresh_label(*origin);
                actions.extend(
                    self.apply_primitive(
                        state,
                        &Operation::Create {
                            destination: label,
                            shape: shape.clone(),
                        },
                    )?
                    .actions,
                );
                state.facts.bindings.insert(*output, label);
                return Ok(actions);
            }
            FlowInstruction::FinishProjection(source) => {
                if !state.facts.bindings.contains_key(&source.slot) {
                    return Ok(vec![]);
                }
                let region = state.region(source)?;
                let position = state
                    .path
                    .lookup(region.label)
                    .and_then(|v| v.owners)
                    .and_then(|v| v.stack.active())
                    .filter(|owner| owner.label() == region.label)
                    .map(|owner| {
                        let mut position = owner.position();
                        position.path = region.path;
                        position
                    });
                if let Some(position) = position {
                    self.engine
                        .finish_scalar_projection(&mut state.facts.path, &position)?;
                }
                return Ok(vec![]);
            }
            FlowInstruction::CaptureRegion { source, selection } => {
                let region = state.region(source)?;
                let (position, value) = self.engine.selection_parent(&state.facts.path, &region)?;
                let value = value.address();
                state
                    .captured_regions
                    .insert(*selection, (region, position, value));
                return Ok(vec![]);
            }
            FlowInstruction::SequenceIndex {
                source,
                index,
                known_index,
                selection,
                shape,
            } => {
                let (region, captured, value) = state
                    .facts
                    .captured_regions
                    .remove(selection)
                    .ok_or_else(|| {
                        ValidationError::ImplementationGap(
                            "missing captured indexing receiver".into(),
                        )
                    })?;
                let current = self.engine.selection_parent(&state.facts.path, &region)?;
                if state.region(source)? != region
                    || current.0 != captured
                    || current.1.address() != value
                {
                    return Err(ValidationError::Inactive(region));
                }
                let operand = state.operand(index)?;
                let mut actions = self
                    .apply_primitive(
                        state,
                        &Operation::AccessOperand {
                            source: operand,
                            write: false,
                        },
                    )?
                    .actions;
                let token = self.engine.ids.fresh_selection(*selection);
                let selected = self.apply_primitive(
                    state,
                    &Operation::SelectElement {
                        source: region,
                        index: *known_index,
                        selection: token,
                        shape: shape.clone(),
                    },
                )?;
                state.facts.projections.insert(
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
                    .apply_primitive(
                        state,
                        &Operation::AccessOperand {
                            source: operand,
                            write: false,
                        },
                    )?
                    .actions;
                if !matches!(
                    self.engine.types.get(shape.ty),
                    Some(crate::types::Type::Address(_))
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
                        self.apply_primitive(
                            state,
                            &Operation::AccessOperand {
                                source: operand,
                                write: false,
                            },
                        )?
                        .actions,
                    );
                }
                state.facts.booleans.clear();
                state.facts.boolean_snapshots.clear();
                for (parameter, address) in state.facts.inputs.iter().enumerate() {
                    if state
                        .path
                        .stack(*address)
                        .and_then(|v| v.stack.active())
                        .is_some_and(|o| !o.tree().is_read())
                    {
                        state.effects.writes.insert(InputRegion {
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
                                let actual = self.engine.type_of(
                                    self.engine.resolve(&state.facts.path, &source, false)?.1,
                                )?;
                                if actual != expected {
                                    return Err(ValidationError::TypeMismatch { expected, actual });
                                }
                                actions.extend(
                                    self.apply_primitive(
                                        state,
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
                if state.facts.bindings.contains_key(slot) {
                    return Err(super::lowering::gap("reservation slot is already bound"));
                }
                let destination = self.engine.ids.fresh_label(*origin);
                let result = self.apply_primitive(
                    state,
                    &Operation::Reserve {
                        destination,
                        shape: shape.clone(),
                    },
                )?;
                state.facts.bindings.insert(*slot, destination);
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
                            .apply_primitive(
                                state,
                                &Operation::Materialize {
                                    source: c,
                                    destination: temporary,
                                    shape: ValueShape::leaf(c.ty),
                                },
                            )?
                            .actions;
                        let assigned = self.apply_primitive(
                            state,
                            &Operation::Assign {
                                target,
                                source: Region::whole(temporary),
                                effect: *effect,
                            },
                        )?;
                        if let Some(position) = &assigned.value {
                            self.invalidate_projected_facts(state, position)?;
                        }
                        if let Some(tree) = assigned
                            .value
                            .as_ref()
                            .and_then(|p| state.facts.path.position(p))
                        {
                            // Constant evaluation has supplied no content fact;
                            // replacing a known boolean must forget its old value.
                            state.facts.booleans.remove(&tree.address());
                        }
                        actions.extend(assigned.actions);
                        actions.extend(
                            self.apply_primitive(
                                state,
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
                    .resolve(&state.facts.path, &source, false)
                    .ok()
                    .and_then(|(_, t)| state.facts.booleans.get(&t.address()).copied());
                let result = self.apply_primitive(
                    state,
                    &Operation::Assign {
                        target,
                        source,
                        effect: *effect,
                    },
                )?;
                if let Some(position) = &result.value {
                    self.invalidate_projected_facts(state, position)?;
                }
                if *effect == AssignmentEffect::Definitive {
                    if let Some(tree) = result
                        .value
                        .as_ref()
                        .and_then(|p| state.facts.path.position(p))
                    {
                        if let Some(fact) = fact {
                            state.facts.booleans.insert(tree.address(), fact);
                        } else {
                            state.facts.booleans.remove(&tree.address());
                        }
                    }
                }
                return Ok(result.actions);
            }
            FlowInstruction::Unpack { source, components } => {
                let mut destinations = BTreeMap::new();
                let mut bindings = vec![];
                for &(component, slot, origin) in components {
                    if state.facts.bindings.contains_key(&slot) {
                        return Err(super::lowering::gap("unpack destination is live"));
                    }
                    let label = self.engine.ids.fresh_label(origin);
                    destinations.insert(component, label);
                    bindings.push((slot, label));
                }
                let source = state.region(source)?;
                let result = self.apply_primitive(
                    state,
                    &Operation::Unpack {
                        source,
                        destinations,
                    },
                )?;
                state.facts.bindings.extend(bindings);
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
                    .apply_primitive(state, &Operation::Finalize { source: region })?
                    .actions;
                state.facts.bindings.remove(slot);
                actions.extend(self.bind(state, *slot, *origin, value)?);
                if activation != state.facts.path.current_activation() {
                    let source = state.region(&Place::whole(*slot))?;
                    actions.extend(
                        self.apply_primitive(state, &Operation::Relocate { source, activation })?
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
                let (_, t) = self.engine.resolve(&state.facts.path, &target, false)?;
                let address = t.address();
                let (_, t) = self.engine.resolve(&state.facts.path, &source, false)?;
                let fact = state.facts.booleans.get(&t.address()).copied();
                let result = self.apply_primitive(state, &Operation::Write { target, source })?;
                if let Some(position) = &result.value {
                    self.invalidate_projected_facts(state, position)?;
                }
                if let Some(fact) = fact {
                    state.facts.booleans.insert(address, fact);
                } else {
                    state.facts.booleans.remove(&address);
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
            FlowInstruction::RestrictBoolean { source, value } => {
                if let Operand::Owned(region) = state.operand(source)? {
                    let (_, tree) = self.engine.resolve(&state.facts.path, &region, false)?;
                    let address = tree.address();
                    let allowed = if *value { 2 } else { 1 };
                    if !state.facts.boolean_snapshots.assume(
                        &mut state.facts.booleans,
                        address,
                        allowed,
                    ) {
                        return Err(ValidationError::ImpossibleAlternative);
                    }
                }
                return Ok(vec![]);
            }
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
                    .finish_positions(&mut state.facts.path, &ending, &survivors)?
                    .actions;
                for slot in slots {
                    state.facts.bindings.remove(slot);
                    state.facts.constants.remove(slot);
                }
                actions.extend(
                    self.apply_primitive(state, &Operation::PruneSelections)?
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
                if state.facts.constants.remove(&source.slot).is_some() {
                    return Ok(vec![]);
                }
                let region = state.region(source)?;
                let actions = self
                    .apply_primitive(state, &Operation::Finalize { source: region })?
                    .actions;
                state.facts.bindings.remove(&source.slot);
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
                    .apply_primitive(
                        state,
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
                    self.apply_primitive(
                        state,
                        &Operation::SelectInterval {
                            source: source.clone(),
                            interval: *interval,
                            selection,
                        },
                    )?
                } else {
                    self.apply_primitive(
                        state,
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
                    .address(state.facts.path.position(position).unwrap().address())
                    .unwrap()
                    .ty
                    != *ty
                {
                    return Err(ValidationError::InvalidType(*ty));
                }
                let label = self.engine.ids.fresh_label(*origin);
                let acquired = self.apply_primitive(
                    state,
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
                state.facts.bindings.insert(*output, label);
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
                let result = self.apply_primitive(
                    state,
                    &Operation::Select {
                        source,
                        selection: token,
                        shape: shape.clone(),
                    },
                )?;
                state.facts.selections.insert(*selection, token);
                return Ok(result.actions);
            }
            FlowInstruction::EnterScope(scope) => Operation::EnterScope(*scope),
            FlowInstruction::LeaveScope { carry } => return self.leave_scope(state, *carry),
        };
        Ok(self.apply_primitive(state, &operation)?.actions)
    }

    pub(super) fn leave_scope(
        &mut self,
        state: &mut FlowState,
        carry: Option<SlotId>,
    ) -> Result<Vec<Action>, ValidationError> {
        let mut survivors = vec![];
        let mut carried = None;
        let constant =
            carry.and_then(|slot| state.facts.constants.get(&slot).map(|(c, _)| (slot, *c)));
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
        let effect = self.engine.exit_scope(&mut state.facts.path, &survivors)?;
        if let Some((slot, label)) = carried {
            state.facts.bindings.insert(slot, label);
        }
        state.prune_bindings();
        let depth = state.facts.path.scopes().len();
        state
            .facts
            .constants
            .retain(|_, (_, level)| *level <= depth);
        if let Some((slot, value)) = constant {
            state.bind_constant(slot, value);
        }
        Ok(effect.actions)
    }

    pub(super) fn ending_owners(state: &FlowState, slots: &[SlotId]) -> Vec<OwnerId> {
        slots
            .iter()
            .filter_map(|slot| {
                let label = state.facts.bindings.get(slot)?;
                let view = state.facts.path.lookup(*label)?.owners?;
                view.stack
                    .entries()
                    .iter()
                    .find(|owner| owner.label() == *label)
                    .map(Owner::id)
            })
            .collect()
    }

    pub(super) fn publish_cleanup(&mut self, proof: &mut FlowResult) {
        proof.steps.append(&mut self.cleanup_observations);
    }
    pub(super) fn record_effects(&self, state: &mut FlowState, actions: &[Action]) {
        record_action_effects(
            state,
            actions,
            self.engine.ids,
            self.engine.types,
            self.effects,
        );
    }
}

pub(super) fn record_action_effects(
    state: &mut FlowState,
    actions: &[Action],
    ids: &OwnershipIdentities,
    types: &crate::types::TypeTable,
    effects: Option<&EffectTable>,
) {
    state.evidence.actions.extend_from_slice(actions);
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
        if let Some(tree) = state.facts.path.position(&root) {
            let end = action
                .position
                .path
                .len()
                .saturating_sub(usize::from(action.kind == ActionKind::Rebind));
            for depth in (0..=end).rev() {
                if let Some(node) = tree.at(&action.position.path[..depth]) {
                    if let Some(parameter) =
                        state.facts.inputs.iter().position(|a| *a == node.address())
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
                if let Some(parameter) = state.facts.inputs.iter().position(|a| *a == address) {
                    path.reverse();
                    input = Some(InputRegion { parameter, path });
                    break;
                }
                let Some((parent, component)) = ids.address(address).and_then(|a| a.parent) else {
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
            state.effects.reads.insert(region.clone());
            let element_mutation = action.kind == ActionKind::FinalizeElements
                && matches!(types.get(action.ty),Some(crate::types::Type::Sequence(element)) if effects.and_then(|effects|effects.finalizer(*element)).is_some_and(|f|f.mutates));
            if matches!(action.kind, ActionKind::Mutate | ActionKind::Rebind) || element_mutation {
                state.effects.writes.insert(region);
            }
        }
    }
}

/// Current value facts are updated once at the primitive boundary. Applying an
/// already completed call's action summary must not replay old value writes.
pub(super) fn record_boolean_effects(
    state: &mut FlowState,
    actions: &[Action],
    types: &crate::types::TypeTable,
) {
    for action in actions {
        if !matches!(
            types.get(action.ty),
            Some(crate::types::Type::Builtin(
                crate::ast::BuiltinTypeKind::Bool
            ))
        ) {
            continue;
        }
        if let Some(source) = action.copied_from {
            let value = state.facts.booleans.get(&source).copied();
            state.facts.boolean_snapshots.copied(source, action.region);
            if let Some(value) = value {
                state.facts.booleans.insert(action.region, value);
            } else {
                state.facts.booleans.remove(&action.region);
            }
        } else if matches!(
            action.kind,
            ActionKind::Mutate | ActionKind::Destroy | ActionKind::Release
        ) {
            state.facts.boolean_snapshots.forget(action.region);
            state.facts.booleans.remove(&action.region);
        }
    }
}
