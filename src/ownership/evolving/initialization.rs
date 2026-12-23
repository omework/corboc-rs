//! Reservation and publication use the same positions and guard-qualified
//! structure as ordinary access. Initialization privilege never escapes its root.
use super::access::{guard_error, invalid};
use super::*;
use crate::types::Type;

impl Engine<'_> {
    fn evolving_uninitialized_when(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
    ) -> Result<GuardId, ValidationError> {
        let facts = state
            .position(position)
            .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?
            .clone();
        let mut result = facts
            .initialization
            .predicate(&mut state.guards, |i| *i == Initialization::Uninitialized)
            .map_err(guard_error)?;
        for component in state.child_fields(position) {
            let present = state
                .relevant_child_when(position, component)
                .map_err(invalid)?;
            let mut child = position.clone();
            child.path.push(component);
            let uninitialized = self.evolving_uninitialized_when(state, &child)?;
            let absent = state.guards.not(present).map_err(guard_error)?;
            let permitted = state
                .guards
                .or(absent, uninitialized)
                .map_err(guard_error)?;
            result = state.guards.and(result, permitted).map_err(guard_error)?;
        }
        Ok(result)
    }

    pub fn initialize_sequence_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
    ) -> Result<EvolvingTransition, ValidationError> {
        if state
            .guards
            .is_false(state.reachable())
            .map_err(guard_error)?
        {
            return Ok(EvolvingTransition::default());
        }
        self.evolving_transaction(state, |engine, state| {
            let positions = engine.resolve_evolving_storage(state, source, true)?;
            let when = state.reachable();
            let action =
                engine.evolving_action(state, ActionKind::InitializeSequence, positions.clone())?;
            if !matches!(engine.types.get(action.ty), Some(Type::Sequence(_))) {
                return Err(ValidationError::ImplementationGap(
                    "sequence initialization requires sequence storage".into(),
                ));
            }
            for (under, position) in positions
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let position = position.as_ref().unwrap();
                let uninitialized = engine.evolving_uninitialized_when(state, position)?;
                if !state
                    .guards
                    .implies(under, uninitialized)
                    .map_err(guard_error)?
                {
                    return Err(ValidationError::DestinationState {
                        target: source.clone(),
                        state: PositionState::Initialized,
                    });
                }
                state.set_reachable(under).map_err(invalid)?;
                let mut facts = state.position(position).unwrap().clone();
                facts.initialization = ConditionalFact::known(Initialization::Initialized);
                facts.bounds = facts.bounds.map(|bounds| {
                    let mut bounds = *bounds;
                    bounds.bounds.end = Some(bounds.bounds.start);
                    bounds
                });
                state
                    .update_position(position.clone(), facts)
                    .map_err(invalid)?;
                state
                    .update_structural(
                        position.clone(),
                        StructuralField::InitializedElements,
                        ConditionalFact::known(StructuralValue::Count(Some(0))),
                    )
                    .map_err(invalid)?;
            }
            state.set_reachable(when).map_err(invalid)?;
            Ok(EvolvingTransition {
                value: positions,
                actions: vec![action],
            })
        })
    }

    pub fn begin_initialization_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
    ) -> Result<EvolvingTransition, ValidationError> {
        if state
            .guards
            .is_false(state.reachable())
            .map_err(guard_error)?
        {
            return Ok(EvolvingTransition::default());
        }
        if !source.path.is_empty() {
            return Err(ValidationError::RootRequired);
        }
        self.evolving_transaction(state, |engine, state| {
            let positions = engine.resolve_evolving_storage(state, source, false)?;
            let when = state.reachable();
            let action = engine.evolving_action(
                state,
                ActionKind::BeginInitialization,
                positions.clone(),
            )?;
            let mut actions = vec![action];
            for (under, position) in positions
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let position = position.as_ref().unwrap();
                let uninitialized = engine.evolving_uninitialized_when(state, position)?;
                if !state
                    .guards
                    .implies(under, uninitialized)
                    .map_err(guard_error)?
                {
                    return Err(ValidationError::DestinationState {
                        target: source.clone(),
                        state: PositionState::PartiallyInitialized,
                    });
                }
                let facts = state.position(position).unwrap().clone();
                let phase = state
                    .guards
                    .and(under, facts.initializing)
                    .map_err(guard_error)?;
                if !state.guards.is_false(phase).map_err(guard_error)? {
                    return Err(ValidationError::InitializationInProgress(source.clone()));
                }
                let read = state.guards.and(under, facts.read).map_err(guard_error)?;
                if engine.permissions && !state.guards.is_false(read).map_err(guard_error)? {
                    return Err(ValidationError::ReadOnly(source.clone()));
                }
                for (region_when, region) in state
                    .structural(position, StructuralField::Region)
                    .guarded_values(&mut state.guards, under)
                    .map_err(guard_error)?
                {
                    let StructuralValue::Region(Some(region)) = region else {
                        return Err(ValidationError::DanglingTarget(position.clone()));
                    };
                    let root = state.stack(region).unwrap();
                    let predecessor = state
                        .stacks
                        .predecessor(&mut state.guards, root, position, region_when)
                        .map_err(|e| invalid(e.into()))?;
                    let definitive = predecessor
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
                state.set_reachable(under).map_err(invalid)?;
                let mut facts = facts;
                facts.initializing = state.guards.truth();
                state
                    .update_position(position.clone(), facts)
                    .map_err(invalid)?;
                for component in state.child_fields(position) {
                    let present = state
                        .relevant_child_when(position, component)
                        .map_err(invalid)?;
                    let child_when = state.guards.and(under, present).map_err(guard_error)?;
                    if state.guards.is_false(child_when).map_err(guard_error)? {
                        continue;
                    }
                    let mut child = position.clone();
                    child.path.push(component);
                    let storage = engine.evolving_storage(
                        state,
                        &ConditionalFact::known(Some(child)),
                        child_when,
                    )?;
                    let ty = engine.evolving_storage_type(state, &storage, child_when)?;
                    if matches!(engine.types.get(ty), Some(Type::Sequence(_))) {
                        state.set_reachable(child_when).map_err(invalid)?;
                        actions.extend(
                            engine
                                .initialize_sequence_evolving(state, &source.component(component))?
                                .actions,
                        );
                    }
                }
            }
            state.set_reachable(when).map_err(invalid)?;
            Ok(EvolvingTransition {
                value: positions,
                actions,
            })
        })
    }

    fn complete_evolving_position(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
        label: LabelId,
    ) -> Result<(), ValidationError> {
        let when = state.reachable();
        let facts = state
            .position(position)
            .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?
            .clone();
        let ended = facts
            .initialization
            .predicate(&mut state.guards, |i| *i == Initialization::Ended)
            .map_err(guard_error)?;
        let ended = state.guards.and(when, ended).map_err(guard_error)?;
        let unavailable = || {
            ValidationError::Unavailable(Region {
                label,
                path: position.path.clone(),
            })
        };
        if !state.guards.is_false(ended).map_err(guard_error)? {
            return Err(unavailable());
        }
        let uninitialized = facts
            .initialization
            .predicate(&mut state.guards, |i| *i == Initialization::Uninitialized)
            .map_err(guard_error)?;
        let pending = state.guards.and(when, uninitialized).map_err(guard_error)?;
        if state.guards.is_false(pending).map_err(guard_error)? {
            return Ok(());
        }
        let storage = self.evolving_storage(
            state,
            &ConditionalFact::known(Some(position.clone())),
            pending,
        )?;
        let ty = self.evolving_storage_type(state, &storage, pending)?;
        let opaque = state
            .structural_flag(position, StructuralField::Opaque)
            .map_err(invalid)?;
        let mut child_present = state.guards.falsehood();
        for component in state.child_fields(position) {
            let present = state
                .relevant_child_when(position, component)
                .map_err(invalid)?;
            child_present = state
                .guards
                .or(child_present, present)
                .map_err(guard_error)?;
            let child_when = state.guards.and(pending, present).map_err(guard_error)?;
            if state.guards.is_false(child_when).map_err(guard_error)? {
                continue;
            }
            let mut child = position.clone();
            child.path.push(component);
            state.set_reachable(child_when).map_err(invalid)?;
            self.complete_evolving_position(state, &child, label)?;
        }
        let no_child = state.guards.not(child_present).map_err(guard_error)?;
        let leaf_invalid = if matches!(
            self.types.get(ty),
            Some(Type::Struct { .. } | Type::Tuple(_) | Type::Unit)
        ) {
            opaque
        } else {
            state.guards.truth()
        };
        let invalid = state
            .guards
            .and(no_child, leaf_invalid)
            .map_err(guard_error)?;
        let invalid = state.guards.and(pending, invalid).map_err(guard_error)?;
        if !state.guards.is_false(invalid).map_err(guard_error)? {
            return Err(unavailable());
        }
        state.set_reachable(pending).map_err(access::invalid)?;
        let mut completed = state.position(position).unwrap().clone();
        completed.initialization = ConditionalFact::known(Initialization::Initialized);
        state
            .update_position(position.clone(), completed)
            .map_err(access::invalid)?;
        state.set_reachable(when).map_err(access::invalid)?;
        Ok(())
    }

    pub fn complete_initialization_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
    ) -> Result<EvolvingTransition, ValidationError> {
        if state
            .guards
            .is_false(state.reachable())
            .map_err(guard_error)?
        {
            return Ok(EvolvingTransition::default());
        }
        self.evolving_transaction(state, |engine, state| {
            let positions = engine.resolve_evolving_storage(state, source, false)?;
            let when = state.reachable();
            for (under, position) in positions
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let position = position.as_ref().unwrap();
                state.set_reachable(under).map_err(invalid)?;
                engine.complete_evolving_position(state, position, source.label)?;
                let mut facts = state.position(position).unwrap().clone();
                facts.initializing = state.guards.falsehood();
                state
                    .update_position(position.clone(), facts)
                    .map_err(invalid)?;
            }
            state.set_reachable(when).map_err(invalid)?;
            // Publication must pass ordinary readability: no incomplete field,
            // transferred component or initialization phase may escape.
            let positions = engine.resolve_evolving(state, source, false)?;
            let action = engine.evolving_action(
                state,
                ActionKind::CompleteInitialization,
                positions.clone(),
            )?;
            Ok(EvolvingTransition {
                value: positions,
                actions: vec![action],
            })
        })
    }
}
