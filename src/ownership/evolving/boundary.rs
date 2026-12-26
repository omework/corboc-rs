//! Scope/call settlement reads guarded position relationships from the same
//! owner stacks. Shadow schemas are not an inventory of active possessions.
use super::access::{guard_error, invalid};
use super::*;

#[derive(Clone, Debug)]
pub(super) struct Relationship {
    pub holder: OwnershipPosition,
    pub when: GuardId,
    pub predecessor: ConditionalFact<ConditionalTop<OwnershipPosition>>,
}
impl Engine<'_> {
    fn lift_evolving_boundary_target(
        &self,
        state: &mut EvolvingScopeState,
        target: &OwnershipPosition,
    ) -> Result<ConditionalFact<Option<OwnershipPosition>>, ValidationError> {
        let when = state.reachable();
        let mut remaining = when;
        let mut result = ConditionalFact::known(None);
        // A member's address is distinct from its carrier. Rebase the
        // receiver acquisition as a whole, keeping the live target on its
        // existing stack. Bypassing only the member would strand the carrier.
        if let Some(binding) = self
            .ids
            .owner_label(target.owner)
            .and_then(|label| state.binding(label))
            .cloned()
        {
            for (under, entry) in binding
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let EncounteredBinding::Position { position, .. } = entry else {
                    continue;
                };
                if position.owner != target.owner || position.address == target.address {
                    continue;
                }
                let covered = self.resource_covered_evolving(state, position, target)?;
                let live = state.guards.and(under, covered).map_err(guard_error)?;
                if state.guards.is_false(live).map_err(guard_error)? {
                    continue;
                }
                let temporary = state.temporary_when(position, live)?;
                if !state.guards.implies(live, temporary).map_err(guard_error)? {
                    return Err(ValidationError::EscapingLocalTarget(target.clone()));
                }
                result = ConditionalFact::select(
                    &state.guards,
                    live,
                    &ConditionalFact::known(Some(position.clone())),
                    &result,
                )
                .map_err(guard_error)?;
                let outside = state.guards.not(live).map_err(guard_error)?;
                remaining = state.guards.and(remaining, outside).map_err(guard_error)?;
            }
        }
        for depth in 0..=target.path.len() {
            if state.guards.is_false(remaining).map_err(guard_error)? {
                break;
            }
            let mut node = target.clone();
            node.path.truncate(depth);
            let storage = self.evolving_storage(
                state,
                &ConditionalFact::known(Some(node.clone())),
                remaining,
            )?;
            let ty = self.evolving_storage_type(state, &storage, remaining)?;
            if depth == target.path.len()
                || !matches!(
                    self.types.get(ty),
                    Some(crate::types::Type::Partial { .. } | crate::types::Type::Callable(_))
                )
            {
                result = ConditionalFact::select(
                    &state.guards,
                    remaining,
                    &ConditionalFact::known(Some(node)),
                    &result,
                )
                .map_err(guard_error)?;
                break;
            }
            let mut definitive = state.guards.falsehood();
            for (under, region) in state
                .structural(&node, StructuralField::Region)
                .guarded_values(&mut state.guards, remaining)
                .map_err(guard_error)?
            {
                let StructuralValue::Region(Some(region)) = region else {
                    return Err(ValidationError::DanglingTarget(node));
                };
                let root = state
                    .stack(region)
                    .ok_or_else(|| ValidationError::DanglingTarget(node.clone()))?;
                let predecessor = state
                    .stacks
                    .member_predecessor(&mut state.guards, root, &node, under)
                    .map_err(|e| invalid(e.into()))?;
                let empty = predecessor
                    .predicate(&mut state.guards, |p| *p == ConditionalTop::Empty)
                    .map_err(guard_error)?;
                let empty = state.guards.and(under, empty).map_err(guard_error)?;
                definitive = state.guards.or(definitive, empty).map_err(guard_error)?;
            }
            let not_definitive = state.guards.not(definitive).map_err(guard_error)?;
            let stop = state
                .guards
                .and(remaining, not_definitive)
                .map_err(guard_error)?;
            result = ConditionalFact::select(
                &state.guards,
                stop,
                &ConditionalFact::known(Some(node)),
                &result,
            )
            .map_err(guard_error)?;
            remaining = state
                .guards
                .and(remaining, definitive)
                .map_err(guard_error)?;
        }
        Ok(result)
    }

    #[cfg(test)]
    pub(super) fn rebase_evolving_survivors(
        &mut self,
        state: &mut EvolvingScopeState,
        ending: &HashSet<OwnerId>,
        outgoing: &[ConditionalFact<Option<OwnershipPosition>>],
    ) -> Result<Vec<EvolvingAction>, ValidationError> {
        let when = state.reachable();
        let membership = ending.iter().map(|&owner| (owner, when)).collect();
        self.rebase_evolving_survivor_memberships(state, &membership, outgoing)
    }

    pub(super) fn rebase_evolving_survivor_memberships(
        &mut self,
        state: &mut EvolvingScopeState,
        ending: &HashMap<OwnerId, GuardId>,
        outgoing: &[ConditionalFact<Option<OwnershipPosition>>],
    ) -> Result<Vec<EvolvingAction>, ValidationError> {
        self.evolving_transaction(state, |engine, state| {
            let when = state.reachable();
            let mut actions = vec![];
            loop {
                state.set_reachable(when).map_err(invalid)?;
                let mut selected = None;
                for link in engine.evolving_relationships(
                    state,
                    ending.keys().copied(),
                    LinkRole::Target,
                )? {
                    let holder_end = ending
                        .get(&link.holder.owner)
                        .copied()
                        .unwrap_or(state.guards.falsehood());
                    let holder_survives = state.guards.not(holder_end).map_err(guard_error)?;
                    let live = state
                        .guards
                        .and(link.when, holder_survives)
                        .map_err(guard_error)?;
                    for (under, target) in link
                        .predecessor
                        .guarded_values(&mut state.guards, live)
                        .map_err(guard_error)?
                    {
                        if let ConditionalTop::Owner(target) = target {
                            let ends = ending
                                .get(&target.owner)
                                .copied()
                                .unwrap_or(state.guards.falsehood());
                            let under = state.guards.and(under, ends).map_err(guard_error)?;
                            if !state.guards.is_false(under).map_err(guard_error)? {
                                selected = Some((under, target.clone(), link.holder.clone()));
                                break;
                            }
                        }
                    }
                    if selected.is_some() {
                        break;
                    }
                }
                let Some((under, target, holder)) = selected else {
                    break;
                };
                state.set_reachable(under).map_err(invalid)?;
                let targets = engine.lift_evolving_boundary_target(state, &target)?;
                let mut allow_definitive = state.guards.falsehood();
                for root in outgoing {
                    for (reach, root) in root.guarded_values(&mut state.guards, under).map_err(guard_error)? {
                        if let Some(root) = root {
                            let covers = engine.resource_covered_evolving(state, root, &holder)?;
                            let covers = state.guards.and(reach, covers).map_err(guard_error)?;
                            allow_definitive = state.guards.or(allow_definitive, covers).map_err(guard_error)?;
                        }
                    }
                }
                for (target_when, target) in targets
                    .guarded_values(&mut state.guards, under)
                    .map_err(guard_error)?
                {
                    state.set_reachable(target_when).map_err(invalid)?;
                    actions.extend(engine.rebase_evolving_position(
                        state,
                        target.as_ref().unwrap(),
                        allow_definitive,
                    )?);
                }
            }
            state.set_reachable(when).map_err(invalid)?;
            Ok(actions)
        })
    }

    /// Collapse one already-selected ending position. The boundary policy
    /// chooses the whole acquisition/group member first; this edit does not
    /// authorize a partial definitive move from an ordinary object.
    pub(super) fn rebase_evolving_position(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &OwnershipPosition,
        allow_definitive: GuardId,
    ) -> Result<Vec<EvolvingAction>, ValidationError> {
        self.evolving_transaction(state,|engine,state| {
            let when = state.reachable();
            let mut actions = vec![];
            let regions = state.structural(source,StructuralField::Region);
            for (region_when,region) in regions.guarded_values(&mut state.guards,when).map_err(guard_error)? {
                let StructuralValue::Region(Some(region)) = region else { return Err(ValidationError::DanglingTarget(source.clone())); };
                let root = state.stack(region).ok_or_else(|| ValidationError::DanglingTarget(source.clone()))?;
                let predecessor = state.stacks.member_predecessor(&mut state.guards,root,source,region_when).map_err(|e| invalid(e.into()))?;
                for (under,target) in predecessor.guarded_values(&mut state.guards,region_when).map_err(guard_error)? {
                    state.set_reachable(under).map_err(invalid)?;
                    let mut action = engine.evolving_action(state,ActionKind::Rebase,ConditionalFact::known(Some(source.clone())))?;
                    match target {
                        ConditionalTop::Empty => {
                            if !state.guards.implies(under,allow_definitive).map_err(guard_error)? { return Err(ValidationError::EscapingLocalTarget(source.clone())); }
                            // Promoting a whole value cannot promote a loan of
                            // only its ordinary subobject to definitive ownership.
                            for link in engine.evolving_relationships(state, [source.owner], LinkRole::Target)? {
                                for (_,target) in link.predecessor.guarded_values(&mut state.guards,link.when).map_err(guard_error)? {
                                    if let ConditionalTop::Owner(target) = target
                                        && target.owner == source.owner && target.path.starts_with(&source.path) && target.path != source.path {
                                        return Err(ValidationError::EscapingLocalTarget(target.clone()));
                                    }
                                }
                            }
                            action.kind = ActionKind::Retain;
                        }
                        ConditionalTop::Input(input) => {
                            // Whole-value delegation is representable. Concrete
                            // contained links require the actual input receiver,
                            // not a fabricated endpoint/owner from its number.
                            for link in engine.evolving_relationships(state, [source.owner], LinkRole::HolderOrTarget)? {
                                let contained = link.holder.owner == source.owner && link.holder.path.starts_with(&source.path) && link.holder.path != source.path;
                                for (_,target) in link.predecessor.guarded_values(&mut state.guards,link.when).map_err(guard_error)? {
                                    if (contained && *target != ConditionalTop::Empty)
                                        || matches!(target,ConditionalTop::Owner(target) if target.owner == source.owner && target.path.starts_with(&source.path) && target.path != source.path) {
                                        return Err(ValidationError::ImplementationGap("external rebase requires instantiated contained ownership links".into()));
                                    }
                                }
                            }
                            action.external = ConditionalFact::select(&state.guards,under,&ConditionalFact::known(Some(input.clone())),&ConditionalFact::known(None)).map_err(guard_error)?;
                        }
                        ConditionalTop::Owner(target) => {
                            if target.owner == source.owner { return Err(ValidationError::InvalidLink(source.clone())); }
                            let present = state.position_present_when(target).map_err(invalid)?;
                            if !state.guards.implies(under,present).map_err(guard_error)? { return Err(ValidationError::DanglingTarget(target.clone())); }
                            let target_storage = engine.evolving_storage(state,&ConditionalFact::known(Some(target.clone())),under)?;
                            let ty = engine.evolving_storage_type(state,&target_storage,under)?;
                            if ty != action.ty { return Err(ValidationError::TypeMismatch { expected:ty,actual:action.ty }); }
                            let read = state.position(target).unwrap().read;
                            engine.copy_evolving_boundary_structure(state,source,target)?;
                            let mut restored = state.position(target).unwrap().clone();restored.read = read;
                            state.update_position(target.clone(),restored).map_err(invalid)?;
                            action.related = ConditionalFact::select(&state.guards,under,&ConditionalFact::known(Some(target.clone())),&ConditionalFact::known(None)).map_err(guard_error)?;
                        }
                    }
                    let current = state.stack(region).ok_or_else(|| ValidationError::DanglingTarget(source.clone()))?;
                    let bypassed = state.stacks.bypass_when(&mut state.guards,current,source,under).map_err(|e| invalid(e.into()))?;
                    state.update_stack(region.clone(),bypassed).map_err(invalid)?;
                    let mut ended = state.position(source).ok_or_else(|| ValidationError::DanglingTarget(source.clone()))?.clone();
                    ended.initialization = ConditionalFact::known(Initialization::Ended);
                    state.update_position(source.clone(),ended).map_err(invalid)?;
                    if let Some((&component,parent_path)) = source.path.split_last() {
                        let mut parent = source.clone();parent.path = parent_path.to_vec();
                        state.update_structural(parent,StructuralField::Child(component),ConditionalFact::known(StructuralValue::Flag(false))).map_err(invalid)?;
                    } else {
                        let label = engine.ids.owner_label(source.owner).ok_or_else(|| ValidationError::DanglingTarget(source.clone()))?;
                        state.update_binding(label,ConditionalFact::known(EncounteredBinding::Ended)).map_err(invalid)?;
                    }
                    if let ConditionalTop::Owner(target) = target { engine.refresh_evolving_selection_guards(state,target)?; }
                    actions.push(action);
                }
            }
            state.set_reachable(when).map_err(invalid)?;
            Ok(actions)
        })
    }

    pub(super) fn evolving_relationships(
        &self,
        state: &mut EvolvingScopeState,
        owners: impl IntoIterator<Item = OwnerId>,
        role: LinkRole,
    ) -> Result<Vec<Relationship>, ValidationError> {
        let when = state.reachable();
        #[cfg(test)]
        let owners = owners.into_iter().collect::<Vec<_>>();
        #[cfg(test)]
        let expected = owners.clone();
        let regions = state.link_regions(owners, role).map_err(invalid)?;
        // Compare omitted stacks with the complete guarded relationship walk.
        #[cfg(test)]
        for region in state.stack_regions() {
            if !regions.contains(&region) {
                for link in self
                    .evolving_region_relationships(state, &region, when)
                    .expect("excluded stack must have valid links")
                {
                    assert!(
                        role != LinkRole::HolderOrTarget || !expected.contains(&link.holder.owner)
                    );
                    for (_, target) in link
                        .predecessor
                        .guarded_values(&mut state.guards, link.when)
                        .map_err(guard_error)?
                    {
                        assert!(
                            !matches!(target, ConditionalTop::Owner(p) if expected.contains(&p.owner))
                        );
                    }
                }
            }
        }
        let mut result = vec![];
        for region in regions {
            result.extend(self.evolving_region_relationships(state, &region, when)?);
        }
        Ok(result)
    }
    pub(super) fn evolving_region_relationships(
        &self,
        state: &mut EvolvingScopeState,
        region: &StackRegion,
        when: GuardId,
    ) -> Result<Vec<Relationship>, ValidationError> {
        let mut result = vec![];
        if state.stack(region).is_none() {
            return Ok(result);
        }
        let root = state.stack(region).unwrap();
        for (holder, member, predecessor) in state
            .stacks
            .entries(&mut state.guards, root, when)
            .map_err(|e| invalid(e.into()))?
        {
            let present = state.position_present_when(&holder).map_err(invalid)?;
            let mut live = state.guards.and(member, present).map_err(guard_error)?;
            // A node below a masked ancestor is a historical schema. Its
            // actual children live under the selected receiving owner.
            for depth in 0..holder.path.len() {
                let mut ancestor = holder.clone();
                ancestor.path.truncate(depth);
                let active = state.position_active_when(&ancestor).map_err(invalid)?;
                live = state.guards.and(live, active).map_err(guard_error)?;
            }
            if !state.guards.is_false(live).map_err(guard_error)? {
                let matches_region = state
                    .structural(&holder, StructuralField::Region)
                    .predicate(&mut state.guards, |value| {
                        *value == StructuralValue::Region(Some(region.to_owned()))
                    })
                    .map_err(guard_error)?;
                if !state
                    .guards
                    .implies(live, matches_region)
                    .map_err(guard_error)?
                {
                    return Err(ValidationError::InvalidLink(holder));
                }
                result.push(Relationship {
                    holder,
                    when: live,
                    predecessor,
                });
            }
        }
        Ok(result)
    }
}
