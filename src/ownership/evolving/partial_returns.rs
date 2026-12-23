//! Project a declared partial source in the caller's guard domain.
//! The actual result binding is chosen by the callee and linked at publication.
use super::access::{guard_error, invalid};
use super::*;
use crate::{ast::NodeId, types::Type};

impl Engine<'_> {
    pub(in crate::ownership) fn partial_receipt(
        &mut self,
        state: &mut EvolvingScopeState,
        code: &CallableEffects,
        source: &Place,
        shape: &ValueShape,
        keyed: bool,
        index: Option<u64>,
        node: NodeId,
        destination: SlotId,
    ) -> Result<Vec<EvolvingAction>, ValidationError> {
        let when = state.reachable();
        let mut actions = vec![];
        let mut choices = Vec::new();
        let operands = self.operand_evolving(state, source)?;
        for (under, operand) in operands
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            let Some(Operand::Owned(region)) = operand else {
                return Err(ValidationError::ImplementationGap(
                    "partial result needs input storage".into(),
                ));
            };
            state.set_reachable(under).map_err(invalid)?;
            let roots = self.resolve_evolving_parent(state, region)?;
            // Walk only the stored schema. Enum payloads keep their tag guards.
            for (active, root) in roots
                .guarded_values(&mut state.guards, under)
                .map_err(guard_error)?
            {
                let root = root
                    .as_ref()
                    .ok_or(ValidationError::InvalidType(shape.ty))?;
                let mut pending = vec![(active, root.clone(), source.clone(), region.clone())];
                while let Some((parent_guard, parent, place, region)) = pending.pop() {
                    let storage = self.evolving_storage(
                        state,
                        &ConditionalFact::known(Some(parent.clone())),
                        parent_guard,
                    )?;
                    let ty = self.evolving_storage_type(state, &storage, parent_guard)?;
                    if matches!(self.types.get(ty), Some(Type::Sequence(element)) if *element == shape.ty)
                    {
                        state.set_reachable(parent_guard).map_err(invalid)?;
                        let token = self.ids.fresh_selection(node);
                        let selection =
                            self.select_element_evolving(state, &region, index, token, shape)?;
                        for (active, child) in selection
                            .value
                            .guarded_values(&mut state.guards, parent_guard)
                            .map_err(guard_error)?
                        {
                            let child = child.as_ref().ok_or(ValidationError::InvalidType(ty))?;
                            choices.push((
                                active,
                                place.component(
                                    *child.path.last().ok_or(ValidationError::InvalidType(ty))?,
                                ),
                            ));
                        }
                        actions.extend(selection.actions);
                        continue;
                    }
                    if place != *source && ty == shape.ty && !keyed {
                        choices.push((parent_guard, place.clone()));
                    }
                    for component in state.child_fields(&parent) {
                        let present = state
                            .relevant_child_when(&parent, component)
                            .map_err(invalid)?;
                        let live = state
                            .guards
                            .and(parent_guard, present)
                            .map_err(guard_error)?;
                        if state.guards.is_false(live).map_err(guard_error)? {
                            continue;
                        }
                        let mut child = parent.clone();
                        child.path.push(component);
                        let child_place = place.component(component);
                        let mut nested = region.clone();
                        nested.path.push(component);
                        pending.push((live, child, child_place, nested));
                    }
                }
            }
        }
        let mut remaining = when;
        let mut later = state.guards.falsehood();
        // Keep all compatible positions. A fresh decision is needed only
        // where several same-typed descendants coexist on the same guard.
        let mut pending = vec![];
        for (eligible, place) in choices.into_iter().rev() {
            pending.push((eligible, place, later));
            later = state.guards.or(later, eligible).map_err(guard_error)?;
        }
        for (i, (eligible, place, later)) in pending.into_iter().rev().enumerate() {
            let mut selected = state.guards.and(remaining, eligible).map_err(guard_error)?;
            let overlap = state.guards.and(selected, later).map_err(guard_error)?;
            if !state.guards.is_false(overlap).map_err(guard_error)? {
                let choose = state.declared_root_predicate(code.key.clone(), i);
                let forced = state.guards.not(later).map_err(guard_error)?;
                let accept = state.guards.or(forced, choose).map_err(guard_error)?;
                selected = state.guards.and(selected, accept).map_err(guard_error)?;
            }
            if state.guards.is_false(selected).map_err(guard_error)? {
                continue;
            }
            state.set_reachable(selected).map_err(invalid)?;
            let value = ValueInit::Acquire {
                source: place,
                contract: crate::types::ParameterContract {
                    retain: false,
                    read: false,
                    send: false,
                },
            };
            actions.extend(
                self.bind_value_evolving(state, destination, LabelOrigin::Temporary(node), &value)?
                    .actions,
            );
            let outside = state.guards.not(selected).map_err(guard_error)?;
            remaining = state.guards.and(remaining, outside).map_err(guard_error)?;
        }
        state.set_reachable(when).map_err(invalid)?;
        if !state.guards.is_false(remaining).map_err(guard_error)? {
            return Err(ValidationError::ImplementationGap(
                "partial source has no compatible active component".into(),
            ));
        }
        Ok(actions)
    }
}
