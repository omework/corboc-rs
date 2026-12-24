//! Only free projection metadata may be forgotten. Empty acquisitions still
//! have predecessors and therefore fail this test until they are restituted.
use super::access::{guard_error, invalid};
use super::*;

impl Engine<'_> {
    /// Only selections evaluated by the ending lexical activation are
    /// eligible here. Paused caller selections remain pending; live temporary
    /// acquisitions (including empty intervals) keep their owner-stack links.
    pub(super) fn prune_ending_scope_projections_evolving(
        &self,
        state: &mut EvolvingScopeState,
    ) -> Result<(), ValidationError> {
        let when = state.reachable();
        let projections = state
            .frames
            .last()
            .unwrap()
            .projections
            .values()
            .cloned()
            .collect::<Vec<_>>();
        for projection in projections {
            for (under, component) in projection
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let Some(component @ (Component::Selected(_) | Component::Interval(..))) =
                    component
                else {
                    continue;
                };
                self.prune_indexed(state, Some(*component), under)?;
            }
        }
        state.set_reachable(when).map_err(invalid)
    }

    pub fn prune_selections_evolving(
        &self,
        state: &mut EvolvingScopeState,
    ) -> Result<(), ValidationError> {
        state.transaction(|state| self.prune_indexed(state, None, state.reachable()))
    }

    /// Keep the binding guard and the exact route to each indexed parent.
    /// A parent overlay may remain indexed while a child hides it. Recheck
    /// every ancestor edge, including the active alternative of an enum.
    fn prune_indexed(
        &self,
        state: &mut EvolvingScopeState,
        selection: Option<Component>,
        when: GuardId,
    ) -> Result<(), ValidationError> {
        let parents = state.selection_parents(selection);
        let labels = state.labels_for(parents.iter().map(|p| p.owner));
        for label in labels {
            let bindings = state.binding(label).unwrap().clone();
            for (live, binding) in bindings
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let EncounteredBinding::Position { position: root, .. } = binding else {
                    continue;
                };
                let mut matches: Vec<_> = parents
                    .iter()
                    .filter(|parent| {
                        parent.owner == root.owner
                            && parent.scope == root.scope
                            && parent.address == root.address
                            && parent.path.starts_with(&root.path)
                    })
                    .collect();
                // Lexical pruning previously pushed children in ascending
                // order onto a LIFO worklist. Preserve parent-before-child
                // and reverse sibling order for overlapping descriptors.
                if selection.is_some() {
                    matches.sort_by(|a, b| {
                        a.path
                            .iter()
                            .map(std::cmp::Reverse)
                            .cmp(b.path.iter().map(std::cmp::Reverse))
                    });
                }
                for parent in matches {
                    let mut position = root.clone();
                    let mut active = live;
                    for &edge in &parent.path[root.path.len()..] {
                        if Some(edge) == selection {
                            active = state.guards.falsehood();
                            break;
                        }
                        let present = state
                            .relevant_child_when(&position, edge)
                            .map_err(invalid)?;
                        active = state.guards.and(active, present).map_err(guard_error)?;
                        if state.guards.is_false(active).map_err(guard_error)? {
                            break;
                        }
                        position.path.push(edge);
                    }
                    if state.guards.is_false(active).map_err(guard_error)? {
                        continue;
                    }
                    if let Some(key) = selection {
                        let present = state.relevant_child_when(parent, key).map_err(invalid)?;
                        active = state.guards.and(active, present).map_err(guard_error)?;
                        if state.guards.is_false(active).map_err(guard_error)? {
                            continue;
                        }
                        position.path.push(key);
                        let free = self.free_evolving_projection_when(state, &position, active)?;
                        if !state.guards.is_false(free).map_err(guard_error)? {
                            state.set_reachable(free).map_err(invalid)?;
                            self.discard_evolving_projection(state, &position)?;
                        }
                    } else {
                        state.set_reachable(active).map_err(invalid)?;
                        self.prune_evolving_free_children(state, parent)?;
                    }
                }
            }
        }
        state.set_reachable(when).map_err(invalid)
    }

    pub fn finish_scalar_projection_evolving(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
    ) -> Result<(), ValidationError> {
        if !matches!(position.path.last(), Some(Component::Selected(_))) {
            return Ok(());
        }
        state.transaction(|state| {
            let when = state.reachable();
            let present = state.position_present_when(position).map_err(invalid)?;
            let present = state.guards.and(when, present).map_err(guard_error)?;
            if state.guards.is_false(present).map_err(guard_error)? {
                return Ok(());
            }
            let storage = self.evolving_storage(
                state,
                &ConditionalFact::known(Some(position.clone())),
                present,
            )?;
            let ty = self.evolving_storage_type(state, &storage, present)?;
            if !self.is_scalar(ty) {
                return Ok(());
            }
            let free = self.free_evolving_projection_when(state, position, present)?;
            let mut required = state.guards.falsehood();
            for depth in 0..position.path.len() {
                let mut ancestor = position.clone();
                ancestor.path.truncate(depth);
                let regions = state.structural(&ancestor, StructuralField::Region);
                for (under, region) in regions
                    .guarded_values(&mut state.guards, free)
                    .map_err(guard_error)?
                {
                    let StructuralValue::Region(Some(region)) = region else {
                        continue;
                    };
                    let Some(root) = state.stack(region) else {
                        continue;
                    };
                    let member = state
                        .stacks
                        .contains_when(&mut state.guards, root, &ancestor)
                        .map_err(|e| invalid(e.into()))?;
                    let under = state.guards.and(under, member).map_err(guard_error)?;
                    if state.guards.is_false(under).map_err(guard_error)? {
                        continue;
                    }
                    let predecessor = state
                        .stacks
                        .member_predecessor(&mut state.guards, root, &ancestor, under)
                        .map_err(|e| invalid(e.into()))?;
                    for (target_when, target) in predecessor
                        .guarded_values(&mut state.guards, under)
                        .map_err(guard_error)?
                    {
                        let preserve = match target {
                            ConditionalTop::Empty => state.guards.falsehood(),
                            // Unknown incoming metadata is not proof of absence.
                            ConditionalTop::Input(_) => target_when,
                            ConditionalTop::Owner(target) => {
                                let mut prior = target.clone();
                                prior.path.extend_from_slice(&position.path[depth..]);
                                let exists =
                                    state.position_present_when(&prior).map_err(invalid)?;
                                state.guards.and(target_when, exists).map_err(guard_error)?
                            }
                        };
                        required = state.guards.or(required, preserve).map_err(guard_error)?;
                    }
                }
            }
            let unused = state.guards.not(required).map_err(guard_error)?;
            let unused = state.guards.and(free, unused).map_err(guard_error)?;
            if !state.guards.is_false(unused).map_err(guard_error)? {
                state.set_reachable(unused).map_err(invalid)?;
                self.discard_evolving_projection(state, position)?;
            }
            state.set_reachable(when).map_err(invalid)?;
            Ok(())
        })
    }

    pub(super) fn free_evolving_projection_when(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
        when: GuardId,
    ) -> Result<GuardId, ValidationError> {
        let active = state.position_active_when(position).map_err(invalid)?;
        let when = state.guards.and(when, active).map_err(guard_error)?;
        let mut free = state.guards.falsehood();
        let regions = state.structural(position, StructuralField::Region);
        for (under, region) in regions
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            let StructuralValue::Region(Some(region)) = region else {
                continue;
            };
            let Some(root) = state.stack(region) else {
                continue;
            };
            let predecessor = state
                .stacks
                .predecessor(&mut state.guards, root, position, under)
                .map_err(|e| invalid(e.into()))?;
            let definitive = predecessor
                .predicate(&mut state.guards, |p| *p == ConditionalTop::Empty)
                .map_err(guard_error)?;
            let definitive = state.guards.and(under, definitive).map_err(guard_error)?;
            free = state.guards.or(free, definitive).map_err(guard_error)?;
        }
        // Do not skip empty descendants, unlike ordinary byte availability.
        // All present links matter when discarding a projection descriptor.
        for component in state.child_fields(position) {
            let present = state
                .structural_flag(position, StructuralField::Child(component))
                .map_err(invalid)?;
            let mut child = position.clone();
            child.path.push(component);
            let child_free = self.free_evolving_projection_when(state, &child, when)?;
            let absent = state.guards.not(present).map_err(guard_error)?;
            let permitted = state.guards.or(absent, child_free).map_err(guard_error)?;
            free = state.guards.and(free, permitted).map_err(guard_error)?;
        }
        Ok(free)
    }

    fn discard_evolving_projection(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
    ) -> Result<(), ValidationError> {
        let when = state.reachable();
        for component in state.child_fields(position) {
            let present = state
                .structural_flag(position, StructuralField::Child(component))
                .map_err(invalid)?;
            let under = state.guards.and(when, present).map_err(guard_error)?;
            if state.guards.is_false(under).map_err(guard_error)? {
                continue;
            }
            let mut child = position.clone();
            child.path.push(component);
            state.set_reachable(under).map_err(invalid)?;
            self.discard_evolving_projection(state, &child)?;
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
        state
            .update_position(position.clone(), facts)
            .map_err(invalid)?;
        if let Some((&component, parent_path)) = position.path.split_last() {
            let mut parent = position.clone();
            parent.path = parent_path.to_vec();
            state
                .update_structural(
                    parent,
                    StructuralField::Child(component),
                    ConditionalFact::known(StructuralValue::Flag(false)),
                )
                .map_err(invalid)?;
        }
        Ok(())
    }

    pub(super) fn prune_evolving_read_projections(
        &self,
        state: &mut EvolvingScopeState,
        holder: &OwnershipPosition,
        predecessor: &OwnershipPosition,
    ) -> Result<(), ValidationError> {
        let when = state.reachable();
        for component in state.child_fields(holder) {
            let present = state
                .structural_flag(holder, StructuralField::Child(component))
                .map_err(invalid)?;
            let child_when = state.guards.and(when, present).map_err(guard_error)?;
            if state.guards.is_false(child_when).map_err(guard_error)? {
                continue;
            }
            let mut child = holder.clone();
            child.path.push(component);
            let mut prior = predecessor.clone();
            prior.path.push(component);
            let old = state
                .structural_flag(predecessor, StructuralField::Child(component))
                .map_err(invalid)?;
            let mut removed = state.guards.falsehood();
            if matches!(component, Component::Selected(_) | Component::Interval(..)) {
                let new = state.guards.not(old).map_err(guard_error)?;
                let free = self.free_evolving_projection_when(state, &child, child_when)?;
                removed = state.guards.and(child_when, new).map_err(guard_error)?;
                removed = state.guards.and(removed, free).map_err(guard_error)?;
                if !state.guards.is_false(removed).map_err(guard_error)? {
                    state.set_reachable(removed).map_err(invalid)?;
                    self.discard_evolving_projection(state, &child)?;
                }
            }
            let retained = state.guards.not(removed).map_err(guard_error)?;
            let retained = state
                .guards
                .and(child_when, retained)
                .map_err(guard_error)?;
            if !state.guards.is_false(retained).map_err(guard_error)? {
                state.set_reachable(retained).map_err(invalid)?;
                self.prune_evolving_read_projections(state, &child, &prior)?;
            }
        }
        state.set_reachable(when).map_err(invalid)?;
        Ok(())
    }

    pub(super) fn prune_evolving_free_children(
        &self,
        state: &mut EvolvingScopeState,
        parent: &OwnershipPosition,
    ) -> Result<(), ValidationError> {
        let when = state.reachable();
        for component in state.child_fields(parent).into_iter().filter(|component| {
            matches!(component, Component::Selected(_) | Component::Interval(..))
        }) {
            let present = state
                .structural_flag(parent, StructuralField::Child(component))
                .map_err(invalid)?;
            let mut child = parent.clone();
            child.path.push(component);
            let present = state.guards.and(when, present).map_err(guard_error)?;
            let free = self.free_evolving_projection_when(state, &child, present)?;
            if !state.guards.is_false(free).map_err(guard_error)? {
                state.set_reachable(free).map_err(invalid)?;
                self.discard_evolving_projection(state, &child)?;
            }
        }
        state.set_reachable(when).map_err(invalid)?;
        Ok(())
    }

    pub(super) fn refresh_evolving_selection_guards(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
    ) -> Result<(), ValidationError> {
        for depth in (0..position.path.len()).rev() {
            if matches!(
                position.path[depth],
                Component::Selected(_) | Component::Interval(..) | Component::Element(_)
            ) {
                let mut parent = position.clone();
                parent.path.truncate(depth);
                self.prune_evolving_free_children(state, &parent)?;
            }
        }
        Ok(())
    }
}
