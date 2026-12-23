//! Resumable shared finalization. A cursor holds positions/phases, never scope
//! states. User clean bodies must finish before the current children are read.
use super::access::{guard_error, invalid};
use super::*;
use crate::{body_typer::BodyKey, types::Type};

#[derive(Debug)]
enum Phase {
    Start,
    AfterClean,
    Children,
    FinishStorage,
    EndValue,
    Release,
    Emit(EvolvingAction),
}
#[derive(Debug)]
struct Task {
    position: OwnershipPosition,
    when: GuardId,
    phase: Phase,
}
#[derive(Debug)]
pub enum FinalizationEvent {
    Action(EvolvingAction),
    Clean {
        key: BodyKey,
        position: OwnershipPosition,
        when: GuardId,
    },
    /// Ask the ordinary value-predicate resolver to select mutually exclusive
    /// tags of this saved value. This is not a request to fork environments.
    Alternatives {
        position: OwnershipPosition,
        when: GuardId,
    },
    Done {
        continuing: GuardId,
    },
}
#[derive(Debug)]
pub struct EvolvingFinalization {
    tasks: Vec<Task>,
    live: GuardId,
    waiting: Option<(GuardId, ActivationId)>,
}
impl EvolvingFinalization {
    /// A callback may terminate some paths. Keep other pending guards intact;
    /// neither returning paths nor nonreturning paths create a state clone.
    pub fn resume(
        &mut self,
        state: &mut EvolvingScopeState,
        continuing: GuardId,
    ) -> Result<(), ValidationError> {
        let (when, activation) = self.waiting.ok_or_else(|| {
            ValidationError::ImplementationGap("no suspended finalization callback".into())
        })?;
        if state.activation() != activation {
            return Err(ValidationError::ImplementationGap(
                "finalization callback has not returned to its calling scope".into(),
            ));
        }
        if !state
            .guards
            .implies(continuing, when)
            .map_err(guard_error)?
        {
            return Err(ValidationError::ImplementationGap(
                "finalization callback resumed a foreign guard".into(),
            ));
        }
        let outside = state.guards.not(when).map_err(guard_error)?;
        let untouched = state.guards.and(self.live, outside).map_err(guard_error)?;
        self.live = state
            .guards
            .or(untouched, continuing)
            .map_err(guard_error)?;
        self.waiting = None;
        Ok(())
    }

    pub fn next(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        effects: &EffectTable,
    ) -> Result<FinalizationEvent, ValidationError> {
        if self.waiting.is_some() {
            return Err(ValidationError::ImplementationGap(
                "finalization callback has not resumed".into(),
            ));
        }
        while let Some(task) = self.tasks.pop() {
            let when = state
                .guards
                .and(task.when, self.live)
                .map_err(guard_error)?;
            if state.guards.is_false(when).map_err(guard_error)? {
                continue;
            }
            state.set_reachable(when).map_err(invalid)?;
            let position = task.position;
            if let Phase::Emit(action) = task.phase {
                return Ok(FinalizationEvent::Action(action));
            }
            let positions = ConditionalFact::known(Some(position.clone()));
            match task.phase {
                Phase::Start => {
                    let facts = state
                        .position(&position)
                        .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?
                        .clone();
                    let ended = facts
                        .initialization
                        .predicate(&mut state.guards, |i| *i == Initialization::Ended)
                        .map_err(guard_error)?;
                    let ended = state.guards.and(when, ended).map_err(guard_error)?;
                    if !state.guards.is_false(ended).map_err(guard_error)? {
                        return Err(ValidationError::InvalidLink(position));
                    }
                    let reserved = facts
                        .initialization
                        .predicate(&mut state.guards, |i| *i == Initialization::Uninitialized)
                        .map_err(guard_error)?;
                    let reserved = state
                        .guards
                        .or(reserved, facts.initializing)
                        .map_err(guard_error)?;
                    let reserved = state.guards.and(when, reserved).map_err(guard_error)?;
                    let not_reserved = state.guards.not(reserved).map_err(guard_error)?;
                    let initialized = state.guards.and(when, not_reserved).map_err(guard_error)?;
                    if !state.guards.is_false(reserved).map_err(guard_error)? {
                        self.tasks.push(Task {
                            position: position.clone(),
                            when: reserved,
                            phase: Phase::Release,
                        });
                        for component in state.child_fields(&position) {
                            let present = state
                                .relevant_child_when(&position, component)
                                .map_err(invalid)?;
                            let mut child = position.clone();
                            child.path.push(component);
                            let live = state
                                .position(&child)
                                .cloned()
                                .ok_or_else(|| ValidationError::DanglingTarget(child.clone()))?
                                .initialization
                                .predicate(&mut state.guards, |i| *i != Initialization::Ended)
                                .map_err(guard_error)?;
                            let under = state.guards.and(reserved, present).map_err(guard_error)?;
                            let under = state.guards.and(under, live).map_err(guard_error)?;
                            self.tasks.push(Task {
                                position: child,
                                when: under,
                                phase: Phase::Start,
                            });
                        }
                    }
                    if state.guards.is_false(initialized).map_err(guard_error)? {
                        continue;
                    }
                    let available = state
                        .position_available_when(&position, engine.ids)
                        .map_err(invalid)?;
                    if !state
                        .guards
                        .implies(initialized, available)
                        .map_err(guard_error)?
                    {
                        return Err(ValidationError::InvalidLink(position));
                    }
                    let temporary = state.temporary_when(&position, initialized)?;
                    if !state.guards.is_false(temporary).map_err(guard_error)? {
                        state.set_reachable(temporary).map_err(invalid)?;
                        for action in engine.restore_position_evolving(state, &position)?.actions {
                            self.tasks.push(Task {
                                position: position.clone(),
                                when: temporary,
                                phase: Phase::Emit(action),
                            });
                        }
                    }
                    let definitive = state.guards.not(temporary).map_err(guard_error)?;
                    let definitive = state
                        .guards
                        .and(initialized, definitive)
                        .map_err(guard_error)?;
                    if state.guards.is_false(definitive).map_err(guard_error)? {
                        continue;
                    }
                    state.set_reachable(definitive).map_err(invalid)?;
                    let opaque = state
                        .structural_flag(&position, StructuralField::Opaque)
                        .map_err(invalid)?;
                    let opaque_when = state.guards.and(definitive, opaque).map_err(guard_error)?;
                    if !state.guards.is_false(opaque_when).map_err(guard_error)? {
                        state.set_reachable(opaque_when).map_err(invalid)?;
                        let storage = engine.evolving_storage(state, &positions, opaque_when)?;
                        let ty = engine.evolving_storage_type(state, &storage, opaque_when)?;
                        let contract = effects.finalizer(ty).ok_or_else(|| ValidationError::ImplementationGap("recursive storage finalization requires a proved recursive or intrinsic effect".into()))?;
                        let mut represented = state.guards.falsehood();
                        for component in state.child_fields(&position) {
                            let present = state
                                .structural_flag(&position, StructuralField::Child(component))
                                .map_err(invalid)?;
                            represented =
                                state.guards.or(represented, present).map_err(guard_error)?;
                        }
                        let expand = state
                            .guards
                            .and(opaque_when, represented)
                            .map_err(guard_error)?;
                        if !state.guards.is_false(expand).map_err(guard_error)? {
                            state.set_reachable(expand).map_err(invalid)?;
                            engine.expand_evolving(
                                state,
                                &engine.evolving_position_region(&position)?,
                                &contract.shape,
                            )?;
                            self.tasks.push(Task {
                                position: position.clone(),
                                when: expand,
                                phase: Phase::Start,
                            });
                        }
                        let absent = state.guards.not(represented).map_err(guard_error)?;
                        let summarized =
                            state.guards.and(opaque_when, absent).map_err(guard_error)?;
                        if !state.guards.is_false(summarized).map_err(guard_error)? {
                            state.set_reachable(summarized).map_err(invalid)?;
                            if contract.mutates {
                                engine
                                    .evolving_finalizer_write_check(state, &position, summarized)?;
                            }
                            let action = engine.evolving_action(
                                state,
                                ActionKind::FinalizeRecursive,
                                positions.clone(),
                            )?;
                            engine.end_evolving_position(state, &position)?;
                            self.tasks.push(Task {
                                position: position.clone(),
                                when: summarized,
                                phase: Phase::Emit(action),
                            });
                        }
                    }
                    let not_opaque = state.guards.not(opaque).map_err(guard_error)?;
                    let ordinary = state
                        .guards
                        .and(definitive, not_opaque)
                        .map_err(guard_error)?;
                    if state.guards.is_false(ordinary).map_err(guard_error)? {
                        continue;
                    }
                    state.set_reachable(ordinary).map_err(invalid)?;
                    let action = engine.evolving_action(state, ActionKind::Clean, positions)?;
                    self.tasks.push(Task {
                        position,
                        when: ordinary,
                        phase: Phase::AfterClean,
                    });
                    return Ok(FinalizationEvent::Action(action));
                }
                Phase::AfterClean => {
                    // This phase first yields the user call, if any, then
                    // schedules child discovery as a separate continuation.
                    self.tasks.push(Task {
                        position: position.clone(),
                        when,
                        phase: Phase::Children,
                    });
                    if let Some(event) =
                        engine.evolving_cleanup_request(state, effects, &position)?
                    {
                        self.waiting = Some((when, state.activation()));
                        return Ok(event);
                    }
                }

                Phase::Children => {
                    let available = state
                        .position_available_when(&position, engine.ids)
                        .map_err(invalid)?;
                    if !state.guards.implies(when, available).map_err(guard_error)? {
                        return Err(ValidationError::InvalidLink(position));
                    }
                    // Child discovery is implemented below in the shared
                    // continuation, after the callback's effects are installed.
                    if let Some(event) =
                        engine.schedule_evolving_children(self, state, position, when)?
                    {
                        return Ok(event);
                    }
                }
                Phase::FinishStorage => {
                    let storage = engine.evolving_storage(state, &positions, when)?;
                    let ty = engine.evolving_storage_type(state, &storage, when)?;
                    self.tasks.push(Task {
                        position: position.clone(),
                        when,
                        phase: Phase::EndValue,
                    });
                    if let Some(Type::Sequence(element)) = engine.types.get(ty) {
                        let contents = state
                            .structural_flag(&position, StructuralField::SequenceContents)
                            .map_err(invalid)?;
                        // The recorded suffix has already been settled in
                        // reverse order. The remaining prefix has its own
                        // extent, saved at the first successful insertion.
                        let prefix = state
                            .structural(&position, StructuralField::IncomingElements)
                            .predicate(&mut state.guards, |value| {
                                *value != StructuralValue::Count(Some(0))
                            })
                            .map_err(guard_error)?;
                        let untracked = state.guards.not(contents).map_err(guard_error)?;
                        let pending = state.guards.or(untracked, prefix).map_err(guard_error)?;
                        let incoming = state.guards.and(when, pending).map_err(guard_error)?;
                        if !state.guards.is_false(incoming).map_err(guard_error)? {
                            let contract = effects.finalizer(*element);
                            if contract.is_none()
                                && !matches!(
                                    engine.types.get(*element),
                                    Some(Type::Builtin(_) | Type::NativeAddress | Type::Unit)
                                )
                            {
                                return Err(ValidationError::ImplementationGap(
                                    "sequence elements require a saved finalization contract"
                                        .into(),
                                ));
                            }
                            if contract.is_some_and(|c| c.mutates) {
                                let nonempty = state
                                    .structural(&position, StructuralField::InitializedElements)
                                    .predicate(&mut state.guards, |v| {
                                        *v != StructuralValue::Count(Some(0))
                                    })
                                    .map_err(guard_error)?;
                                let nonempty =
                                    state.guards.and(incoming, nonempty).map_err(guard_error)?;
                                engine
                                    .evolving_finalizer_write_check(state, &position, nonempty)?;
                            }
                            state.set_reachable(incoming).map_err(invalid)?;
                            return Ok(FinalizationEvent::Action(engine.evolving_action(
                                state,
                                ActionKind::FinalizeElements,
                                positions,
                            )?));
                        }
                    }
                }
                Phase::EndValue => {
                    let action = engine.evolving_action(state, ActionKind::Destroy, positions)?;
                    engine.end_evolving_position(state, &position)?;
                    return Ok(FinalizationEvent::Action(action));
                }
                Phase::Release => {
                    let action = engine.evolving_action(state, ActionKind::Release, positions)?;
                    engine.end_evolving_position(state, &position)?;
                    return Ok(FinalizationEvent::Action(action));
                }
                Phase::Emit(_) => unreachable!(),
            }
        }
        state.set_reachable(self.live).map_err(invalid)?;
        Ok(FinalizationEvent::Done {
            continuing: self.live,
        })
    }
}

impl Engine<'_> {
    pub fn begin_destruction_evolving(
        &self,
        state: &mut EvolvingScopeState,
        source: &Region,
    ) -> Result<EvolvingFinalization, ValidationError> {
        if !source.path.is_empty() {
            return Err(ValidationError::RootRequired);
        }
        let when = state.reachable();
        let positions = self.resolve_evolving_schema(state, source)?;
        for (under, position) in positions
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            let position = position.as_ref().unwrap();
            for (region_when, region) in state
                .structural(position, StructuralField::Region)
                .guarded_values(&mut state.guards, under)
                .map_err(guard_error)?
            {
                let StructuralValue::Region(Some(region)) = region else {
                    return Err(ValidationError::DanglingTarget(position.clone()));
                };
                let root = state
                    .stack(region)
                    .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?;
                let previous = state
                    .stacks
                    .predecessor(&mut state.guards, root, position, region_when)
                    .map_err(|e| invalid(e.into()))?;
                let definitive = previous
                    .predicate(&mut state.guards, |p| *p == ConditionalTop::Empty)
                    .map_err(guard_error)?;
                if !state
                    .guards
                    .implies(region_when, definitive)
                    .map_err(guard_error)?
                {
                    return Err(ValidationError::ExistingObligation(position.clone()));
                }
            }
        }
        self.finalization_of_evolving_positions(state, &positions)
    }

    pub(super) fn evolving_cleanup_request(
        &self,
        state: &mut EvolvingScopeState,
        effects: &EffectTable,
        position: &OwnershipPosition,
    ) -> Result<Option<FinalizationEvent>, ValidationError> {
        let when = state.reachable();
        let storage =
            self.evolving_storage(state, &ConditionalFact::known(Some(position.clone())), when)?;
        let ty = self.evolving_storage_type(state, &storage, when)?;
        let Some(key) = effects.cleanup(ty) else {
            return Ok(None);
        };
        let code = effects.get(key).ok_or_else(|| {
            ValidationError::ImplementationGap("missing clean effect program".into())
        })?;
        if code.parameters.len() != 1
            || code.parameters[0].contract.retain
            || !matches!(self.types.get(code.return_type), Some(Type::Unit))
        {
            return Err(ValidationError::ImplementationGap(
                "clean must temporarily acquire self and return unit".into(),
            ));
        }
        Ok(Some(FinalizationEvent::Clean {
            key: key.clone(),
            position: position.clone(),
            when,
        }))
    }

    pub(super) fn finalize_evolving_remaining_children(
        &self,
        state: &mut EvolvingScopeState,
        position: OwnershipPosition,
    ) -> EvolvingFinalization {
        let live = state.reachable();
        EvolvingFinalization {
            tasks: vec![Task {
                position,
                when: live,
                phase: Phase::Children,
            }],
            live,
            waiting: None,
        }
    }
    pub(super) fn finalization_of_evolving_positions(
        &self,
        state: &mut EvolvingScopeState,
        positions: &ConditionalFact<Option<OwnershipPosition>>,
    ) -> Result<EvolvingFinalization, ValidationError> {
        let live = state.reachable();
        let tasks = positions
            .guarded_values(&mut state.guards, live)
            .map_err(guard_error)?
            .into_iter()
            .map(|(when, position)| Task {
                position: position.as_ref().unwrap().clone(),
                when,
                phase: Phase::Start,
            })
            .collect();
        Ok(EvolvingFinalization {
            tasks,
            live,
            waiting: None,
        })
    }
    fn schedule_evolving_children(
        &self,
        cursor: &mut EvolvingFinalization,
        state: &mut EvolvingScopeState,
        position: OwnershipPosition,
        when: GuardId,
    ) -> Result<Option<FinalizationEvent>, ValidationError> {
        let storage =
            self.evolving_storage(state, &ConditionalFact::known(Some(position.clone())), when)?;
        let ty = self.evolving_storage_type(state, &storage, when)?;
        if matches!(self.types.get(ty), Some(Type::Enum { .. })) {
            let mut covered = state.guards.falsehood();
            let mut overlap = state.guards.falsehood();
            for tag in self.declared_variant_tags(ty)? {
                let possible = state
                    .structural_flag(&position, StructuralField::Alternative(tag))
                    .map_err(invalid)?;
                let duplicate = state.guards.and(covered, possible).map_err(guard_error)?;
                overlap = state.guards.or(overlap, duplicate).map_err(guard_error)?;
                covered = state.guards.or(covered, possible).map_err(guard_error)?;
            }
            if !state.guards.implies(when, covered).map_err(guard_error)? {
                return Err(ValidationError::ImpossibleAlternative);
            }
            let overlap = state.guards.and(when, overlap).map_err(guard_error)?;
            if !state.guards.is_false(overlap).map_err(guard_error)? {
                cursor.tasks.push(Task {
                    position: position.clone(),
                    when,
                    phase: Phase::Children,
                });
                cursor.waiting = Some((when, state.activation()));
                return Ok(Some(FinalizationEvent::Alternatives { position, when }));
            }
        }
        let sequence = matches!(self.types.get(ty), Some(Type::Sequence(_)));
        if sequence {
            self.prune_evolving_free_children(state, &position)?;
            for component in state
                .child_fields(&position)
                .into_iter()
                .filter(|c| matches!(c, Component::Selected(_) | Component::Interval(..)))
            {
                let present = state
                    .structural_flag(&position, StructuralField::Child(component))
                    .map_err(invalid)?;
                let present = state.guards.and(when, present).map_err(guard_error)?;
                if !state.guards.is_false(present).map_err(guard_error)? {
                    return Err(ValidationError::ImplementationGap(
                        "projected sequence items require a saved prefix finalization partition"
                            .into(),
                    ));
                }
            }
        }
        let mut ordered = vec![];
        let mut inserted = std::collections::BTreeMap::new();
        if sequence {
            // Insertion IDs are fresh, monotonically allocated execution-event
            // identities. Transfers retain them; no insertion site is reused as
            // an instance. Sorting them preserves each guard's insertion order.
            for field in state
                .structural_fields(&position)
                .into_iter()
                .filter(|f| matches!(f, StructuralField::Insertion(_)))
            {
                for (under, value) in state
                    .structural(&position, field)
                    .guarded_values(&mut state.guards, when)
                    .map_err(guard_error)?
                {
                    if let StructuralValue::Insertion(Some(component)) = value {
                        let previous = inserted
                            .entry(*component)
                            .or_insert(state.guards.falsehood());
                        *previous = state.guards.or(*previous, under).map_err(guard_error)?;
                        ordered.push((*component, under));
                    }
                }
            }
        }
        for component in state.child_fields(&position) {
            let present = state
                .relevant_child_when(&position, component)
                .map_err(invalid)?;
            let mut under = state.guards.and(when, present).map_err(guard_error)?;
            if let Some(inserted) = inserted.get(&component) {
                let not_inserted = state.guards.not(*inserted).map_err(guard_error)?;
                under = state.guards.and(under, not_inserted).map_err(guard_error)?;
            }
            ordered.push((component, under));
        }
        cursor.tasks.push(Task {
            position: position.clone(),
            when,
            phase: Phase::FinishStorage,
        });
        for membership in state.resource_memberships(&position) {
            for (under, member) in membership
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                if let Some(member) = member {
                    cursor.tasks.push(Task {
                        position: member.clone(),
                        when: under,
                        phase: Phase::Start,
                    });
                }
            }
        }
        for (component, under) in ordered {
            let present = state
                .relevant_child_when(&position, component)
                .map_err(invalid)?;
            let under = state.guards.and(under, present).map_err(guard_error)?;
            let mut child = position.clone();
            child.path.push(component);
            cursor.tasks.push(Task {
                position: child,
                when: under,
                phase: Phase::Start,
            });
        }
        Ok(None)
    }
    pub fn begin_finalization_evolving(
        &self,
        state: &mut EvolvingScopeState,
        source: &Region,
    ) -> Result<EvolvingFinalization, ValidationError> {
        if state
            .guards
            .is_false(state.reachable())
            .map_err(guard_error)?
        {
            return Ok(EvolvingFinalization {
                tasks: vec![],
                live: state.reachable(),
                waiting: None,
            });
        }
        if !source.path.is_empty() {
            return Err(ValidationError::RootRequired);
        }
        let positions = self.resolve_evolving_schema(state, source)?;
        self.finalization_of_evolving_positions(state, &positions)
    }
    pub(super) fn evolving_position_region(
        &self,
        position: &OwnershipPosition,
    ) -> Result<Region, ValidationError> {
        Ok(Region {
            label: self
                .ids
                .owner_label(position.owner)
                .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?,
            path: position.path.clone(),
        })
    }
    pub(super) fn started_evolving_position_when(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
    ) -> Result<GuardId, ValidationError> {
        let Some(facts) = state.position(position).cloned() else {
            return Ok(state.guards.falsehood());
        };
        let initialized = facts
            .initialization
            .predicate(&mut state.guards, |i| *i == Initialization::Initialized)
            .map_err(guard_error)?;
        let uninitialized = facts
            .initialization
            .predicate(&mut state.guards, |i| *i == Initialization::Uninitialized)
            .map_err(guard_error)?;
        let mut children = state.guards.falsehood();
        for component in state.child_fields(position) {
            let present = state
                .relevant_child_when(position, component)
                .map_err(invalid)?;
            let mut child = position.clone();
            child.path.push(component);
            let started = self.started_evolving_position_when(state, &child)?;
            let started = state.guards.and(present, started).map_err(guard_error)?;
            children = state.guards.or(children, started).map_err(guard_error)?;
        }
        let partial = state
            .guards
            .and(uninitialized, children)
            .map_err(guard_error)?;
        state.guards.or(initialized, partial).map_err(guard_error)
    }
    fn evolving_finalizer_write_check(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
        when: GuardId,
    ) -> Result<(), ValidationError> {
        if !self.permissions {
            return Ok(());
        }
        let read = state
            .position_read_when(position, self.ids, self.types)
            .map_err(invalid)?;
        let forbidden = state.guards.and(when, read).map_err(guard_error)?;
        if !state.guards.is_false(forbidden).map_err(guard_error)? {
            return Err(ValidationError::ReadOnly(
                self.evolving_position_region(position)?,
            ));
        }
        Ok(())
    }
    pub(super) fn end_evolving_position(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
    ) -> Result<(), ValidationError> {
        let when = state.reachable();
        let storage =
            self.evolving_storage(state, &ConditionalFact::known(Some(position.clone())), when)?;
        for (under, address) in storage
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            state.set_reachable(under).map_err(invalid)?;
            self.end_evolving_boolean(state, address.unwrap())?;
        }
        state.set_reachable(when).map_err(invalid)?;
        for (under, region) in state
            .structural(position, StructuralField::Region)
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            let StructuralValue::Region(Some(region)) = region else {
                return Err(ValidationError::DanglingTarget(position.clone()));
            };
            let root = state
                .stack(region)
                .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?;
            let root = state
                .stacks
                .pop_when(&mut state.guards, root, position, under)
                .map_err(|e| invalid(e.into()))?;
            state.set_reachable(under).map_err(invalid)?;
            state.update_stack(region.clone(), root).map_err(invalid)?;
        }
        state.set_reachable(when).map_err(invalid)?;
        let mut facts = state.position(position).unwrap().clone();
        facts.initialization = ConditionalFact::known(Initialization::Ended);
        facts.initializing = state.guards.falsehood();
        state
            .update_position(position.clone(), facts)
            .map_err(invalid)?;
        self.end_position_binding_evolving(state, position)?;
        Ok(())
    }

    /// Several resources may share one binding's logical owner. Ending one
    /// member must not end the containing binding; only its actual root does.
    pub(super) fn end_position_binding_evolving(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
    ) -> Result<(), ValidationError> {
        let label = self.evolving_position_region(position)?.label;
        if let Some(binding) = state.binding(label).cloned() {
            let ended = binding.map(|value| match value {
                EncounteredBinding::Position {
                    position: current, ..
                } if current == position => EncounteredBinding::Ended,
                other => other.clone(),
            });
            state.update_binding(label, ended).map_err(invalid)?;
        }
        Ok(())
    }
}

impl EvolvingScopeState {
    /// Presence of an outstanding predecessor, shared by settlement and
    /// parametric call equations. The stack is the sole source of this fact.
    pub(super) fn temporary_when(
        &mut self,
        position: &OwnershipPosition,
        initialized: GuardId,
    ) -> Result<GuardId, ValidationError> {
        let mut temporary = self.guards.falsehood();
        for (under, region) in self
            .structural(position, StructuralField::Region)
            .guarded_values(&mut self.guards, initialized)
            .map_err(guard_error)?
        {
            let StructuralValue::Region(Some(region)) = region else {
                return Err(ValidationError::DanglingTarget(position.clone()));
            };
            let root = self
                .stack(region)
                .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?;
            let predecessor = self
                .stacks
                .predecessor(&mut self.guards, root, position, under)
                .map_err(|e| invalid(e.into()))?;
            let has_predecessor = predecessor
                .predicate(&mut self.guards, |p| *p != ConditionalTop::Empty)
                .map_err(guard_error)?;
            let under = self
                .guards
                .and(under, has_predecessor)
                .map_err(guard_error)?;
            temporary = self.guards.or(temporary, under).map_err(guard_error)?;
        }

        Ok(temporary)
    }
}
