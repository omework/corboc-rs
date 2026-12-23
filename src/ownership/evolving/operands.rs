//! Saved flow operands share the scope ledger. Constants remain values without
//! invented owner/address identities; projections reuse saved component tokens.
use super::access::{guard_error, invalid};
use super::*;
use crate::ast::NodeId;

impl EvolvingScopeState {
    pub fn projection(&self, node: NodeId) -> Option<&ConditionalFact<Option<Component>>> {
        for frame in self.frames.iter().rev() {
            if let Some(value) = frame.projections.get(&node) {
                return Some(value);
            }
            if frame.call_boundary {
                break;
            }
        }
        None
    }
    pub fn save_projection(
        &mut self,
        node: NodeId,
        component: Option<Component>,
    ) -> Result<(), EvolvingError> {
        let old = self
            .projection(node)
            .cloned()
            .unwrap_or_else(|| ConditionalFact::known(None));
        let next = ConditionalFact::select(
            &self.guards,
            self.reachable(),
            &ConditionalFact::known(component),
            &old,
        )?;
        let index = self.frames.len() - 1;
        let previous = self.frames[index].projections.insert(node, next);
        self.note_edit(Edit::Projection(index, node, previous));
        Ok(())
    }
}
impl Engine<'_> {
    pub(super) fn owned_regions_evolving(
        &self,
        state: &mut EvolvingScopeState,
        place: &Place,
    ) -> Result<ConditionalFact<Option<Region>>, ValidationError> {
        let values = self.operand_evolving(state, place)?;
        for (_, value) in values
            .guarded_values(&mut state.guards, state.reachable)
            .map_err(guard_error)?
        {
            match value {
                Some(Operand::Owned(_)) => {}
                Some(Operand::Constant(value)) => {
                    return Err(ValidationError::ConstantAssignment(*value));
                }
                None => {
                    return Err(ValidationError::ImplementationGap(
                        "missing owned operand".into(),
                    ));
                }
            }
        }
        Ok(values.map(|value| match value {
            Some(Operand::Owned(region)) => Some(region.clone()),
            _ => None,
        }))
    }

    pub fn bind_constant_evolving(
        &self,
        state: &mut EvolvingScopeState,
        slot: SlotId,
        value: ConstantValue,
    ) -> Result<(), ValidationError> {
        self.check_constant(value)?;
        state
            .bind_slot_value(slot, SlotValue::Constant(value))
            .map_err(invalid)
    }

    /// Project saved compiler operands only. Actual readability, initialization,
    /// active possession and contracts are checked by the consuming primitive.
    pub fn operand_evolving(
        &self,
        state: &mut EvolvingScopeState,
        place: &Place,
    ) -> Result<ConditionalFact<Option<Operand>>, ValidationError> {
        let when = state.reachable();
        let mut result = ConditionalFact::known(None);
        if state.guards.is_false(when).map_err(guard_error)? {
            return Ok(result);
        }
        let slots = state.slot(place.slot).cloned().ok_or_else(|| {
            ValidationError::ImplementationGap(format!("missing flow slot {:?}", place.slot))
        })?;
        for (under, value) in slots
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            let operand = match value {
                SlotValue::Constant(value) => {
                    if !place.path.is_empty() {
                        return Err(ValidationError::ConstantAssignment(*value));
                    }
                    self.check_constant(*value)?;
                    ConditionalFact::known(Some(Operand::Constant(*value)))
                }
                SlotValue::Owned(label) => {
                    let mut paths = ConditionalFact::known(Some(Region::whole(*label)));
                    for projection in &place.path {
                        let components = match projection {
                            Projection::Static(component) => {
                                ConditionalFact::known(Some(*component))
                            }
                            Projection::Saved(node) => {
                                state.projection(*node).cloned().ok_or_else(|| {
                                    ValidationError::ImplementationGap(format!(
                                        "missing saved selection {}",
                                        node.index()
                                    ))
                                })?
                            }
                        };
                        let mut next = ConditionalFact::known(None);
                        for (path_when, path) in paths
                            .guarded_values(&mut state.guards, under)
                            .map_err(guard_error)?
                        {
                            let path = path.as_ref().unwrap();
                            let projected =
                                components.map(|component| component.map(|c| path.component(c)));
                            let present = projected
                                .predicate(&mut state.guards, Option::is_some)
                                .map_err(guard_error)?;
                            if !state
                                .guards
                                .implies(path_when, present)
                                .map_err(guard_error)?
                            {
                                return Err(ValidationError::ImplementationGap(
                                    "saved selection is absent on a reachable operand".into(),
                                ));
                            }
                            next = ConditionalFact::select(
                                &state.guards,
                                path_when,
                                &projected,
                                &next,
                            )
                            .map_err(guard_error)?;
                        }
                        paths = next;
                    }
                    paths.map(|path| path.clone().map(Operand::Owned))
                }
                SlotValue::Vacant => {
                    return Err(ValidationError::ImplementationGap(format!(
                        "vacant flow slot {:?}",
                        place.slot
                    )));
                }
            };
            result = ConditionalFact::select(&state.guards, under, &operand, &result)
                .map_err(guard_error)?;
        }
        Ok(result)
    }
}
