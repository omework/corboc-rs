//! Assignment operates on ownership positions, independent of AST destination
//! syntax. Reservation is explicit; missing or suspended labels are never empty.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssignmentEffect {
    Definitive,
    Temporary,
    /// Transport an already produced value under its existing contract. This
    /// is the same internal relocation as Move, preserving contained debts.
    Produced,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssignmentTarget {
    Position(Region),
    /// A returned acquisition designates its exact recorded predecessor slot.
    Acquired(Region),
}

#[cfg(test)]
impl Engine<'_> {
    pub(super) fn check_temporary_source(
        &self,
        state: &PathState,
        source: &Region,
    ) -> Result<(), ValidationError> {
        let (position, _) = self.resolve(state, source, false)?;
        if !self.has_restitution_origin(state, &position, &mut std::collections::HashSet::new()) {
            return Err(ValidationError::NoRestitutionOrigin(source.clone()));
        }
        Ok(())
    }
    fn has_restitution_origin(
        &self,
        state: &PathState,
        position: &OwnershipPosition,
        seen: &mut std::collections::HashSet<OwnershipPosition>,
    ) -> bool {
        if !seen.insert(position.clone()) {
            return false;
        }
        let Some(owner) = super::boundary::effective_owners(state)
            .into_iter()
            .find(|o| o.id() == position.owner)
        else {
            return false;
        };
        if state.position(position).is_none() {
            return false;
        }
        if matches!(
            self.ids.label_origin(owner.label()),
            Some(LabelOrigin::Binding(_))
        ) {
            return true;
        }
        // Stored independent binding positions (e.g. descriptor captures) keep
        // their resolved binding symbol even when the enclosing value is anonymous.
        if position.path.iter().any(|component|matches!(component,Component::Field(symbol) if self.symbols.symbol(*symbol).is_some_and(|s|matches!(s.kind,crate::symbol::SymbolKind::Variable|crate::symbol::SymbolKind::Parameter)))){
            return true;
        }
        for depth in (0..=position.path.len()).rev() {
            if let Some(node) = owner.tree().at(&position.path[..depth]) {
                if let Possession::Temporary(origin) = node.possession() {
                    let mut target = origin.position.clone();
                    target.path.extend_from_slice(&position.path[depth..]);
                    if self.has_restitution_origin(state, &target, seen) {
                        return true;
                    }
                }
            }
        }
        false
    }
    pub fn position_state(
        &self,
        state: &PathState,
        region: &Region,
    ) -> Result<PositionState, ValidationError> {
        let Some(view) = state.lookup(region.label) else {
            return Err(ValidationError::UnknownLabel(region.label));
        };
        let Some(stack) = view.owners.map(|v| v.stack) else {
            return Ok(PositionState::Ended);
        };
        let Some(owner) = stack.entries().iter().find(|o| o.label() == region.label) else {
            return Ok(PositionState::Ended);
        };
        if owner.tree().initialization() == Initialization::Ended {
            return Ok(PositionState::Ended);
        }
        if stack.active().is_none_or(|o| o.id() != owner.id()) {
            return Ok(PositionState::Suspended);
        }
        let mut node = owner.tree();
        for component in &region.path {
            if matches!(
                node.position_state(),
                PositionState::Suspended | PositionState::Ended | PositionState::Inaccessible
            ) {
                return Ok(node.position_state());
            }
            node = node
                .children()
                .get(component)
                .ok_or_else(|| StateError::UnknownPath(region.path.clone()))?;
        }
        Ok(node.position_state())
    }
    fn destination_position(
        &self,
        state: &PathState,
        target: &Region,
    ) -> Result<OwnershipPosition, ValidationError> {
        let status = self.position_state(state, target)?;
        if !matches!(
            status,
            PositionState::Initialized
                | PositionState::Uninitialized
                | PositionState::PartiallyInitialized
        ) {
            return Err(ValidationError::DestinationState {
                target: target.clone(),
                state: status,
            });
        }
        let owner = state
            .lookup(target.label)
            .unwrap()
            .owners
            .unwrap()
            .stack
            .active()
            .unwrap();
        let mut position = owner.position();
        position.path = target.path.clone();
        let mut node = owner.tree();
        for component in &target.path {
            if let Component::Alternative(tag, _) = component {
                if !node
                    .alternatives()
                    .is_some_and(|tags| tags.len() == 1 && tags.contains(tag))
                {
                    return Err(ValidationError::ImplementationGap(
                        "assignment alternative needs a presence proof".into(),
                    ));
                }
            }
            node = &node.children()[component];
        }
        Ok(position)
    }
    pub(super) fn assign(
        &mut self,
        state: &mut PathState,
        target: &AssignmentTarget,
        source: &Region,
        effect: AssignmentEffect,
    ) -> Result<Transition, ValidationError> {
        let mut actions = vec![];
        let target = match target {
            AssignmentTarget::Position(target) => target.clone(),
            AssignmentTarget::Acquired(receipt) => {
                let (holder, tree) = self.resolve(state, receipt, true)?;
                let Possession::Temporary(origin) = tree.possession() else {
                    return Err(ValidationError::NotAssignmentPlace(receipt.clone()));
                };
                let origin = origin.position.clone();
                if effect == AssignmentEffect::Temporary {
                    return Err(ValidationError::DestinationState {
                        target: receipt.clone(),
                        state: PositionState::Initialized,
                    });
                }
                let owner = super::boundary::effective_owners(state)
                    .into_iter()
                    .find(|o| o.id() == origin.owner)
                    .ok_or_else(|| ValidationError::DanglingTarget(origin.clone()))?;
                let target = Region {
                    label: owner.label(),
                    path: origin.path.clone(),
                };
                self.restore_for_assignment(state, &holder, &mut actions)?;
                target
            }
        };
        let position = self.destination_position(state, &target)?;
        let old = state.position(&position).unwrap().clone();
        let initialized = old.initialization() == Initialization::Initialized;
        let destination_state = old.position_state();
        if effect == AssignmentEffect::Temporary
            && destination_state != PositionState::Uninitialized
        {
            return Err(ValidationError::DestinationState {
                target,
                state: destination_state,
            });
        }
        if effect == AssignmentEffect::Temporary {
            self.check_temporary_source(state, source)?;
        }
        if effect == AssignmentEffect::Produced
            && (!source.path.is_empty()
                || !matches!(
                    self.ids.label_origin(source.label),
                    Some(LabelOrigin::Temporary(_))
                ))
        {
            return Err(ValidationError::NotProducedValue(source.clone()));
        }
        let (_, source_tree) = self.resolve(state, source, false)?;
        let expected = self.type_of(&old)?;
        let actual = self.type_of(source_tree)?;
        if expected != actual {
            return Err(ValidationError::TypeMismatch { expected, actual });
        }
        if source_tree.address() == old.address() {
            return Err(ValidationError::SelfAssignment);
        }
        // A field is writable under its parent's contract. Ending a read-only
        // child acquisition does not mutate the released external value.
        let owner = state
            .lookup(target.label)
            .unwrap()
            .owners
            .unwrap()
            .stack
            .active()
            .unwrap();
        let mut parent = target.path.clone();
        parent.pop();
        if !target.path.is_empty() && self.effective_read(owner.tree(), &parent)? {
            return Err(ValidationError::ReadOnly(target));
        }
        if effect == AssignmentEffect::Definitive && self.is_scalar(expected) && initialized {
            let result = self.apply(
                state,
                &Operation::Write {
                    target,
                    source: source.clone(),
                },
            )?;
            actions.extend(result.actions);
            return Ok(Transition {
                value: result.value,
                actions,
            });
        }
        let label = self.ids.fresh_label(
            self.ids
                .label_origin(source.label)
                .ok_or(StateError::InvalidLabel(source.label))?,
        );
        let operation = match effect {
            AssignmentEffect::Temporary => Operation::Transfer {
                source: source.clone(),
                destination: label,
                contract: crate::types::ParameterContract {
                    send: false,
                    retain: false,
                    read: false,
                },
            },
            AssignmentEffect::Definitive if self.is_scalar(expected) => Operation::Copy {
                source: source.clone(),
                destination: label,
            },
            AssignmentEffect::Definitive => Operation::Transfer {
                source: source.clone(),
                destination: label,
                contract: crate::types::ParameterContract {
                    send: false,
                    retain: true,
                    read: false,
                },
            },
            AssignmentEffect::Produced => Operation::Move {
                source: source.clone(),
                destination: label,
            },
        };
        actions.extend(self.apply(state, &operation)?.actions);
        let region = Region::whole(label);
        let (staged, tree) = self.resolve(state, &region, false)?;
        let tree = tree.clone();
        if initialized || destination_state == PositionState::PartiallyInitialized {
            actions.push(self.action(ActionKind::Rebind, position.clone(), None, &old)?);
            self.finalize(state, &position, &mut actions)?;
        }
        let installed = if target.path.is_empty() {
            self.install_binding(state, &target, &position, &staged, &tree)?
        } else {
            self.retarget_tree(state, &staged, &position, &tree)?;
            self.owner_tree_mut(state, &position)?
                .replace(&target.path, tree.clone())?;
            state
                .materialize_stack(staged.address)?
                .remove(staged.owner);
            position.clone()
        };
        actions.push(self.action(ActionKind::Move, installed.clone(), Some(staged), &tree)?);
        Ok(Transition {
            value: Some(installed),
            actions,
        })
    }
    fn install_binding(
        &mut self,
        state: &mut PathState,
        target: &Region,
        old: &OwnershipPosition,
        staged: &OwnershipPosition,
        tree: &OwnershipTree,
    ) -> Result<OwnershipPosition, ValidationError> {
        let frame = state
            .scopes
            .iter()
            .rposition(|f| f.ownership.labels.contains_key(&target.label))
            .ok_or(ValidationError::UnknownLabel(target.label))?;
        let mut owner = self
            .ids
            .owner(state.scopes[frame].scope, target.label, tree.clone())?;
        owner.activation = Some(state.scopes[frame].activation);
        let new = owner.position();
        self.retarget_tree(state, staged, &new, tree)?;
        state.materialize_stack(old.address)?.remove(old.owner);
        state
            .materialize_stack(staged.address)?
            .remove(staged.owner);
        state.materialize_stack(staged.address)?.push(owner)?;
        state.scopes[frame]
            .ownership
            .replace_label(target.label, staged.address);
        Ok(new)
    }
}
