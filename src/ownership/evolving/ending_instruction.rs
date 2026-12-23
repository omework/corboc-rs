//! Cleanup instructions drive the common cursors, without trial states. Pending
//! work contains evaluated operands/guards, not before/after ownership maps.
use super::access::{guard_error, invalid};
use super::*;
use std::collections::VecDeque;

#[derive(Debug)]
pub enum EndingInstructionEvent {
    Effect(FinalizationEvent),
    Done { continuing: GuardId },
}
#[derive(Debug)]
pub struct EvolvingEndingInstruction {
    settlement: Option<EvolvingSettlement>,
    operation: Option<EvolvingOperation>,
    tasks: VecDeque<(GuardId, Operation)>,
    clearing: Vec<SlotId>,
    prune_selections: bool,
    live: GuardId,
    executing: GuardId,
    completed: bool,
}
impl EvolvingEndingInstruction {
    pub(super) fn for_operations(live: GuardId, tasks: VecDeque<(GuardId, Operation)>) -> Self {
        Self {
            settlement: None,
            operation: None,
            tasks,
            clearing: vec![],
            prune_selections: false,
            live,
            executing: live,
            completed: false,
        }
    }

    pub fn resume(
        &mut self,
        state: &mut EvolvingScopeState,
        continuing: GuardId,
    ) -> Result<(), ValidationError> {
        if let Some(cursor) = &mut self.settlement {
            return cursor.resume(state, continuing);
        }
        if let Some(cursor) = &mut self.operation {
            return cursor.resume(state, continuing);
        }
        Err(ValidationError::ImplementationGap(
            "cleanup instruction has no suspended effect".into(),
        ))
    }
    pub fn next(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        effects: &EffectTable,
    ) -> Result<EndingInstructionEvent, ValidationError> {
        if self.completed {
            return Err(ValidationError::ImplementationGap(
                "cleanup instruction is already complete".into(),
            ));
        }
        loop {
            if let Some(cursor) = &mut self.settlement {
                match cursor.next(engine, state, effects)? {
                    SettlementEvent::Effect(event) => {
                        return Ok(EndingInstructionEvent::Effect(event));
                    }
                    SettlementEvent::Done { continuing, .. } => {
                        self.live = continuing;
                        self.settlement = None;
                    }
                }
                continue;
            }
            if let Some(cursor) = &mut self.operation {
                match cursor.next(engine, state, effects)? {
                    OperationEvent::Effect(event) => {
                        return Ok(EndingInstructionEvent::Effect(event));
                    }
                    OperationEvent::Done { continuing, .. } => {
                        let outside = state.guards.not(self.executing).map_err(guard_error)?;
                        let outside = state.guards.and(self.live, outside).map_err(guard_error)?;
                        self.live = state.guards.or(outside, continuing).map_err(guard_error)?;
                        self.operation = None;
                    }
                }
                continue;
            }
            if let Some((when, operation)) = self.tasks.pop_front() {
                let when = state.guards.and(when, self.live).map_err(guard_error)?;
                if state.guards.is_false(when).map_err(guard_error)? {
                    continue;
                }
                state.set_reachable(when).map_err(invalid)?;
                self.executing = when;
                self.operation = Some(engine.begin_operation_evolving(state, &operation)?);
                continue;
            }
            state.set_reachable(self.live).map_err(invalid)?;
            for slot in &self.clearing {
                state.bind_slot(*slot, None).map_err(invalid)?;
            }
            if self.prune_selections {
                engine.prune_selections_evolving(state)?;
            }
            self.completed = true;
            return Ok(EndingInstructionEvent::Done {
                continuing: self.live,
            });
        }
    }
}
impl Engine<'_> {
    pub fn ending_memberships_evolving(
        &self,
        state: &mut EvolvingScopeState,
        slots: &[SlotId],
    ) -> Result<HashMap<OwnerId, GuardId>, ValidationError> {
        let when = state.reachable();
        let mut ending = HashMap::new();
        for &slot in slots {
            let Some(values) = state.slot(slot).cloned() else {
                continue;
            };
            for (under, value) in values
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let SlotValue::Owned(label) = value else {
                    continue;
                };
                let Some(bindings) = state.binding(*label).cloned() else {
                    continue;
                };
                for (under, binding) in bindings
                    .guarded_values(&mut state.guards, under)
                    .map_err(guard_error)?
                {
                    let EncounteredBinding::Position { position, .. } = binding else {
                        continue;
                    };
                    if self.ids.owner_label(position.owner) != Some(*label) {
                        return Err(ValidationError::InvalidLink(position.clone()));
                    }
                    let present = state.position_present_when(position).map_err(invalid)?;
                    let under = state.guards.and(under, present).map_err(guard_error)?;
                    let old = ending
                        .entry(position.owner)
                        .or_insert(state.guards.falsehood());
                    *old = state.guards.or(*old, under).map_err(guard_error)?;
                }
            }
        }
        Ok(ending)
    }

    pub fn begin_ending_instruction_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        instruction: &FlowInstruction,
    ) -> Result<Option<EvolvingEndingInstruction>, ValidationError> {
        if !matches!(
            instruction,
            FlowInstruction::Finalize(_) | FlowInstruction::Finish { .. }
        ) {
            return Ok(None);
        }
        self.evolving_transaction(state, |engine, state| {
            let live = state.reachable();
            let mut cursor = EvolvingEndingInstruction {
                settlement: None,
                operation: None,
                tasks: VecDeque::new(),
                clearing: vec![],
                prune_selections: false,
                live,
                executing: live,
                completed: false,
            };
            match instruction {
                FlowInstruction::Finalize(source) => {
                    let values = engine.operand_evolving(state, source)?;
                    for (under, value) in values
                        .guarded_values(&mut state.guards, live)
                        .map_err(guard_error)?
                    {
                        if let Some(Operand::Owned(region)) = value {
                            cursor.tasks.push_back((
                                under,
                                Operation::Finalize {
                                    source: region.clone(),
                                },
                            ));
                        }
                    }
                    cursor.clearing.push(source.slot);
                }
                FlowInstruction::Finish { slots, survivors } => {
                    cursor.prune_selections = true;
                    let ending = engine.ending_memberships_evolving(state, slots)?;
                    let mut outgoing = vec![];
                    for source in survivors {
                        let operands = engine.operand_evolving(state, source)?;
                        let mut positions = ConditionalFact::known(None);
                        for (under, value) in operands
                            .guarded_values(&mut state.guards, live)
                            .map_err(guard_error)?
                        {
                            state.set_reachable(under).map_err(invalid)?;
                            if let Some(Operand::Owned(region)) = value {
                                let resolved = engine.resolve_evolving(state, region, false)?;
                                positions = ConditionalFact::select(
                                    &state.guards,
                                    under,
                                    &resolved,
                                    &positions,
                                )
                                .map_err(guard_error)?;
                            }
                        }
                        outgoing.push(positions);
                    }
                    state.set_reachable(live).map_err(invalid)?;
                    cursor.settlement =
                        Some(engine.begin_finish_memberships_evolving(state, ending, outgoing)?);
                    cursor.clearing = slots.clone();
                }
                _ => unreachable!("cleanup instruction selected above"),
            }
            Ok(Some(cursor))
        })
    }
}
