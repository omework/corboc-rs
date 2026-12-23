//! Rebind a previous equation's return reach before changing any input facts.
//! The declared output choices stay independent of this reachability test.
use super::access::{guard_error, invalid};
use super::*;

impl Engine<'_> {
    pub(in crate::ownership) fn recursive_continuation(
        &self,
        state: &mut EvolvingScopeState,
        code: &CallableEffects,
        proof: &GuardedBodyProof,
    ) -> Result<GuardId, ValidationError> {
        let saved = &proof.resources.guards;
        let incoming = state.reachable();
        let mut variables = HashMap::new();
        let mut relation = state.guards.falsehood();
        for &event in &proof.root_returns {
            let GuardedWitness::Return { when, .. } = proof.events[event].witness else {
                return Err(ValidationError::ImplementationGap(
                    "invalid recursive exit".into(),
                ));
            };
            let reach = saved
                .bind_equation_variables(&mut state.guards, when, &mut variables)
                .map_err(guard_error)?;
            relation = state.guards.or(relation, reach).map_err(guard_error)?;
        }
        if state.guards.is_false(relation).map_err(guard_error)? {
            return Ok(relation);
        }
        let entry = &proof.entry;
        let inputs = entry
            .initial_booleans
            .iter()
            .map(|(input, g)| (input, *g, InputPredicateKind::Boolean))
            .chain(
                entry
                    .initial_alternatives
                    .iter()
                    .map(|((input, tag), g)| (input, *g, InputPredicateKind::Alternative(*tag))),
            )
            .chain(
                entry
                    .input_modes
                    .iter()
                    .map(|(input, g)| (input, *g, InputPredicateKind::Definitive)),
            );
        for (input, formal, kind) in inputs {
            let formal = saved
                .bind_equation_variables(&mut state.guards, formal, &mut variables)
                .map_err(guard_error)?;
            let slot = code
                .parameters
                .get(input.parameter)
                .ok_or_else(|| {
                    ValidationError::ImplementationGap(
                        "recursive input outside parameter schema".into(),
                    )
                })?
                .slot;
            let operands = self.operand_evolving(state, &Place::whole(slot))?;
            for (under, operand) in operands
                .guarded_values(&mut state.guards, incoming)
                .map_err(guard_error)?
            {
                state.set_reachable(under).map_err(invalid)?;
                let Some(operand) = operand else {
                    return Err(invalid(EvolvingError::InvalidSlot(slot)));
                };
                let actual = match operand {
                    Operand::Constant(value) => self.constant_boolean_evolving(state, *value)?,
                    Operand::Owned(region) => {
                        let roots = self.resolve_evolving(state, region, false)?;

                        for (active, root) in roots
                            .guarded_values(&mut state.guards, under)
                            .map_err(guard_error)?
                        {
                            let mut position = root
                                .clone()
                                .ok_or(ValidationError::UnknownLabel(region.label))?;
                            position.path.extend_from_slice(&input.path);
                            let present =
                                state.position_present_when(&position).map_err(invalid)?;
                            let active = state.guards.and(active, present).map_err(guard_error)?;
                            if state.guards.is_false(active).map_err(guard_error)? {
                                continue;
                            }
                            state.set_reachable(active).map_err(invalid)?;
                            let value = match kind {
                                InputPredicateKind::Boolean => {
                                    let mut selected = region.clone();
                                    selected.path.extend_from_slice(&input.path);
                                    self.boolean_evolving(state, &selected)?
                                }
                                InputPredicateKind::Alternative(tag) => state
                                    .structural_flag(&position, StructuralField::Alternative(tag))
                                    .map_err(invalid)?,
                                InputPredicateKind::Definitive => {
                                    let temporary = state.temporary_when(&position, active)?;
                                    state.guards.not(temporary).map_err(guard_error)?
                                }
                            };
                            // A missing payload has no value to bind. Keep its
                            // formal predicates unconstrained outside presence.
                            let required = state
                                .guards
                                .bind_when(active, formal, value)
                                .map_err(guard_error)?;
                            relation = state.guards.and(relation, required).map_err(guard_error)?;
                        }
                        state.set_reachable(incoming).map_err(invalid)?;
                        continue;
                    }
                };
                let required = state
                    .guards
                    .bind_when(under, formal, actual)
                    .map_err(guard_error)?;
                relation = state.guards.and(relation, required).map_err(guard_error)?;
                state.set_reachable(incoming).map_err(invalid)?;
            }
        }
        for &variable in variables.values() {
            for id in state.guards.support(variable).map_err(guard_error)? {
                relation = state.guards.exists(relation, id).map_err(guard_error)?;
            }
        }
        state.guards.and(incoming, relation).map_err(guard_error)
    }
}
