//! Generated, parametric finalization equations. A recursive edge invokes the
//! same restitution/clean/children/storage contract on the actual runtime child.
//! Explicit ownership relationships remain in the mirrors and are never folded.
use super::*;
use crate::body_typer::BodyKey;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinalizationContract {
    pub ty: TypeId,
    pub shape: ValueShape,
    pub children: BTreeMap<Component, TypeId>,
    pub cleanup: Option<BodyKey>,
    pub element: Option<TypeId>,
    pub mutates: bool,
    pub proved: bool,
}

impl EffectTable {
    pub(super) fn generate_finalizers(&mut self, shapes: &ShapeTable) -> bool {
        let mut changed = false;
        for (ty, shape) in shapes.iter() {
            if !self.finalizers.contains_key(&ty) && !shape.opaque {
                self.finalizers.insert(
                    ty,
                    FinalizationContract {
                        ty,
                        shape: shape.clone(),
                        children: shape.children.iter().map(|(c, s)| (*c, s.ty)).collect(),
                        cleanup: self.cleanup(ty).cloned(),
                        element: shapes.sequence_element(ty),
                        mutates: false,
                        proved: false,
                    },
                );
                changed = true;
            }
        }
        loop {
            let mut propagated = false;
            let snapshot = self.finalizers.clone();
            for finalizer in self.finalizers.values_mut() {
                let mutates = finalizer
                    .cleanup
                    .as_ref()
                    .and_then(|key| self.contracts.get(key))
                    .is_some_and(|c| !c.writes.is_empty())
                    || finalizer
                        .children
                        .values()
                        .copied()
                        .chain(finalizer.element)
                        .any(|ty| snapshot.get(&ty).is_some_and(|f| f.mutates));
                if mutates && !finalizer.mutates {
                    finalizer.mutates = true;
                    propagated = true;
                }
            }
            changed |= propagated;
            if !propagated {
                break;
            }
        }
        changed
    }
}

#[cfg(test)]
impl Engine<'_> {
    pub(super) fn finalize_recursive(
        &mut self,
        state: &mut PathState,
        position: &OwnershipPosition,
        tree: &OwnershipTree,
        actions: &mut Vec<Action>,
    ) -> Result<(), ValidationError> {
        let ty = self.type_of(tree)?;
        let contract = self.cleanup.as_ref().and_then(|choice| choice.effects.finalizer(ty))
            .cloned().ok_or_else(|| super::lowering::gap("recursive storage finalization requires a proved recursive or intrinsic effect"))?;
        let owner = super::boundary::effective_owners(state)
            .into_iter()
            .find(|o| o.id() == position.owner)
            .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?;
        let region = Region {
            label: owner.label(),
            path: position.path.clone(),
        };
        // Never fold concrete obligations into a type-only summary. Reify one
        // schema layer while preserving every existing child, then execute the
        // ordinary clean-before-children finalizer on that concrete mirror.
        if !tree.children().is_empty() {
            self.apply(
                state,
                &Operation::Expand {
                    source: region,
                    shape: contract.shape,
                },
            )?;
            return self.finalize(state, position, actions);
        }
        if contract.mutates && self.effective_read(owner.tree(), &position.path)? {
            return Err(ValidationError::ReadOnly(region));
        }
        actions.push(self.action(ActionKind::FinalizeRecursive, position.clone(), None, tree)?);
        if position.path.is_empty() {
            state
                .materialize_stack(position.address)?
                .remove(position.owner);
        } else {
            self.owner_tree_mut(state, position)?
                .mark_unavailable(&position.path, None)?;
            self.owner_tree_mut(state, position)?
                .set_initialization(&position.path, Initialization::Ended)?;
        }
        Ok(())
    }
}
