//! Signature-only state application. Ordinary callable bodies are never entered
//! here. Finite construction recipes apply prepared initialization primitives.
use super::*;
mod result;

impl<'a, O> EvolvingFlowRunner<'a, O>
where
    O: FnMut(
        &Engine<'_>,
        &mut EvolvingScopeState,
        &EvolvingFlowPoint,
        StoragePointId,
        EvolvingFlowEvent,
    ) -> Result<(), ValidationError>,
{
    pub(super) fn invoke_state_signature(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        point: &EvolvingFlowPoint,
        key: &BodyKey,
        arguments: &[ConditionalFact<Option<Operand>>],
        descriptor: Option<&ConditionalFact<Option<Operand>>>,
        close_descriptor: bool,
        materialize_unit: bool,
    ) -> Result<Execution, ValidationError> {
        self.state_callees.insert(key.clone());
        self.collected.push(CallableDependency {
            caller: self
                .stack
                .first()
                .cloned()
                .unwrap_or_else(|| point.body.clone()),
            origin: point.body.clone(),
            callee: key.clone(),
            node: point.node,
        });
        let code = self
            .effects
            .entries
            .get(key)
            .cloned()
            .ok_or_else(|| gap("missing saved callable signature"))?;
        // Await lowering has already opened the consumed future and frozen its
        // captured argument bindings. These ordinary inputs use the same call
        // entry/return primitives; no async body is executed at this boundary.
        let construction = self.effects.intrinsic_constructions.get(key).cloned();
        let declared = code
            .return_contract
            .as_ref()
            .or_else(|| self.effects.inferred_returns.get(key));
        if construction.is_none() && declared.is_none() {
            return Err(gap(
                "callable has no declared state interface; callee body was not entered",
            ));
        }
        let mut sources = vec![];
        if let Some(contract) = declared {
            for group in &contract.alternatives {
                let mut mapped = vec![];
                for source in group {
                    let parameter = code
                        .parameters
                        .get(source.parameter)
                        .ok_or_else(|| gap("return source outside signature"))?;
                    let mut shape = self
                        .state_shapes
                        .and_then(|table| table.get(parameter.ty))
                        .ok_or_else(|| gap("missing saved formal input shape"))?;
                    let mut place = Place::whole(parameter.slot);
                    for &field in &source.fields {
                        place = place.component(Component::Field(field));
                        shape = shape
                            .children
                            .get(&Component::Field(field))
                            .ok_or_else(|| gap("return field outside saved input shape"))?;
                    }
                    mapped.push((
                        if source.partial {
                            code.return_type
                        } else {
                            shape.ty
                        },
                        place,
                    ));
                }
                sources.push(mapped);
            }
        }
        let shape = self
            .state_shapes
            .and_then(|table| table.get(code.return_type))
            .cloned()
            .ok_or_else(|| gap("missing saved return shape"))?;
        let requires_position = point.instruction.is_some_and(|instruction| {
            self.effects
                .position_results
                .contains(&(point.body.clone(), point.block, instruction))
        }) && !sources.is_empty()
            && sources
                .iter()
                .all(|group| group.len() == 1 && group[0].0 == shape.ty);
        let base = state.suspended_parents() + 1;
        let entered = engine.enter_call_evolving(
            state,
            &code,
            arguments,
            descriptor,
            InstructionCursor {
                block: point.block,
                instruction: point.instruction.map_or(0, |i| i + 1),
            },
        )?;
        for action in entered.actions {
            self.emit(engine, state, point, EvolvingFlowEvent::Action(action))?;
        }
        engine.snapshot_signature_inputs(state, &code)?;
        self.emit(
            engine,
            state,
            point,
            EvolvingFlowEvent::CallEnter {
                key: key.clone(),
                activation: entered.activation,
                inputs: entered.inputs,
            },
        )?;
        self.emit(
            engine,
            state,
            point,
            EvolvingFlowEvent::SignatureApplied {
                key: key.clone(),
                requires_position,
            },
        )?;
        self.calls.push(point.node);
        let mut header = EvolvingFlowPoint {
            body: key.clone(),
            block: code.graph.entry,
            instruction: None,
            node: point.node,
            activation: entered.activation,
            when: state.reachable(),
            calls: self.calls.clone(),
            mode: self.mode.clone(),
        };
        let mut returning = state.reachable();
        // Only a cyclic equation starts from bottom. Ordinary callers use
        // the declaration, including during the first main-first frontier.
        let in_equation = self
            .effects
            .contract(&point.body)
            .is_some_and(|c| c.recursive);
        if let Some(contract) = self.effects.contract(key).filter(|c| {
            (in_equation && c.recursive)
                || c.guarded_model
                    .as_ref()
                    .is_some_and(|proof| proof.root_returns.is_empty())
                || c.equation_model
                    .as_ref()
                    .is_some_and(|m| m.proof.root_returns.is_empty())
        }) {
            returning = match &contract.equation_model {
                None => {
                    self.emit(
                        engine,
                        state,
                        point,
                        EvolvingFlowEvent::ContractBottom { key: key.clone() },
                    )?;
                    state.guards.falsehood()
                }
                Some(model) => {
                    if model.proof.key != *key
                        || model.program.key != *key
                        || model
                            .hypotheses
                            .values()
                            .any(|prior| prior.generation >= model.generation)
                    {
                        return Err(gap("invalid recursive signature dependency"));
                    }
                    let index = self.models.len();
                    self.models.push(model.clone());
                    self.emit(
                        engine,
                        state,
                        point,
                        EvolvingFlowEvent::ContractApplied { model: index },
                    )?;
                    if model.proof.root_returns.is_empty() {
                        self.emit(
                            engine,
                            state,
                            point,
                            EvolvingFlowEvent::ContractBottom { key: key.clone() },
                        )?;
                    }
                    engine.recursive_continuation(state, &code, &model.proof)?
                }
            };
            let outside = state.guards.not(returning).map_err(guard_error)?;
            let terminated = state
                .guards
                .and(header.when, outside)
                .map_err(guard_error)?;
            if !state.guards.is_false(terminated).map_err(guard_error)? {
                state.set_reachable(terminated).map_err(state_error)?;
                header.when = terminated;
                let scope = state
                    .settle_child(&HashSet::new(), state.guards.falsehood(), terminated)
                    .map_err(state_error)?;
                self.emit_bookkeeping(
                    engine,
                    state,
                    &header,
                    EvolvingFlowEvent::Terminated {
                        activation: entered.activation,
                        when: terminated,
                    },
                )?;
                self.emit_bookkeeping(engine, state, &header, EvolvingFlowEvent::Scope(scope))?;
                state.set_reachable(returning).map_err(state_error)?;
                header.when = returning;
            }
        }
        let result = if state.guards.is_false(returning).map_err(guard_error)? {
            Ok(Execution {
                returns: vec![],
                continuing: returning,
                visited: 0,
            })
        } else if let Some(mapping) = construction {
            self.apply_boundary_mapping(engine, state, &code, point.node, &mapping)
        } else {
            (|| -> Result<Execution, ValidationError> {
                for action in engine.forget_signature_contents(
                    state,
                    &code,
                    self.state_shapes
                        .ok_or_else(|| gap("missing prepared parameter schemas"))?,
                )? {
                    self.emit(engine, state, &header, EvolvingFlowEvent::Action(action))?;
                }
                let contract = declared.unwrap();
                let formal = code
                    .parameters
                    .iter()
                    .map(|p| engine.operand_evolving(state, &Place::whole(p.slot)))
                    .collect::<Result<Vec<_>, _>>()?;
                let mut choices =
                    engine.declared_return_choices_evolving(state, key, contract, &formal)?;
                let bindings = self.effects.address_inputs.get(key);
                let projection = self.effects.address_results.get(key);
                // A freshly constructed scoped value cannot leave its own
                // creating body. Forwarding a scoped input therefore has no
                // independent creation arm.
                let forwards_scope = engine.types.is_scoped(shape.ty)
                    && !self.effects.constructed_returns.contains(key)
                    && !choices.carried.is_empty();
                if requires_position || bindings.is_some() || projection.is_some() || forwards_scope
                {
                    // This is a saved operation precondition, not an inferred
                    // public contract. Its later return proof must establish
                    // that the concrete output is an acquired position.
                    if let Some(last) = choices.carried.last_mut() {
                        last.when = state
                            .guards
                            .or(last.when, choices.independent)
                            .map_err(guard_error)?;
                    }
                    choices.independent = state.guards.falsehood();
                }
                let slot = SlotId(
                    code.parameters
                        .iter()
                        .map(|p| p.slot.0)
                        .max()
                        .map_or(0, |slot| slot + 1),
                );
                let mut result = Execution {
                    returns: vec![],
                    continuing: state.guards.falsehood(),
                    visited: 0,
                };
                let mut alternatives = choices
                    .carried
                    .into_iter()
                    .map(|choice| (choice.when, Some(choice.alternative)))
                    .collect::<Vec<_>>();
                alternatives.push((choices.independent, None));
                for (when, source) in alternatives {
                    if state.guards.is_false(when).map_err(guard_error)? {
                        continue;
                    }
                    state.set_reachable(when).map_err(state_error)?;
                    header.when = when;
                    let output = if let Some(alternative) = source {
                        let mut source = sources[alternative].clone();
                        let mut next_slot = slot.0 + 1;
                        let mut selected = vec![];
                        for (spec, (_, place)) in
                            contract.alternatives[alternative].iter().zip(&mut source)
                        {
                            if !spec.partial {
                                continue;
                            }
                            let destination = SlotId(next_slot);
                            next_slot += 1;
                            let index = self
                                .effects
                                .selection_keys
                                .get(&(point.body.clone(), point.node, spec.parameter))
                                .copied();
                            selected.extend(engine.partial_receipt(
                                state,
                                &code,
                                place,
                                &shape,
                                spec.unique.is_some(),
                                index,
                                point.node,
                                destination,
                            )?);
                            *place = Place::whole(destination);
                        }
                        for action in selected {
                            self.emit(engine, state, &header, EvolvingFlowEvent::Action(action))?;
                        }
                        let actions = if let Some(field) = projection {
                            let binding = source[0].1.component(*field);
                            engine
                                .resolve_target(
                                    state,
                                    &binding,
                                    slot,
                                    LabelOrigin::Temporary(point.node),
                                    &shape,
                                )?
                                .actions
                        } else if let Some(bindings) = bindings {
                            let mut actions = engine
                                .bind_value_evolving(
                                    state,
                                    slot,
                                    LabelOrigin::Temporary(point.node),
                                    &ValueInit::Fresh(shape.clone()),
                                )?
                                .actions;
                            for &(field, input) in bindings {
                                let binding = Place::whole(slot).component(field);
                                let receipt = Place::whole(code.parameters[input].slot);
                                engine.mark_binding(
                                    state,
                                    &binding,
                                    StructuralField::AddressBinding,
                                )?;
                                actions.extend(
                                    engine
                                        .hold_resource_evolving(state, &binding, &receipt)?
                                        .actions,
                                );
                            }
                            actions
                        } else if requires_position {
                            result::receipt(
                                engine,
                                state,
                                &source[0].1,
                                source[0].0,
                                slot,
                                LabelOrigin::Temporary(point.node),
                            )?
                        } else {
                            result::bind(
                                engine,
                                state,
                                &shape,
                                self.state_shapes.ok_or_else(|| {
                                    gap("missing prepared result storage schemas")
                                })?,
                                key,
                                self.effects.constructed_returns.contains(key),
                                &source,
                                slot,
                                &mut next_slot,
                                LabelOrigin::Temporary(point.node),
                            )?
                        };
                        for action in actions {
                            self.emit(engine, state, &header, EvolvingFlowEvent::Action(action))?;
                        }
                        Some(slot)
                    } else if matches!(
                        engine.types.get(code.return_type),
                        Some(crate::types::Type::Unit)
                    ) {
                        None
                    } else {
                        let transition = engine.bind_value_evolving(
                            state,
                            slot,
                            LabelOrigin::Temporary(point.node),
                            &ValueInit::Fresh(shape.clone()),
                        )?;
                        for action in transition.actions {
                            self.emit(engine, state, &header, EvolvingFlowEvent::Action(action))?;
                        }
                        Some(slot)
                    };
                    let returned =
                        self.finish_call_return(engine, state, &code, &header, point.node, output)?;
                    result.continuing = state
                        .guards
                        .or(result.continuing, returned.point.when)
                        .map_err(guard_error)?;
                    result.returns.push(returned);
                }
                Ok(result)
            })()
        };
        self.calls.pop();
        let mut result = result?;
        if state.suspended_parents() + 1 != base {
            return Err(gap(
                "signature application left its parameter scope unsettled",
            ));
        }
        for returned in &mut result.returns {
            if materialize_unit && returned.output.as_known() == Some(&None) {
                state
                    .set_reachable(returned.point.when)
                    .map_err(state_error)?;
                let label = engine.ids.fresh_label(LabelOrigin::Temporary(point.node));
                let created = engine.create_evolving(state, label, &shape, false)?;
                returned.output =
                    ConditionalFact::known(Some(Operand::Owned(Region::whole(label))));
                returned.positions = created.value;
                for action in created.actions {
                    self.emit(engine, state, point, EvolvingFlowEvent::Action(action))?;
                }
            }
        }
        state
            .set_reachable(result.continuing)
            .map_err(state_error)?;
        self.emit(
            engine,
            state,
            point,
            EvolvingFlowEvent::CallEnd {
                key: key.clone(),
                continuing: result.continuing,
            },
        )?;
        if close_descriptor {
            self.close_descriptor(state, point, result.continuing)?;
        }
        Ok(result)
    }
}
