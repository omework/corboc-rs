//! Saved callable interfaces bind to the same evolving scope ledger. Inputs
//! are evaluated before entering the isolated SlotId namespace; no caller map
//! is copied or reconstructed on resumption.
use super::access::{guard_error, invalid};
use super::*;
use std::collections::VecDeque;

#[derive(Debug)]
pub struct EvolvingBodyEntry {
    pub state: EvolvingScopeState,
    pub resources: EntryResources,
}
#[derive(Debug)]
pub struct EvolvingCallEntry {
    pub activation: ActivationId,
    pub inputs: Vec<ConditionalFact<Option<OwnershipPosition>>>,
    pub actions: Vec<EvolvingAction>,
}
#[derive(Debug)]
pub struct EvolvingCallReturn {
    pub settlement: EvolvingSettlement,
    pub output: ConditionalFact<Option<Operand>>,
}
impl Engine<'_> {
    pub fn body_entry_evolving(
        &mut self,
        code: &CallableEffects,
        shapes: &ShapeTable,
    ) -> Result<EvolvingBodyEntry, ValidationError> {
        self.body_entry_fields_evolving(code, shapes, false, true)
    }

    /// Parametric callable equations quantify each existing stored tail. This
    /// uses the same birth/transfer/stack primitives as ordinary call entry.
    pub fn body_entry_parametric_evolving(
        &mut self,
        code: &CallableEffects,
        shapes: &ShapeTable,
    ) -> Result<EvolvingBodyEntry, ValidationError> {
        self.body_entry_fields_evolving(code, shapes, true, true)
    }

    /// Parametric signature input state without a proof-resource subscriber.
    pub fn body_entry_mutations(
        &mut self,
        code: &CallableEffects,
        shapes: &ShapeTable,
    ) -> Result<EvolvingBodyEntry, ValidationError> {
        self.body_entry_fields_evolving(code, shapes, true, false)
    }

    fn body_entry_fields_evolving(
        &mut self,
        code: &CallableEffects,
        shapes: &ShapeTable,
        parametric: bool,
        record_resources: bool,
    ) -> Result<EvolvingBodyEntry, ValidationError> {
        // Validate the saved schema inputs before allocating identities. This
        // is not ShapeBuilder/type resolution and never consults AST syntax.
        for parameter in &code.parameters {
            if shapes.get(parameter.ty).is_none() {
                return Err(ValidationError::ImplementationGap(
                    "missing saved ownership parameter schema".into(),
                ));
            }
        }
        let checkpoint = self.ids.checkpoint();
        let result = (|| {
            let mut state = if record_resources {
                EvolvingScopeState::new(self.symbols)
            } else {
                EvolvingScopeState::for_mutations(self.symbols)
            };
            let mut resources = EntryResources::default();
            let mut sources = vec![];
            for (index, parameter) in code.parameters.iter().enumerate() {
                let shape = shapes.get(parameter.ty).unwrap();
                let label = self.ids.fresh_label(parameter.origin);
                let result = self.create_evolving(&mut state, label, shape, false)?;
                let position = result
                    .value
                    .as_known()
                    .and_then(Option::as_ref)
                    .ok_or_else(|| {
                        ValidationError::ImplementationGap(
                            "symbolic input has no storage identity".into(),
                        )
                    })?;
                resources.roots.push(position.address);
                resources.shadows.push(position.clone());
                self.record_evolving_input_schema(
                    &mut state,
                    position,
                    shape,
                    InputRegion {
                        parameter: index,
                        path: vec![],
                    },
                    &mut resources,
                    shapes,
                    parameter.origin,
                )?;
                if parametric {
                    self.parameterize_input_dispositions_evolving(
                        &mut state,
                        position,
                        shape,
                        InputRegion {
                            parameter: index,
                            path: vec![],
                        },
                        // Retain already requires a definitive incoming root;
                        // only its contained prior obligations are parametric.
                        false,
                        &mut resources,
                    )?;
                }
                sources.push(label);
            }
            state
                .enter_call_scope(
                    self.symbols,
                    code.parameter_scope,
                    InstructionCursor {
                        block: code.graph.entry,
                        instruction: 0,
                    },
                )
                .map_err(invalid)?;
            for (parameter, source) in code.parameters.iter().zip(sources) {
                let label = self.ids.fresh_label(parameter.origin);
                self.transfer_evolving(
                    &mut state,
                    &Region::whole(source),
                    label,
                    parameter.contract,
                )?;
                state
                    .bind_slot(parameter.slot, Some(label))
                    .map_err(invalid)?;
            }
            state.set_cursor(InstructionCursor {
                block: code.graph.entry,
                instruction: 0,
            });
            Ok(EvolvingBodyEntry { state, resources })
        })();
        match result {
            Ok(value) => {
                self.ids.commit(checkpoint);
                Ok(value)
            }
            Err(error) => {
                self.ids.rollback(checkpoint);
                Err(error)
            }
        }
    }
    fn parameterize_input_dispositions_evolving(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
        shape: &ValueShape,
        input: InputRegion,
        include_root: bool,
        resources: &mut EntryResources,
    ) -> Result<(), ValidationError> {
        if include_root {
            let definitive = state.input_disposition_predicate(input.clone());
            resources.input_modes.insert(input.clone(), definitive);
            let empty = state.stacks.empty();
            let inherited = state.stacks.input(input.clone());
            let tail = state
                .stacks
                .select(&state.guards, definitive, empty, inherited)
                .map_err(|error| invalid(error.into()))?;
            let root = state
                .stacks
                .push(&mut state.guards, tail, position.clone())
                .map_err(|error| invalid(error.into()))?;
            let field = state.structural(position, StructuralField::Region);
            let Some(StructuralValue::Region(Some(region))) = field.as_known() else {
                return Err(ValidationError::DanglingTarget(position.clone()));
            };
            // A schema describes every payload, but only the selected payload
            // has an incoming owner or predecessor. A later tag change must
            // never revive a fictitious owner on the complementary guard.
            let root = state
                .stacks
                .select(&state.guards, resources.input_presence[&input], root, empty)
                .map_err(|error| invalid(error.into()))?;
            state.update_stack(region.clone(), root).map_err(invalid)?;
        }
        // The whole argument may owe restitution. CORE-07 rules out an
        // inherited debt anywhere inside its stored fields. Their identities,
        // presence guards and storage still belong to the full input schema.
        if matches!(
            self.types.get(shape.ty),
            Some(crate::types::Type::Struct { .. })
        ) {
            return Ok(());
        }
        for (&component, child) in &shape.children {
            let mut selected = position.clone();
            selected.path.push(component);
            let mut nested = input.clone();
            nested.path.push(component);
            self.parameterize_input_dispositions_evolving(
                state, &selected, child, nested, true, resources,
            )?;
        }
        Ok(())
    }

    fn record_evolving_input_schema(
        &mut self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
        shape: &ValueShape,
        source: InputRegion,
        out: &mut EntryResources,
        shapes: &ShapeTable,
        origin: LabelOrigin,
    ) -> Result<(), ValidationError> {
        let when = state.reachable();
        let storage = state.structural(position, StructuralField::Storage);
        // Inline positions are registered at argument birth. A target and
        // its children are born under their carrier's presence guard. Their
        // storage must be unique there, even when other arms have no target.
        let Some(StructuralValue::Storage(Some(address))) = storage
            .unique_under(&mut state.guards, when)
            .map_err(guard_error)?
        else {
            return Err(ValidationError::DanglingTarget(position.clone()));
        };
        let address = *address;
        out.origins.insert(address, source.clone());
        out.input_presence.insert(source.clone(), when);
        // A typed address is a leaf of the inline layout. Its external
        // target is a separate input, with its own obligations and guards.
        // Register nested targets before attaching them to their carrier.
        if let Some(crate::types::Type::Address(target)) = self.types.get(shape.ty)
            && let Some(schema) = shapes.get(*target)
            && !state.guards.is_false(when).map_err(guard_error)?
        {
            let mut cursor = self.ids.address(address).and_then(|a| a.parent);
            while let Some((parent, _)) = cursor {
                let ancestor = self
                    .ids
                    .address(parent)
                    .ok_or(ValidationError::InvalidAddressOrigin)?;
                if ancestor.ty == shape.ty {
                    return Err(ValidationError::InvalidAddressOrigin);
                }
                cursor = ancestor.parent;
            }
            let loan = self.ids.fresh_label(origin);
            let external = self.create_at(state, loan, schema, false, Some(address))?;
            let external = external
                .value
                .unique_under(&mut state.guards, when)
                .map_err(guard_error)?
                .and_then(Option::as_ref)
                .ok_or(ValidationError::InvalidAddressOrigin)?;
            let mut input = source.clone();
            input.path.push(Component::Target);
            self.record_evolving_input_schema(
                state,
                external,
                schema,
                input.clone(),
                out,
                shapes,
                origin,
            )?;
            let inherited = state.stacks.input(input);
            let stack = state
                .stacks
                .push(&mut state.guards, inherited, external.clone())
                .map_err(|error| invalid(error.into()))?;
            state
                .update_stack(StackRegion::whole(external.address), stack)
                .map_err(invalid)?;
            state
                .update_structural(
                    position.clone(),
                    StructuralField::AddressBinding,
                    ConditionalFact::known(StructuralValue::Flag(true)),
                )
                .map_err(invalid)?;
            self.hold_position_evolving(state, position, external, when, &mut vec![])?;
        }
        if let Some(value) = state.entry_boolean_value(address) {
            out.initial_booleans.insert(source.clone(), value);
        }
        if !shape.children.is_empty() {
            out.structural_inputs.insert(address);
        }
        let alternatives = if matches!(
            self.types.get(shape.ty),
            Some(crate::types::Type::Enum { .. })
        ) {
            let alternatives = self.partition_evolving_alternatives(state, position)?;
            for (&tag, &guard) in &alternatives {
                out.initial_alternatives
                    .insert((source.clone(), tag), guard);
            }
            alternatives
        } else {
            std::collections::BTreeMap::new()
        };
        for (&component, child) in &shape.children {
            let mut position = position.clone();
            position.path.push(component);
            let mut source = source.clone();
            source.path.push(component);
            let under = if let Component::Alternative(tag, _) = component {
                state
                    .guards
                    .and(
                        when,
                        alternatives
                            .get(&tag)
                            .copied()
                            .unwrap_or(state.guards.falsehood()),
                    )
                    .map_err(guard_error)?
            } else {
                when
            };
            state.set_reachable(under).map_err(invalid)?;
            self.record_evolving_input_schema(
                state, &position, child, source, out, shapes, origin,
            )?;
        }
        state.set_reachable(when).map_err(invalid)?;
        Ok(())
    }

    pub fn bind_call_output_evolving(
        &self,
        state: &mut EvolvingScopeState,
        slot: SlotId,
        output: &ConditionalFact<Option<Operand>>,
    ) -> Result<(), ValidationError> {
        state.transaction(|state| {
            let entry = state.reachable();
            self.vacant_evolving_slot(state, slot)?;
            for (under, operand) in output
                .guarded_values(&mut state.guards, entry)
                .map_err(guard_error)?
            {
                state.set_reachable(under).map_err(invalid)?;
                match operand {
                    Some(Operand::Owned(region)) => {
                        if !region.path.is_empty() {
                            return Err(ValidationError::RootRequired);
                        }
                        self.resolve_evolving(state, region, false)?;
                        state.bind_slot(slot, Some(region.label)).map_err(invalid)?;
                    }
                    Some(Operand::Constant(value)) => {
                        self.bind_constant_evolving(state, slot, *value)?
                    }
                    None => {
                        return Err(ValidationError::ImplementationGap(
                            "return has no binding on a continuing guard".into(),
                        ));
                    }
                }
            }
            state.set_reachable(entry).map_err(invalid)
        })
    }

    pub fn begin_call_return_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        code: &CallableEffects,
        node: crate::ast::NodeId,
        value: Option<SlotId>,
    ) -> Result<EvolvingCallReturn, ValidationError> {
        if state.frames.len() < 2 || !state.frames.last().unwrap().call_boundary {
            return Err(ValidationError::ImplementationGap(
                "call return requires its parameter activation after lexical unwind".into(),
            ));
        }
        self.evolving_transaction(state, |engine, state| {
            let entry = state.reachable();
            let operands = match value {
                Some(slot) => engine.operand_evolving(state, &Place::whole(slot))?,
                None => ConditionalFact::known(None),
            };
            let mut returned = ConditionalFact::known(None);
            let mut prefix = VecDeque::new();
            for (under, operand) in operands
                .guarded_values(&mut state.guards, entry)
                .map_err(guard_error)?
            {
                state.set_reachable(under).map_err(invalid)?;
                let (actual, operand) = match operand {
                    Some(Operand::Constant(value)) => {
                        engine.check_constant(*value)?;
                        if engine.is_scalar(value.ty) {
                            let label = engine.ids.fresh_label(LabelOrigin::Temporary(node));
                            let materialized = engine.materialize_evolving(
                                state,
                                *value,
                                label,
                                &ValueShape::leaf(value.ty),
                            )?;
                            prefix.extend(materialized.actions);
                            (value.ty, Some(Operand::Owned(Region::whole(label))))
                        } else {
                            (value.ty, Some(Operand::Constant(*value)))
                        }
                    }
                    Some(Operand::Owned(region)) => {
                        let resolved = engine.resolve_evolving(state, region, false)?;
                        let storage = engine.evolving_storage(state, &resolved, under)?;
                        (
                            engine.evolving_storage_type(state, &storage, under)?,
                            Some(Operand::Owned(region.clone())),
                        )
                    }
                    None => {
                        if !matches!(
                            engine.types.get(code.return_type),
                            Some(crate::types::Type::Unit)
                        ) {
                            return Err(ValidationError::ImplementationGap(
                                "reachable exit lacks the declared return value".into(),
                            ));
                        }
                        // An omitted value has no callee payload. Invocation
                        // adaptation supplies a Unit expression binding in the
                        // resumed caller, as for the ordinary saved call ABI.
                        (code.return_type, None)
                    }
                };
                if actual != code.return_type {
                    return Err(ValidationError::TypeMismatch {
                        expected: code.return_type,
                        actual,
                    });
                }
                returned = ConditionalFact::select(
                    &state.guards,
                    under,
                    &ConditionalFact::known(operand),
                    &returned,
                )
                .map_err(guard_error)?;
            }
            state.set_reachable(entry).map_err(invalid)?;
            let (mut settlement, output) = engine.begin_scope_exit_operand_evolving(
                state,
                &returned,
                Some(LabelOrigin::Temporary(node)),
                None,
            )?;
            prefix.extend(std::mem::take(&mut settlement.actions));
            settlement.actions = prefix;
            Ok(EvolvingCallReturn { settlement, output })
        })
    }

    pub fn enter_call_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        code: &CallableEffects,
        arguments: &[ConditionalFact<Option<Operand>>],
        descriptor: Option<&ConditionalFact<Option<Operand>>>,
        resume: InstructionCursor,
    ) -> Result<EvolvingCallEntry, ValidationError> {
        let entry = state.reachable();
        let mut actuals = vec![];
        let mut index = 0;
        for parameter in &code.parameters {
            let operand = if parameter.descriptor {
                descriptor.ok_or_else(|| {
                    ValidationError::ImplementationGap("missing callable capture descriptor".into())
                })?
            } else {
                let value = arguments.get(index).ok_or_else(|| {
                    ValidationError::ImplementationGap("missing actual argument position".into())
                })?;
                index += 1;
                value
            };
            actuals.push(operand);
        }
        if index != arguments.len() {
            return Err(ValidationError::ImplementationGap(
                "extra actual ownership arguments".into(),
            ));
        }
        // Reading a receipt is validation, not a second acquisition. Source
        // lowering has already prepared the arguments under their contracts.
        state.transaction(|state| {
            for (i, (parameter, operands)) in code.parameters.iter().zip(&actuals).enumerate() {
                for (under, operand) in operands
                    .guarded_values(&mut state.guards, entry)
                    .map_err(guard_error)?
                {
                    state.set_reachable(under).map_err(invalid)?;
                    let actual = match operand.as_ref().ok_or_else(|| {
                        ValidationError::ImplementationGap("missing guarded call argument".into())
                    })? {
                        Operand::Constant(value) => {
                            self.check_constant_acquisition(*value, parameter.contract)?;
                            value.ty
                        }
                        Operand::Owned(region) => {
                            let positions = if code.selects_from(i) {
                                self.resolve_evolving_parent(state, region)?
                            } else {
                                self.resolve_evolving(state, region, false)?
                            };
                            let storage = self.evolving_storage(state, &positions, under)?;
                            self.evolving_storage_type(state, &storage, under)?
                        }
                    };
                    if actual != parameter.ty {
                        return Err(ValidationError::TypeMismatch {
                            expected: parameter.ty,
                            actual,
                        });
                    }
                }
            }
            state.set_reachable(entry).map_err(invalid)
        })?;
        state
            .enter_call_scope(self.symbols, code.parameter_scope, resume)
            .map_err(invalid)?;
        let activation = state.activation();
        // The only retained parent context is the actual call scope entry.
        // A body failure aborts publication; no partial successful call exists.
        let result = self.evolving_transaction(state, |engine, state| {
            let mut inputs = vec![];
            let mut actions = vec![];
            for (i, (parameter, operands)) in code.parameters.iter().zip(actuals).enumerate() {
                let mut input = ConditionalFact::known(None);
                let mut destination = None;
                for (under, operand) in operands
                    .guarded_values(&mut state.guards, entry)
                    .map_err(guard_error)?
                {
                    state.set_reachable(under).map_err(invalid)?;
                    match operand.as_ref().unwrap() {
                        Operand::Constant(value) => {
                            engine.bind_constant_evolving(state, parameter.slot, *value)?
                        }
                        Operand::Owned(region) => {
                            let label = *destination
                                .get_or_insert_with(|| engine.ids.fresh_label(parameter.origin));
                            let result = if code.selects_from(i) {
                                engine.move_selection_parent(state, region, label, None)?
                            } else {
                                engine.move_evolving(state, region, label)?
                            };
                            input = ConditionalFact::select(
                                &state.guards,
                                under,
                                &result.value,
                                &input,
                            )
                            .map_err(guard_error)?;
                            actions.extend(result.actions);
                            state
                                .bind_slot(parameter.slot, Some(label))
                                .map_err(invalid)?;
                        }
                    }
                }
                inputs.push(input);
            }
            state.set_reachable(entry).map_err(invalid)?;
            Ok(EvolvingCallEntry {
                activation,
                inputs,
                actions,
            })
        })?;
        state.set_cursor(InstructionCursor {
            block: code.graph.entry,
            instruction: 0,
        });
        Ok(result)
    }
}
