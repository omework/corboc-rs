//! Scalar effects use the same guarded access and storage identities as movement.
//! An assignment copies a value; it never creates an acquisition or predecessor.
use super::access::{guard_error, invalid};
use super::*;

impl Engine<'_> {
    pub(super) fn evolving_transaction<T>(
        &mut self,
        state: &mut EvolvingScopeState,
        edit: impl FnOnce(&mut Self, &mut EvolvingScopeState) -> Result<T, ValidationError>,
    ) -> Result<T, ValidationError> {
        let checkpoint = self.ids.checkpoint();
        match state.transaction(|state| edit(self, state)) {
            Ok(value) => {
                self.ids.commit(checkpoint);
                Ok(value)
            }
            Err(error) => {
                self.ids.rollback(checkpoint);
                Err(error)
            }
        }
    }

    pub(super) fn evolving_action(
        &self,
        state: &mut EvolvingScopeState,
        kind: ActionKind,
        positions: ConditionalFact<Option<OwnershipPosition>>,
    ) -> Result<EvolvingAction, ValidationError> {
        let when = state.reachable();
        let positions = ConditionalFact::select(
            &state.guards,
            when,
            &positions,
            &ConditionalFact::known(None),
        )
        .map_err(guard_error)?;
        let region = self.evolving_storage(state, &positions, when)?;
        let ty = self.evolving_storage_type(state, &region, when)?;
        let guards = positions.map(|position| {
            position
                .as_ref()
                .map(|p| {
                    p.path
                        .iter()
                        .enumerate()
                        .filter_map(|(i, c)| {
                            if let Component::Alternative(tag, _) = c {
                                let mut parent = p.clone();
                                parent.path.truncate(i);
                                Some((parent, *tag))
                            } else {
                                None
                            }
                        })
                        .collect()
                })
                .unwrap_or_default()
        });
        Ok(EvolvingAction {
            when,
            kind,
            position: positions,
            related: ConditionalFact::known(None),
            external: ConditionalFact::known(None),
            ty,
            region,
            guards,
            constant: None,
            copied_from: ConditionalFact::known(None),
        })
    }

    pub fn access_evolving(
        &self,
        state: &mut EvolvingScopeState,
        source: &Region,
        write: bool,
    ) -> Result<EvolvingTransition, ValidationError> {
        self.access_evolving_regions(state, &ConditionalFact::known(Some(source.clone())), write)
    }

    pub fn access_evolving_regions(
        &self,
        state: &mut EvolvingScopeState,
        sources: &ConditionalFact<Option<Region>>,
        write: bool,
    ) -> Result<EvolvingTransition, ValidationError> {
        if state
            .guards
            .is_false(state.reachable())
            .map_err(guard_error)?
        {
            return Ok(EvolvingTransition::default());
        }
        state.transaction(|state| {
            let when = state.reachable();
            let mut positions = ConditionalFact::known(None);
            for (under, source) in sources
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let source = source.as_ref().ok_or_else(|| {
                    ValidationError::ImplementationGap("missing guarded access operand".into())
                })?;
                state.set_reachable(under).map_err(invalid)?;
                let resolved = self.resolve_evolving(state, source, write)?;
                positions = ConditionalFact::select(&state.guards, under, &resolved, &positions)
                    .map_err(guard_error)?;
            }
            state.set_reachable(when).map_err(invalid)?;
            let action = self.evolving_action(
                state,
                if write {
                    ActionKind::Mutate
                } else {
                    ActionKind::Read
                },
                positions.clone(),
            )?;
            if write {
                state.transaction(|state| {
                    let when = state.reachable();
                    for (under, position) in positions
                        .guarded_values(&mut state.guards, when)
                        .map_err(guard_error)?
                    {
                        state.set_reachable(under).map_err(invalid)?;
                        self.invalidate_evolving_values(state, position.as_ref().unwrap())?;
                        self.invalidate_evolving_projected_values(
                            state,
                            position.as_ref().unwrap(),
                        )?;
                    }
                    state.set_reachable(when).map_err(invalid)
                })?;
            }
            Ok(EvolvingTransition {
                value: positions,
                actions: vec![action],
            })
        })
    }

    pub fn copy_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
        destination: LabelId,
    ) -> Result<EvolvingTransition, ValidationError> {
        if state
            .guards
            .is_false(state.reachable())
            .map_err(guard_error)?
        {
            return Ok(EvolvingTransition::default());
        }
        self.evolving_transaction(state, |engine, state| {
            engine.evolving_destination(state, destination)?;
            let read = engine.access_evolving(state, source, false)?;
            let read_action = &read.actions[0];
            if !engine.is_scalar(read_action.ty) {
                return Err(ValidationError::NotScalar(read_action.ty));
            }
            let mut result = engine.create_evolving(
                state,
                destination,
                &ValueShape::leaf(read_action.ty),
                false,
            )?;
            let copied = &mut result.actions[0];
            copied.kind = ActionKind::Copy;
            copied.related = read.value;
            copied.copied_from = read_action.region.clone();
            if matches!(
                engine.types.get(read_action.ty),
                Some(crate::types::Type::Builtin(
                    crate::ast::BuiltinTypeKind::Bool
                ))
            ) {
                engine.copy_evolving_boolean(state, &read_action.region, &copied.region)?;
            }
            result.actions.insert(0, read_action.clone());
            Ok(result)
        })
    }

    pub fn write_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        target: &Region,
        source: &Region,
    ) -> Result<EvolvingTransition, ValidationError> {
        self.write_evolving_regions(
            state,
            &ConditionalFact::known(Some(target.clone())),
            &ConditionalFact::known(Some(source.clone())),
        )
    }

    pub fn write_evolving_regions(
        &mut self,
        state: &mut EvolvingScopeState,
        target: &ConditionalFact<Option<Region>>,
        source: &ConditionalFact<Option<Region>>,
    ) -> Result<EvolvingTransition, ValidationError> {
        if state
            .guards
            .is_false(state.reachable())
            .map_err(guard_error)?
        {
            return Ok(EvolvingTransition::default());
        }
        self.evolving_transaction(state, |engine, state| {
            let read = engine.access_evolving_regions(state, source, false)?;
            // Freeze evaluated contents before an overlapping projected write
            // invalidates other live coordinate facts.
            let contents = if matches!(
                engine.types.get(read.actions[0].ty),
                Some(crate::types::Type::Builtin(
                    crate::ast::BuiltinTypeKind::Bool
                ))
            ) {
                Some(engine.evolving_boolean_contents(state, &read.actions[0].region)?)
            } else {
                None
            };
            let mut write = engine.access_evolving_regions(state, target, true)?;
            let mutation = &mut write.actions[0];
            let observation = &read.actions[0];
            if mutation.ty != observation.ty {
                return Err(ValidationError::TypeMismatch {
                    expected: mutation.ty,
                    actual: observation.ty,
                });
            }
            if !engine.is_scalar(mutation.ty) {
                return Err(ValidationError::NotScalar(mutation.ty));
            }
            // Compare two resource fields into a predicate, never their product
            // into paired ownership cases.
            let equal = mutation
                .region
                .bind::<bool, GuardError>(&mut state.guards, |target, _| {
                    Ok(observation
                        .region
                        .map(|source| target.is_some() && target == source))
                })
                .map_err(guard_error)?;
            let equal = equal
                .predicate(&mut state.guards, |equal| *equal)
                .map_err(guard_error)?;
            let overlap = state
                .guards
                .and(state.reachable(), equal)
                .map_err(guard_error)?;
            if !state.guards.is_false(overlap).map_err(guard_error)? {
                return Err(ValidationError::SelfAssignment);
            }
            mutation.copied_from = observation.region.clone();
            if let Some(contents) = contents {
                engine.install_evolving_boolean_contents(state, &mutation.region, &contents)?;
            }
            write.actions.insert(0, observation.clone());
            Ok(write)
        })
    }

    pub fn restrict_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
        allowed: &std::collections::BTreeSet<crate::symbol::SymbolId>,
    ) -> Result<EvolvingTransition, ValidationError> {
        if state
            .guards
            .is_false(state.reachable())
            .map_err(guard_error)?
        {
            return Ok(EvolvingTransition::default());
        }
        self.evolving_transaction(state, |engine, state| {
            let read = engine.access_evolving(state, source, false)?;
            let when = state.reachable();
            let tags = engine.declared_variant_tags(read.actions[0].ty)?;
            for (under, position) in read
                .value
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let position = position.as_ref().unwrap();
                let mut possible = state.guards.falsehood();
                for tag in tags.iter().filter(|tag| allowed.contains(tag)) {
                    let present = state
                        .structural_flag(position, StructuralField::Alternative(*tag))
                        .map_err(invalid)?;
                    possible = state.guards.or(possible, present).map_err(guard_error)?;
                }
                if !state.guards.implies(under, possible).map_err(guard_error)? {
                    return Err(ValidationError::ImpossibleAlternative);
                }
                state.set_reachable(under).map_err(invalid)?;
                for tag in tags.iter().filter(|tag| !allowed.contains(tag)) {
                    state
                        .update_structural(
                            position.clone(),
                            StructuralField::Alternative(*tag),
                            ConditionalFact::known(StructuralValue::Flag(false)),
                        )
                        .map_err(invalid)?;
                }
            }
            state.set_reachable(when).map_err(invalid)?;
            Ok(read)
        })
    }
}
