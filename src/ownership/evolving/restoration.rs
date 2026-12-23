//! Restitution reads the selected predecessor from the same conditional stack.
//! It does not create another mutable obligation table or enumerate paths.
use super::access::{guard_error, invalid};
use super::*;

impl Engine<'_> {
    pub fn restore_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
    ) -> Result<EvolvingTransition, ValidationError> {
        self.restore_evolving_selected(state, source, true, None)
    }
    pub(super) fn restore_evolving_for_assignment(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
    ) -> Result<EvolvingTransition, ValidationError> {
        self.restore_evolving_selected(state, source, false, None)
    }
    pub(super) fn restore_position_evolving(
        &mut self, state: &mut EvolvingScopeState, position: &OwnershipPosition,
    ) -> Result<EvolvingTransition, ValidationError> {
        let source = self.evolving_position_region(position)?;
        self.restore_evolving_selected(state, &source, true,
            Some(ConditionalFact::known(Some(position.clone()))))
    }
    fn restore_evolving_selected(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
        prune: bool,
        positions: Option<ConditionalFact<Option<OwnershipPosition>>>,
    ) -> Result<EvolvingTransition, ValidationError> {
        let when = state.reachable();
        if state.guards.is_false(when).map_err(guard_error)? {
            return Ok(EvolvingTransition::default());
        }
        let checkpoint = self.ids.checkpoint();
        let result = state.transaction(|state| {
            let holders = match positions {
                Some(positions) => positions,
                None => self.resolve_evolving(state, source, false)?,
            };
            let mut related = ConditionalFact::known(None);
            let mut external = ConditionalFact::known(None);
            let mut physical = ConditionalFact::known(None);
            let mut expected = None;
            let mut actions = vec![];
            for (holder_when, holder) in holders
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let holder = holder
                    .as_ref()
                    .ok_or_else(|| ValidationError::UnknownLabel(source.label))?;
                let regions = state.structural(holder, StructuralField::Region);
                for (region_when, region) in regions
                    .guarded_values(&mut state.guards, holder_when)
                    .map_err(guard_error)?
                {
                    let StructuralValue::Region(Some(region)) = region else {
                        return Err(ValidationError::DanglingTarget(holder.clone()));
                    };
                    let root = state
                        .stack(region)
                        .ok_or_else(|| ValidationError::DanglingTarget(holder.clone()))?;
                    let predecessor = state
                        .stacks
                        .predecessor(&mut state.guards, root, holder, region_when)
                        .map_err(|e| invalid(e.into()))?;
                    let storage = state.structural(holder, StructuralField::Storage);
                    for (storage_when, storage) in storage
                        .guarded_values(&mut state.guards, region_when)
                        .map_err(guard_error)?
                    {
                        let StructuralValue::Storage(Some(address)) = storage else {
                            return Err(ValidationError::DanglingTarget(holder.clone()));
                        };
                        let ty = self
                            .ids
                            .address(*address)
                            .ok_or(StateError::InvalidAddress(*address))?
                            .ty;
                        if let Some(expected) = expected {
                            if expected != ty {
                                return Err(ValidationError::TypeMismatch {
                                    expected,
                                    actual: ty,
                                });
                            }
                        } else {
                            expected = Some(ty);
                        }
                        for (target_when, target) in predecessor
                            .guarded_values(&mut state.guards, storage_when)
                            .map_err(guard_error)?
                        {
                            state.set_reachable(target_when).map_err(invalid)?;
                            let mut refresh = None;
                            match target {
                                ConditionalTop::Empty => {
                                    return Err(ValidationError::NoRestitution(holder.clone()));
                                }
                                ConditionalTop::Input(input) => {
                                    // Return the complete symbolic input, including
                                    // its unchanged inherited child tails. Local
                                    // loans and unrelated tails cannot escape in
                                    // this restoration. No child is destroyed.
                                    self.restore_external_children_evolving(state, holder, input)?;
                                    external = ConditionalFact::select(
                                        &state.guards,
                                        target_when,
                                        &ConditionalFact::known(Some(input.clone())),
                                        &external,
                                    )
                                    .map_err(guard_error)?;
                                }
                                ConditionalTop::Owner(target) => {
                                    let alive =
                                        state.owner_live_when(target.owner).map_err(invalid)?;
                                    if !state
                                        .guards
                                        .implies(target_when, alive)
                                        .map_err(guard_error)?
                                    {
                                        return Err(ValidationError::DanglingTarget(
                                            target.clone(),
                                        ));
                                    }
                                    let old = state
                                        .position(target)
                                        .ok_or_else(|| {
                                            ValidationError::DanglingTarget(target.clone())
                                        })?
                                        .clone();
                                    let initialized = old
                                        .initialization
                                        .predicate(&mut state.guards, |i| {
                                            *i == Initialization::Initialized
                                        })
                                        .map_err(guard_error)?;
                                    if !state
                                        .guards
                                        .implies(target_when, initialized)
                                        .map_err(guard_error)?
                                    {
                                        return Err(ValidationError::DanglingTarget(
                                            target.clone(),
                                        ));
                                    }
                                    let target_storage =
                                        state.structural(target, StructuralField::Storage);
                                    for (_, target_storage) in target_storage
                                        .guarded_values(&mut state.guards, target_when)
                                        .map_err(guard_error)?
                                    {
                                        let StructuralValue::Storage(Some(target_address)) =
                                            target_storage
                                        else {
                                            return Err(ValidationError::DanglingTarget(
                                                target.clone(),
                                            ));
                                        };
                                        let target_type = self
                                            .ids
                                            .address(*target_address)
                                            .ok_or(StateError::InvalidAddress(*target_address))?
                                            .ty;
                                        if target_type != ty {
                                            return Err(ValidationError::TypeMismatch {
                                                expected: target_type,
                                                actual: ty,
                                            });
                                        }
                                    }
                                    let read = state.position(holder).unwrap().read;
                                    let prune_when =
                                        state.guards.and(target_when, read).map_err(guard_error)?;
                                    if prune
                                        && !state
                                            .guards
                                            .is_false(prune_when)
                                            .map_err(guard_error)?
                                    {
                                        state.set_reachable(prune_when).map_err(invalid)?;
                                        self.prune_evolving_read_projections(
                                            state, holder, target,
                                        )?;
                                    }
                                    state.set_reachable(target_when).map_err(invalid)?;
                                    if let Some(field) = self.containing_field(target) {
                                        state.check_field_restitution(field, holder, target_when)?;
                                    }
                                    self.copy_evolving_structure(state, holder, target, false)?;
                                    let mut restored = state.position(target).unwrap().clone();
                                    restored.read = old.read;
                                    state
                                        .update_position(target.clone(), restored)
                                        .map_err(invalid)?;
                                    refresh = Some(target.clone());
                                    related = ConditionalFact::select(
                                        &state.guards,
                                        target_when,
                                        &ConditionalFact::known(Some(target.clone())),
                                        &related,
                                    )
                                    .map_err(guard_error)?;
                                }
                            }
                            let current_root = state
                                .stack(region)
                                .ok_or_else(|| ValidationError::DanglingTarget(holder.clone()))?;
                            let popped = state
                                .stacks
                                .pop_when(&mut state.guards, current_root, holder, target_when)
                                .map_err(|e| invalid(e.into()))?;
                            state
                                .update_stack(region.clone(), popped)
                                .map_err(invalid)?;
                            let mut ended = state.position(holder).unwrap().clone();
                            ended.initialization = ConditionalFact::known(Initialization::Ended);
                            state
                                .update_position(holder.clone(), ended)
                                .map_err(invalid)?;
                            if let Some(target) = refresh
                                && prune
                            {
                                self.refresh_evolving_selection_guards(state, &target)?;
                            }
                            physical = ConditionalFact::select(
                                &state.guards,
                                target_when,
                                &ConditionalFact::known(Some(*address)),
                                &physical,
                            )
                            .map_err(guard_error)?;
                        }
                    }
                }
            }
            state.set_reachable(when).map_err(invalid)?;
            for (under, holder) in holders.guarded_values(&mut state.guards, when).map_err(guard_error)? {
                if let Some(holder) = holder {
                    state.set_reachable(under).map_err(invalid)?;
                    self.end_position_binding_evolving(state, holder)?;
                }
            }
            state.set_reachable(when).map_err(invalid)?;
            actions.push(EvolvingAction {
                when,
                kind: ActionKind::Restore,
                position: holders.clone(),
                related,
                external,
                ty: expected.ok_or_else(|| ValidationError::UnknownLabel(source.label))?,
                region: physical,
                guards: holders.map(|p| {
                    p.as_ref()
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
                }),
                constant: None,
                copied_from: ConditionalFact::known(None),
            });
            Ok(EvolvingTransition {
                value: ConditionalFact::known(None),
                actions,
            })
        });
        match result {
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

    /// Retire local mirrors of a whole value returned to an external input
    /// endpoint. Every outstanding child obligation must already be that same
    /// input's typed child. This is substitution of a saved input schema, not
    /// an assumption that all children are definitive or debt-free.
    fn restore_external_children_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        parent: &OwnershipPosition,
        input: &InputRegion,
    ) -> Result<(), ValidationError> {
        let when = state.reachable();
        for component in state.child_fields(parent) {
            let present = state
                .relevant_child_when(parent, component)
                .map_err(invalid)?;
            let under = state.guards.and(when, present).map_err(guard_error)?;
            if state.guards.is_false(under).map_err(guard_error)? {
                continue;
            }
            let mut child = parent.clone();
            child.path.push(component);
            let available = state
                .position_available_when(&child, self.ids)
                .map_err(invalid)?;
            if !state
                .guards
                .implies(under, available)
                .map_err(guard_error)?
            {
                return Err(ValidationError::InvalidLink(child));
            }
            let mut expected = input.clone();
            expected.path.push(component);
            let regions = state.structural(&child, StructuralField::Region);
            for (at, region) in regions
                .guarded_values(&mut state.guards, under)
                .map_err(guard_error)?
            {
                let StructuralValue::Region(Some(region)) = region else {
                    return Err(ValidationError::DanglingTarget(child.clone()));
                };
                let stack = state
                    .stack(region)
                    .ok_or_else(|| ValidationError::DanglingTarget(child.clone()))?;
                let predecessor = state
                    .stacks
                    .predecessor(&mut state.guards, stack, &child, at)
                    .map_err(|e| invalid(e.into()))?;
                for (active, tail) in predecessor
                    .guarded_values(&mut state.guards, at)
                    .map_err(guard_error)?
                {
                    if !matches!(tail, ConditionalTop::Empty)
                        && *tail != ConditionalTop::Input(expected.clone())
                    {
                        return Err(ValidationError::ImplementationGap("external restitution changes a contained input relationship not declared by the signature".into()));
                    }
                    state.set_reachable(active).map_err(invalid)?;
                    self.restore_external_children_evolving(state, &child, &expected)?;
                    let stack = state
                        .stack(region)
                        .ok_or_else(|| ValidationError::DanglingTarget(child.clone()))?;
                    let popped = state
                        .stacks
                        .pop_when(&mut state.guards, stack, &child, active)
                        .map_err(|e| invalid(e.into()))?;
                    state
                        .update_stack(region.clone(), popped)
                        .map_err(invalid)?;
                    let mut facts = state.position(&child).unwrap().clone();
                    facts.initialization = ConditionalFact::known(Initialization::Ended);
                    state
                        .update_position(child.clone(), facts)
                        .map_err(invalid)?;
                }
            }
        }
        state.set_reachable(when).map_err(invalid)?;
        Ok(())
    }
}
