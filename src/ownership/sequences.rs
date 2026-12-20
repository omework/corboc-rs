//! Inserted values remain ordinary ownership subtrees. There is no independent
//! debt table, payload relocation, byte initialization, or capacity allocator.
use super::*;
use crate::types::{ParameterContract, Type};

impl Engine<'_> {
    pub(super) fn append_sequence(
        &mut self,
        state: &mut PathState,
        sequence: &Region,
        item: &Region,
        selection: SelectionId,
    ) -> Result<Transition, ValidationError> {
        if self.ids.selection_origin(selection).is_none() {
            return Err(ValidationError::ImplementationGap(
                "unknown insertion instance".into(),
            ));
        }
        let (position, contents) = self.resolve(state, sequence, true)?;
        let Some(Type::Sequence(element)) = self.types.get(self.type_of(contents)?) else {
            return Err(ValidationError::ImplementationGap(
                "append requires sequence storage".into(),
            ));
        };
        let expected = *element;
        if contents.bounds().derived {
            return Err(ValidationError::Bounds(BoundsError::OutOfBounds));
        }
        let next = contents
            .initialized_elements()
            .map(|n| {
                n.checked_add(1)
                    .ok_or(ValidationError::Bounds(BoundsError::Overflow))
            })
            .transpose()?;
        let component = contents
            .initialized_elements()
            .map(Component::Index)
            .unwrap_or(Component::Element(selection));
        if contents.children().contains_key(&component) {
            return Err(ValidationError::ImplementationGap(
                "insertion instance already has a stored item".into(),
            ));
        }
        if let Some(contents) = contents.sequence_contents() {
            // Unknown-index insertions require distinct saved execution events;
            // an allocation/source site is never a runtime instance identity.
            if contents
                .inserted()
                .iter()
                .any(|entry| entry.selection == selection)
            {
                return Err(ValidationError::ImplementationGap(
                    "insertion selection was reused".into(),
                ));
            }
        }
        let sequence_address = contents.address();
        let (_, tree) = self.resolve(state, item, false)?;
        let actual = self.type_of(tree)?;
        if actual != expected {
            return Err(ValidationError::TypeMismatch { expected, actual });
        }
        // A structural cycle cannot be introduced through containment. Retain
        // eligibility (including whole-value and existing-debt checks) belongs
        // to the ordinary Transfer transition below.
        if tree.nodes().any(|n| n.address() == sequence_address) {
            return Err(ValidationError::OverlappingRegions);
        }
        let label = self.ids.fresh_label(
            self.ids
                .label_origin(item.label)
                .ok_or(StateError::InvalidLabel(item.label))?,
        );
        let mut result = self.apply(
            state,
            &Operation::Transfer {
                source: item.clone(),
                destination: label,
                contract: ParameterContract {
                    retain: true,
                    read: false,
                    send: false,
                },
            },
        )?;
        let mut old = result.value.take().unwrap();
        // Cell initialization has the same scalar-copy effect as ordinary
        // scalar field initialization. The argument's retain contract above
        // still governs acquisition; the stored copy has a fresh identity.
        if self.is_scalar(actual) {
            let copied = self.ids.fresh_label(LabelOrigin::Temporary(
                self.ids.selection_origin(selection).unwrap(),
            ));
            let copy = self.apply(
                state,
                &Operation::Copy {
                    source: Region::whole(label),
                    destination: copied,
                },
            )?;
            result.actions.extend(copy.actions);
            result.actions.extend(
                self.apply(
                    state,
                    &Operation::Finalize {
                        source: Region::whole(label),
                    },
                )?
                .actions,
            );
            old = copy.value.unwrap();
        }
        let tree = state.position(&old).unwrap().clone();
        let mut stored = position.clone();
        stored.path.push(component);
        self.ids
            .attach_component(sequence_address, component, &tree)?;
        self.owner_tree_mut(state, &position)?
            .insert(&position.path, component, tree.clone())?;
        self.retarget_tree(state, &old, &stored, &tree)?;
        state.materialize_stack(old.address)?.remove(old.owner);
        self.owner_tree_mut(state, &position)?.record_insertion(
            &position.path,
            component,
            selection,
            next,
        )?;
        result
            .actions
            .push(self.action(ActionKind::Move, stored.clone(), Some(old), &tree)?);
        result.actions.push(self.action(
            ActionKind::Mutate,
            position.clone(),
            None,
            state.position(&position).unwrap(),
        )?);
        result.value = Some(stored);
        Ok(result)
    }
}
