//! Guarded execution of the saved ownership CFG. A frontier contains control
//! continuations only; one evolving scope object holds every current fact.
//! This replacement runner is being connected to normal proof publication.
use super::evolving::{LoopOwnershipState, LoopStateError};
use super::*;
use crate::{ast::NodeId, body_typer::BodyKey};
use std::collections::HashSet;
mod signatures;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum EvolvingFlowMode {
    Running,
    Cancellation(NodeId),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvolvingFlowPoint {
    pub body: BodyKey,
    pub block: BlockId,
    pub instruction: Option<usize>,
    pub node: NodeId,
    pub activation: ActivationId,
    pub when: GuardId,
    pub calls: Vec<NodeId>,
    pub mode: EvolvingFlowMode,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuardedReturn {
    pub point: EvolvingFlowPoint,
    pub output: ConditionalFact<Option<Operand>>,
    pub positions: ConditionalFact<Option<OwnershipPosition>>,
}
#[derive(Clone, Debug)]
pub enum EvolvingFlowEvent {
    Before,
    Suspending,
    Resumed,
    InstructionEnd {
        continuing: GuardId,
    },
    Cleanup {
        key: BodyKey,
        source: OwnershipPosition,
        when: GuardId,
        completed: bool,
    },
    Action(EvolvingAction),
    Edge {
        target: BlockId,
        when: GuardId,
    },
    Scope(ScopeSettlement),
    CallEnter {
        key: BodyKey,
        activation: ActivationId,
        inputs: Vec<ConditionalFact<Option<OwnershipPosition>>>,
    },
    CallEnd {
        key: BodyKey,
        continuing: GuardId,
    },
    Return(GuardedReturn),
    /// A finite proof frontier is closed by this saved resource equation.
    /// This is not a runtime exit or an instruction to release storage.
    CycleClosed {
        closure: usize,
    },
    /// Index into this proof's immutable equation-model dependencies.
    ContractApplied {
        model: usize,
    },
    StateFunctionApplied {
        contract: std::sync::Arc<ValidatedStateFunction>,
    },
    /// Local body checking is deferred to a later callable frontier. This
    /// dependency must discharge before Program can publish a successful proof.
    StateFunctionAssumed {
        candidate: std::sync::Arc<SimpleStateFunction>,
    },
    /// Application of the saved declaration only. Its local body is checked in
    /// a subsequent level and linked by the exact invocation receipt.
    SignatureApplied {
        key: BodyKey,
        requires_position: bool,
    },
    /// Explicit bottom hypothesis, discharged only by the published fixed point.
    ContractBottom {
        key: BodyKey,
    },
    Terminated {
        activation: ActivationId,
        when: GuardId,
    },
}
#[derive(Clone, Debug)]
pub struct GuardedLoopClosure {
    pub source: EvolvingFlowPoint,
    pub equation: BoundaryEquation,
    pub incoming: Vec<StoragePointId>,
}
#[derive(Debug)]
pub struct EvolvingFlowProof {
    pub key: BodyKey,
    pub guards: GuardProof,
    pub resources: EvolvingResourceProof,
    pub descriptors: Vec<DescriptorLifetime>,
    pub loop_closures: Vec<GuardedLoopClosure>,
    pub models: Vec<std::sync::Arc<GuardedContractModel>>,
    pub predicates: Vec<ValuePredicateOrigin>,
    pub returns: Vec<GuardedReturn>,
    pub continuing: GuardId,
    pub visited: usize,
    pub collected: Vec<CallableDependency>,
    pub contract_frontier: bool,
}
#[derive(Debug)]
struct Execution {
    returns: Vec<GuardedReturn>,
    continuing: GuardId,
    visited: usize,
}

/// Local checking result, not a physical/lifetime proof. The state and temporary
/// rollback entries die with this body. Callees are only the next level's work.
#[derive(Debug)]
pub struct StateBodyValidation {
    pub key: BodyKey,
    pub visited: usize,
    pub callees: Vec<BodyKey>,
}
struct SettlementResult {
    outgoing: Vec<ConditionalFact<Option<OwnershipPosition>>>,
    continuing: GuardId,
}

pub struct EvolvingFlowRunner<'a, O> {
    effects: &'a EffectTable,
    observer: O,
    pub(super) dispatch: Option<execution::Dispatch>,
    resources: EvolvingResourcePublisher,
    // Diagnostics only: aggregate observation cost instead of emitting a timer
    // for every primitive event. No state/fact snapshot is retained.
    observations: usize,
    evolution_ns: u128,
    witness_ns: u128,
    descriptors: Vec<DescriptorLifetime>,
    loop_closures: Vec<GuardedLoopClosure>,
    models: Vec<std::sync::Arc<GuardedContractModel>>,
    equation_models: Option<std::sync::Arc<ContractModels>>,
    pending_descriptors:
        std::collections::HashMap<(ActivationId, NodeId, EvolvingFlowMode), Vec<usize>>,
    released_descriptors: Vec<GuardId>,
    stack: Vec<BodyKey>,
    calls: Vec<NodeId>,
    mode: EvolvingFlowMode,
    suspension_base: Option<usize>,
    contracts_only: bool,
    collected: Vec<CallableDependency>,
    state_only: bool,
    /// Signature execution and evidence retention are independent. The normal
    /// pipeline saves committed resource changes from the same mutation run;
    /// the ownership-only profiler needs no downstream subscriber.
    record_events: bool,
    state_entry: Option<(BodyKey, EntryResources)>,
    state_callees: HashSet<BodyKey>,
    state_shapes: Option<&'a ShapeTable>,
    pub max_states: usize,
}
fn gap(message: &str) -> ValidationError {
    ValidationError::ImplementationGap(message.into())
}
fn guard_error(error: GuardError) -> ValidationError {
    gap(&format!("invalid evolving control guard: {error:?}"))
}
fn state_error(error: EvolvingError) -> ValidationError {
    gap(&format!("invalid evolving control state: {error:?}"))
}
impl<'a, O> EvolvingFlowRunner<'a, O>
where
    O: FnMut(
        &Engine<'_>,
        &mut EvolvingScopeState,
        &EvolvingFlowPoint,
        StoragePointId,
        EvolvingFlowEvent,
    ) -> Result<(), ValidationError>,
{
    pub fn new(effects: &'a EffectTable, observer: O) -> Self {
        Self {
            effects,
            observer,
            dispatch: None,
            resources: EvolvingResourcePublisher::default(),
            observations: 0,
            evolution_ns: 0,
            witness_ns: 0,
            descriptors: vec![],
            loop_closures: vec![],
            models: vec![],
            equation_models: None,
            pending_descriptors: Default::default(),
            released_descriptors: vec![],
            stack: vec![],
            calls: vec![],
            mode: EvolvingFlowMode::Running,
            suspension_base: None,
            contracts_only: false,
            collected: vec![],
            state_only: false,
            record_events: true,
            state_entry: None,
            state_callees: HashSet::new(),
            state_shapes: None,
            max_states: 4096,
        }
    }
    pub(super) fn with_equations(mut self, models: std::sync::Arc<ContractModels>) -> Self {
        self.equation_models = Some(models);
        self
    }
    pub(super) fn with_contract_frontier(mut self) -> Self {
        self.contracts_only = true;
        self
    }
    /// Validate through the existing dispatcher with no observer, publisher,
    /// per-instruction recording or later-stage data. Missing state interfaces
    /// are errors; this method must never enter a callee body as a fallback.
    pub fn run_mutations(
        &mut self,
        engine: &mut Engine<'_>,
        code: &CallableEffects,
        mut entry: EvolvingBodyEntry,
        shapes: &'a ShapeTable,
    ) -> Result<StateBodyValidation, FlowError> {
        if engine.permissions {
            return Err(FlowError {
                block: code.graph.entry,
                node: Some(code.key.declaration),
                error: gap("state-only validation requires the ownership-only kernel"),
            });
        }
        self.state_only = true;
        self.record_events = false;
        self.contracts_only = false;
        self.equation_models = None;
        self.resources = EvolvingResourcePublisher::default();
        self.descriptors.clear();
        self.loop_closures.clear();
        self.models.clear();
        self.pending_descriptors.clear();
        self.released_descriptors.clear();
        self.collected.clear();
        self.mode = EvolvingFlowMode::Running;
        self.state_entry = Some((code.key.clone(), entry.resources));
        self.state_callees.clear();
        self.state_shapes = Some(shapes);
        self.stack.clear();
        self.calls.clear();
        entry.state.stop_resource_recording();
        let checkpoint = engine.ids.checkpoint();
        let base = entry.state.suspended_parents();
        self.suspension_base = code.is_async.then_some(base);
        let execution = self.run_inner(engine, &mut entry.state, code, code.key.declaration, base);
        match execution {
            Ok(execution) => {
                engine.ids.commit(checkpoint);
                let mut callees = self.state_callees.drain().collect::<Vec<_>>();
                callees.sort_by(|a, b| {
                    a.declaration
                        .cmp(&b.declaration)
                        .then(a.arguments.cmp(&b.arguments))
                });
                Ok(StateBodyValidation {
                    key: code.key.clone(),
                    visited: execution.visited,
                    callees,
                })
            }
            Err(error) => {
                engine.ids.rollback(checkpoint);
                Err(error)
            }
        }
    }
    /// A failed body discards its draft state and cannot publish a valid proof.
    /// Nested calls use run_inner on this same state; no alternate interpreter.
    pub fn run(
        &mut self,
        engine: &mut Engine<'_>,
        code: &CallableEffects,
        state: EvolvingScopeState,
    ) -> Result<EvolvingFlowProof, FlowError> {
        self.run_recorded(engine, code, state, None)
    }

    /// Run the local mutation controller once, saving only the committed field
    /// changes and exact call/return witnesses required by subsequent stages.
    /// A callee invocation still applies its signature, never its body graph.
    pub(super) fn run_recorded_mutations(
        &mut self,
        engine: &mut Engine<'_>,
        code: &CallableEffects,
        entry: EvolvingBodyEntry,
        shapes: &'a ShapeTable,
    ) -> Result<EvolvingFlowProof, FlowError> {
        let EvolvingBodyEntry { state, resources } = entry;
        self.run_recorded(engine, code, state, Some((resources, shapes)))
    }

    fn run_recorded(
        &mut self,
        engine: &mut Engine<'_>,
        code: &CallableEffects,
        mut state: EvolvingScopeState,
        mutation_entry: Option<(EntryResources, &'a ShapeTable)>,
    ) -> Result<EvolvingFlowProof, FlowError> {
        self.state_only = mutation_entry.is_some();
        self.record_events = true;
        self.state_entry = mutation_entry.as_ref().map(|(entry, _)| (code.key.clone(), entry.clone()));
        self.state_shapes = mutation_entry.map(|(_, shapes)| shapes);
        self.state_callees.clear();
        self.resources = EvolvingResourcePublisher::default();
        self.descriptors.clear();
        self.loop_closures.clear();
        self.models.clear();
        self.pending_descriptors.clear();
        self.released_descriptors.clear();
        self.collected.clear();
        let checkpoint = engine.ids.checkpoint();
        let base = state.suspended_parents();
        let previous = self.suspension_base;
        if code.is_async {
            self.suspension_base = Some(base);
        }
        let result = self.run_inner(engine, &mut state, code, code.key.declaration, base);
        if crate::timing::enabled() {
            use std::io::Write;
            let _ = writeln!(
                std::io::stderr().lock(),
                "corboc-ownership\tobservations\t{}\t{}\t{}\t{}",
                code.key.declaration.index(),
                self.observations,
                self.evolution_ns,
                self.witness_ns
            );
        }
        self.suspension_base = previous;
        match result {
            Ok(result) => {
                engine.ids.commit(checkpoint);
                let guards = state.guards.save_proof();
                let resources = std::mem::take(&mut self.resources).finish(
                    guards.clone(),
                    &mut state,
                    engine.ids,
                    engine.types,
                );
                Ok(EvolvingFlowProof {
                    key: code.key.clone(),
                    guards,
                    resources,
                    descriptors: std::mem::take(&mut self.descriptors),
                    loop_closures: std::mem::take(&mut self.loop_closures),
                    models: std::mem::take(&mut self.models),
                    predicates: state.value_predicates().to_vec(),
                    returns: result.returns,
                    continuing: result.continuing,
                    visited: result.visited,
                    collected: std::mem::take(&mut self.collected),
                    contract_frontier: self.contracts_only || self.state_only,
                })
            }
            Err(error) => {
                self.resources = EvolvingResourcePublisher::default();
                engine.ids.rollback(checkpoint);
                Err(error)
            }
        }
    }
    fn point(
        &self,
        code: &CallableEffects,
        state: &EvolvingScopeState,
        block: BlockId,
        index: Option<usize>,
        node: NodeId,
    ) -> EvolvingFlowPoint {
        EvolvingFlowPoint {
            body: code.key.clone(),
            block,
            instruction: index,
            node,
            activation: state.activation(),
            when: state.reachable(),
            calls: self.calls.clone(),
            mode: self.mode.clone(),
        }
    }
    fn emit(
        &mut self,
        engine: &Engine<'_>,
        state: &mut EvolvingScopeState,
        point: &EvolvingFlowPoint,
        event: EvolvingFlowEvent,
    ) -> Result<(), ValidationError> {
        self.emit_classified(engine, state, point, event, true)
    }
    fn emit_bookkeeping(
        &mut self,
        engine: &Engine<'_>,
        state: &mut EvolvingScopeState,
        point: &EvolvingFlowPoint,
        event: EvolvingFlowEvent,
    ) -> Result<(), ValidationError> {
        self.emit_classified(engine, state, point, event, false)
    }
    fn emit_classified(
        &mut self,
        engine: &Engine<'_>,
        state: &mut EvolvingScopeState,
        point: &EvolvingFlowPoint,
        event: EvolvingFlowEvent,
        runtime: bool,
    ) -> Result<(), ValidationError> {
        if !self.record_events {
            return Ok(());
        }
        let mut observed = point.clone();
        observed.mode = self.mode.clone();
        // A saved resource coordinate denotes this event's actual reach, not
        // the wider reach of the instruction which requested the operation.
        observed.when = match &event {
            EvolvingFlowEvent::Action(action) => action.when,
            EvolvingFlowEvent::InstructionEnd { continuing }
            | EvolvingFlowEvent::CallEnd { continuing, .. } => *continuing,
            EvolvingFlowEvent::Edge { when, .. }
            | EvolvingFlowEvent::Terminated { when, .. }
            | EvolvingFlowEvent::Cleanup { when, .. } => *when,
            EvolvingFlowEvent::Return(returned) => returned.point.when,
            EvolvingFlowEvent::Scope(_) => point.when,
            _ => state.reachable(),
        };
        let started = crate::timing::enabled().then(std::time::Instant::now);
        let saved = self
            .resources
            .observe_classified(engine, state, &observed, runtime)?;
        if let Some(started) = started {
            self.evolution_ns += started.elapsed().as_nanos();
            self.observations += 1;
        }
        let started = crate::timing::enabled().then(std::time::Instant::now);
        if let Some(dispatch) = &mut self.dispatch {
            let operation = observed.instruction.and_then(|index| {
                self.effects.get(&observed.body)?.graph.blocks.get(observed.block.0)?
                    .instructions.get(index).map(|op| &op.instruction)
            });
            dispatch.record(state, &observed, saved, &event, operation)?;
        }
        let result = (self.observer)(engine, state, &observed, saved, event);
        if let Some(started) = started {
            self.witness_ns += started.elapsed().as_nanos();
        }
        result
    }
    fn open_descriptor(
        &mut self,
        engine: &Engine<'_>,
        state: &mut EvolvingScopeState,
        source: &EvolvingFlowPoint,
        place: &Place,
    ) -> Result<(), ValidationError> {
        if !self.record_events {
            return Ok(());
        }
        let receiver = engine.evaluated_place_evolving(state, place)?;
        let storage = receiver
            .storage
            .guarded_values(&mut state.guards, source.when)
            .map_err(guard_error)?
            .into_iter()
            .filter_map(|(g, v)| v.map(|a| (g, a)))
            .collect();
        let namespace = state.call_activation();
        let point = self
            .resources
            .last_point()
            .ok_or_else(|| gap("descriptor opening has no resource coordinate"))?;
        let index = self.descriptors.len();
        self.descriptors.push(DescriptorLifetime {
            source: source.clone(),
            namespace,
            creator: state.activation(),
            opened: point,
            storage,
            releases: vec![],
            live: vec![(point, source.when)],
        });
        self.released_descriptors.push(state.guards.falsehood());
        self.pending_descriptors
            .entry((namespace, source.node, self.mode.clone()))
            .or_default()
            .push(index);
        Ok(())
    }
    fn close_descriptor(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &EvolvingFlowPoint,
        continuing: GuardId,
    ) -> Result<(), ValidationError> {
        if !self.record_events {
            return Ok(());
        }
        let point = self
            .resources
            .last_point()
            .ok_or_else(|| gap("descriptor completion has no resource coordinate"))?;
        let namespace = state.call_activation();
        if let Some(pending) =
            self.pending_descriptors
                .get_mut(&(namespace, source.node, self.mode.clone()))
        {
            for &index in pending.iter() {
                let outside = state
                    .guards
                    .not(self.released_descriptors[index])
                    .map_err(guard_error)?;
                let reached = state
                    .guards
                    .and(self.descriptors[index].source.when, continuing)
                    .map_err(guard_error)?;
                let release = state.guards.and(reached, outside).map_err(guard_error)?;
                if !state.guards.is_false(release).map_err(guard_error)? {
                    self.descriptors[index].releases.push((release, point));
                    self.released_descriptors[index] = state
                        .guards
                        .or(self.released_descriptors[index], release)
                        .map_err(guard_error)?;
                    let remaining = state
                        .guards
                        .not(self.released_descriptors[index])
                        .map_err(guard_error)?;
                    let remaining = state
                        .guards
                        .and(self.descriptors[index].source.when, remaining)
                        .map_err(guard_error)?;
                    self.descriptors[index].live.push((point, remaining));
                }
            }
            pending.retain(|&index| {
                !state
                    .guards
                    .implies(
                        self.descriptors[index].source.when,
                        self.released_descriptors[index],
                    )
                    .expect("descriptor guard domain")
            });
        }
        Ok(())
    }
    fn effect(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        point: &EvolvingFlowPoint,
        event: FinalizationEvent,
    ) -> Result<GuardId, ValidationError> {
        match event {
            FinalizationEvent::Action(action) => {
                let continuing = state.reachable();
                self.emit(engine, state, point, EvolvingFlowEvent::Action(action))?;
                Ok(continuing)
            }
            FinalizationEvent::Alternatives { position, when } => {
                state.set_reachable(when).map_err(state_error)?;
                engine.partition_evolving_alternatives(state, &position)?;
                Ok(when)
            }
            FinalizationEvent::Clean {
                key,
                position,
                when,
            } => self.clean(engine, state, point, &key, &position, when),
            FinalizationEvent::Done { .. } => {
                Err(gap("finalization completion escaped its primitive cursor"))
            }
        }
    }
    fn drive_operation(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        point: &EvolvingFlowPoint,
        mut cursor: EvolvingOperation,
    ) -> Result<GuardId, ValidationError> {
        loop {
            match cursor.next(engine, state, self.effects)? {
                OperationEvent::Effect(FinalizationEvent::Action(action)) => {
                    self.emit(engine, state, point, EvolvingFlowEvent::Action(action))?
                }
                OperationEvent::Effect(event) => {
                    let continuing = self.effect(engine, state, point, event)?;
                    cursor.resume(state, continuing)?;
                }
                OperationEvent::Done { continuing, .. } => return Ok(continuing),
            }
        }
    }
    fn drive_settlement(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        point: &EvolvingFlowPoint,
        mut cursor: EvolvingSettlement,
    ) -> Result<SettlementResult, ValidationError> {
        loop {
            match cursor.next(engine, state, self.effects)? {
                SettlementEvent::Effect(FinalizationEvent::Action(action)) => {
                    self.emit(engine, state, point, EvolvingFlowEvent::Action(action))?
                }
                SettlementEvent::Effect(event) => {
                    let continuing = self.effect(engine, state, point, event)?;
                    cursor.resume(state, continuing)?;
                }
                SettlementEvent::Done {
                    outgoing,
                    continuing,
                    scope,
                } => {
                    if let Some(scope) = &scope {
                        self.emit(
                            engine,
                            state,
                            point,
                            EvolvingFlowEvent::Scope(scope.clone()),
                        )?;
                    }
                    return Ok(SettlementResult {
                        outgoing,
                        continuing,
                    });
                }
            }
        }
    }
    fn drive_instruction(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        point: &EvolvingFlowPoint,
        instruction: &FlowInstruction,
    ) -> Result<(GuardId, Option<ScopeSettlement>), ValidationError> {
        if matches!(instruction, FlowInstruction::OpaqueEffect { .. }) {
            // Native code is emitted once using this callable's saved access
            // representation. An inherited read restriction at an executed
            // call boundary cannot silently become a mutable native pointer.
            // Check the saved primitive requirement here, on its actual guard,
            // rather than applying a path-insensitive whole-call write union.
            let required = self
                .effects
                .contract(&point.body)
                .and_then(|contract| contract.guarded_model.as_ref())
                .map(|proof| {
                    proof
                        .steps
                        .iter()
                        .filter(|row| {
                            row.calls.is_empty()
                                && row.mode == EvolvingFlowMode::Running
                                && row.source.body == point.body
                                && row.block == point.block
                                && row.instruction == point.instruction
                        })
                        .flat_map(|row| row.native_access.iter())
                        .filter_map(|(source, readonly)| {
                            (readonly == &Ok(false)).then_some(source.clone())
                        })
                        .collect::<std::collections::BTreeSet<_>>()
                })
                .unwrap_or_default();
            for source in required {
                self.drive_instruction(
                    engine,
                    state,
                    point,
                    &FlowInstruction::Access {
                        source,
                        write: true,
                    },
                )?;
            }
        }
        let rhs = if matches!(instruction, FlowInstruction::Assign { .. }) {
            let saved = point
                .instruction
                .and_then(|index| self.effects.rhs_mutation(&point.body, point.block, index));
            if saved.is_none() {
                #[cfg(not(test))]
                return Err(gap("assignment has no saved typed RHS mutation"));
                #[cfg(test)]
                if self.effects.rhs_mutations.contains_key(&point.body) {
                    return Err(gap("assignment has no saved typed RHS mutation"));
                }
            }
            saved
        } else {
            None
        };
        let selection_parent = matches!(instruction, FlowInstruction::Bind { slot, .. }
            if !self.effects.selection_arguments.is_empty()
                && self.effects.selection_arguments.contains(&(point.body.clone(), *slot)));
        let mut cursor = engine
            .begin_instruction_with_rhs_evolving(state, instruction, rhs, selection_parent)?
            .ok_or_else(|| gap("saved instruction has no evolving dispatcher"))?;
        loop {
            match cursor.next(engine, state, self.effects)? {
                InstructionEvent::Effect(FinalizationEvent::Action(action)) => {
                    self.emit(engine, state, point, EvolvingFlowEvent::Action(action))?
                }
                InstructionEvent::Effect(event) => {
                    let continuing = self.effect(engine, state, point, event)?;
                    cursor.resume(state, continuing)?;
                }
                InstructionEvent::Request(InstructionRequest::Call {
                    key,
                    arguments,
                    descriptor,
                    output,
                }) => {
                    let result = self.invoke(
                        engine,
                        state,
                        point,
                        &key,
                        &arguments,
                        descriptor.as_ref(),
                        true,
                        true,
                    )?;
                    for returned in &result.returns {
                        state
                            .set_reachable(returned.point.when)
                            .map_err(state_error)?;
                        engine.bind_call_output_evolving(state, output, &returned.output)?;
                    }
                    state
                        .set_reachable(result.continuing)
                        .map_err(state_error)?;
                    cursor.resume(state, result.continuing)?;
                }
                InstructionEvent::Request(InstructionRequest::Suspension { when }) => {
                    let base = self
                        .suspension_base
                        .ok_or_else(|| gap("suspension requires an async execution frame"))?;
                    self.emit(engine, state, point, EvolvingFlowEvent::Suspending)?;
                    let mode = self.mode.clone();
                    self.mode = EvolvingFlowMode::Cancellation(point.node);
                    let effects = self.effects;
                    let result = engine.cancellation_evolving(
                        state,
                        base,
                        effects,
                        |engine, state, event| match event {
                            CancellationEvent::Effect(FinalizationEvent::Action(action)) => {
                                self.emit(engine, state, point, EvolvingFlowEvent::Action(action))?;
                                Ok(None)
                            }
                            CancellationEvent::Effect(FinalizationEvent::Alternatives {
                                ..
                            }) => Ok(None),
                            CancellationEvent::Effect(event) => {
                                Ok(Some(self.effect(engine, state, point, event)?))
                            }
                            CancellationEvent::ScopeExit { scope, .. } => {
                                self.emit(engine, state, point, EvolvingFlowEvent::Scope(scope))?;
                                Ok(None)
                            }
                        },
                    );
                    self.mode = mode;
                    result?;
                    self.emit(engine, state, point, EvolvingFlowEvent::Resumed)?;
                    cursor.resume(state, when)?;
                }
                InstructionEvent::Done { continuing, scope } => {
                    if let Some(scope) = &scope {
                        self.emit(
                            engine,
                            state,
                            point,
                            EvolvingFlowEvent::Scope(scope.clone()),
                        )?;
                    }
                    return Ok((continuing, scope));
                }
            }
        }
    }
    fn invoke(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        point: &EvolvingFlowPoint,
        key: &BodyKey,
        arguments: &[ConditionalFact<Option<Operand>>],
        descriptor: Option<&ConditionalFact<Option<Operand>>>,
        close_descriptor: bool,
        materialize_unit: bool,
    ) -> Result<Execution, ValidationError> {
        if self.state_only {
            return self.invoke_state_signature(
                engine,
                state,
                point,
                key,
                arguments,
                descriptor,
                close_descriptor,
                materialize_unit,
            );
        }
        let recursive = self.stack.contains(key);
        let candidate = if self.contracts_only {
            self.collected.push(CallableDependency {
                caller: self
                    .stack
                    .first()
                    .cloned()
                    .unwrap_or_else(|| point.body.clone()),
                origin: point.body.clone(),
                callee: key.clone(),
                node: point.node,
            });
            Some(self.effects.contract(key).and_then(|contract| contract.candidate.clone())
                .ok_or_else(|| gap(&format!("missing ownership boundary contract for {key:?} at {:?}; callee body was not entered", point.node)))?)
        } else {
            None
        };
        let model = if recursive && !self.contracts_only {
            match &self.equation_models {
                Some(models) => models.get(key).cloned(),
                None => self
                    .effects
                    .contract(key)
                    .filter(|contract| contract.proved)
                    .and_then(|contract| contract.equation_model.clone()),
            }
        } else {
            None
        };
        if recursive && !self.contracts_only && self.equation_models.is_none() && model.is_none() {
            return Err(gap(
                "recursive invocation requires its saved guarded effect fixed point",
            ));
        }
        let code = model
            .as_ref()
            .map(|model| model.program.clone())
            .or_else(|| self.effects.entries.get(key).cloned())
            .ok_or_else(|| gap("missing saved callable effect graph"))?;
        let state_function = if recursive || self.contracts_only {
            None
        } else {
            self.effects
                .contract(key)
                .and_then(|contract| contract.state_function.clone())
        };
        if let Some(model) = &model {
            if model.proof.key != *key
                || model.program.key != *key
                || model
                    .hypotheses
                    .values()
                    .any(|prior| prior.generation >= model.generation)
            {
                return Err(gap("invalid saved recursive witness dependency"));
            }
        }
        let base = state.suspended_parents() + 1;
        let resume = InstructionCursor {
            block: point.block,
            instruction: point.instruction.map_or(0, |index| index + 1),
        };
        let entered = engine.enter_call_evolving(state, &code, arguments, descriptor, resume)?;
        for action in entered.actions {
            self.emit(engine, state, point, EvolvingFlowEvent::Action(action))?;
        }
        self.emit(
            engine,
            state,
            point,
            EvolvingFlowEvent::CallEnter {
                key: key.clone(),
                activation: entered.activation,
                inputs: entered.inputs,
            },
        )?;
        let old_base = self.suspension_base;
        if old_base.is_none() && code.is_async {
            self.suspension_base = Some(base);
        }
        if let Some(model) = &model {
            let index = self
                .models
                .iter()
                .position(|saved| std::sync::Arc::ptr_eq(saved, model))
                .unwrap_or_else(|| {
                    let index = self.models.len();
                    self.models.push(model.clone());
                    index
                });
            self.emit(
                engine,
                state,
                point,
                EvolvingFlowEvent::ContractApplied { model: index },
            )?;
        }
        if let Some(contract) = &state_function {
            self.emit(
                engine,
                state,
                point,
                EvolvingFlowEvent::StateFunctionApplied {
                    contract: contract.clone(),
                },
            )?;
        }
        if let Some(candidate) = &candidate {
            self.emit(
                engine,
                state,
                point,
                EvolvingFlowEvent::StateFunctionAssumed {
                    candidate: candidate.clone(),
                },
            )?;
        }
        self.calls.push(point.node);
        let previous_models = if let Some(model) = &model {
            Some(self.equation_models.replace(model.hypotheses.clone()))
        } else {
            None
        };
        let result = if let Some(candidate) = &candidate {
            let _call_timing = crate::timing::Span::new("ownership.apply_assumed_contract");
            self.apply_boundary_mapping(engine, state, &code, point.node, candidate)
        } else if recursive && model.is_none() {
            // Bottom is an unproved equation hypothesis, never an assumed
            // harmless returning effect. Acquisitions above have been checked;
            // no destruction/restitution/return is invented for this frontier.
            self.emit(
                engine,
                state,
                point,
                EvolvingFlowEvent::ContractBottom { key: key.clone() },
            )?;
            let actor = state.activation();
            let scope = state
                .settle_child_outputs(
                    &HashSet::new(),
                    &HashSet::new(),
                    state.guards.falsehood(),
                    point.when,
                )
                .map_err(state_error)?;
            let mut assumed = point.clone();
            assumed.body = key.clone();
            assumed.block = code.graph.entry;
            assumed.instruction = None;
            assumed.activation = actor;
            assumed.calls = self.calls.clone();
            self.emit_bookkeeping(
                engine,
                state,
                &assumed,
                EvolvingFlowEvent::Terminated {
                    activation: actor,
                    when: point.when,
                },
            )?;
            self.emit_bookkeeping(engine, state, &assumed, EvolvingFlowEvent::Scope(scope))?;
            Ok(Execution {
                returns: vec![],
                continuing: state.guards.falsehood(),
                visited: 0,
            })
        } else if let Some(contract) = &state_function {
            let _call_timing = crate::timing::Span::new("ownership.apply_state_function");
            self.stack.push(code.key.clone());
            let result = self.apply_state_function(engine, state, &code, point.node, contract);
            self.stack.pop();
            result
        } else {
            let _call_timing = crate::timing::Span::new("ownership.call_graph");
            self.run_inner(engine, state, &code, point.node, base)
                .map_err(|error| error.error)
        };
        if let Some(previous) = previous_models {
            self.equation_models = previous;
        }
        self.calls.pop();
        self.suspension_base = old_base;
        let mut result = result?;
        if state.suspended_parents() + 1 != base {
            return Err(gap("saved call did not settle its parameter activation"));
        }
        // The callee's value-less return has no physical output payload.
        // Supply its Unit expression binding only after its scope has ended.
        for returned in &mut result.returns {
            if materialize_unit && returned.output.as_known() == Some(&None) {
                if !matches!(
                    engine.types.get(code.return_type),
                    Some(crate::types::Type::Unit)
                ) {
                    return Err(gap("value-less return does not have Unit type"));
                }
                state
                    .set_reachable(returned.point.when)
                    .map_err(state_error)?;
                let label = engine.ids.fresh_label(LabelOrigin::Temporary(point.node));
                let made = engine.create_evolving(
                    state,
                    label,
                    &ValueShape::leaf(code.return_type),
                    false,
                )?;
                returned.output =
                    ConditionalFact::known(Some(Operand::Owned(Region::whole(label))));
                returned.positions = made.value;
                for action in made.actions {
                    self.emit(engine, state, point, EvolvingFlowEvent::Action(action))?;
                }
            }
        }
        state
            .set_reachable(result.continuing)
            .map_err(state_error)?;
        self.emit(
            engine,
            state,
            point,
            EvolvingFlowEvent::CallEnd {
                key: key.clone(),
                continuing: result.continuing,
            },
        )?;
        if close_descriptor {
            self.close_descriptor(state, point, result.continuing)?;
        }
        Ok(result)
    }

    /// Apply the initial ownership boundary mapping. The finite source recipe
    /// preserves scope/acquisition observations, but contains no body CFG and
    /// cannot express a call, branch, allocation or arbitrary computation.
    fn apply_state_function(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        code: &CallableEffects,
        call_node: NodeId,
        contract: &ValidatedStateFunction,
    ) -> Result<Execution, ValidationError> {
        if contract.proof().key != code.key {
            return Err(gap("state function has a foreign conformance proof"));
        }
        self.apply_boundary_mapping(engine, state, code, call_node, contract.function())
    }
    fn apply_boundary_mapping(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        code: &CallableEffects,
        call_node: NodeId,
        function: &SimpleStateFunction,
    ) -> Result<Execution, ValidationError> {
        if function.key != code.key
            || function.inputs != code.parameters
            || function.return_type != code.return_type
        {
            return Err(gap("state function has a foreign callable interface"));
        }
        if function.steps.len() + 1 > self.max_states {
            return Err(gap(
                "ownership state convergence limit exceeded; no proof published",
            ));
        }
        let entry = state.reachable();
        for step in &function.steps {
            state.set_cursor(InstructionCursor {
                block: function.block,
                instruction: step.instruction,
            });
            let point = self.point(
                code,
                state,
                function.block,
                Some(step.instruction),
                step.node,
            );
            self.emit(engine, state, &point, EvolvingFlowEvent::Before)?;
            let (continuing, _) =
                self.drive_instruction(engine, state, &point, &step.primitive())?;
            self.emit(
                engine,
                state,
                &point,
                EvolvingFlowEvent::InstructionEnd { continuing },
            )?;
            if !state
                .guards
                .implies(entry, continuing)
                .map_err(guard_error)?
            {
                return Err(gap(
                    "simple boundary unexpectedly stopped before settlement",
                ));
            }
        }
        state.set_cursor(InstructionCursor {
            block: function.block,
            instruction: function.steps.len(),
        });
        let point = self.point(code, state, function.block, None, function.exit_node);
        self.emit(engine, state, &point, EvolvingFlowEvent::Before)?;
        let mut remaining = function.unwind;
        while !state.in_call_scope() {
            if remaining <= 1 {
                return Err(gap("state-function exit crosses its caller activation"));
            }
            state.set_cursor(InstructionCursor {
                block: function.block,
                instruction: function.steps.len(),
            });
            let point = self.point(code, state, function.block, None, function.exit_node);
            let (continuing, _) = self.drive_instruction(
                engine,
                state,
                &point,
                &FlowInstruction::LeaveScope {
                    carry: function.exit_value,
                },
            )?;
            if !state
                .guards
                .implies(entry, continuing)
                .map_err(guard_error)?
            {
                return Err(gap(
                    "simple boundary unexpectedly stopped while carrying its result",
                ));
            }
            remaining -= 1;
        }
        if remaining != 1 {
            return Err(gap("state-function exit omitted its parameter settlement"));
        }
        state.set_cursor(InstructionCursor {
            block: function.block,
            instruction: function.steps.len(),
        });
        let point = self.point(code, state, function.block, None, function.exit_node);
        let returned =
            self.finish_call_return(engine, state, code, &point, call_node, function.exit_value)?;
        Ok(Execution {
            continuing: returned.point.when,
            returns: vec![returned],
            visited: function.steps.len() + 1,
        })
    }

    fn finish_call_return(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        code: &CallableEffects,
        point: &EvolvingFlowPoint,
        call_node: NodeId,
        value: Option<SlotId>,
    ) -> Result<GuardedReturn, ValidationError> {
        let returned = engine.begin_call_return_evolving(state, code, call_node, value)?;
        let settled = self.drive_settlement(engine, state, point, returned.settlement)?;
        let mut returned_point = point.clone();
        returned_point.when = settled.continuing;
        let witness = GuardedReturn {
            point: returned_point,
            output: returned.output,
            positions: settled
                .outgoing
                .into_iter()
                .next()
                .unwrap_or_else(|| ConditionalFact::known(None)),
        };
        if self.state_only && self.calls.is_empty() {
            if let Some((key, inputs)) = &self.state_entry {
                if *key == code.key {
                    engine.check_live_return(state, code, inputs, &witness)?;
                }
            }
        }
        self.emit(
            engine,
            state,
            point,
            EvolvingFlowEvent::Return(witness.clone()),
        )?;
        Ok(witness)
    }
    fn clean(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        point: &EvolvingFlowPoint,
        key: &BodyKey,
        position: &OwnershipPosition,
        when: GuardId,
    ) -> Result<GuardId, ValidationError> {
        let code = self
            .effects
            .get(key)
            .ok_or_else(|| gap("missing saved clean effect graph"))?;
        if code.parameters.len() != 1
            || code.parameters[0].contract.retain
            || !matches!(
                engine.types.get(code.return_type),
                Some(crate::types::Type::Unit)
            )
        {
            return Err(gap("clean must temporarily acquire self and return unit"));
        }
        self.emit(
            engine,
            state,
            point,
            EvolvingFlowEvent::Cleanup {
                key: key.clone(),
                source: position.clone(),
                when,
                completed: false,
            },
        )?;
        state.set_reachable(when).map_err(state_error)?;
        let destination = engine
            .ids
            .fresh_label(LabelOrigin::Temporary(key.declaration));
        let acquired =
            engine.transfer_position_evolving(state, position, destination, code.parameters[0].contract)?;
        for action in acquired.actions {
            self.emit(engine, state, point, EvolvingFlowEvent::Action(action))?;
        }
        let argument = ConditionalFact::known(Some(Operand::Owned(Region::whole(destination))));
        let result = self.invoke(engine, state, point, key, &[argument], None, false, false)?;
        let mut continuing = state.guards.falsehood();
        for returned in result.returns {
            state
                .set_reachable(returned.point.when)
                .map_err(state_error)?;
            for (under, operand) in returned
                .output
                .guarded_values(&mut state.guards, returned.point.when)
                .map_err(guard_error)?
            {
                state.set_reachable(under).map_err(state_error)?;
                let Some(Operand::Owned(region)) = operand else {
                    // A finalization callback has no source expression result.
                    // Its omitted/immutable Unit carries no storage to destroy.
                    continuing = state.guards.or(continuing, under).map_err(guard_error)?;
                    continue;
                };
                let cursor = engine.begin_operation_evolving(
                    state,
                    &Operation::Finalize {
                        source: region.clone(),
                    },
                )?;
                let live = self.drive_operation(engine, state, &returned.point, cursor)?;
                continuing = state.guards.or(continuing, live).map_err(guard_error)?;
            }
        }
        state.set_reachable(continuing).map_err(state_error)?;
        self.emit(
            engine,
            state,
            point,
            EvolvingFlowEvent::Cleanup {
                key: key.clone(),
                source: position.clone(),
                when: continuing,
                completed: true,
            },
        )?;
        Ok(continuing)
    }
    fn run_inner(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        code: &CallableEffects,
        call_node: NodeId,
        base: usize,
    ) -> Result<Execution, FlowError> {
        self.stack.push(code.key.clone());
        let result = self.traverse(engine, state, code, call_node, base);
        self.stack.pop();
        result
    }
    fn traverse(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        code: &CallableEffects,
        call_node: NodeId,
        base: usize,
    ) -> Result<Execution, FlowError> {
        let entry = state.reachable();
        let mut result = Execution {
            returns: vec![],
            continuing: state.guards.falsehood(),
            visited: 0,
        };
        let activation = state.activation();
        let mut agenda = FlowAgenda::new(&code.graph).map_err(|error| FlowError {
            block: code.graph.entry,
            node: Some(code.key.declaration),
            error,
        })?;
        agenda
            .enqueue(
                &mut state.guards,
                activation,
                FlowLocation::Instruction {
                    block: code.graph.entry,
                    instruction: 0,
                },
                entry,
            )
            .map_err(|error| FlowError {
                block: code.graph.entry,
                node: None,
                error,
            })?;
        let mut construction_boundaries: std::collections::BTreeMap<
            (ActivationId, BlockId, usize),
            Vec<StoragePointId>,
        > = Default::default();
        let mut boundaries: std::collections::BTreeMap<
            (ActivationId, BlockId),
            Vec<StoragePointId>,
        > = Default::default();
        let mut incoming: std::collections::BTreeMap<
            (ActivationId, BlockId),
            Vec<(BlockId, GuardId, StoragePointId)>,
        > = Default::default();
        let mut state_boundaries: std::collections::BTreeMap<
            (ActivationId, BlockId, usize),
            Vec<LoopOwnershipState>,
        > = Default::default();
        let mut state_incoming: std::collections::BTreeMap<
            (ActivationId, BlockId),
            Vec<(BlockId, GuardId)>,
        > = Default::default();
        while !agenda.is_empty() {
            let Some((location, when)) = agenda.pop(state.activation()) else {
                return Err(FlowError {
                    block: state.cursor().block,
                    node: None,
                    error: gap(
                        "ownership frontier has only parked parent work in an unsettled child",
                    ),
                });
            };
            state.set_reachable(when).map_err(|error| FlowError {
                block: state.cursor().block,
                node: None,
                error: state_error(error),
            })?;
            let (block, index) = match &location {
                FlowLocation::Instruction { block, instruction } => (*block, Some(*instruction)),
                FlowLocation::Edge { from, .. } => (*from, None),
                FlowLocation::Return { block, .. } | FlowLocation::Terminate { block, .. } => {
                    (*block, None)
                }
            };
            let saved = &code.graph.blocks[block.0];
            let index = index.filter(|&index| index < saved.instructions.len());
            let node = index
                .map(|index| saved.instructions[index].node)
                .or_else(|| code.origins.get(&block).copied())
                .unwrap_or(code.key.declaration);
            let point = self.point(code, state, block, index, node);
            state.set_cursor(InstructionCursor {
                block,
                instruction: index.unwrap_or(saved.instructions.len()),
            });
            let fail = |error| FlowError {
                block,
                node: Some(node),
                error,
            };
            let step = (|| -> Result<(), ValidationError> {
                match location {
                    FlowLocation::Instruction { instruction, .. } => {
                        result.visited += 1;
                        if result.visited > self.max_states {
                            return Err(gap(
                                "ownership state convergence limit exceeded; no proof published",
                            ));
                        }
                        self.emit(engine, state, &point, EvolvingFlowEvent::Before)?;
                        let spawning_scope =
                            saved.instructions.get(instruction).is_some_and(|located| {
                                matches!(located.instruction, FlowInstruction::EnterScope(_))
                            });
                        if agenda.cyclic_block(block)
                            && ((self.record_events && instruction == 0)
                                || (!self.record_events && self.state_only && spawning_scope))
                        {
                            if self.state_only && !self.record_events {
                                let arrivals = state_incoming
                                    .remove(&(point.activation, block))
                                    .unwrap_or_default();
                                let mut cyclic = state.guards.falsehood();
                                for (from, reached) in arrivals {
                                    if agenda.cyclic_edge(from, block) {
                                        cyclic = state
                                            .guards
                                            .or(cyclic, reached)
                                            .map_err(guard_error)?;
                                    }
                                }
                                match state.loop_ownership_state(engine.ids) {
                                    Ok(current) => {
                                        let previous = state_boundaries
                                            .entry((point.activation, block, instruction))
                                            .or_default();
                                        let matching = previous.iter().any(|saved| *saved == current);
                                        if state
                                            .guards
                                            .implies(when, cyclic)
                                            .map_err(guard_error)?
                                            && matching
                                        {
                                            // Close continuing control only: this is not a runtime exit.
                                            let remaining = state.suspended_parents() + 1 - base;
                                            agenda.enqueue(
                                                &mut state.guards,
                                                point.activation,
                                                FlowLocation::Terminate { block, remaining },
                                                when,
                                            )?;
                                            return Ok(());
                                        }
                                        if !matching {
                                            previous.push(current);
                                        }
                                    }
                                    // Decline this closure and keep all current guarded work.
                                    Err(LoopStateError::NeedRelation) => {}
                                    Err(LoopStateError::Invalid(error)) => return Err(error),
                                }
                            } else {
                                let boundary = self
                                    .resources
                                    .last_point()
                                    .ok_or_else(|| gap("cycle has no resource point"))?;
                                let arrivals = incoming
                                    .remove(&(point.activation, block))
                                    .unwrap_or_default();
                                let cyclic = arrivals
                                    .iter()
                                    .filter(|(from, _, _)| agenda.cyclic_edge(*from, block))
                                    .map(|(_, when, _)| *when)
                                    .collect::<Vec<_>>();
                                if state
                                    .guards
                                    .save_proof()
                                    .all_imply_any(&[when], &cyclic)
                                    .map_err(guard_error)?
                                {
                                    if let Some(previous) =
                                        boundaries.get(&(point.activation, block))
                                    {
                                        for &entry in previous.iter().rev() {
                                            let mut equation = self.resources.boundary_equation(
                                                engine,
                                                state,
                                                entry,
                                                boundary,
                                                &self.descriptors,
                                            )?;
                                            if equation.is_none() {
                                                equation =
                                                    self.resources.relational_boundary_equation(
                                                        engine,
                                                        state,
                                                        entry,
                                                        boundary,
                                                        previous[0],
                                                        &self.descriptors,
                                                    )?;
                                            }
                                            if let Some(equation) = equation {
                                                if let Some(dispatch) = &mut self.dispatch {
                                                    dispatch.updates.loops.push(execution::LoopEdge {
                                                        source: point.clone(),
                                                        entry, reentry: boundary,
                                                        incoming: arrivals.iter().map(|(_,_,p)| *p).collect(),
                                                    });
                                                }
                                                self.loop_closures.push(GuardedLoopClosure {
                                                    source: point.clone(),
                                                    equation,
                                                    incoming: arrivals
                                                        .iter()
                                                        .map(|(_, _, point)| *point)
                                                        .collect(),
                                                });
                                                self.emit(
                                                    engine,
                                                    state,
                                                    &point,
                                                    EvolvingFlowEvent::CycleClosed {
                                                        closure: self.loop_closures.len() - 1,
                                                    },
                                                )?;
                                                let remaining =
                                                    state.suspended_parents() + 1 - base;
                                                agenda.enqueue(
                                                    &mut state.guards,
                                                    point.activation,
                                                    FlowLocation::Terminate { block, remaining },
                                                    when,
                                                )?;
                                                return Ok(());
                                            }
                                        }
                                    }
                                }
                                boundaries
                                    .entry((point.activation, block))
                                    .or_default()
                                    .push(boundary);
                            }
                        }
                        if self.record_events
                            && agenda.cyclic_block(block)
                            && saved.instructions.get(instruction).is_some_and(|located| {
                                matches!(
                                    located.instruction,
                                    FlowInstruction::AppendSequence { .. }
                                        | FlowInstruction::Invoke { .. }
                                )
                            })
                        {
                            let boundary = self
                                .resources
                                .last_point()
                                .ok_or_else(|| gap("construction has no resource point"))?;
                            let previous = construction_boundaries
                                .entry((state.call_activation(), block, instruction))
                                .or_default();
                            for &before in previous.iter() {
                                if self.resources.has_persistent_insertion_growth(
                                    engine, state, before, boundary,
                                )? {
                                    return Err(gap(
                                        "repeated sequence insertion requires a finite contents summary; no proof published",
                                    ));
                                }
                            }
                            previous.push(boundary);
                        }
                        if let Some(LocatedInstruction {
                            instruction: FlowInstruction::OpenCapture { source, .. },
                            ..
                        }) = saved.instructions.get(instruction)
                        {
                            self.open_descriptor(engine, state, &point, source)?;
                        }
                        if instruction < saved.instructions.len() {
                            let source = &saved.instructions[instruction].instruction;
                            let parent = state.parent_activation();
                            let (continuing, scope) =
                                self.drive_instruction(engine, state, &point, source)?;
                            self.emit(
                                engine,
                                state,
                                &point,
                                EvolvingFlowEvent::InstructionEnd { continuing },
                            )?;
                            let stopped = state.guards.not(continuing).map_err(guard_error)?;
                            let stopped = state.guards.and(when, stopped).map_err(guard_error)?;
                            if !state.guards.is_false(stopped).map_err(guard_error)? {
                                let remaining = state.suspended_parents() + 1 - base;
                                let stopped_activation = state.activation();
                                agenda.enqueue(
                                    &mut state.guards,
                                    stopped_activation,
                                    FlowLocation::Terminate { block, remaining },
                                    stopped,
                                )?;
                            }
                            let activation = if scope.is_some() {
                                parent.ok_or(ValidationError::RootScopeExit)?
                            } else {
                                state.activation()
                            };
                            agenda.enqueue(
                                &mut state.guards,
                                activation,
                                FlowLocation::Instruction {
                                    block,
                                    instruction: instruction + 1,
                                },
                                continuing,
                            )?;
                        } else {
                            self.terminate_block(
                                engine,
                                state,
                                code,
                                &point,
                                &saved.terminator,
                                &mut agenda,
                                base,
                            )?;
                        }
                    }
                    FlowLocation::Edge {
                        from,
                        target,
                        remaining,
                        carry,
                    } => {
                        if remaining == 0 {
                            self.emit(
                                engine,
                                state,
                                &point,
                                EvolvingFlowEvent::Edge { target, when },
                            )?;
                            let activation = state.activation();
                            if self.state_only {
                                state_incoming
                                    .entry((activation, target))
                                    .or_default()
                                    .push((from, when));
                            }
                            if self.record_events {
                                let witness = self
                                    .resources
                                    .last_point()
                                    .ok_or_else(|| gap("edge has no resource coordinate"))?;
                                incoming
                                    .entry((activation, target))
                                    .or_default()
                                    .push((from, when, witness));
                            }
                            agenda.enqueue(
                                &mut state.guards,
                                activation,
                                FlowLocation::Instruction {
                                    block: target,
                                    instruction: 0,
                                },
                                when,
                            )?;
                        } else {
                            let parent = state
                                .parent_activation()
                                .ok_or(ValidationError::RootScopeExit)?;
                            let (continuing, _) = self.drive_instruction(
                                engine,
                                state,
                                &point,
                                &FlowInstruction::LeaveScope { carry },
                            )?;
                            agenda.enqueue(
                                &mut state.guards,
                                parent,
                                FlowLocation::Edge {
                                    from,
                                    target,
                                    remaining: remaining - 1,
                                    carry,
                                },
                                continuing,
                            )?;
                        }
                    }
                    FlowLocation::Return {
                        remaining, value, ..
                    } => {
                        if remaining == 0 {
                            return Err(gap(
                                "callable exit omitted its parameter-scope settlement",
                            ));
                        }
                        if state.in_call_scope() {
                            if remaining != 1 {
                                return Err(gap("callable exit crosses its caller activation"));
                            }
                            let witness = self.finish_call_return(
                                engine, state, code, &point, call_node, value,
                            )?;
                            result.continuing = state
                                .guards
                                .or(result.continuing, witness.point.when)
                                .map_err(guard_error)?;
                            result.returns.push(witness);
                        } else {
                            let parent = state
                                .parent_activation()
                                .ok_or(ValidationError::RootScopeExit)?;
                            let (continuing, _) = self.drive_instruction(
                                engine,
                                state,
                                &point,
                                &FlowInstruction::LeaveScope { carry: value },
                            )?;
                            agenda.enqueue(
                                &mut state.guards,
                                parent,
                                FlowLocation::Return {
                                    block,
                                    remaining: remaining - 1,
                                    value,
                                },
                                continuing,
                            )?;
                        }
                    }
                    FlowLocation::Terminate { remaining, .. } => {
                        if remaining == 0 {
                            return Ok(());
                        }
                        let activation = state.activation();
                        let parent = state
                            .parent_activation()
                            .ok_or(ValidationError::RootScopeExit)?;
                        let scope = state
                            .settle_child_outputs(
                                &HashSet::new(),
                                &HashSet::new(),
                                state.guards.falsehood(),
                                when,
                            )
                            .map_err(state_error)?;
                        self.emit_bookkeeping(
                            engine,
                            state,
                            &point,
                            EvolvingFlowEvent::Terminated { activation, when },
                        )?;
                        self.emit_bookkeeping(
                            engine,
                            state,
                            &point,
                            EvolvingFlowEvent::Scope(scope),
                        )?;
                        agenda.enqueue(
                            &mut state.guards,
                            parent,
                            FlowLocation::Terminate {
                                block,
                                remaining: remaining - 1,
                            },
                            when,
                        )?;
                    }
                }
                Ok(())
            })();
            step.map_err(fail)?;
        }
        if state.suspended_parents() + 1 != base {
            return Err(FlowError {
                block: code.graph.entry,
                node: Some(code.key.declaration),
                error: gap("saved body left an unsettled activation"),
            });
        }
        state
            .set_reachable(result.continuing)
            .map_err(|error| FlowError {
                block: code.graph.entry,
                node: None,
                error: state_error(error),
            })?;
        Ok(result)
    }
    fn terminate_block(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        _code: &CallableEffects,
        point: &EvolvingFlowPoint,
        terminator: &Terminator,
        agenda: &mut FlowAgenda,
        base: usize,
    ) -> Result<(), ValidationError> {
        let entry = state.reachable();
        let activation = state.activation();
        let mut edges = vec![];
        match terminator {
            Terminator::Jump(edge) => edges.push((entry, edge)),
            Terminator::Branch {
                truth: Truth::True,
                yes,
                ..
            } => edges.push((entry, yes)),
            Terminator::Branch {
                truth: Truth::False,
                no,
                ..
            } => edges.push((entry, no)),
            Terminator::Branch {
                truth: Truth::Unknown,
                yes,
                no,
            } => {
                let test = engine.control_predicate_evolving(state, 0);
                let positive = state.guards.and(entry, test).map_err(guard_error)?;
                let negative = state.guards.not(test).map_err(guard_error)?;
                let negative = state.guards.and(entry, negative).map_err(guard_error)?;
                edges.extend([(positive, yes), (negative, no)]);
            }
            Terminator::Choice(choices) => {
                let mut remaining = entry;
                for (index, edge) in choices.iter().enumerate() {
                    let chosen = if index + 1 == choices.len() {
                        remaining
                    } else {
                        let test = engine.control_predicate_evolving(state, index);
                        state.guards.and(remaining, test).map_err(guard_error)?
                    };
                    edges.push((chosen, edge));
                    let other = state.guards.not(chosen).map_err(guard_error)?;
                    remaining = state.guards.and(remaining, other).map_err(guard_error)?;
                }
            }
            Terminator::TestBoolean { source, yes, no } => {
                let positive = engine.assume_boolean_evolving(state, source, true)?;
                state.set_reachable(entry).map_err(state_error)?;
                let negative = state.guards.not(positive).map_err(guard_error)?;
                let negative = state.guards.and(entry, negative).map_err(guard_error)?;
                edges.extend([(positive, yes), (negative, no)]);
            }
            Terminator::TestEqual {
                source,
                operand,
                negative,
                yes,
                no,
            } => {
                let test = engine.equal_predicate_evolving(state, source, *operand)?;
                let test = if *negative {
                    state.guards.not(test).map_err(guard_error)?
                } else {
                    test
                };
                let positive = state.guards.and(entry, test).map_err(guard_error)?;
                let negative = state.guards.not(test).map_err(guard_error)?;
                let negative = state.guards.and(entry, negative).map_err(guard_error)?;
                edges.extend([(positive, yes), (negative, no)]);
            }
            Terminator::TestAlternative {
                source,
                alternative,
                yes,
                no,
            } => {
                let operands = engine.operand_evolving(state, source)?;
                let mut positive = state.guards.falsehood();
                for (under, operand) in operands
                    .guarded_values(&mut state.guards, entry)
                    .map_err(guard_error)?
                {
                    let Some(Operand::Owned(region)) = operand else {
                        return Err(gap("alternative test requires owned storage"));
                    };
                    state.set_reachable(under).map_err(state_error)?;
                    let resolved = engine.resolve_evolving(state, region, false)?;
                    for (under, position) in resolved
                        .guarded_values(&mut state.guards, under)
                        .map_err(guard_error)?
                    {
                        state.set_reachable(under).map_err(state_error)?;
                        let selected = engine
                            .partition_evolving_alternatives(state, position.as_ref().unwrap())?;
                        let selected = selected
                            .get(alternative)
                            .copied()
                            .unwrap_or(state.guards.falsehood());
                        positive = state.guards.or(positive, selected).map_err(guard_error)?;
                    }
                }
                let negative = state.guards.not(positive).map_err(guard_error)?;
                let negative = state.guards.and(entry, negative).map_err(guard_error)?;
                edges.extend([(positive, yes), (negative, no)]);
            }
            Terminator::Exit { unwind, value } => {
                agenda.enqueue(
                    &mut state.guards,
                    activation,
                    FlowLocation::Return {
                        block: point.block,
                        remaining: *unwind,
                        value: *value,
                    },
                    entry,
                )?;
            }
            Terminator::Halt => {
                let remaining = state.suspended_parents() + 1 - base;
                agenda.enqueue(
                    &mut state.guards,
                    activation,
                    FlowLocation::Terminate {
                        block: point.block,
                        remaining,
                    },
                    entry,
                )?;
            }
        }
        state.set_reachable(entry).map_err(state_error)?;
        for (when, edge) in edges {
            agenda.enqueue(
                &mut state.guards,
                activation,
                FlowLocation::Edge {
                    from: point.block,
                    target: edge.target,
                    remaining: edge.unwind,
                    carry: edge.carry,
                },
                when,
            )?;
        }
        Ok(())
    }
}
