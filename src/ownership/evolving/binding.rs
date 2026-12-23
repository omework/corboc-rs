//! The normal flow binding vocabulary lowers to the existing shared operations.
//! Each source operand is factored independently; no environment products.
use super::access::{guard_error, invalid};
use super::*;
use std::collections::BTreeMap;

impl Engine<'_> {
    pub fn bind_value_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        slot: SlotId,
        origin: LabelOrigin,
        value: &ValueInit,
    ) -> Result<EvolvingTransition, ValidationError> {
        self.bind_argument_evolving(state, slot, origin, value, false)
    }

    pub(super) fn bind_argument_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        slot: SlotId,
        origin: LabelOrigin,
        value: &ValueInit,
        selection_parent: bool,
    ) -> Result<EvolvingTransition, ValidationError> {
        if state
            .guards
            .is_false(state.reachable())
            .map_err(guard_error)?
        {
            return Ok(EvolvingTransition::default());
        }
        self.evolving_transaction(state, |engine, state| {
            let when = state.reachable();
            if let Some(old) = state.slot(slot).cloned() {
                let vacant = old
                    .predicate(&mut state.guards, |value| *value == SlotValue::Vacant)
                    .map_err(guard_error)?;
                if !state.guards.implies(when, vacant).map_err(guard_error)? {
                    return Err(ValidationError::ImplementationGap(
                        "ownership slot must end before rebinding".into(),
                    ));
                }
            }
            let mut result = EvolvingTransition::default();
            let mut destination = None;
            let mut primitives = vec![];
            match value {
                ValueInit::Constant(value) => {
                    engine.bind_constant_evolving(state, slot, *value)?;
                    return Ok(result);
                }
                ValueInit::Fresh(shape)
                | ValueInit::Boolean(shape, _)
                | ValueInit::Materialize { shape, .. } => {
                    if matches!(value, ValueInit::Boolean(..))
                        && !matches!(
                            engine.types.get(shape.ty),
                            Some(crate::types::Type::Builtin(
                                crate::ast::BuiltinTypeKind::Bool
                            ))
                        )
                    {
                        return Err(ValidationError::ImplementationGap(
                            "boolean initializer requires bool storage".into(),
                        ));
                    }
                    let label = engine.ids.fresh_label(origin);
                    destination = Some(label);
                    let operation = match value {
                        ValueInit::Materialize { source, .. } => Operation::Materialize {
                            source: *source,
                            destination: label,
                            shape: shape.clone(),
                        },
                        _ => Operation::Create {
                            destination: label,
                            shape: shape.clone(),
                        },
                    };
                    primitives.push((when, operation));
                }
                ValueInit::Aggregate { ty, components } => {
                    let mut fields = BTreeMap::new();
                    for (&component, source) in components {
                        fields.insert(component, engine.operand_evolving(state, source)?);
                    }
                    let label = engine.ids.fresh_label(origin);
                    let created = engine.compose_evolving_operands(state, label, *ty, &fields)?;
                    state.bind_slot(slot, Some(label)).map_err(invalid)?;
                    return Ok(created);
                }
                ValueInit::Copy(source)
                | ValueInit::Move(source)
                | ValueInit::Acquire { source, .. }
                | ValueInit::View { source, .. } => {
                    let operands = engine.operand_evolving(state, source)?;
                    for (under, operand) in operands
                        .guarded_values(&mut state.guards, when)
                        .map_err(guard_error)?
                    {
                        state.set_reachable(under).map_err(invalid)?;
                        let operation = match operand.as_ref().unwrap() {
                            Operand::Constant(constant) => {
                                engine.check_constant(*constant)?;
                                match value {
                                    ValueInit::Copy(_) => {
                                        engine.check_constant_assignment(
                                            *constant,
                                            AssignmentEffect::Definitive,
                                        )?;
                                        let label = *destination
                                            .get_or_insert_with(|| engine.ids.fresh_label(origin));
                                        Operation::Materialize {
                                            source: *constant,
                                            destination: label,
                                            shape: ValueShape::leaf(constant.ty),
                                        }
                                    }
                                    ValueInit::Move(_) | ValueInit::Acquire { .. } => {
                                        if let ValueInit::Acquire { contract, .. } = value {
                                            engine
                                                .check_constant_acquisition(*constant, *contract)?;
                                        }
                                        engine.bind_constant_evolving(state, slot, *constant)?;
                                        if matches!(value, ValueInit::Move(_)) {
                                            state.bind_slot(source.slot, None).map_err(invalid)?;
                                        }
                                        continue;
                                    }
                                    _ => {
                                        return Err(ValidationError::ConstantAssignment(*constant));
                                    }
                                }
                            }
                            Operand::Owned(region) => {
                                let label = *destination
                                    .get_or_insert_with(|| engine.ids.fresh_label(origin));
                                match value {
                                    ValueInit::Copy(_) => Operation::Copy {
                                        source: region.clone(),
                                        destination: label,
                                    },
                                    ValueInit::Move(_) => Operation::Move {
                                        source: region.clone(),
                                        destination: label,
                                    },
                                    ValueInit::Acquire { contract, .. } => Operation::Transfer {
                                        source: region.clone(),
                                        destination: label,
                                        contract: *contract,
                                    },
                                    ValueInit::View { shape, read, .. } => Operation::AcquireView {
                                        source: region.clone(),
                                        destination: label,
                                        shape: shape.clone(),
                                        read: *read,
                                    },
                                    _ => unreachable!("a source initializer was selected"),
                                }
                            }
                        };
                        primitives.push((under, operation));
                    }
                }
            }
            for (under, operation) in primitives {
                state.set_reachable(under).map_err(invalid)?;
                let output = match &operation {
                    Operation::Transfer {
                        source,
                        destination,
                        contract,
                    } if selection_parent && !contract.retain => engine.move_selection_parent(
                        state,
                        source,
                        *destination,
                        Some(*contract),
                    )?,
                    _ => engine
                        .begin_operation_evolving(state, &operation)?
                        .into_immediate()?,
                };
                let label = destination.unwrap();
                state.bind_slot(slot, Some(label)).map_err(invalid)?;
                if let ValueInit::Boolean(_, value) = value {
                    engine.set_boolean_evolving(state, &Region::whole(label), *value)?;
                }
                result.value =
                    ConditionalFact::select(&state.guards, under, &output.value, &result.value)
                        .map_err(guard_error)?;
                result.actions.extend(output.actions);
            }
            state.set_reachable(when).map_err(invalid)?;
            Ok(result)
        })
    }
}
