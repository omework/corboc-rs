//! Assignment composes existing acquisition/copy, finalization and binding
//! transitions. The continuation retains evaluated operands, never an old state.
use super::access::{guard_error, invalid};
use super::*;
use crate::types::ParameterContract;
use std::collections::VecDeque;

#[derive(Clone, Copy)]
enum InputMode {
    Assignment(AssignmentEffect),
    Replacement,
}

#[derive(Debug)]
pub enum AssignmentEvent {
    Effect(FinalizationEvent),
    Done {
        value: ConditionalFact<Option<OwnershipPosition>>,
        continuing: GuardId,
    },
}
#[derive(Debug)]
pub struct EvolvingAssignment {
    actions: VecDeque<EvolvingAction>,
    finalizer: Option<EvolvingFinalization>,
    finalizing: GuardId,
    installing: GuardId,
    live: GuardId,
    staged: Option<Region>,
    targets: ConditionalFact<Option<OwnershipPosition>>,
    value: ConditionalFact<Option<OwnershipPosition>>,
}
impl EvolvingAssignment {
    pub fn resume(
        &mut self,
        state: &mut EvolvingScopeState,
        continuing: GuardId,
    ) -> Result<(), ValidationError> {
        self.finalizer
            .as_mut()
            .ok_or_else(|| {
                ValidationError::ImplementationGap("assignment has no suspended finalizer".into())
            })?
            .resume(state, continuing)
    }
    pub fn next(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        effects: &EffectTable,
    ) -> Result<AssignmentEvent, ValidationError> {
        loop {
            if let Some(action) = self.actions.pop_front() {
                return Ok(AssignmentEvent::Effect(FinalizationEvent::Action(action)));
            }
            if let Some(finalizer) = &mut self.finalizer {
                match finalizer.next(engine, state, effects)? {
                    FinalizationEvent::Done { continuing } => {
                        let other = state.guards.not(self.finalizing).map_err(guard_error)?;
                        let other = state.guards.and(self.live, other).map_err(guard_error)?;
                        self.live = state.guards.or(other, continuing).map_err(guard_error)?;
                        self.finalizer = None;
                    }
                    event => return Ok(AssignmentEvent::Effect(event)),
                }
                continue;
            }
            if let Some(staged) = self.staged.take() {
                let when = state
                    .guards
                    .and(self.installing, self.live)
                    .map_err(guard_error)?;
                for (under, target) in self
                    .targets
                    .guarded_values(&mut state.guards, when)
                    .map_err(guard_error)?
                {
                    state.set_reachable(under).map_err(invalid)?;
                    let installed = engine.install_evolving_assignment(
                        state,
                        target.as_ref().unwrap(),
                        &staged,
                    )?;
                    self.value = ConditionalFact::select(
                        &state.guards,
                        under,
                        &installed.value,
                        &self.value,
                    )
                    .map_err(guard_error)?;
                    self.actions.extend(installed.actions);
                }
                continue;
            }
            state.set_reachable(self.live).map_err(invalid)?;
            return Ok(AssignmentEvent::Done {
                value: self.value.clone(),
                continuing: self.live,
            });
        }
    }
}

impl Engine<'_> {
    pub fn begin_assignment_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        target: &AssignmentTarget,
        source: &Region,
        effect: AssignmentEffect,
    ) -> Result<EvolvingAssignment, ValidationError> {
        self.begin_evolving_assignment_inner(
            state,
            &ConditionalFact::known(Some(target.clone())),
            &ConditionalFact::known(Some(source.clone())),
            InputMode::Assignment(effect),
            None,
        )
    }

    pub fn begin_assignment_fields_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        target: &ConditionalFact<Option<AssignmentTarget>>,
        source: &ConditionalFact<Option<Region>>,
        effect: AssignmentEffect,
    ) -> Result<EvolvingAssignment, ValidationError> {
        self.begin_evolving_assignment_inner(
            state,
            target,
            source,
            InputMode::Assignment(effect),
            None,
        )
    }

    pub(in crate::ownership) fn begin_prepared_assignment_fields_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        target: &ConditionalFact<Option<AssignmentTarget>>,
        source: &ConditionalFact<Option<Region>>,
        effect: AssignmentEffect,
        prepared: &PreparedRhsMutation,
    ) -> Result<EvolvingAssignment, ValidationError> {
        self.begin_evolving_assignment_inner(
            state,
            target,
            source,
            InputMode::Assignment(effect),
            Some(prepared),
        )
    }

    /// Internal component replacement transports an already evaluated whole
    /// operand, including its debts. It is not a source-level retained field.
    pub fn begin_replacement_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        target: &Region,
        source: &Region,
    ) -> Result<EvolvingAssignment, ValidationError> {
        if target.path.is_empty() || !source.path.is_empty() {
            return Err(ValidationError::RootRequired);
        }
        self.resolve_evolving(state, target, false)?;
        self.begin_evolving_assignment_inner(
            state,
            &ConditionalFact::known(Some(AssignmentTarget::Position(target.clone()))),
            &ConditionalFact::known(Some(source.clone())),
            InputMode::Replacement,
            None,
        )
    }

    pub fn begin_replacement_fields_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        target: &ConditionalFact<Option<Region>>,
        source: &ConditionalFact<Option<Region>>,
    ) -> Result<EvolvingAssignment, ValidationError> {
        self.evolving_transaction(state, |engine, state| {
            let when = state.reachable();
            for (under, region) in target
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let region = region.as_ref().ok_or(ValidationError::RootRequired)?;
                if region.path.is_empty() {
                    return Err(ValidationError::RootRequired);
                }
                state.set_reachable(under).map_err(invalid)?;
                engine.resolve_evolving(state, region, false)?;
            }
            state.set_reachable(when).map_err(invalid)?;
            let targets = target.map(|target| target.clone().map(AssignmentTarget::Position));
            engine.begin_evolving_assignment_inner(
                state,
                &targets,
                source,
                InputMode::Replacement,
                None,
            )
        })
    }

    fn begin_evolving_assignment_inner(
        &mut self,
        state: &mut EvolvingScopeState,
        target: &ConditionalFact<Option<AssignmentTarget>>,
        source: &ConditionalFact<Option<Region>>,
        input: InputMode,
        prepared: Option<&PreparedRhsMutation>,
    ) -> Result<EvolvingAssignment, ValidationError> {
        let effect = match input {
            InputMode::Assignment(effect) => effect,
            InputMode::Replacement => AssignmentEffect::Produced,
        };
        let when = state.reachable();
        if state.guards.is_false(when).map_err(guard_error)? {
            return Ok(EvolvingAssignment {
                actions: VecDeque::new(),
                finalizer: None,
                finalizing: when,
                installing: when,
                live: when,
                staged: None,
                targets: ConditionalFact::known(None),
                value: ConditionalFact::known(None),
            });
        }
        self.evolving_transaction(state, |engine, state| {
            let mut actions = VecDeque::new();
            let mut targets = ConditionalFact::known(None);
            for (under, target) in target
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                state.set_reachable(under).map_err(invalid)?;
                let selected = match target.as_ref().ok_or_else(|| {
                    ValidationError::ImplementationGap("missing assignment destination".into())
                })? {
                    AssignmentTarget::Position(target) => {
                        engine.resolve_evolving_assignment(state, target)?
                    }
                    AssignmentTarget::Acquired(receipt) => {
                        let holders = engine.resolve_evolving(state, receipt, true)?;
                        if effect == AssignmentEffect::Temporary {
                            return Err(ValidationError::DestinationState {
                                target: receipt.clone(),
                                state: PositionState::Initialized,
                            });
                        }
                        // Validate every receipt endpoint before committing any
                        // restoration. An abstract endpoint is not a fabricated
                        // addressable assignment destination.
                        for (under, holder) in holders
                            .guarded_values(&mut state.guards, under)
                            .map_err(guard_error)?
                        {
                            let holder = holder.as_ref().unwrap();
                            for (region_when, region) in state
                                .structural(holder, StructuralField::Region)
                                .guarded_values(&mut state.guards, under)
                                .map_err(guard_error)?
                            {
                                let StructuralValue::Region(Some(region)) = region else {
                                    return Err(ValidationError::DanglingTarget(holder.clone()));
                                };
                                let root = state.stack(region).ok_or_else(|| {
                                    ValidationError::DanglingTarget(holder.clone())
                                })?;
                                let predecessor = state
                                    .stacks
                                    .predecessor(&mut state.guards, root, holder, region_when)
                                    .map_err(|e| invalid(e.into()))?;
                                let concrete = predecessor
                                    .predicate(&mut state.guards, |p| {
                                        matches!(p, ConditionalTop::Owner(_))
                                    })
                                    .map_err(guard_error)?;
                                if !state
                                    .guards
                                    .implies(region_when, concrete)
                                    .map_err(guard_error)?
                                {
                                    return Err(ValidationError::NotAssignmentPlace(
                                        receipt.clone(),
                                    ));
                                }
                            }
                        }
                        let restored = engine.restore_evolving_for_assignment(state, receipt)?;
                        let targets = restored.actions[0].related.clone();
                        actions.extend(restored.actions);
                        targets
                    }
                };
                targets = ConditionalFact::select(&state.guards, under, &selected, &targets)
                    .map_err(guard_error)?;
            }
            // Destination eligibility precedes source acquisition: := cannot
            // replace an initialized position, even with an invalid source.
            if effect == AssignmentEffect::Temporary {
                for (under, position) in targets
                    .guarded_values(&mut state.guards, when)
                    .map_err(guard_error)?
                {
                    let position = position.as_ref().unwrap();
                    let started = engine.started_evolving_position_when(state, position)?;
                    let invalid_destination =
                        state.guards.and(under, started).map_err(guard_error)?;
                    if !state
                        .guards
                        .is_false(invalid_destination)
                        .map_err(guard_error)?
                    {
                        return Err(ValidationError::DestinationState {
                            target: Region {
                                label: engine.ids.owner_label(position.owner).unwrap(),
                                path: position.path.clone(),
                            },
                            state: PositionState::Initialized,
                        });
                    }
                }
            }
            state.set_reachable(when).map_err(invalid)?;
            let mut sources = ConditionalFact::known(None);
            for (under, source) in source
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let source = source.as_ref().ok_or_else(|| {
                    ValidationError::ImplementationGap("missing assignment source".into())
                })?;
                state.set_reachable(under).map_err(invalid)?;
                if matches!(input, InputMode::Assignment(AssignmentEffect::Produced))
                    && (!source.path.is_empty()
                        || !matches!(
                            engine.ids.label_origin(source.label),
                            Some(LabelOrigin::Temporary(_))
                        ))
                {
                    return Err(ValidationError::NotProducedValue(source.clone()));
                }
                if matches!(input, InputMode::Replacement) && !source.path.is_empty() {
                    return Err(ValidationError::RootRequired);
                }
                if effect == AssignmentEffect::Temporary {
                    engine.check_temporary_source_evolving(state, source)?;
                }
                let resolved = engine.resolve_evolving(state, source, false)?;
                sources = ConditionalFact::select(&state.guards, under, &resolved, &sources)
                    .map_err(guard_error)?;
            }
            state.set_reachable(when).map_err(invalid)?;
            let target_storage = engine.evolving_storage(state, &targets, when)?;
            let source_storage = engine.evolving_storage(state, &sources, when)?;
            let expected = engine.evolving_storage_type(state, &target_storage, when)?;
            let actual = engine.evolving_storage_type(state, &source_storage, when)?;
            if expected != actual {
                return Err(ValidationError::TypeMismatch { expected, actual });
            }
            if let Some(prepared) = prepared {
                if prepared.ty != actual {
                    return Err(ValidationError::TypeMismatch {
                        expected: prepared.ty,
                        actual,
                    });
                }
                prepared.mutation.ensure_resolved().map_err(|_| {
                    ValidationError::ImplementationGap(
                        "assignment RHS still contains an unresolved mutation".into(),
                    )
                })?;
            }
            let equal = target_storage
                .bind::<bool, GuardError>(&mut state.guards, |target, _| {
                    Ok(source_storage.map(|source| target.is_some() && target == source))
                })
                .map_err(guard_error)?;
            let equal = equal
                .predicate(&mut state.guards, |v| *v)
                .map_err(guard_error)?;
            let alias = state.guards.and(when, equal).map_err(guard_error)?;
            if !state.guards.is_false(alias).map_err(guard_error)? {
                return Err(ValidationError::SelfAssignment);
            }
            let mut initialized = state.guards.falsehood();
            let mut finalizing = state.guards.falsehood();
            for (under, position) in targets
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let position = position.as_ref().unwrap();
                let facts = state
                    .position(position)
                    .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?
                    .clone();
                let init = facts
                    .initialization
                    .predicate(&mut state.guards, |i| *i == Initialization::Initialized)
                    .map_err(guard_error)?;
                let init = state.guards.and(under, init).map_err(guard_error)?;
                if matches!(
                    engine.types.get(expected),
                    Some(crate::types::Type::Address(_))
                ) && !state.guards.is_false(init).map_err(guard_error)?
                {
                    return Err(ValidationError::ImmutableAddress);
                }
                initialized = state.guards.or(initialized, init).map_err(guard_error)?;
                let started = engine.started_evolving_position_when(state, position)?;
                let started = state.guards.and(under, started).map_err(guard_error)?;
                // Replacing a reserved schema retires its complete placeholder
                // subtree too. Unconstructed descendants have storage identities
                // and stack entries, but no value cleanup may run for them.
                let mut descendants = state.guards.falsehood();
                for component in state.child_fields(position) {
                    let present = state
                        .relevant_child_when(position, component)
                        .map_err(invalid)?;
                    let mut child = position.clone();
                    child.path.push(component);
                    let alive = state.position_present_when(&child).map_err(invalid)?;
                    let live = state.guards.and(present, alive).map_err(guard_error)?;
                    descendants = state.guards.or(descendants, live).map_err(guard_error)?;
                }
                let reserved = facts
                    .initialization
                    .predicate(&mut state.guards, |i| *i == Initialization::Uninitialized)
                    .map_err(guard_error)?;
                let reserved = state
                    .guards
                    .and(reserved, descendants)
                    .map_err(guard_error)?;
                let reserved = state.guards.and(under, reserved).map_err(guard_error)?;
                let retiring = state.guards.or(started, reserved).map_err(guard_error)?;
                finalizing = state.guards.or(finalizing, retiring).map_err(guard_error)?;
                if effect == AssignmentEffect::Temporary
                    && !state.guards.is_false(started).map_err(guard_error)?
                {
                    return Err(ValidationError::DestinationState {
                        target: Region {
                            label: engine.ids.owner_label(position.owner).unwrap(),
                            path: position.path.clone(),
                        },
                        state: PositionState::Initialized,
                    });
                }
                if engine.permissions && !position.path.is_empty() {
                    let mut parent = position.clone();
                    parent.path.pop();
                    let read = state
                        .position_read_when(&parent, engine.ids, engine.types)
                        .map_err(invalid)?;
                    let read = state.guards.and(under, read).map_err(guard_error)?;
                    if !state.guards.is_false(read).map_err(guard_error)? {
                        return Err(ValidationError::ReadOnly(Region {
                            label: engine.ids.owner_label(position.owner).unwrap(),
                            path: position.path.clone(),
                        }));
                    }
                }
            }
            let direct_write = if prepared.map_or_else(
                || effect == AssignmentEffect::Definitive && engine.is_scalar(expected),
                |prepared| {
                    matches!(
                        prepared.mutation,
                        OwnershipScopeMutation::CreateValueFrom { .. }
                    )
                },
            ) {
                initialized
            } else {
                state.guards.falsehood()
            };
            if !state.guards.is_false(direct_write).map_err(guard_error)? {
                state.set_reachable(direct_write).map_err(invalid)?;
                let target_regions = targets.map(|position| {
                    position.as_ref().map(|position| Region {
                        label: engine.ids.owner_label(position.owner).unwrap(),
                        path: position.path.clone(),
                    })
                });
                actions.extend(
                    engine
                        .write_evolving_regions(state, &target_regions, source)?
                        .actions,
                );
            }
            let not_write = state.guards.not(direct_write).map_err(guard_error)?;
            let installing = state.guards.and(when, not_write).map_err(guard_error)?;
            let value = ConditionalFact::select(
                &state.guards,
                direct_write,
                &targets,
                &ConditionalFact::known(None),
            )
            .map_err(guard_error)?;
            let staged = if state.guards.is_false(installing).map_err(guard_error)? {
                None
            } else {
                state.set_reachable(installing).map_err(invalid)?;
                // One receiving label may denote distinct storage on disjoint
                // guards. Source and target fields never form ownership worlds.
                let label = engine
                    .ids
                    .fresh_label(LabelOrigin::Temporary(crate::ast::NodeId::new(0)));
                for (under, source) in source
                    .guarded_values(&mut state.guards, installing)
                    .map_err(guard_error)?
                {
                    let source = source.as_ref().unwrap();
                    state.set_reachable(under).map_err(invalid)?;
                    let transition = if let Some(prepared) = prepared {
                        engine.apply_rhs_scope_mutation(state, prepared, source, label)?
                    } else {
                        match effect {
                            AssignmentEffect::Temporary => engine.transfer_evolving(
                                state,
                                source,
                                label,
                                ParameterContract {
                                    retain: false,
                                    read: false,
                                    send: false,
                                },
                            )?,
                            AssignmentEffect::Definitive if engine.is_scalar(expected) => {
                                engine.copy_evolving(state, source, label)?
                            }
                            AssignmentEffect::Definitive => engine.transfer_evolving(
                                state,
                                source,
                                label,
                                ParameterContract {
                                    retain: true,
                                    read: false,
                                    send: false,
                                },
                            )?,
                            AssignmentEffect::Produced => {
                                engine.move_evolving(state, source, label)?
                            }
                        }
                    };
                    // Check the actual staged value, including returned acquisitions,
                    // before scheduling any cleanup of the previous occupant.
                    for (at, target) in targets
                        .guarded_values(&mut state.guards, under)
                        .map_err(guard_error)?
                    {
                        let target = target.as_ref().unwrap();
                        if let Some(field) = engine.containing_field(target) {
                            state.require_owned_field(field, &transition.value, at)?;
                        }
                    }
                    actions.extend(transition.actions);
                }
                state.set_reachable(installing).map_err(invalid)?;
                Some(Region::whole(label))
            };
            let finalizing = state
                .guards
                .and(finalizing, installing)
                .map_err(guard_error)?;
            let finalizer = if state.guards.is_false(finalizing).map_err(guard_error)? {
                None
            } else {
                state.set_reachable(finalizing).map_err(invalid)?;
                actions.push_back(engine.evolving_action(
                    state,
                    ActionKind::Rebind,
                    targets.clone(),
                )?);
                Some(engine.finalization_of_evolving_positions(state, &targets)?)
            };
            state.set_reachable(when).map_err(invalid)?;
            Ok(EvolvingAssignment {
                actions,
                finalizer,
                finalizing,
                installing,
                live: when,
                staged,
                targets,
                value,
            })
        })
    }

    fn install_evolving_assignment(
        &mut self,
        state: &mut EvolvingScopeState,
        target: &OwnershipPosition,
        staged: &Region,
    ) -> Result<EvolvingTransition, ValidationError> {
        self.evolving_transaction(state, |engine, state| {
            let when = state.reachable();
            let sources = engine.resolve_evolving(state, staged, false)?;
            let label = engine
                .ids
                .owner_label(target.owner)
                .ok_or_else(|| ValidationError::DanglingTarget(target.clone()))?;
            let mut value = ConditionalFact::known(None);
            let target_facts = state
                .position(target)
                .ok_or_else(|| ValidationError::DanglingTarget(target.clone()))?
                .clone();
            let eligible = target_facts
                .initialization
                .predicate(&mut state.guards, |i| *i != Initialization::Initialized)
                .map_err(guard_error)?;
            if !state.guards.implies(when, eligible).map_err(guard_error)? {
                return Err(ValidationError::InvalidLink(target.clone()));
            }
            // Reserved destination storage has no constructed value to clean.
            // An already finalized destination has already lost this entry.
            for (under, region) in state
                .structural(target, StructuralField::Region)
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let StructuralValue::Region(Some(region)) = region else {
                    return Err(ValidationError::DanglingTarget(target.clone()));
                };
                let Some(root) = state.stack(region) else {
                    continue;
                };
                let active = state
                    .stacks
                    .active_when(&mut state.guards, root, target)
                    .map_err(|e| invalid(e.into()))?;
                let active = state.guards.and(under, active).map_err(guard_error)?;
                if !state.guards.is_false(active).map_err(guard_error)? {
                    let root = state
                        .stacks
                        .pop_when(&mut state.guards, root, target, active)
                        .map_err(|e| invalid(e.into()))?;
                    state.set_reachable(active).map_err(invalid)?;
                    state.update_stack(region.clone(), root).map_err(invalid)?;
                }
            }
            state.set_reachable(when).map_err(invalid)?;
            let mut ended = target_facts;
            ended.initialization = ConditionalFact::known(Initialization::Ended);
            state
                .update_position(target.clone(), ended)
                .map_err(invalid)?;
            for (under, source) in sources
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let source = source.as_ref().unwrap();
                state.set_reachable(under).map_err(invalid)?;
                let storage = engine.evolving_storage(
                    state,
                    &ConditionalFact::known(Some(source.clone())),
                    under,
                )?;
                for (storage_when, address) in storage
                    .guarded_values(&mut state.guards, under)
                    .map_err(guard_error)?
                {
                    state.set_reachable(storage_when).map_err(invalid)?;
                    let address =
                        address.ok_or_else(|| ValidationError::DanglingTarget(source.clone()))?;
                    let destination = if target.path.is_empty() {
                        let activation = state
                            .owner_activation(target.owner)
                            .ok_or(ValidationError::UnresolvedExit)?;
                        let scope = state
                            .scope_for_activation(activation)
                            .ok_or(ValidationError::UnresolvedExit)?;
                        let destination = engine.ids.owner_position(scope, label, address)?;
                        state
                            .register_owner_origin(destination.owner, activation)
                            .map_err(invalid)?;
                        destination
                    } else {
                        target.clone()
                    };
                    engine.move_into_evolving_position(state, source, &destination)?;
                    if target.path.is_empty() {
                        let binding = state.structural(&destination, StructuralField::Region).map(
                            |r| match r {
                                StructuralValue::Region(Some(region)) => {
                                    EncounteredBinding::Position {
                                        position: destination.clone(),
                                        region: region.clone(),
                                    }
                                }
                                _ => EncounteredBinding::Absent,
                            },
                        );
                        state.update_binding(label, binding).map_err(invalid)?;
                    }
                    value = ConditionalFact::select(
                        &state.guards,
                        storage_when,
                        &ConditionalFact::known(Some(destination)),
                        &value,
                    )
                    .map_err(guard_error)?;
                }
            }
            state.set_reachable(when).map_err(invalid)?;
            let mut action = engine.evolving_action(state, ActionKind::Move, value.clone())?;
            action.related = sources;
            Ok(EvolvingTransition {
                value,
                actions: vec![action],
            })
        })
    }
}
