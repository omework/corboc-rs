//! Dependency-driven exits over the evolving ledger. A continuation stores
//! only its pending effect, ending identities and guards, never an environment.
use super::access::{guard_error, invalid};
use super::*;
use std::collections::VecDeque;

#[derive(Debug)]
enum Ending {
    Owners(HashMap<OwnerId, GuardId>),
    Activation(ActivationId),
}
#[derive(Debug)]
pub enum SettlementEvent {
    Effect(FinalizationEvent),
    Done {
        outgoing: Vec<ConditionalFact<Option<OwnershipPosition>>>,
        continuing: GuardId,
        scope: Option<ScopeSettlement>,
    },
}
#[derive(Debug)]
pub struct EvolvingSettlement {
    ending: Ending,
    outgoing: Vec<ConditionalFact<Option<OwnershipPosition>>>,
    pub(super) actions: VecDeque<EvolvingAction>,
    finalizer: Option<EvolvingFinalization>,
    finalizing: GuardId,
    entry: GuardId,
    live: GuardId,
    scope_exports: Option<HashSet<LabelId>>,
    scope_slots: HashSet<SlotId>,
    completed: bool,
}
impl EvolvingSettlement {
    pub fn resume(
        &mut self,
        state: &mut EvolvingScopeState,
        continuing: GuardId,
    ) -> Result<(), ValidationError> {
        self.finalizer
            .as_mut()
            .ok_or_else(|| {
                ValidationError::ImplementationGap("settlement has no suspended finalizer".into())
            })?
            .resume(state, continuing)
    }

    pub fn next(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        effects: &EffectTable,
    ) -> Result<SettlementEvent, ValidationError> {
        if self.completed {
            return Err(ValidationError::ImplementationGap(
                "settlement is already complete".into(),
            ));
        }
        loop {
            if let Some(action) = self.actions.pop_front() {
                return Ok(SettlementEvent::Effect(FinalizationEvent::Action(action)));
            }
            if let Some(cursor) = &mut self.finalizer {
                match cursor.next(engine, state, effects)? {
                    FinalizationEvent::Done { continuing } => {
                        let outside = state.guards.not(self.finalizing).map_err(guard_error)?;
                        let outside = state.guards.and(self.live, outside).map_err(guard_error)?;
                        self.live = state.guards.or(outside, continuing).map_err(guard_error)?;
                        self.finalizer = None;
                    }
                    event => return Ok(SettlementEvent::Effect(event)),
                }
                continue;
            }
            state.set_reachable(self.live).map_err(invalid)?;
            let ending = match &self.ending {
                Ending::Owners(owners) => owners.clone(),
                // Cleanup may create new possessions in the ending activation.
                // Query current creation identities again after its effects.
                Ending::Activation(activation) => state
                    .by_activation
                    .get(activation)
                    .into_iter()
                    .flatten()
                    .map(|&owner| (owner, self.live))
                    .collect(),
            };
            #[cfg(test)]
            if let Ending::Activation(active) = self.ending {
                let scanned: HashSet<_> = state
                    .owner_origins
                    .iter()
                    .filter_map(|(&owner, &origin)| (origin == active).then_some(owner))
                    .collect();
                assert_eq!(scanned, ending.keys().copied().collect());
            }
            self.actions
                .extend(engine.rebase_evolving_survivor_memberships(
                    state,
                    &ending,
                    &self.outgoing,
                )?);
            if !self.actions.is_empty() {
                continue;
            }
            let mut candidates = vec![];
            let mut pending = state.guards.falsehood();
            let labels = state.labels_for(ending.keys().copied());
            #[cfg(test)]
            for label in state.encountered_labels() {
                let binding = state.binding(label).unwrap();
                if binding.values().iter().any(|b| matches!(b, EncounteredBinding::Position{position,..} if ending.contains_key(&position.owner))) {
                    assert!(labels.contains(&label), "missing ending label {label:?}");
                }
            }
            for label in labels {
                let binding = state.binding(label).unwrap().clone();
                for (under, value) in binding
                    .guarded_values(&mut state.guards, self.live)
                    .map_err(guard_error)?
                {
                    let EncounteredBinding::Position { position, .. } = value else {
                        continue;
                    };
                    let ends = ending
                        .get(&position.owner)
                        .copied()
                        .unwrap_or(state.guards.falsehood());
                    let under = state.guards.and(under, ends).map_err(guard_error)?;
                    if state.guards.is_false(under).map_err(guard_error)? {
                        continue;
                    }
                    let present = state.position_present_when(position).map_err(invalid)?;
                    let under = state.guards.and(under, present).map_err(guard_error)?;
                    pending = state.guards.or(pending, under).map_err(guard_error)?;
                    if state.guards.is_false(under).map_err(guard_error)? {
                        continue;
                    }
                    let ready = engine.evolving_settlement_ready_when(state, position)?;
                    let ready = state.guards.and(under, ready).map_err(guard_error)?;
                    if !state.guards.is_false(ready).map_err(guard_error)? {
                        candidates.push((position.clone(), ready));
                    }
                }
            }
            candidates.sort_by_key(|(p, _)| std::cmp::Reverse(p.owner));
            if let Some((position, when)) = candidates.into_iter().next() {
                state.set_reachable(when).map_err(invalid)?;
                self.finalizing = when;
                self.finalizer = Some(engine.finalization_of_evolving_positions(
                    state,
                    &ConditionalFact::known(Some(position)),
                )?);
                continue;
            }
            if !state.guards.is_false(pending).map_err(guard_error)? {
                return Err(ValidationError::UnresolvedExit);
            }
            for link in
                engine.evolving_relationships(state, ending.keys().copied(), LinkRole::Target)?
            {
                for (under, target) in link
                    .predecessor
                    .guarded_values(&mut state.guards, link.when)
                    .map_err(guard_error)?
                {
                    if let ConditionalTop::Owner(target) = target {
                        let ends = ending
                            .get(&target.owner)
                            .copied()
                            .unwrap_or(state.guards.falsehood());
                        let under = state.guards.and(under, ends).map_err(guard_error)?;
                        if !state.guards.is_false(under).map_err(guard_error)? {
                            return Err(ValidationError::DanglingTarget(target.clone()));
                        }
                    }
                }
            }
            let scope = if let Some(exports) = &self.scope_exports {
                engine.prune_ending_scope_projections_evolving(state)?;
                let stopped = state.guards.not(self.live).map_err(guard_error)?;
                let stopped = state.guards.and(self.entry, stopped).map_err(guard_error)?;
                state.set_reachable(self.entry).map_err(invalid)?;
                Some(
                    state
                        .settle_child_outputs(exports, &self.scope_slots, self.live, stopped)
                        .map_err(invalid)?,
                )
            } else {
                None
            };
            self.completed = true;
            return Ok(SettlementEvent::Done {
                outgoing: self.outgoing.clone(),
                continuing: self.live,
                scope,
            });
        }
    }
}

impl Engine<'_> {
    pub fn begin_finish_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        ending: &[OwnerId],
        survivors: &[Region],
    ) -> Result<EvolvingSettlement, ValidationError> {
        let when = state.reachable();
        let ending = ending.iter().map(|&owner| (owner, when)).collect();
        let mut outgoing = vec![];
        for source in survivors {
            outgoing.push(self.resolve_evolving(state, source, false)?);
        }
        self.begin_finish_memberships_evolving(state, ending, outgoing)
    }

    pub fn begin_finish_memberships_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        ending: HashMap<OwnerId, GuardId>,
        outgoing: Vec<ConditionalFact<Option<OwnershipPosition>>>,
    ) -> Result<EvolvingSettlement, ValidationError> {
        state.transaction(|state| {
            let entry = state.reachable();
            for &under in ending.values() {
                state.guards.is_true(under).map_err(guard_error)?;
            }
            for positions in &outgoing {
                for (under, position) in positions
                    .guarded_values(&mut state.guards, entry)
                    .map_err(guard_error)?
                {
                    let Some(position) = position else { continue };
                    let ends = ending
                        .get(&position.owner)
                        .copied()
                        .unwrap_or(state.guards.falsehood());
                    let overlap = state.guards.and(under, ends).map_err(guard_error)?;
                    if !state.guards.is_false(overlap).map_err(guard_error)? {
                        return Err(ValidationError::OverlappingRegions);
                    }
                    state.set_reachable(under).map_err(invalid)?;
                    let label = self
                        .ids
                        .owner_label(position.owner)
                        .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?;
                    let actual = self.resolve_evolving(
                        state,
                        &Region {
                            label,
                            path: position.path.clone(),
                        },
                        false,
                    )?;
                    let same = actual
                        .predicate(&mut state.guards, |actual| {
                            actual.as_ref() == Some(position)
                        })
                        .map_err(guard_error)?;
                    if !state.guards.implies(under, same).map_err(guard_error)? {
                        return Err(ValidationError::InvalidLink(position.clone()));
                    }
                }
            }
            state.set_reachable(entry).map_err(invalid)?;
            Ok(EvolvingSettlement {
                ending: Ending::Owners(ending),
                outgoing,
                actions: VecDeque::new(),
                finalizer: None,
                finalizing: entry,
                entry,
                live: entry,
                scope_exports: None,
                scope_slots: HashSet::new(),
                completed: false,
            })
        })
    }

    pub fn begin_scope_exit_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        survivors: &[Survivor],
    ) -> Result<EvolvingSettlement, ValidationError> {
        self.begin_scope_exit_values_evolving(state, survivors, &[])
    }
    pub fn begin_scope_exit_values_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        survivors: &[Survivor],
        slots: &[SlotId],
    ) -> Result<EvolvingSettlement, ValidationError> {
        if state.frames.len() < 2 {
            return Err(ValidationError::RootScopeExit);
        }
        let activation = state.activation();
        let parent = state.frames[state.frames.len() - 2].activation;
        self.evolving_transaction(state, |engine, state| {
            let entry = state.reachable();
            let mut outgoing = vec![];
            let mut actions = VecDeque::new();
            let mut exports = HashSet::new();
            for survivor in survivors {
                let transition =
                    engine.carry_evolving(state, &survivor.source, survivor.destination, parent)?;
                outgoing.push(transition.value);
                actions.extend(transition.actions);
                exports.insert(survivor.destination);
            }
            Ok(EvolvingSettlement {
                ending: Ending::Activation(activation),
                outgoing,
                actions,
                finalizer: None,
                finalizing: entry,
                entry,
                live: entry,
                scope_exports: Some(exports),
                scope_slots: slots.iter().copied().collect(),
                completed: false,
            })
        })
    }

    /// The flow spelling carries one saved slot; call return uses the same
    /// operation with an explicit caller label origin and no slot export.
    pub fn begin_leave_instruction_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        carry: Option<SlotId>,
    ) -> Result<EvolvingSettlement, ValidationError> {
        let operands = match carry {
            Some(slot) => self.operand_evolving(state, &Place::whole(slot))?,
            None => ConditionalFact::known(None),
        };
        self.begin_scope_exit_operand_evolving(state, &operands, None, carry)
            .map(|(cursor, _)| cursor)
    }

    pub(super) fn begin_scope_exit_operand_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        operands: &ConditionalFact<Option<Operand>>,
        origin: Option<LabelOrigin>,
        slot: Option<SlotId>,
    ) -> Result<(EvolvingSettlement, ConditionalFact<Option<Operand>>), ValidationError> {
        if state.frames.len() < 2 {
            return Err(ValidationError::RootScopeExit);
        }
        let activation = state.activation();
        let parent = state.frames[state.frames.len() - 2].activation;
        self.evolving_transaction(state, |engine, state| {
            let entry = state.reachable();
            let mut output_positions = ConditionalFact::known(None);
            let mut output = ConditionalFact::known(None);
            let mut actions = VecDeque::new();
            let mut exports = HashSet::new();
            for (under, operand) in operands
                .guarded_values(&mut state.guards, entry)
                .map_err(guard_error)?
            {
                state.set_reachable(under).map_err(invalid)?;
                let result = if let Some(Operand::Owned(source)) = operand {
                    let origin = origin
                        .or_else(|| engine.ids.label_origin(source.label))
                        .ok_or(StateError::InvalidLabel(source.label))?;
                    let destination = engine.ids.fresh_label(origin);
                    let result = engine.carry_evolving(state, source, destination, parent)?;
                    output_positions = ConditionalFact::select(
                        &state.guards,
                        under,
                        &result.value,
                        &output_positions,
                    )
                    .map_err(guard_error)?;
                    actions.extend(result.actions);
                    exports.insert(destination);
                    if let Some(slot) = slot {
                        state.bind_slot(slot, Some(destination)).map_err(invalid)?;
                    }
                    Some(Operand::Owned(Region::whole(destination)))
                } else {
                    operand.clone()
                };
                output = ConditionalFact::select(
                    &state.guards,
                    under,
                    &ConditionalFact::known(result),
                    &output,
                )
                .map_err(guard_error)?;
            }
            state.set_reachable(entry).map_err(invalid)?;
            Ok((
                EvolvingSettlement {
                    ending: Ending::Activation(activation),
                    outgoing: vec![output_positions],
                    actions,
                    finalizer: None,
                    finalizing: entry,
                    entry,
                    live: entry,
                    scope_exports: Some(exports),
                    scope_slots: slot.into_iter().collect(),
                    completed: false,
                },
                output,
            ))
        })
    }

    /// Select a finalizable possession using field dependencies. Empty loans
    /// mask no bytes, but a definitive parent's destruction still waits for
    /// their restoration. This query does not speculatively run user cleanup.
    fn evolving_settlement_ready_when(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
    ) -> Result<GuardId, ValidationError> {
        let active = state.position_active_when(position).map_err(invalid)?;
        let Some(facts) = state.position(position).cloned() else {
            return Ok(state.guards.falsehood());
        };
        let initialized = facts
            .initialization
            .predicate(&mut state.guards, |i| *i == Initialization::Initialized)
            .map_err(guard_error)?;
        let not_initializing = state.guards.not(facts.initializing).map_err(guard_error)?;
        let initialized = state
            .guards
            .and(initialized, not_initializing)
            .map_err(guard_error)?;
        let available = state
            .position_available_when(position, self.ids)
            .map_err(invalid)?;
        let mut temporary = state.guards.falsehood();
        for (under, region) in state
            .structural(position, StructuralField::Region)
            .guarded_values(&mut state.guards, active)
            .map_err(guard_error)?
        {
            let StructuralValue::Region(Some(region)) = region else {
                continue;
            };
            let root = state
                .stack(region)
                .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?;
            let predecessor = state
                .stacks
                .predecessor(&mut state.guards, root, position, under)
                .map_err(|e| invalid(e.into()))?;
            let has = predecessor
                .predicate(&mut state.guards, |p| *p != ConditionalTop::Empty)
                .map_err(guard_error)?;
            let has = state.guards.and(under, has).map_err(guard_error)?;
            temporary = state.guards.or(temporary, has).map_err(guard_error)?;
        }
        let mut children = state.guards.truth();
        for component in state.child_fields(position) {
            let relevant = state
                .relevant_child_when(position, component)
                .map_err(invalid)?;
            let mut child = position.clone();
            child.path.push(component);
            let started = self.started_evolving_position_when(state, &child)?;
            // Completed values require every actual child. Construction
            // cancellation requires only children whose initialization began.
            let required = state.guards.or(initialized, started).map_err(guard_error)?;
            let required = state.guards.and(relevant, required).map_err(guard_error)?;
            let ready = self.evolving_settlement_ready_when(state, &child)?;
            let absent = state.guards.not(required).map_err(guard_error)?;
            let permitted = state.guards.or(absent, ready).map_err(guard_error)?;
            children = state.guards.and(children, permitted).map_err(guard_error)?;
        }
        let restoring = state
            .guards
            .and(temporary, available)
            .map_err(guard_error)?;
        let definitive = state.guards.not(temporary).map_err(guard_error)?;
        let definitive = state
            .guards
            .and(definitive, children)
            .map_err(guard_error)?;
        let permitted = state
            .guards
            .or(restoring, definitive)
            .map_err(guard_error)?;
        Ok(state.guards.and(active, permitted).map_err(guard_error)?)
    }
}
