//! Ordered operation witnesses plus independently versioned resources. Recording
//! never stores current scopes, slots, owner stacks or ownership environments.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedOwnershipAction {
    pub when: GuardId,
    pub kind: ActionKind,
    pub ty: crate::types::TypeId,
    pub position: Vec<(GuardId, OwnershipPosition)>,
    pub related: Vec<(GuardId, OwnershipPosition)>,
    pub external: Vec<(GuardId, InputRegion)>,
    pub region: Vec<(GuardId, AddressId)>,
    pub guards: Vec<(GuardId, Vec<(OwnershipPosition, crate::symbol::SymbolId)>)>,
    pub constant: Option<ConstantValue>,
    pub copied_from: Vec<(GuardId, AddressId)>,
}
impl EvolvingAction {
    pub fn save(&self, arena: &mut GuardArena) -> Result<SavedOwnershipAction, GuardError> {
        fn values<T: Clone + Eq>(
            fact: &ConditionalFact<Option<T>>,
            arena: &mut GuardArena,
            when: GuardId,
        ) -> Result<Vec<(GuardId, T)>, GuardError> {
            Ok(fact
                .guarded_values(arena, when)?
                .into_iter()
                .filter_map(|(under, value)| value.clone().map(|value| (under, value)))
                .collect())
        }
        Ok(SavedOwnershipAction {
            when: self.when,
            kind: self.kind,
            ty: self.ty,
            position: values(&self.position, arena, self.when)?,
            related: values(&self.related, arena, self.when)?,
            external: values(&self.external, arena, self.when)?,
            region: values(&self.region, arena, self.when)?,
            guards: self
                .guards
                .guarded_values(arena, self.when)?
                .into_iter()
                .map(|(under, value)| (under, value.clone()))
                .collect(),
            constant: self.constant,
            copied_from: values(&self.copied_from, arena, self.when)?,
        })
    }
}
#[derive(Clone, Debug)]
pub enum GuardedWitness {
    Flow(EvolvingFlowEvent),
    Action(SavedOwnershipAction),
    Return {
        when: GuardId,
        output: Vec<(GuardId, Operand)>,
        positions: Vec<(GuardId, OwnershipPosition)>,
    },
    CallEnter {
        key: crate::body_typer::BodyKey,
        activation: ActivationId,
        inputs: Vec<Vec<(GuardId, OwnershipPosition)>>,
    },
}
#[derive(Clone, Debug)]
pub struct GuardedProofEvent {
    pub point: StoragePointId,
    pub witness: GuardedWitness,
}
/// Instruction/boundary coordinates and references into the ordered witness
/// stream. Conditional endings are resource points, never current environments.
#[derive(Clone, Debug)]
pub struct GuardedProofStep {
    pub source: EvolvingFlowPoint,
    pub before: StoragePointId,
    pub endings: Vec<(GuardId, StoragePointId)>,
    pub actions: Vec<usize>,
    pub operation: Option<ProofOperation>,
    /// Original relative component paths of births within this construction.
    pub created_paths: Result<std::collections::BTreeMap<AddressId, Vec<Component>>, String>,
    pub edges: Vec<(GuardId, BlockId, StoragePointId)>,
    pub native_access: Vec<(Place, Result<bool, String>)>,
    pub assignment: Option<GuardedAssignmentResource>,
    pub invocation: Option<Result<GuardedInvocationResource, String>>,
    pub view: Option<GuardedViewResource>,
    pub insertions:
        Option<Result<Vec<SavedResourceValue<super::resources::InsertionResource>>, String>>,
}
impl std::ops::Deref for GuardedProofStep {
    type Target = EvolvingFlowPoint;
    fn deref(&self) -> &Self::Target {
        &self.source
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct StepKey {
    body: crate::body_typer::BodyKey,
    block: BlockId,
    instruction: Option<usize>,
    calls: Vec<crate::ast::NodeId>,
    mode: EvolvingFlowMode,
}
impl From<&EvolvingFlowPoint> for StepKey {
    fn from(point: &EvolvingFlowPoint) -> Self {
        Self {
            body: point.body.clone(),
            block: point.block,
            instruction: point.instruction,
            calls: point.calls.clone(),
            mode: point.mode.clone(),
        }
    }
}
#[derive(Clone, Debug)]
pub struct GuardedAssignmentResource {
    pub receipt: Place,
    pub predecessors: Result<Vec<SavedResourceValue<(ActivationId, Place)>>, String>,
}
/// Cleanup keeps its original operand boundary even after that slot is ended
/// or rebound. Missing executable sources remain an explicit backend boundary.
#[derive(Clone, Debug)]
pub struct GuardedCleanupResource {
    pub key: crate::body_typer::BodyKey,
    pub source: OwnershipPosition,
    pub entered: StoragePointId,
    pub when: GuardId,
    pub completed: Option<(GuardId, StoragePointId)>,
    pub operands: Result<Vec<SavedResourceValue<(ActivationId, Place)>>, String>,
}
/// Invocation links to the original callee and its exact entry/return events.
/// Universal callee construction witnesses remain in that callee's body proof;
/// caller value narrowing never replaces them with a representative result.
#[derive(Clone, Debug)]
pub struct GuardedCallResource {
    pub source: EvolvingFlowPoint,
    pub key: crate::body_typer::BodyKey,
    pub activation: ActivationId,
    pub entry: usize,
    pub returns: Vec<usize>,
    /// Exact saved selection witnesses in this invocation, excluding nested calls.
    pub selections: Vec<usize>,
    pub end: Option<(GuardId, StoragePointId)>,
    /// Shared local conformance proof plus this call's entry/return bindings.
    pub state_function: Option<std::sync::Arc<ValidatedStateFunction>>,
    pub state_function_assumption: Option<std::sync::Arc<SimpleStateFunction>>,
    /// The caller used only the declaration, not a body-derived finite recipe.
    /// This receipt is discharged by the independently checked local body.
    pub declared_signature: bool,
    pub result_requires_position: bool,
}
/// The executable code descriptor must outlive opening its stored captures,
/// even if ordinary unpack/finalization has already ended its ownership slot.
#[derive(Clone, Debug)]
pub struct DescriptorLifetime {
    pub source: EvolvingFlowPoint,
    pub namespace: ActivationId,
    pub creator: ActivationId,
    pub opened: StoragePointId,
    pub storage: Vec<(GuardId, AddressId)>,
    pub releases: Vec<(GuardId, StoragePointId)>,
    pub live: Vec<(StoragePointId, GuardId)>,
}
#[derive(Clone, Debug)]
pub struct GuardedSuspension {
    pub source: EvolvingFlowPoint,
    pub point: StoragePointId,
    pub destruction: Vec<usize>,
    pub endings: Vec<StoragePointId>,
}
#[derive(Clone, Debug)]
pub struct GuardedBodyProof {
    /// Arena of this checking body's logical identities. Calls have separate
    /// invocation bindings; a local index alone is never a cross-body identity.
    pub identity_namespace: IdentityNamespace,
    pub models: Vec<std::sync::Arc<GuardedContractModel>>,
    pub loop_closures: Vec<GuardedLoopClosure>,
    pub suspensions: Vec<GuardedSuspension>,
    /// Consumer-derived fields below are empty in semantic ownership output.
    /// Memory-owned views prepare executable recipes from the saved evolution.
    pub metadata: std::collections::BTreeMap<(BlockId, Option<usize>), Vec<MetadataResource>>,
    pub callbacks: std::collections::BTreeMap<(BlockId, Option<usize>), CallbackPlan>,
    pub cancellation_callbacks: std::collections::BTreeMap<crate::ast::NodeId, CallbackPlan>,
    pub storage: GuardedStorage,
    pub key: crate::body_typer::BodyKey,
    pub root_returns: Vec<usize>,
    pub entry: EntryResources,
    pub predicates: Vec<ValuePredicateOrigin>,
    pub continuing: GuardId,
    pub visited: usize,
    pub resources: std::sync::Arc<EvolvingResourceProof>,
    pub events: std::sync::Arc<Vec<GuardedProofEvent>>,
    pub steps: Vec<GuardedProofStep>,
    pub descriptors: std::sync::Arc<Vec<DescriptorLifetime>>,
    pub calls: Vec<GuardedCallResource>,
    pub cleanups: Vec<GuardedCleanupResource>,
    pub collected: Vec<CallableDependency>,
    pub contract_frontier: bool,
    /// Origin of each actual constant materialization. Indexed at the primitive
    /// event, so call binding does not recover this fact by rescanning history.
    pub materialized_constants: std::collections::BTreeMap<AddressId, ConstantValue>,
}
#[derive(Default)]
pub struct GuardedProofRecorder {
    events: Vec<GuardedProofEvent>,
    steps: Vec<GuardedProofStep>,
    current: std::collections::HashMap<StepKey, usize>,
    calls: Vec<GuardedCallResource>,
    pending_calls: Vec<usize>,
    root_returns: Vec<usize>,
    cleanups: Vec<GuardedCleanupResource>,
    pending_cleanups: Vec<usize>,
    suspensions: Vec<GuardedSuspension>,
    pending_suspensions: Vec<usize>,
    materialized_constants: std::collections::BTreeMap<AddressId, ConstantValue>,
}
fn proof_guard_error(error: GuardError) -> ValidationError {
    ValidationError::ImplementationGap(format!("invalid descriptor lifetime guard: {error:?}"))
}
impl GuardedProofRecorder {
    pub fn observe(
        &mut self,
        _engine: &Engine<'_>,
        state: &mut EvolvingScopeState,
        source: &EvolvingFlowPoint,
        point: StoragePointId,
        event: EvolvingFlowEvent,
        instruction: Option<&FlowInstruction>,
    ) -> Result<(), ValidationError> {
        // Resolve only the operands of this effect while the responsible stage
        // owns the mutable guard arena. Later consumers use immutable fields.
        fn values<T: Clone + Eq>(
            state: &mut EvolvingScopeState,
            fact: &ConditionalFact<Option<T>>,
            when: GuardId,
        ) -> Result<Vec<(GuardId, T)>, ValidationError> {
            fact.guarded_values(&mut state.guards, when)
                .map(|values| {
                    values
                        .into_iter()
                        .filter_map(|(guard, value)| value.clone().map(|value| (guard, value)))
                        .collect()
                })
                .map_err(|error| {
                    ValidationError::ImplementationGap(format!(
                        "invalid operand witness: {error:?}"
                    ))
                })
        }
        let witness = match event {
            EvolvingFlowEvent::Return(returned) => GuardedWitness::Return {
                when: returned.point.when,
                output: values(state, &returned.output, returned.point.when)?,
                positions: values(state, &returned.positions, returned.point.when)?,
            },
            EvolvingFlowEvent::CallEnter {
                key,
                activation,
                inputs,
            } => GuardedWitness::CallEnter {
                key,
                activation,
                inputs: inputs
                    .iter()
                    .map(|input| values(state, input, source.when))
                    .collect::<Result<_, _>>()?,
            },
            EvolvingFlowEvent::Action(action) => {
                GuardedWitness::Action(action.save(&mut state.guards).map_err(|error| {
                    ValidationError::ImplementationGap(format!("invalid action witness: {error:?}"))
                })?)
            }
            other => GuardedWitness::Flow(other),
        };
        if let GuardedWitness::Action(action) = &witness {
            if action.kind == ActionKind::SaveSelection
                && let Some(&call) = self.pending_calls.last()
            {
                self.calls[call].selections.push(self.events.len());
            }
            if action.kind == ActionKind::Materialize {
                if let Some(constant) = action.constant {
                    for (_, address) in &action.region {
                        if self.materialized_constants.insert(*address, constant).is_some_and(|old| old != constant) {
                            return Err(ValidationError::ImplementationGap("materialized storage changed its constant origin".into()));
                        }
                    }
                }
            }
        }
        if let GuardedWitness::Flow(EvolvingFlowEvent::Cleanup {
            key,
            source: receiver,
            when,
            completed,
        }) = &witness
        {
            if !completed {
                let index = self.cleanups.len();
                self.cleanups.push(GuardedCleanupResource {
                    key: key.clone(),
                    source: receiver.clone(),
                    entered: point,
                    when: *when,
                    completed: None,
                    operands: Err("cleanup sources have not been published".into()),
                });
                self.pending_cleanups.push(index);
            } else {
                let index = self.pending_cleanups.pop().ok_or_else(|| {
                    ValidationError::ImplementationGap("cleanup completion has no start".into())
                })?;
                if self.cleanups[index].key != *key || self.cleanups[index].source != *receiver {
                    return Err(ValidationError::ImplementationGap(
                        "cleanup completion crosses another receiver".into(),
                    ));
                }
                self.cleanups[index].completed = Some((*when, point));
            }
        }
        match &witness {
            GuardedWitness::CallEnter {
                key, activation, ..
            } => {
                let index = self.calls.len();
                self.calls.push(GuardedCallResource {
                    source: source.clone(),
                    key: key.clone(),
                    activation: *activation,
                    entry: self.events.len(),
                    returns: vec![],
                    selections: vec![],
                    end: None,
                    state_function: None,
                    state_function_assumption: None,
                    declared_signature: false,
                    result_requires_position: false,
                });
                self.pending_calls.push(index);
            }
            GuardedWitness::Return { .. } => {
                if let Some(&index) = self.pending_calls.last() {
                    self.calls[index].returns.push(self.events.len());
                } else if let GuardedWitness::Return { when, .. } = &witness {
                    if !state.guards.is_false(*when).map_err(proof_guard_error)? {
                        self.root_returns.push(self.events.len());
                    }
                }
            }
            GuardedWitness::Flow(EvolvingFlowEvent::StateFunctionApplied { contract }) => {
                let index = *self.pending_calls.last().ok_or_else(|| {
                    ValidationError::ImplementationGap(
                        "state-function receipt has no call entry".into(),
                    )
                })?;
                if self.calls[index].key != contract.function().key {
                    return Err(ValidationError::ImplementationGap(
                        "state-function receipt names another callable".into(),
                    ));
                }
                self.calls[index].state_function = Some(contract.clone());
            }
            GuardedWitness::Flow(EvolvingFlowEvent::StateFunctionAssumed { candidate }) => {
                let index = *self.pending_calls.last().ok_or_else(|| {
                    ValidationError::ImplementationGap(
                        "contract assumption has no call entry".into(),
                    )
                })?;
                if self.calls[index].key != candidate.key {
                    return Err(ValidationError::ImplementationGap(
                        "contract assumption names another callable".into(),
                    ));
                }
                self.calls[index].state_function_assumption = Some(candidate.clone());
            }
            GuardedWitness::Flow(EvolvingFlowEvent::SignatureApplied { key, requires_position }) => {
                let index = *self.pending_calls.last().ok_or_else(|| {
                    ValidationError::ImplementationGap("signature receipt has no call entry".into())
                })?;
                if self.calls[index].key != *key {
                    return Err(ValidationError::ImplementationGap("signature receipt names another callable".into()));
                }
                self.calls[index].declared_signature = true;
                self.calls[index].result_requires_position = *requires_position;
            }
            GuardedWitness::Flow(EvolvingFlowEvent::CallEnd { key, continuing }) => {
                let index = self.pending_calls.pop().ok_or_else(|| {
                    ValidationError::ImplementationGap("call-end witness has no invocation".into())
                })?;
                if self.calls[index].key != *key {
                    return Err(ValidationError::ImplementationGap(
                        "call-end witness crosses another invocation".into(),
                    ));
                }
                self.calls[index].end = Some((*continuing, point));
            }
            _ => {}
        }
        match &witness {
            GuardedWitness::Flow(EvolvingFlowEvent::Suspending) => {
                self.pending_suspensions.push(self.suspensions.len());
                self.suspensions.push(GuardedSuspension {
                    source: source.clone(),
                    point,
                    destruction: vec![],
                    endings: vec![],
                });
            }
            GuardedWitness::Flow(EvolvingFlowEvent::Resumed) => {
                self.pending_suspensions.pop().ok_or_else(|| {
                    ValidationError::ImplementationGap("resume lacks suspension witness".into())
                })?;
            }
            _ => {
                if let Some(&index) = self.pending_suspensions.last() {
                    let suspension = &mut self.suspensions[index];
                    if source.mode == EvolvingFlowMode::Cancellation(suspension.source.node)
                        && source.body == suspension.source.body
                        && source.calls == suspension.source.calls
                    {
                        if matches!(witness, GuardedWitness::Action(_)) {
                            suspension.destruction.push(self.events.len());
                        }
                        if matches!(
                            witness,
                            GuardedWitness::Flow(EvolvingFlowEvent::Scope(_))
                                | GuardedWitness::Flow(EvolvingFlowEvent::Terminated { .. })
                        ) {
                            suspension.endings.push(point);
                        }
                    }
                }
            }
        }
        let key = StepKey::from(source);
        let begins = matches!(witness, GuardedWitness::Flow(EvolvingFlowEvent::Before));
        let step = if begins || !self.current.contains_key(&key) {
            let index = self.steps.len();
            self.steps.push(GuardedProofStep {
                source: source.clone(),
                before: point,
                endings: vec![],
                actions: vec![],
                operation: instruction.map(|instruction| match instruction {
                    FlowInstruction::Invoke { .. } => ProofOperation::Call {
                        node: source.node,
                        instruction: instruction.clone(),
                    },
                    _ => ProofOperation::Instruction(LocatedInstruction {
                        node: source.node,
                        instruction: instruction.clone(),
                    }),
                }),
                created_paths: Ok(Default::default()),
                edges: vec![],
                native_access: vec![],
                assignment: None,
                invocation: None,
                view: None,
                insertions: None,
            });
            self.current.insert(key.clone(), index);
            index
        } else {
            self.current[&key]
        };
        let ending = match &witness {
            GuardedWitness::Flow(EvolvingFlowEvent::InstructionEnd { continuing }) => {
                Some(*continuing)
            }
            GuardedWitness::Flow(EvolvingFlowEvent::Edge { when, .. }) => Some(*when),
            GuardedWitness::Return { when, .. } => Some(*when),
            // Nonreturn settlement is proof bookkeeping, not a physical
            // lifetime exit or an executable release on a loop backedge.
            GuardedWitness::Flow(EvolvingFlowEvent::Terminated { .. }) => None,
            _ => None,
        };
        if let Some(when) = ending {
            self.steps[step].endings.push((when, point));
        }
        if let GuardedWitness::Flow(EvolvingFlowEvent::Edge { target, when }) = &witness {
            self.steps[step].edges.push((*when, *target, point));
        }
        if matches!(witness, GuardedWitness::Action(_)) {
            self.steps[step].actions.push(self.events.len());
        }
        if matches!(
            witness,
            GuardedWitness::Flow(EvolvingFlowEvent::InstructionEnd { .. })
        ) {
            self.current.remove(&key);
        }
        self.events.push(GuardedProofEvent { point, witness });
        Ok(())
    }
    pub fn finish(
        mut self,
        entry: EntryResources,
        execution: EvolvingFlowProof,
        ids: &OwnershipIdentities,
    ) -> GuardedBodyProof {
        let resources = std::sync::Arc::new(execution.resources);
        // Native access is a semantic boundary requirement checked when callers
        // execute this body. It is not a physical planning/emission recipe.
    for step in &mut self.steps {
        let Some(ProofOperation::Instruction(LocatedInstruction {
            instruction: FlowInstruction::OpaqueEffect { operands },
            ..
        })) = &step.operation
        else {
            continue;
        };
        let namespace = resources.points[step.before.ordinal()].namespace;
        for source in operands {
            let readonly = (|| -> Result<bool, String> {
                let values = resources
                    .place_at(namespace, source, step.before, step.when)
                    .map_err(|error| format!("invalid saved native operand: {error:?}"))?;
                if values.is_empty() {
                    return Err("missing saved native operand".into());
                }
                let mut read = false;
                for value in values {
                    match value.value {
                        SavedSlotValue::Constant(_) => read = true,
                        SavedSlotValue::Owned(position) => {
                            for (guard, ()) in resources
                                .read
                                .at(&resources.guards, &position, step.before, step.when)
                                .map_err(|error| {
                                    format!("invalid saved native read flag: {error:?}")
                                })?
                            {
                                let mut terms = value.condition.terms().to_vec();
                                terms.push(guard);
                                read |=
                                    resources.guards.all_compatible(&terms).map_err(|error| {
                                        format!("invalid native read conjunction: {error:?}")
                                    })?;
                            }
                        }
                    }
                }
                Ok(read)
            })();
            step.native_access.push((source.clone(), readonly));
        }
    }
        let descriptors = std::sync::Arc::new(execution.descriptors);
        let storage = GuardedStorage::unprepared(resources.clone(), descriptors.clone());
        GuardedBodyProof {
            identity_namespace: ids.namespace(),
            models: execution.models,
            loop_closures: execution.loop_closures,
            suspensions: self.suspensions,
            metadata: Default::default(),
            callbacks: Default::default(),
            cancellation_callbacks: Default::default(),
            storage,
            key: execution.key,
            root_returns: self.root_returns,
            entry,
            predicates: execution.predicates,
            continuing: execution.continuing,
            visited: execution.visited,
            resources,
            events: self.events.into(),
            steps: self.steps,
            descriptors,
            calls: self.calls,
            cleanups: self.cleanups,
            collected: execution.collected,
            contract_frontier: execution.contract_frontier,
            materialized_constants: self.materialized_constants,
        }
    }
}
impl GuardedBodyProof {
    /// Execute a lowered callable and publish only after its full guarded proof
    /// succeeds. This is the saved-CFG runner's resource-producing interface;
    /// lowering, type analysis and memory planning are never invoked here.
    pub fn run(
        engine: &mut Engine<'_>,
        effects: &EffectTable,
        code: &CallableEffects,
        entry: EvolvingBodyEntry,
    ) -> Result<Self, FlowError> {
        Self::run_with_models(engine, effects, code, entry, None, false, None)
    }
    pub(super) fn run_equation(
        engine: &mut Engine<'_>,
        effects: &EffectTable,
        code: &CallableEffects,
        entry: EvolvingBodyEntry,
        models: std::sync::Arc<ContractModels>,
    ) -> Result<Self, FlowError> {
        Self::run_with_models(engine, effects, code, entry, Some(models), false, None)
    }
    pub(super) fn run_contract_frontier(
        engine: &mut Engine<'_>,
        effects: &EffectTable,
        code: &CallableEffects,
        entry: EvolvingBodyEntry,
    ) -> Result<Self, FlowError> {
        Self::run_with_models(engine, effects, code, entry, None, true, None)
    }
    /// Save downstream witnesses during the local signature/mutation run. This
    /// is not a second validation or an invocation of the old equation solver.
    pub(super) fn run_mutations(
        engine: &mut Engine<'_>,
        effects: &EffectTable,
        code: &CallableEffects,
        entry: EvolvingBodyEntry,
        shapes: &ShapeTable,
    ) -> Result<Self, FlowError> {
        Self::run_with_models(engine, effects, code, entry, None, false, Some(shapes))
    }
    fn run_with_models(
        engine: &mut Engine<'_>,
        effects: &EffectTable,
        code: &CallableEffects,
        entry: EvolvingBodyEntry,
        models: Option<std::sync::Arc<ContractModels>>,
        contracts_only: bool,
        mutation_shapes: Option<&ShapeTable>,
    ) -> Result<Self, FlowError> {
        let mut recorder = GuardedProofRecorder::default();
        let mut runner = EvolvingFlowRunner::new(
            effects,
            |engine: &Engine<'_>,
             state: &mut EvolvingScopeState,
             point: &EvolvingFlowPoint,
             saved_point: StoragePointId,
             event| {
                let saved = if point.body == code.key {
                    Some(code)
                } else {
                    effects.get(&point.body)
                };
                let instruction = point
                    .instruction
                    .and_then(|index| {
                        saved?
                            .graph
                            .blocks
                            .get(point.block.0)?
                            .instructions
                            .get(index)
                    })
                    .map(|located| &located.instruction);
                let terminal =
                    if point.instruction.is_none() && matches!(event, EvolvingFlowEvent::Before) {
                        saved
                            .and_then(|code| code.graph.blocks.get(point.block.0))
                            .and_then(|block| match block.terminator {
                                Terminator::Exit { unwind, value } => {
                                    Some(ProofOperation::Exit { unwind, value })
                                }
                                _ => None,
                            })
                    } else {
                        None
                    };
                recorder.observe(engine, state, point, saved_point, event, instruction)?;
                if let Some(operation) = terminal {
                    let index = recorder.current[&StepKey::from(point)];
                    recorder.steps[index].operation = Some(operation);
                }
                Ok(())
            },
        );
        if let Some(models) = models {
            runner = runner.with_equations(models);
        }
        if contracts_only {
            runner = runner.with_contract_frontier();
        }
        let inputs = entry.resources.clone();
        let execution = match mutation_shapes {
            Some(shapes) => runner.run_recorded_mutations(engine, code, entry, shapes)?,
            None => runner.run(engine, code, entry.state)?,
        };
        drop(runner);
        Ok(recorder.finish(
            inputs,
            execution,
            engine.ids,
        ))
    }
}

impl GuardedBodyProof {
    /// Type-level access hypotheses for generated finalizers. These unions are
    /// not a callable postcondition or a replacement for ordered operation and
    /// restitution witnesses; the full immutable graph remains attached.
    pub(super) fn input_access_effects(
        &self,
        ids: &OwnershipIdentities,
        types: &crate::types::TypeTable,
        hypotheses: &EffectTable,
    ) -> Result<AccessEffects, ValidationError> {
        let mut result = AccessEffects::default();
        for (input, write, _) in self.input_access_requirements(ids, types, hypotheses)? {
            result.reads.insert(input.clone());
            if write { result.writes.insert(input); }
        }
        Ok(result)
    }

    /// Guarded boundary requirements retain the original operation's reach.
    /// They are proof constraints, never a poststate or an execution replay.
    pub(super) fn input_access_requirements(
        &self,
        ids: &OwnershipIdentities,
        types: &crate::types::TypeTable,
        hypotheses: &EffectTable,
    ) -> Result<Vec<(InputRegion, bool, GuardId)>, ValidationError> {
        fn origin(
            entry: &EntryResources,
            ids: &OwnershipIdentities,
            mut address: AddressId,
            suffix: &[Component],
        ) -> Option<InputRegion> {
            let mut path = vec![];
            loop {
                if let Some(input) = entry.origins.get(&address) {
                    path.reverse();
                    let mut region = input.clone();
                    region.path.extend(path);
                    region.path.extend_from_slice(suffix);
                    if let Some(index) = region.path.iter().position(|component| {
                        matches!(
                            component,
                            Component::Selected(_)
                                | Component::Element(_)
                                | Component::Interval(..)
                        )
                    }) {
                        region.path.truncate(index);
                    }
                    return Some(region);
                }
                let (parent, component) = ids.address(address)?.parent?;
                path.push(component);
                address = parent;
            }
        }
        let mut result = vec![];
        for step in &self.steps {
            if !matches!(
                step.operation.as_ref(),
                Some(ProofOperation::Instruction(LocatedInstruction {
                    instruction: FlowInstruction::OpaqueEffect { .. },
                    ..
                }))
            ) {
                continue;
            }
            for (parameter, address) in self.entry.roots.iter().enumerate() {
                let Some(positions) = self.resources.storage_positions.get(address) else {
                    continue;
                };
                for position in positions {
                    let active = self
                        .resources
                        .active
                        .at(&self.resources.guards, position, step.before, step.when)
                        .map_err(|error| {
                            ValidationError::ImplementationGap(format!(
                                "invalid native liveness evidence: {error:?}"
                            ))
                        })?;
                    let read = self
                        .resources
                        .read
                        .at(&self.resources.guards, position, step.before, step.when)
                        .map_err(|error| {
                            ValidationError::ImplementationGap(format!(
                                "invalid native read evidence: {error:?}"
                            ))
                        })?
                        .into_iter()
                        .map(|(guard, ())| guard)
                        .collect::<Vec<_>>();
                    for (stored, value) in self
                        .resources
                        .storage
                        .at(&self.resources.guards, position, step.before, step.when)
                        .map_err(|error| {
                            ValidationError::ImplementationGap(format!(
                                "invalid native storage evidence: {error:?}"
                            ))
                        })?
                    {
                        if value != address {
                            continue;
                        }
                        for &(live, ()) in &active {
                            let proof = &self.resources.guards;
                            let guards = proof.query_values::<(), GuardError>(step.when, |arena, reach| {
                                let stored = proof.import_same_domain(arena, stored)?;
                                let live = proof.import_same_domain(arena, live)?;
                                let active = arena.and(stored, live)?;
                                let mut readonly = arena.falsehood();
                                for &guard in &read {
                                    let guard = proof.import_same_domain(arena, guard)?;
                                    readonly = arena.or(readonly, guard)?;
                                }
                                let writable = arena.not(readonly)?;
                                let active = arena.and(active, writable)?;
                                Ok(vec![(arena.and(reach, active)?, ())])
                            }).map_err(proof_guard_error)?;
                            for (guard, ()) in guards {
                                if !proof.is_false(guard).map_err(proof_guard_error)? {
                                    result.push((InputRegion { parameter, path: vec![] }, true, guard));
                                }
                            }
                        }
                    }
                }
            }
        }
        for event in self.events.iter() {
            let GuardedWitness::Action(action) = &event.witness else {
                continue;
            };
            if !matches!(
                action.kind,
                ActionKind::Read
                    | ActionKind::Mutate
                    | ActionKind::Acquire
                    | ActionKind::Retain
                    | ActionKind::Rebind
                    | ActionKind::FinalizeElements
                    | ActionKind::FinalizeRecursive
            ) {
                continue;
            }
            let summarized_mutation = match action.kind {
                ActionKind::FinalizeElements => {
                    let Some(crate::types::Type::Sequence(element)) = types.get(action.ty) else {
                        return Err(ValidationError::ImplementationGap(
                            "element effect has no saved sequence type".into(),
                        ));
                    };
                    match hypotheses.finalizer(*element) {
                        Some(contract) => contract.mutates,
                        None if matches!(
                            types.get(*element),
                            Some(
                                crate::types::Type::Builtin(_)
                                    | crate::types::Type::NativeAddress
                                    | crate::types::Type::Unit
                            )
                        ) =>
                        {
                            false
                        }
                        None => {
                            return Err(ValidationError::ImplementationGap(
                                "missing element finalizer hypothesis".into(),
                            ));
                        }
                    }
                }
                ActionKind::FinalizeRecursive => {
                    hypotheses
                        .finalizer(action.ty)
                        .ok_or_else(|| {
                            ValidationError::ImplementationGap(
                                "missing recursive finalizer hypothesis".into(),
                            )
                        })?
                        .mutates
                }
                _ => false,
            };
            let point = &self.resources.points[event.point.ordinal()].source;
            let mut origins = vec![];
            for (under, position) in &action.position {
                if let Some(input) = origin(&self.entry, ids, position.address, &position.path) {
                    origins.push((input, *under));
                }
            }
            for (under, address) in &action.region {
                if let Some(input) = origin(&self.entry, ids, *address, &[]) {
                    origins.push((input, *under));
                }
            }
            let proof = &self.resources.guards;
            let write = matches!(action.kind, ActionKind::Mutate | ActionKind::Rebind) || summarized_mutation;
            for (input, under) in origins {
                let selected = proof.query_values::<(), GuardError>(point.when, |arena, reach| {
                    let action = proof.import_same_domain(arena, action.when)?;
                    let under = proof.import_same_domain(arena, under)?;
                    let active = arena.and(action, under)?;
                    Ok(vec![(arena.and(reach, active)?, ())])
                }).map_err(proof_guard_error)?;
                for (guard, ()) in selected {
                    if !proof.is_false(guard).map_err(proof_guard_error)? {
                        result.push((input.clone(), write, guard));
                    }
                }
            }
        }
        Ok(result)
    }
}
