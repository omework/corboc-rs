//! Composition rehomes existing guarded positions. It creates only the aggregate
//! identity, preserving child value identities, restrictions and predecessor links.
use super::access::{guard_error, invalid};
use super::*;
use std::collections::BTreeMap;

impl Engine<'_> {
    pub fn acquire_view_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
        destination: LabelId,
        shape: &ValueShape,
        read: bool,
    ) -> Result<EvolvingTransition, ValidationError> {
        if state
            .guards
            .is_false(state.reachable())
            .map_err(guard_error)?
        {
            return Ok(EvolvingTransition::default());
        }
        self.evolving_transaction(state, |engine, state| {
            engine.evolving_destination(state, destination)?;
            let Some(crate::types::Type::Partial { base, .. }) = engine.types.get(shape.ty) else {
                return Err(ValidationError::ImplementationGap(
                    "acquisition view requires a partial semantic type".into(),
                ));
            };
            let parent = engine.resolve_evolving_schema(state, source)?;
            let storage = engine.evolving_storage(state, &parent, state.reachable())?;
            let actual = engine.evolving_storage_type(state, &storage, state.reachable())?;
            let actual_base = match engine.types.get(actual) {
                Some(crate::types::Type::Partial { base, .. }) => *base,
                _ => actual,
            };
            if *base != actual_base {
                return Err(ValidationError::TypeMismatch {
                    expected: *base,
                    actual: actual_base,
                });
            }
            let mut actions = vec![];
            let mut components = BTreeMap::new();
            for (&component, child) in &shape.children {
                let label = engine
                    .ids
                    .fresh_label(engine.ids.label_origin(destination).unwrap());
                let selected = source.component(component);
                let transition = if matches!(
                    engine.types.get(child.ty),
                    Some(crate::types::Type::Partial { .. })
                ) {
                    engine.acquire_view_evolving(state, &selected, label, child, read)?
                } else {
                    engine.transfer_evolving(
                        state,
                        &selected,
                        label,
                        crate::types::ParameterContract {
                            retain: false,
                            read,
                            send: false,
                        },
                    )?
                };
                actions.extend(transition.actions);
                components.insert(component, Region::whole(label));
            }
            let mut composed =
                engine.compose_evolving(state, destination, shape.ty, &components)?;
            actions.append(&mut composed.actions);
            composed.actions = actions;
            Ok(composed)
        })
    }

    pub(super) fn evolving_storage(
        &self,
        state: &mut EvolvingScopeState,
        positions: &ConditionalFact<Option<OwnershipPosition>>,
        when: GuardId,
    ) -> Result<ConditionalFact<Option<AddressId>>, ValidationError> {
        let mut result = ConditionalFact::known(None);
        for (under, position) in positions
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            let position = position.as_ref().ok_or_else(|| {
                ValidationError::ImplementationGap("missing guarded operand position".into())
            })?;
            let storage = state
                .structural(position, StructuralField::Storage)
                .map(|v| {
                    if let StructuralValue::Storage(address) = v {
                        *address
                    } else {
                        None
                    }
                });
            let valid = storage
                .predicate(&mut state.guards, Option::is_some)
                .map_err(guard_error)?;
            if !state.guards.implies(under, valid).map_err(guard_error)? {
                return Err(ValidationError::DanglingTarget(position.clone()));
            }
            result = ConditionalFact::select(&state.guards, under, &storage, &result)
                .map_err(guard_error)?;
        }
        Ok(result)
    }

    pub(super) fn evolving_storage_type(
        &self,
        state: &mut EvolvingScopeState,
        storage: &ConditionalFact<Option<AddressId>>,
        when: GuardId,
    ) -> Result<crate::types::TypeId, ValidationError> {
        let mut ty = None;
        for (_, address) in storage
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            let address = address.ok_or_else(|| {
                ValidationError::ImplementationGap("missing guarded storage identity".into())
            })?;
            let actual = self
                .ids
                .address(address)
                .ok_or(StateError::InvalidAddress(address))?
                .ty;
            if let Some(expected) = ty {
                if expected != actual {
                    return Err(ValidationError::TypeMismatch { expected, actual });
                }
            } else {
                ty = Some(actual);
            }
        }
        ty.ok_or_else(|| ValidationError::ImplementationGap("no reachable operand type".into()))
    }

    pub fn compose_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        destination: LabelId,
        ty: crate::types::TypeId,
        components: &BTreeMap<Component, Region>,
    ) -> Result<EvolvingTransition, ValidationError> {
        let operands = components
            .iter()
            .map(|(&component, source)| {
                (
                    component,
                    ConditionalFact::known(Some(Operand::Owned(source.clone()))),
                )
            })
            .collect();
        self.compose_evolving_operands(state, destination, ty, &operands)
    }

    pub fn compose_evolving_operands(
        &mut self,
        state: &mut EvolvingScopeState,
        destination: LabelId,
        ty: crate::types::TypeId,
        components: &BTreeMap<Component, ConditionalFact<Option<Operand>>>,
    ) -> Result<EvolvingTransition, ValidationError> {
        self.compose_evolving_stored_operands(state, destination, ty, components, false)
    }

    pub(super) fn compose_evolving_stored_operands(
        &mut self,
        state: &mut EvolvingScopeState,
        destination: LabelId,
        ty: crate::types::TypeId,
        components: &BTreeMap<Component, ConditionalFact<Option<Operand>>>,
        allow_constants: bool,
    ) -> Result<EvolvingTransition, ValidationError> {
        let when = state.reachable();
        if state.guards.is_false(when).map_err(guard_error)? {
            return Ok(EvolvingTransition::default());
        }
        let checkpoint = self.ids.checkpoint();
        let result = state.transaction(|state| {
            self.evolving_destination(state, destination)?;
            self.types.get(ty).ok_or(ValidationError::InvalidType(ty))?;
            let mut sources: Vec<(
                Component,
                ConditionalFact<Option<OwnershipPosition>>,
                ConditionalFact<Option<AddressId>>,
            )> = vec![];
            let mut constants = BTreeMap::new();
            for (&component, operands) in components {
                let mut positions = ConditionalFact::known(None);
                let mut immutable = ConditionalFact::known(None);
                for (under, operand) in operands
                    .guarded_values(&mut state.guards, when)
                    .map_err(guard_error)?
                {
                    let source = match operand.as_ref() {
                        Some(Operand::Owned(source)) => source,
                        Some(Operand::Constant(value)) => {
                            if !allow_constants {
                                return Err(ValidationError::ConstantAssignment(*value));
                            }
                            self.check_constant(*value)?;
                            immutable = ConditionalFact::select(
                                &state.guards,
                                under,
                                &ConditionalFact::known(Some(*value)),
                                &immutable,
                            )
                            .map_err(guard_error)?;
                            continue;
                        }
                        None => {
                            return Err(ValidationError::ImplementationGap(
                                "aggregate component has no saved operand".into(),
                            ));
                        }
                    };
                    if !source.path.is_empty() {
                        return Err(ValidationError::RootRequired);
                    }
                    state.set_reachable(under).map_err(invalid)?;
                    let resolved = self.resolve_evolving(state, source, false)?;
                    positions =
                        ConditionalFact::select(&state.guards, under, &resolved, &positions)
                            .map_err(guard_error)?;
                }
                state.set_reachable(when).map_err(invalid)?;
                constants.insert(component, immutable);
                let owned = positions
                    .predicate(&mut state.guards, Option::is_some)
                    .map_err(guard_error)?;
                let owned = state.guards.and(when, owned).map_err(guard_error)?;
                let storage = self.evolving_storage(state, &positions, owned)?;
                if let Component::Field(field) = component
                    && matches!(self.types.get(ty), Some(crate::types::Type::Struct { .. }))
                {
                    state.require_owned_field(field, &positions, owned)?;
                }
                for (_, _, previous) in &sources {
                    let equality = storage
                        .bind::<bool, GuardError>(&mut state.guards, |address, _| {
                            Ok(previous.map(|other| address.is_some() && address == other))
                        })
                        .map_err(guard_error)?;
                    let overlap = equality
                        .predicate(&mut state.guards, |value| *value)
                        .map_err(guard_error)?;
                    let overlap = state.guards.and(when, overlap).map_err(guard_error)?;
                    if !state.guards.is_false(overlap).map_err(guard_error)? {
                        return Err(ValidationError::OverlappingRegions);
                    }
                }
                sources.push((component, positions, storage));
            }
            let address = self.ids.fresh_address(ty);
            let position = self
                .ids
                .owner_position(state.scope(), destination, address)?;
            state
                .register_owner_origin(position.owner, state.activation())
                .map_err(invalid)?;
            state
                .update_position(
                    position.clone(),
                    EvolvingPositionFacts {
                        initialization: ConditionalFact::known(Initialization::Initialized),
                        initializing: state.guards.falsehood(),
                        read: state.guards.falsehood(),
                        bounds: ConditionalFact::known(PositionBounds::unknown(address)),
                    },
                )
                .map_err(invalid)?;
            let region = StackRegion::whole(address);
            for (field, value) in [
                (
                    StructuralField::Storage,
                    StructuralValue::Storage(Some(address)),
                ),
                (
                    StructuralField::Region,
                    StructuralValue::Region(Some(region.clone())),
                ),
                (StructuralField::Opaque, StructuralValue::Flag(false)),
            ] {
                state
                    .update_structural(position.clone(), field, ConditionalFact::known(value))
                    .map_err(invalid)?;
            }
            if matches!(self.types.get(ty), Some(crate::types::Type::Enum { .. })) {
                for tag in self.declared_variant_tags(ty)? {
                    state
                        .update_structural(
                            position.clone(),
                            StructuralField::Alternative(tag),
                            ConditionalFact::known(StructuralValue::Flag(true)),
                        )
                        .map_err(invalid)?;
                }
            }
            let root = state
                .stacks
                .push_when(
                    &mut state.guards,
                    state.stacks.empty(),
                    position.clone(),
                    when,
                )
                .map_err(|e| invalid(e.into()))?;
            state.update_stack(region.clone(), root).map_err(invalid)?;
            let mut actions = vec![];
            for (&component, values) in &constants {
                state
                    .update_structural(
                        position.clone(),
                        StructuralField::StoredConstant(component),
                        values.map(|value| StructuralValue::Constant(*value)),
                    )
                    .map_err(invalid)?;
            }
            for (component, positions, storage) in sources {
                let owned = positions
                    .predicate(&mut state.guards, Option::is_some)
                    .map_err(guard_error)?;
                let owned = state.guards.and(when, owned).map_err(guard_error)?;
                if state.guards.is_false(owned).map_err(guard_error)? {
                    continue;
                }
                state.set_reachable(owned).map_err(invalid)?;
                let component_type = self.evolving_storage_type(state, &storage, owned)?;
                let mut field = position.clone();
                field.path.push(component);
                state
                    .update_structural(
                        position.clone(),
                        StructuralField::Child(component),
                        ConditionalFact::known(StructuralValue::Flag(true)),
                    )
                    .map_err(invalid)?;
                for (under, old) in positions
                    .guarded_values(&mut state.guards, owned)
                    .map_err(guard_error)?
                {
                    let old = old.as_ref().unwrap();
                    state.set_reachable(under).map_err(invalid)?;
                    self.move_into_evolving_position(state, old, &field)?;
                }
                state.set_reachable(owned).map_err(invalid)?;
                let field_fact = ConditionalFact::select(
                    &state.guards,
                    owned,
                    &ConditionalFact::known(Some(field.clone())),
                    &ConditionalFact::known(None),
                )
                .map_err(guard_error)?;
                actions.push(EvolvingAction {
                    when: owned,
                    kind: ActionKind::Move,
                    position: field_fact,
                    related: positions,
                    external: ConditionalFact::known(None),
                    ty: component_type,
                    region: storage,
                    guards: ConditionalFact::known(
                        field
                            .path
                            .iter()
                            .enumerate()
                            .filter_map(|(i, c)| {
                                if let Component::Alternative(tag, _) = c {
                                    let mut parent = field.clone();
                                    parent.path.truncate(i);
                                    Some((parent, *tag))
                                } else {
                                    None
                                }
                            })
                            .collect(),
                    ),
                    constant: None,
                    copied_from: ConditionalFact::known(None),
                });
            }
            state.set_reachable(when).map_err(invalid)?;
            state
                .declare(
                    destination,
                    ConditionalFact::known(EncounteredBinding::Position {
                        position: position.clone(),
                        region,
                    }),
                )
                .map_err(invalid)?;
            let value = ConditionalFact::select(
                &state.guards,
                when,
                &ConditionalFact::known(Some(position)),
                &ConditionalFact::known(None),
            )
            .map_err(guard_error)?;
            actions.push(EvolvingAction {
                when,
                kind: ActionKind::Create,
                position: value.clone(),
                related: ConditionalFact::known(None),
                external: ConditionalFact::known(None),
                ty,
                region: ConditionalFact::select(
                    &state.guards,
                    when,
                    &ConditionalFact::known(Some(address)),
                    &ConditionalFact::known(None),
                )
                .map_err(guard_error)?,
                guards: ConditionalFact::known(vec![]),
                constant: None,
                copied_from: ConditionalFact::known(None),
            });
            Ok(EvolvingTransition { value, actions })
        });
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
}
