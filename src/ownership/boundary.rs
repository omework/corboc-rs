//! One transactional boundary resolver for every control-flow exit kind.
use super::*;
use crate::ast::ScopeId;
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Survivor {
    pub source: Region,
    pub destination: LabelId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundaryEffect {
    pub scope: ScopeId,
    pub parent: ScopeId,
    pub outgoing: Vec<OwnershipPosition>,
    pub actions: Vec<Action>,
}

#[cfg(test)]
impl Engine<'_> {
    pub fn exit_scope(
        &mut self,
        state: &mut PathState,
        survivors: &[Survivor],
    ) -> Result<BoundaryEffect, ValidationError> {
        let checkpoint = self.ids.checkpoint();
        let transaction = state.begin_transaction();
        match self.resolve_boundary(state, survivors) {
            Ok(effect) => {
                state.commit_transaction(transaction);
                self.ids.commit(checkpoint);
                Ok(effect)
            }
            Err(error) => {
                state.rollback_transaction(transaction);
                self.ids.rollback(checkpoint);
                Err(error)
            }
        }
    }

    fn resolve_boundary(
        &mut self,
        state: &mut PathState,
        survivors: &[Survivor],
    ) -> Result<BoundaryEffect, ValidationError> {
        if state.scopes.len() < 2 {
            return Err(ValidationError::RootScopeExit);
        }
        let scope = state.current_scope();
        let activation = state.current_activation();
        let parent_index = state.scopes.len() - 2;
        let parent = state.scopes[parent_index].scope;
        let mut effect = BoundaryEffect {
            scope,
            parent,
            outgoing: vec![],
            actions: vec![],
        };
        let mut moved = HashSet::new();
        for survivor in survivors {
            if !survivor.source.path.is_empty() {
                return Err(ValidationError::RootRequired);
            }
            self.destination(state, survivor.destination)?;
            let (source, tree) = self.resolve(state, &survivor.source, false)?;
            if !moved.insert(source.owner) {
                return Err(ValidationError::OverlappingRegions);
            }
            let tree = tree.clone();
            let mut owner = self.ids.owner(parent, survivor.destination, tree.clone())?;
            owner.activation = Some(state.scopes[parent_index].activation);
            let position = owner.position();
            self.retarget_tree(state, &source, &position, &tree)?;
            state
                .materialize_stack(source.address)?
                .remove(source.owner);
            state
                .current_mut()
                .stack_mut(source.address)
                .unwrap()
                .push(owner)?;
            state.scopes[parent_index]
                .ownership
                .bind(survivor.destination, source.address)?;
            effect.actions.push(self.action(
                ActionKind::Move,
                position.clone(),
                Some(source),
                &tree,
            )?);
            effect.outgoing.push(position);
        }

        let ending: HashSet<_> = effective_owners(state)
            .into_iter()
            .filter(|owner| {
                owner
                    .activation()
                    .map_or(owner.scope() == scope, |a| a == activation)
            })
            .map(|owner| owner.id())
            .collect();
        self.settle_positions(state, &ending, &effect.outgoing, &mut effect.actions)?;

        let ended = state.pop_scope();
        for (&address, stack) in &ended.ownership.owners {
            state.current_mut().set_stack(address, stack.clone())?;
        }
        Ok(effect)
    }

    /// End an explicit set of possession lifetimes, e.g. call argument
    /// acquisitions, using exactly the same resolver as lexical scope exits.
    /// Surviving values must already have their distinct receiving positions.
    pub fn finish_positions(
        &mut self,
        state: &mut PathState,
        ending: &[OwnerId],
        survivors: &[Region],
    ) -> Result<Transition, ValidationError> {
        let checkpoint = self.ids.checkpoint();
        let transaction = state.begin_transaction();
        let attempt = (|| {
            let ending: HashSet<_> = ending.iter().copied().collect();
            let mut outgoing = vec![];
            for region in survivors {
                let (position, _) = self.resolve(state, region, false)?;
                if ending.contains(&position.owner) {
                    return Err(ValidationError::OverlappingRegions);
                }
                outgoing.push(position);
            }
            let mut actions = vec![];
            self.settle_positions(state, &ending, &outgoing, &mut actions)?;
            Ok(Transition {
                value: outgoing.first().cloned(),
                actions,
            })
        })();
        match attempt {
            Ok(result) => {
                state.commit_transaction(transaction);
                self.ids.commit(checkpoint);
                Ok(result)
            }
            Err(error) => {
                state.rollback_transaction(transaction);
                self.ids.rollback(checkpoint);
                Err(error)
            }
        }
    }

    fn rebase_survivors(
        &mut self,
        state: &mut PathState,
        ending: &HashSet<OwnerId>,
        outgoing: &[OwnershipPosition],
        actions: &mut Vec<Action>,
    ) -> Result<(), ValidationError> {
        // Every collapse removes an ending position, so this traversal terminates.
        loop {
            let target = state
                .obligations()
                .into_iter()
                .find(|obligation| {
                    !ending.contains(&obligation.holder.owner)
                        && ending.contains(&obligation.target.position.owner)
                })
                .map(|obligation| (obligation.target.position.clone(), obligation.holder));
            let Some((mut target, holder)) = target else {
                break;
            };
            // Metadata groups store independent acquisition positions (partial
            // views and closure captures). Bypass the selected stored position,
            // rather than promoting a borrowed field of user data to retain.
            let original_path = target.path.clone();
            target.path.clear();
            while target.path.len() < original_path.len() {
                let node = state
                    .position(&target)
                    .ok_or_else(|| ValidationError::DanglingTarget(target.clone()))?;
                if !matches!(node.possession(), Possession::Definitive)
                    || !matches!(
                        self.types.get(self.type_of(node)?),
                        Some(crate::types::Type::Partial { .. } | crate::types::Type::Callable(_))
                    )
                {
                    break;
                }
                target.path.push(original_path[target.path.len()]);
            }
            let allow_definitive = outgoing.iter().any(|root| {
                root.owner == holder.owner
                    && root.address == holder.address
                    && holder.path.starts_with(&root.path)
            });
            self.rebase_ending_owner(state, &target, allow_definitive, actions)?;
        }

        Ok(())
    }

    fn settle_positions(
        &mut self,
        state: &mut PathState,
        ending: &HashSet<OwnerId>,
        outgoing: &[OwnershipPosition],
        actions: &mut Vec<Action>,
    ) -> Result<(), ValidationError> {
        // Retrying the shared transactional finalizer resolves dependencies;
        // unsuccessful attempts publish no state changes or partial actions.
        loop {
            self.rebase_survivors(state, ending, outgoing, actions)?;
            let mut candidates: Vec<_> = effective_owners(state)
                .into_iter()
                .filter(|owner| {
                    ending.contains(&owner.id())
                        && state
                            .stack(owner.tree().address())
                            .and_then(|view| view.stack.active())
                            .is_some_and(|active| active.id() == owner.id())
                })
                .collect();
            if candidates.is_empty() {
                break;
            }
            candidates.sort_by_key(|owner| std::cmp::Reverse(owner.id()));
            let mut progressed = false;
            let mut failure = ValidationError::UnresolvedExit;
            for owner in candidates {
                if owner.tree().availability() == Availability::Transferred
                    && owner.tree().initialization() != Initialization::Uninitialized
                    && owner.tree().transfer().is_none()
                    && matches!(owner.tree().possession(), Possession::Definitive)
                {
                    state
                        .materialize_stack(owner.tree().address())?
                        .remove(owner.id());
                    progressed = true;
                    break;
                }
                match self.apply(
                    state,
                    &Operation::Finalize {
                        source: Region::whole(owner.label()),
                    },
                ) {
                    Ok(transition) => {
                        actions.extend(transition.actions);
                        progressed = true;
                        break;
                    }
                    Err(error) => failure = error,
                }
            }
            if !progressed {
                return Err(failure);
            }
        }

        for owner in effective_owners(state) {
            if !ending.contains(&owner.id()) {
                continue;
            }
            if owner.tree().availability() != Availability::Transferred
                || owner.tree().transfer().is_some()
                || matches!(owner.tree().possession(), Possession::Temporary(_))
            {
                return Err(ValidationError::UnresolvedExit);
            }
            state
                .materialize_stack(owner.tree().address())?
                .remove(owner.id());
        }

        if let Some(obligation) = state
            .obligations()
            .into_iter()
            .find(|o| ending.contains(&o.target.position.owner))
        {
            return Err(ValidationError::DanglingTarget(
                obligation.target.position.clone(),
            ));
        }
        Ok(())
    }

    /// Rebase outstanding destinations when an owner ends. This changes only
    /// ownership positions; storage identities and payload addresses stay fixed.
    pub(super) fn retarget_restitution_targets(
        &mut self,
        state: &mut PathState,
        from: &OwnershipPosition,
        to: Option<&OwnershipPosition>,
    ) -> Result<(), ValidationError> {
        for owner in effective_owners(state) {
            let mut edits = vec![];
            collect_relations(owner.tree(), &mut vec![], &mut edits);
            for (path, target) in edits {
                if target.position.owner != from.owner
                    || target.position.scope != from.scope
                    || !target.position.path.starts_with(&from.path)
                {
                    continue;
                }
                let relation = if let Some(parent) = to {
                    let mut position = parent.clone();
                    position
                        .path
                        .extend_from_slice(&target.position.path[from.path.len()..]);
                    Possession::Temporary(RestitutionTarget { position })
                } else if target.position.path == from.path {
                    Possession::Definitive
                } else {
                    return Err(ValidationError::EscapingLocalTarget(target.position));
                };
                self.owner_tree_mut(state, &owner.position())?
                    .set_possession(&path, relation)?;
            }
        }
        Ok(())
    }

    /// Boundary primitive: bypass one ending owner without losing unavailable
    /// regions or outgoing holders. A Partial rebase is not full restitution.
    fn rebase_ending_owner(
        &mut self,
        state: &mut PathState,
        position: &OwnershipPosition,
        allow_definitive: bool,
        actions: &mut Vec<Action>,
    ) -> Result<(), ValidationError> {
        let tree = state
            .position(position)
            .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?
            .clone();
        let prior = tree.possession().clone();
        match &prior {
            Possession::Temporary(target) => {
                if target.position.owner == position.owner {
                    return Err(ValidationError::InvalidLink(position.clone()));
                }
                let predecessor = state
                    .position(&target.position)
                    .ok_or_else(|| ValidationError::DanglingTarget(target.position.clone()))?
                    .clone();
                if predecessor.transfer() != Some(position) {
                    return Err(ValidationError::InvalidLink(target.position.clone()));
                }
                let expected = self.type_of(&predecessor)?;
                let actual = self.type_of(&tree)?;
                if expected != actual {
                    return Err(ValidationError::TypeMismatch { expected, actual });
                }
                self.retarget_live_children(state, position, &target.position, &tree)?;
                let mut replacement = tree.clone();
                replacement.set_possession(&[], predecessor.possession().clone())?;
                replacement.set_read(&[], predecessor.is_read())?;
                self.owner_tree_mut(state, &target.position)?
                    .replace(&target.position.path, replacement)?;
                self.refresh_selection_guards(state, &target.position)?;
            }
            Possession::Definitive if allow_definitive => {}
            Possession::Definitive => {
                return Err(ValidationError::EscapingLocalTarget(position.clone()));
            }
        }

        self.retarget_restitution_targets(
            state,
            position,
            match &prior {
                Possession::Temporary(parent) => Some(&parent.position),
                Possession::Definitive => None,
            },
        )?;
        if position.path.is_empty() {
            state
                .materialize_stack(position.address)?
                .remove(position.owner);
        } else {
            let mut parent = position.path.clone();
            let component = parent.pop().unwrap();
            self.owner_tree_mut(state, position)?
                .remove_component(&parent, component)?;
        }
        actions.push(self.action(
            if matches!(prior, Possession::Definitive) {
                ActionKind::Retain
            } else {
                ActionKind::Rebase
            },
            position.clone(),
            match prior {
                Possession::Temporary(target) => Some(target.position),
                _ => None,
            },
            &tree,
        )?);
        Ok(())
    }
}

pub(super) fn effective_owners(state: &PathState) -> Vec<Owner> {
    let mut addresses = HashSet::new();
    let mut result = vec![];
    for frame in state.scopes.iter().rev() {
        for (&address, stack) in &frame.ownership.owners {
            if addresses.insert(address) {
                result.extend(stack.entries().iter().cloned());
            }
        }
    }
    result
}

fn collect_relations(
    tree: &OwnershipTree,
    path: &mut Vec<Component>,
    result: &mut Vec<(Vec<Component>, RestitutionTarget)>,
) {
    if let Possession::Temporary(target) = tree.possession() {
        result.push((path.clone(), target.clone()));
    }
    for (&component, child) in tree.children() {
        path.push(component);
        collect_relations(child, path, result);
        path.pop();
    }
}
