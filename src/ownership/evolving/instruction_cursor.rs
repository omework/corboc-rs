//! Continuations for the existing flow instruction vocabulary. Pending work
//! holds evaluated resource fields and cursors, never a draft ownership state.
use super::access::{guard_error, invalid};
use super::*;
use std::collections::{BTreeMap, VecDeque};

#[derive(Debug)]
pub enum InstructionRequest {
    Call {
        key: crate::body_typer::BodyKey,
        arguments: Vec<ConditionalFact<Option<Operand>>>,
        descriptor: Option<ConditionalFact<Option<Operand>>>,
        output: SlotId,
    },
    Suspension {
        when: GuardId,
    },
}
#[derive(Debug)]
struct Waiting {
    request: Option<InstructionRequest>,
    activation: ActivationId,
    when: GuardId,
    output: Option<SlotId>,
    suspension: bool,
    issued: bool,
    completed: bool,
}
impl Waiting {
    fn resume(
        &mut self,
        state: &mut EvolvingScopeState,
        continuing: GuardId,
    ) -> Result<(), ValidationError> {
        if !self.issued
            || self.completed
            || state.activation() != self.activation
            || !state
                .guards
                .implies(continuing, self.when)
                .map_err(guard_error)?
            || (self.suspension && continuing != self.when)
        {
            return Err(ValidationError::ImplementationGap(
                "instruction request did not resume its calling activation/guard".into(),
            ));
        }
        if !state.guards.is_false(continuing).map_err(guard_error)? {
            if let Some(slot) = self.output {
                let values = state.slot(slot).cloned().ok_or_else(|| {
                    ValidationError::ImplementationGap(
                        "call returned without binding its output".into(),
                    )
                })?;
                let present = values
                    .predicate(&mut state.guards, |value| *value != SlotValue::Vacant)
                    .map_err(guard_error)?;
                if !state
                    .guards
                    .implies(continuing, present)
                    .map_err(guard_error)?
                {
                    return Err(ValidationError::ImplementationGap(
                        "call output is absent on a returning guard".into(),
                    ));
                }
            }
        }
        state.set_reachable(continuing).map_err(invalid)?;
        self.completed = true;
        Ok(())
    }
}

#[derive(Debug)]
enum Work {
    Request(Waiting),
    FinishCall {
        ending: HashMap<OwnerId, GuardId>,
        slots: Vec<SlotId>,
        output: SlotId,
    },
    ClearSlots(Vec<SlotId>),
    Emit(VecDeque<EvolvingAction>),
    Operation(EvolvingOperation),
    Ending(EvolvingEndingInstruction),
    Settlement(EvolvingSettlement),
    FinalizeRegions(ConditionalFact<Option<Region>>),
    Bind {
        slot: SlotId,
        origin: LabelOrigin,
        value: ValueInit,
    },
    BindSlots(Vec<(SlotId, LabelId)>),
    BindValues(Vec<(SlotId, ConditionalFact<SlotValue>)>),
    Relocate {
        slot: SlotId,
        origins: ConditionalFact<Option<ActivationId>>,
    },
}
#[derive(Debug)]
pub struct EvolvingInstruction {
    work: VecDeque<Work>,
    live: GuardId,
    completed: bool,
    scope: Option<ScopeSettlement>,
}
#[derive(Debug)]
pub enum InstructionEvent {
    Effect(FinalizationEvent),
    Request(InstructionRequest),
    Done {
        continuing: GuardId,
        scope: Option<ScopeSettlement>,
    },
}
impl EvolvingInstruction {
    pub fn resume(
        &mut self,
        state: &mut EvolvingScopeState,
        continuing: GuardId,
    ) -> Result<(), ValidationError> {
        match self.work.front_mut() {
            Some(Work::Request(wait)) => {
                wait.resume(state, continuing)?;
                self.live = continuing;
                Ok(())
            }
            Some(Work::Operation(c)) => c.resume(state, continuing),
            Some(Work::Ending(c)) => c.resume(state, continuing),
            Some(Work::Settlement(c)) => c.resume(state, continuing),
            _ => Err(ValidationError::ImplementationGap(
                "instruction has no suspended effect".into(),
            )),
        }
    }
    pub fn next(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        effects: &EffectTable,
    ) -> Result<InstructionEvent, ValidationError> {
        if self.completed {
            return Err(ValidationError::ImplementationGap(
                "instruction is already complete".into(),
            ));
        }
        loop {
            let Some(work) = self.work.front_mut() else {
                if self.scope.is_none() {
                    state.set_reachable(self.live).map_err(invalid)?;
                }
                self.completed = true;
                return Ok(InstructionEvent::Done {
                    continuing: self.live,
                    scope: self.scope.take(),
                });
            };
            match work {
                Work::Request(wait) => {
                    if !wait.completed {
                        if let Some(request) = wait.request.take() {
                            wait.issued = true;
                            return Ok(InstructionEvent::Request(request));
                        }
                        return Err(ValidationError::ImplementationGap(
                            "instruction request has not resumed".into(),
                        ));
                    }
                }
                Work::FinishCall {
                    ending,
                    slots,
                    output,
                } => {
                    state.set_reachable(self.live).map_err(invalid)?;
                    let operands = engine.operand_evolving(state, &Place::whole(*output))?;
                    let mut positions = ConditionalFact::known(None);
                    for (under, operand) in operands
                        .guarded_values(&mut state.guards, self.live)
                        .map_err(guard_error)?
                    {
                        if let Some(Operand::Owned(region)) = operand {
                            state.set_reachable(under).map_err(invalid)?;
                            let selected = engine.resolve_evolving(state, region, false)?;
                            positions = ConditionalFact::select(
                                &state.guards,
                                under,
                                &selected,
                                &positions,
                            )
                            .map_err(guard_error)?;
                        }
                    }
                    state.set_reachable(self.live).map_err(invalid)?;
                    let settlement = engine.begin_finish_memberships_evolving(
                        state,
                        ending.clone(),
                        vec![positions],
                    )?;
                    let clearing = slots.clone();
                    self.work.pop_front();
                    self.work.push_front(Work::ClearSlots(clearing));
                    self.work.push_front(Work::Settlement(settlement));
                    continue;
                }
                Work::ClearSlots(slots) => {
                    state.set_reachable(self.live).map_err(invalid)?;
                    for &slot in slots.iter() {
                        state.bind_slot(slot, None).map_err(invalid)?;
                    }
                }
                Work::Emit(actions) => {
                    if let Some(action) = actions.pop_front() {
                        return Ok(InstructionEvent::Effect(FinalizationEvent::Action(action)));
                    }
                }
                Work::Operation(cursor) => match cursor.next(engine, state, effects)? {
                    OperationEvent::Effect(event) => return Ok(InstructionEvent::Effect(event)),
                    OperationEvent::Done { continuing, .. } => self.live = continuing,
                },
                Work::Ending(cursor) => match cursor.next(engine, state, effects)? {
                    EndingInstructionEvent::Effect(event) => {
                        return Ok(InstructionEvent::Effect(event));
                    }
                    EndingInstructionEvent::Done { continuing } => self.live = continuing,
                },
                Work::Settlement(cursor) => match cursor.next(engine, state, effects)? {
                    SettlementEvent::Effect(event) => return Ok(InstructionEvent::Effect(event)),
                    SettlementEvent::Done {
                        continuing, scope, ..
                    } => {
                        self.live = continuing;
                        self.scope = scope;
                    }
                },
                Work::FinalizeRegions(regions) => {
                    state.set_reachable(self.live).map_err(invalid)?;
                    // A staged constant exists only on its own source guard.
                    let exists = regions
                        .predicate(&mut state.guards, Option::is_some)
                        .map_err(guard_error)?;
                    let when = state.guards.and(self.live, exists).map_err(guard_error)?;
                    if !state.guards.is_false(when).map_err(guard_error)? {
                        let mut tasks = VecDeque::new();
                        for (under, region) in regions
                            .guarded_values(&mut state.guards, when)
                            .map_err(guard_error)?
                        {
                            tasks.push_back((
                                under,
                                Operation::Finalize {
                                    source: region.as_ref().unwrap().clone(),
                                },
                            ));
                        }
                        *work = Work::Ending(EvolvingEndingInstruction::for_operations(
                            self.live, tasks,
                        ));
                        continue;
                    }
                }
                Work::Bind {
                    slot,
                    origin,
                    value,
                } => {
                    state.set_reachable(self.live).map_err(invalid)?;
                    let result = engine.bind_value_evolving(state, *slot, *origin, value)?;
                    *work = Work::Emit(result.actions.into());
                    continue;
                }
                Work::BindSlots(bindings) => {
                    state.set_reachable(self.live).map_err(invalid)?;
                    for &(slot, label) in bindings.iter() {
                        state.bind_slot(slot, Some(label)).map_err(invalid)?;
                    }
                }
                Work::BindValues(bindings) => {
                    state.set_reachable(self.live).map_err(invalid)?;
                    for (slot, values) in bindings {
                        for (under, value) in values
                            .guarded_values(&mut state.guards, self.live)
                            .map_err(guard_error)?
                        {
                            state.set_reachable(under).map_err(invalid)?;
                            state
                                .bind_slot_value(*slot, value.clone())
                                .map_err(invalid)?;
                        }
                    }
                    state.set_reachable(self.live).map_err(invalid)?;
                }
                Work::Relocate { slot, origins } => {
                    state.set_reachable(self.live).map_err(invalid)?;
                    let sources = engine.owned_regions_evolving(state, &Place::whole(*slot))?;
                    let mut actions = vec![];
                    for (under, origin) in origins
                        .guarded_values(&mut state.guards, self.live)
                        .map_err(guard_error)?
                    {
                        let origin = origin.ok_or(ValidationError::UnresolvedExit)?;
                        if origin == state.activation() {
                            continue;
                        }
                        for (under, source) in sources
                            .guarded_values(&mut state.guards, under)
                            .map_err(guard_error)?
                        {
                            state.set_reachable(under).map_err(invalid)?;
                            actions.extend(
                                engine
                                    .relocate_evolving(state, source.as_ref().unwrap(), origin)?
                                    .actions,
                            );
                        }
                    }
                    state.set_reachable(self.live).map_err(invalid)?;
                    *work = Work::Emit(actions.into());
                    continue;
                }
            }
            self.work.pop_front();
        }
    }
}
impl Engine<'_> {
    pub fn begin_instruction_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        instruction: &FlowInstruction,
    ) -> Result<Option<EvolvingInstruction>, ValidationError> {
        self.begin_instruction_with_rhs_evolving(state, instruction, None, false)
    }

    pub(in crate::ownership) fn begin_instruction_with_rhs_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        instruction: &FlowInstruction,
        rhs: Option<&PreparedRhsMutation>,
        selection_parent: bool,
    ) -> Result<Option<EvolvingInstruction>, ValidationError> {
        let immediate = match instruction {
            FlowInstruction::Bind {
                slot,
                origin,
                value,
            } if selection_parent => {
                Some(self.bind_argument_evolving(state, *slot, *origin, value, true)?)
            }
            _ => self.immediate_instruction_evolving(state, instruction)?,
        };
        if let Some(result) = immediate {
            return Ok(Some(EvolvingInstruction {
                work: VecDeque::from([Work::Emit(result.actions.into())]),
                live: state.reachable(),
                completed: false,
                scope: None,
            }));
        }
        if let Some(ending) = self.begin_ending_instruction_evolving(state, instruction)? {
            return Ok(Some(EvolvingInstruction {
                work: VecDeque::from([Work::Ending(ending)]),
                live: state.reachable(),
                completed: false,
                scope: None,
            }));
        }
        self.evolving_transaction(state, |engine, state| {
            let live = state.reachable();
            let mut work = VecDeque::new();
            match instruction {
                FlowInstruction::Capture {
                    ty,
                    operands,
                    output,
                    origin,
                } => {
                    engine.vacant_evolving_slot(state, *output)?;
                    let mut fields = BTreeMap::new();
                    for (index, source) in operands.iter().enumerate() {
                        fields.insert(
                            Component::Index(index as u64),
                            engine.operand_evolving(state, source)?,
                        );
                    }
                    let label = engine.ids.fresh_label(*origin);
                    let result = engine
                        .compose_evolving_stored_operands(state, label, *ty, &fields, true)?;
                    state.bind_slot(*output, Some(label)).map_err(invalid)?;
                    work.push_back(Work::Emit(result.actions.into()));
                }
                FlowInstruction::OpenCapture {
                    source,
                    outputs,
                    origin,
                } => {
                    let source = engine.owned_regions_evolving(state, source)?;
                    let positions = engine.resolve_evolving_regions(state, &source, false)?;
                    for (under, position) in positions
                        .guarded_values(&mut state.guards, live)
                        .map_err(guard_error)?
                    {
                        let position = position.as_ref().unwrap();
                        for field in state.structural_fields(position) {
                            if let StructuralField::StoredConstant(Component::Index(index)) = field
                            {
                                if index >= outputs.len() as u64 {
                                    let values = state.structural(
                                        position,
                                        StructuralField::StoredConstant(Component::Index(index)),
                                    );
                                    let present = values
                                        .predicate(&mut state.guards, |value| {
                                            matches!(value, StructuralValue::Constant(Some(_)))
                                        })
                                        .map_err(guard_error)?;
                                    let present =
                                        state.guards.and(under, present).map_err(guard_error)?;
                                    if !state.guards.is_false(present).map_err(guard_error)? {
                                        return Err(ValidationError::ImplementationGap(
                                            "capture output arity omits a stored constant".into(),
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    let mut destinations = BTreeMap::new();
                    let mut bindings = vec![];
                    for (index, &slot) in outputs.iter().enumerate() {
                        engine.vacant_evolving_slot(state, slot)?;
                        let component = Component::Index(index as u64);
                        let mut constants = ConditionalFact::known(None);
                        for (under, position) in positions
                            .guarded_values(&mut state.guards, live)
                            .map_err(guard_error)?
                        {
                            let values = state
                                .structural(
                                    position.as_ref().unwrap(),
                                    StructuralField::StoredConstant(component),
                                )
                                .map(|value| match value {
                                    StructuralValue::Constant(value) => *value,
                                    _ => None,
                                });
                            constants =
                                ConditionalFact::select(&state.guards, under, &values, &constants)
                                    .map_err(guard_error)?;
                        }
                        let immutable = constants
                            .predicate(&mut state.guards, Option::is_some)
                            .map_err(guard_error)?;
                        let mutable = state.guards.not(immutable).map_err(guard_error)?;
                        let mutable = state.guards.and(live, mutable).map_err(guard_error)?;
                        let mut values = constants.map(|value| {
                            value.map(SlotValue::Constant).unwrap_or(SlotValue::Vacant)
                        });
                        if !state.guards.is_false(mutable).map_err(guard_error)? {
                            let label = engine.ids.fresh_label(*origin);
                            destinations.insert(
                                component,
                                ConditionalFact::select(
                                    &state.guards,
                                    mutable,
                                    &ConditionalFact::known(Some(label)),
                                    &ConditionalFact::known(None),
                                )
                                .map_err(guard_error)?,
                            );
                            values = ConditionalFact::select(
                                &state.guards,
                                mutable,
                                &ConditionalFact::known(SlotValue::Owned(label)),
                                &values,
                            )
                            .map_err(guard_error)?;
                        }
                        bindings.push((slot, values));
                    }
                    work.push_back(Work::Operation(EvolvingOperation::unpack(
                        engine.begin_unpack_selection_evolving(state, &source, &destinations)?,
                    )));
                    work.push_back(Work::BindValues(bindings));
                }
                FlowInstruction::Assign {
                    target,
                    source,
                    effect,
                    acquired,
                } => {
                    let targets = engine.owned_regions_evolving(state, target)?;
                    let targets = targets.map(|target| {
                        target.as_ref().map(|target| {
                            if *acquired {
                                AssignmentTarget::Acquired(target.clone())
                            } else {
                                AssignmentTarget::Position(target.clone())
                            }
                        })
                    });
                    let operands = engine.operand_evolving(state, source)?;
                    let mut sources = ConditionalFact::known(None);
                    let mut temporaries = ConditionalFact::known(None);
                    let mut actions = vec![];
                    for (under, source) in operands
                        .guarded_values(&mut state.guards, live)
                        .map_err(guard_error)?
                    {
                        state.set_reachable(under).map_err(invalid)?;
                        let region = match source.as_ref().unwrap() {
                            Operand::Owned(region) => region.clone(),
                            Operand::Constant(value) => {
                                engine.check_constant_assignment(*value, *effect)?;
                                let temporary = engine.ids.fresh_label(LabelOrigin::Temporary(
                                    crate::ast::NodeId::new(0),
                                ));
                                actions.extend(
                                    engine
                                        .materialize_evolving(
                                            state,
                                            *value,
                                            temporary,
                                            &ValueShape::leaf(value.ty),
                                        )?
                                        .actions,
                                );
                                let region = Region::whole(temporary);
                                temporaries = ConditionalFact::select(
                                    &state.guards,
                                    under,
                                    &ConditionalFact::known(Some(region.clone())),
                                    &temporaries,
                                )
                                .map_err(guard_error)?;
                                region
                            }
                        };
                        sources = ConditionalFact::select(
                            &state.guards,
                            under,
                            &ConditionalFact::known(Some(region)),
                            &sources,
                        )
                        .map_err(guard_error)?;
                    }
                    state.set_reachable(live).map_err(invalid)?;
                    let cursor = if let Some(rhs) = rhs {
                        engine.begin_prepared_assignment_fields_evolving(
                            state, &targets, &sources, *effect, rhs,
                        )?
                    } else {
                        engine
                            .begin_assignment_fields_evolving(state, &targets, &sources, *effect)?
                    };
                    work.push_back(Work::Emit(actions.into()));
                    work.push_back(Work::Operation(EvolvingOperation::assignment(cursor)));
                    work.push_back(Work::FinalizeRegions(temporaries));
                }
                FlowInstruction::Replace { target, source } => {
                    let target = engine.owned_regions_evolving(state, target)?;
                    let source = engine.owned_regions_evolving(state, source)?;
                    work.push_back(Work::Operation(EvolvingOperation::assignment(
                        engine.begin_replacement_fields_evolving(state, &target, &source)?,
                    )));
                }
                FlowInstruction::Unpack { source, components } => {
                    let source = engine.owned_regions_evolving(state, source)?;
                    let mut destinations = BTreeMap::new();
                    let mut bindings = vec![];
                    for &(component, slot, origin) in components {
                        engine.vacant_evolving_slot(state, slot)?;
                        let label = engine.ids.fresh_label(origin);
                        if destinations.insert(component, label).is_some() {
                            return Err(ValidationError::ImplementationGap(
                                "duplicate unpack component".into(),
                            ));
                        }
                        bindings.push((slot, label));
                    }
                    work.push_back(Work::Operation(EvolvingOperation::unpack(
                        engine.begin_unpack_fields_evolving(state, &source, &destinations)?,
                    )));
                    work.push_back(Work::BindSlots(bindings));
                }
                FlowInstruction::AppendSequence {
                    sequence,
                    item,
                    selection,
                } => {
                    let sequence = engine.owned_regions_evolving(state, sequence)?;
                    let item = engine.owned_regions_evolving(state, item)?;
                    let selection = engine.ids.fresh_selection(*selection);
                    work.push_back(Work::Operation(EvolvingOperation::insertion(
                        engine
                            .begin_insertion_fields_evolving(state, &sequence, &item, selection)?,
                    )));
                }
                FlowInstruction::Rebind {
                    slot,
                    origin,
                    value,
                } => {
                    let source = engine.owned_regions_evolving(state, &Place::whole(*slot))?;
                    let positions = engine.resolve_evolving_regions(state, &source, false)?;
                    let origins = positions.map(|position| {
                        position
                            .as_ref()
                            .and_then(|position| state.owner_activation(position.owner))
                    });
                    let cursor = engine
                        .begin_ending_instruction_evolving(
                            state,
                            &FlowInstruction::Finalize(Place::whole(*slot)),
                        )?
                        .unwrap();
                    work.push_back(Work::Ending(cursor));
                    work.push_back(Work::Bind {
                        slot: *slot,
                        origin: *origin,
                        value: value.clone(),
                    });
                    work.push_back(Work::Relocate {
                        slot: *slot,
                        origins,
                    });
                }
                FlowInstruction::LeaveScope { carry } => work.push_back(Work::Settlement(
                    engine.begin_leave_instruction_evolving(state, *carry)?,
                )),
                FlowInstruction::Invoke {
                    callee,
                    arguments,
                    descriptor,
                    output,
                    cleanup,
                } => {
                    engine.vacant_evolving_slot(state, *output)?;
                    let mut actuals = vec![];
                    for argument in arguments {
                        actuals.push(engine.operand_evolving(state, argument)?);
                    }
                    let descriptor = descriptor
                        .as_ref()
                        .map(|source| engine.operand_evolving(state, source))
                        .transpose()?;
                    let ending = engine.ending_memberships_evolving(state, cleanup)?;
                    work.push_back(Work::Request(Waiting {
                        request: Some(InstructionRequest::Call {
                            key: callee.clone(),
                            arguments: actuals,
                            descriptor,
                            output: *output,
                        }),
                        activation: state.activation(),
                        when: live,
                        output: Some(*output),
                        suspension: false,
                        issued: false,
                        completed: false,
                    }));
                    work.push_back(Work::FinishCall {
                        ending,
                        slots: cleanup.clone(),
                        output: *output,
                    });
                }
                FlowInstruction::Suspend => work.push_back(Work::Request(Waiting {
                    request: Some(InstructionRequest::Suspension { when: live }),
                    activation: state.activation(),
                    when: live,
                    output: None,
                    suspension: true,
                    issued: false,
                    completed: false,
                })),
                _ => {
                    return Err(ValidationError::ImplementationGap(
                        "immediate instruction was not dispatched".into(),
                    ));
                }
            }
            Ok(Some(EvolvingInstruction {
                work,
                live,
                completed: false,
                scope: None,
            }))
        })
    }
    pub(super) fn vacant_evolving_slot(
        &self,
        state: &mut EvolvingScopeState,
        slot: SlotId,
    ) -> Result<(), ValidationError> {
        if let Some(values) = state.slot(slot).cloned() {
            let empty = values
                .predicate(&mut state.guards, |value| *value == SlotValue::Vacant)
                .map_err(guard_error)?;
            if !state
                .guards
                .implies(state.reachable(), empty)
                .map_err(guard_error)?
            {
                return Err(ValidationError::ImplementationGap(
                    "destination slot is live".into(),
                ));
            }
        }
        Ok(())
    }
}
