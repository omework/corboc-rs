//! Bounds and saved projections are fields of ordinary ownership positions.
//! Derivation never manufactures backing storage or widens acquisition authority.
use super::access::{guard_error, invalid};
use super::*;
use crate::types::Type;

impl Engine<'_> {
    pub fn select_element_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
        index: Option<u64>,
        selection: SelectionId,
        shape: &ValueShape,
    ) -> Result<EvolvingTransition, ValidationError> {
        if state
            .guards
            .is_false(state.reachable())
            .map_err(guard_error)?
        {
            return Ok(EvolvingTransition::default());
        }
        self.evolving_transaction(state,|engine,state| {
            engine.ids.record_selection_region(selection,SelectionRegion::Element(index))?;
            let parents = engine.resolve_evolving_parent(state,source)?;
            let when = state.reachable();
            let storage = engine.evolving_storage(state,&parents,when)?;
            let ty = engine.evolving_storage_type(state,&storage,when)?;
            let Some(Type::Sequence(element)) = engine.types.get(ty) else {
                return Err(ValidationError::ImplementationGap("sequence indexing requires sequence storage".into()));
            };
            if *element != shape.ty { return Err(ValidationError::TypeMismatch { expected:*element,actual:shape.ty }); }
            let scalar = engine.is_scalar(*element);
            let bytes = matches!(engine.types.get(*element),Some(Type::Builtin(crate::ast::BuiltinTypeKind::U8)));
            let mut selected = ConditionalFact::known(None);
            for (under,parent) in parents.guarded_values(&mut state.guards,when).map_err(guard_error)? {
                let parent = parent.as_ref().unwrap();
                if !scalar {
                    if index.is_none() { return Err(ValidationError::ImplementationGap("dynamic sequence selection requires the exact stored item identity".into())); }
                    for component in state.child_fields(parent).into_iter().filter(|c| matches!(c,Component::Element(_))) {
                        let present = state.structural_flag(parent,StructuralField::Child(component)).map_err(invalid)?;
                        let present = state.guards.and(under,present).map_err(guard_error)?;
                        if !state.guards.is_false(present).map_err(guard_error)? {
                            return Err(ValidationError::ImplementationGap("dynamic sequence selection requires the exact stored item identity".into()));
                        }
                    }
                }
                if let Some(index) = index {
                    index.checked_add(1).ok_or(ValidationError::Bounds(BoundsError::Overflow))?;
                    let outside = state.structural(parent,StructuralField::InitializedElements).predicate(&mut state.guards,|v| matches!(v,StructuralValue::Count(Some(len)) if index >= *len)).map_err(guard_error)?;
                    let outside = state.guards.and(under,outside).map_err(guard_error)?;
                    if !state.guards.is_false(outside).map_err(guard_error)? { return Err(ValidationError::Bounds(BoundsError::OutOfBounds)); }
                }
                let parent_bounds = state.position(parent).unwrap().bounds.clone();
                // Choose one existing coordinate resource. This is a fact of
                // this operand alone, not an array of complete ownership cases.
                let mut components = ConditionalFact::known(Component::Selected(selection));
                if let Some(index) = index {
                    let mut candidates = vec![Component::Index(index)];
                    candidates.extend(state.child_fields(parent).into_iter().filter(|c| matches!(c,Component::Selected(s) if engine.ids.selection_region(*s) == Some(SelectionRegion::Element(Some(index))))));
                    let mut remaining = under;
                    for component in candidates {
                        let present = state.structural_flag(parent,StructuralField::Child(component)).map_err(invalid)?;
                        let chosen = state.guards.and(remaining,present).map_err(guard_error)?;
                        components = ConditionalFact::select(&state.guards,chosen,&ConditionalFact::known(component),&components).map_err(guard_error)?;
                        let absent = state.guards.not(present).map_err(guard_error)?;
                        remaining = state.guards.and(remaining,absent).map_err(guard_error)?;
                    }
                }
                for (coordinate_when,component) in components.guarded_values(&mut state.guards,under).map_err(guard_error)? {
                    state.set_reachable(coordinate_when).map_err(invalid)?;
                    engine.evolving_siblings(state,parent,*component,coordinate_when)?;
                    let present = state.structural_flag(parent,StructuralField::Child(*component)).map_err(invalid)?;
                    let mut child = parent.clone();child.path.push(*component);
                    let occupied = state.guards.and(coordinate_when,present).map_err(guard_error)?;
                    if !state.guards.is_false(occupied).map_err(guard_error)? {
                        let active = state.position_active_when(&child).map_err(invalid)?;
                        if !state.guards.implies(occupied,active).map_err(guard_error)? { return Err(ValidationError::OverlappingRegions); }
                    }
                    // Validate literal byte arithmetic even when reusing an
                    // existing projection. Reuse never grants wider bounds.
                    let mut bounds = None;
                    if bytes && let Some(index) = index {
                        let interval = ByteRange::new(index,index.checked_add(1).ok_or(ValidationError::Bounds(BoundsError::Overflow))?).map_err(ValidationError::Bounds)?;
                        let mut narrowed = parent_bounds.clone();
                        for (bounds_when,value) in parent_bounds.guarded_values(&mut state.guards,coordinate_when).map_err(guard_error)? {
                            let value = value.narrow(interval).map_err(ValidationError::Bounds)?;
                            narrowed = ConditionalFact::select(&state.guards,bounds_when,&ConditionalFact::known(value),&narrowed).map_err(guard_error)?;
                        }
                        bounds = Some(narrowed);
                    }
                    let absent = state.guards.not(present).map_err(guard_error)?;
                    let missing = state.guards.and(coordinate_when,absent).map_err(guard_error)?;
                    if !state.guards.is_false(missing).map_err(guard_error)? {
                        state.set_reachable(missing).map_err(invalid)?;
                        engine.insert_evolving_projection(state,parent,*component,shape)?;
                        if let Some(bounds) = bounds {
                            let mut facts = state.position(&child).unwrap().clone();facts.bounds = bounds;
                            state.update_position(child.clone(),facts).map_err(invalid)?;
                        }
                    }
                    selected = ConditionalFact::select(&state.guards,coordinate_when,&ConditionalFact::known(Some(child)),&selected).map_err(guard_error)?;
                }
            }
            state.set_reachable(when).map_err(invalid)?;
            let action = engine.evolving_action(state,ActionKind::SaveSelection,selected.clone())?;
            Ok(EvolvingTransition { value:selected,actions:vec![action] })
        })
    }

    pub fn dynamic_interval_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
        selection: SelectionId,
    ) -> Result<EvolvingTransition, ValidationError> {
        if state
            .guards
            .is_false(state.reachable())
            .map_err(guard_error)?
        {
            return Ok(EvolvingTransition::default());
        }
        self.evolving_transaction(state, |engine, state| {
            engine
                .ids
                .record_selection_region(selection, SelectionRegion::Bytes(None))?;
            let sources = engine.resolve_evolving(state, source, false)?;
            let when = state.reachable();
            let storage = engine.evolving_storage(state, &sources, when)?;
            let ty = engine.evolving_storage_type(state, &storage, when)?;
            if !matches!(engine.types.get(ty), Some(Type::Sequence(_))) {
                return Err(ValidationError::InvalidType(ty));
            }
            let mut result =
                engine.select_evolving(state, source, selection, &ValueShape::leaf(ty))?;
            for (under, parent) in sources
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let parent = parent.as_ref().unwrap();
                let bounds = state.position(parent).unwrap().bounds.map(|bounds| {
                    let mut bounds = *bounds;
                    bounds.derived = true;
                    bounds.bounds.end = None;
                    bounds
                });
                let mut child = parent.clone();
                child.path.push(Component::Selected(selection));
                state.set_reachable(under).map_err(invalid)?;
                let mut facts = state.position(&child).unwrap().clone();
                facts.bounds = bounds;
                state.update_position(child, facts).map_err(invalid)?;
            }
            state.set_reachable(when).map_err(invalid)?;
            result.actions.push(engine.evolving_action(
                state,
                ActionKind::CreateInterval,
                result.value.clone(),
            )?);
            Ok(result)
        })
    }

    /// Unknown initialized length invalidates the cached byte end of a
    /// growing root. Neither a fixed address range nor a derived interval
    /// grants permission to extend the existing bounds.
    pub(super) fn forget_sequence_extent(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
    ) -> Result<(), ValidationError> {
        self.map_evolving_bounds(state, position, |mut bounds| {
            if !bounds.derived && bounds.address_range.end.is_none() {
                bounds.bounds.end = None;
            }
            Ok(bounds)
        })
    }

    fn map_evolving_bounds(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
        mut edit: impl FnMut(PositionBounds) -> Result<PositionBounds, BoundsError>,
    ) -> Result<(), ValidationError> {
        let when = state.reachable();
        let bounds = state
            .position(position)
            .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?
            .bounds
            .clone();
        let mut updated = bounds.clone();
        for (under, bounds) in bounds
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            let value = edit(*bounds).map_err(ValidationError::Bounds)?;
            updated = ConditionalFact::select(
                &state.guards,
                under,
                &ConditionalFact::known(value),
                &updated,
            )
            .map_err(guard_error)?;
        }
        let mut facts = state.position(position).unwrap().clone();
        facts.bounds = updated;
        state
            .update_position(position.clone(), facts)
            .map_err(invalid)
    }

    pub fn bind_bounds_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
        address_range: ByteRange,
        bounds: ByteRange,
    ) -> Result<EvolvingTransition, ValidationError> {
        if state
            .guards
            .is_false(state.reachable())
            .map_err(guard_error)?
        {
            return Ok(EvolvingTransition::default());
        }
        self.evolving_transaction(state, |engine, state| {
            let positions = engine.resolve_evolving(state, source, false)?;
            if !address_range.contains(bounds) {
                return Err(ValidationError::Bounds(BoundsError::OutOfBounds));
            }
            let when = state.reachable();
            for (under, position) in positions
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                state.set_reachable(under).map_err(invalid)?;
                engine.map_evolving_bounds(state, position.as_ref().unwrap(), |old| {
                    if (old.address_range.end.is_some()
                        && old.address_range.known() != Some(address_range))
                        || (old.derived && !old.bounds.known().is_some_and(|r| r.contains(bounds)))
                    {
                        return Err(BoundsError::OutOfBounds);
                    }
                    Ok(PositionBounds {
                        storage: old.storage,
                        address_range: AddressExtent {
                            start: address_range.start,
                            end: Some(address_range.end),
                        },
                        bounds: AddressExtent {
                            start: bounds.start,
                            end: Some(bounds.end),
                        },
                        derived: old.derived,
                    })
                })?;
            }
            state.set_reachable(when).map_err(invalid)?;
            Ok(EvolvingTransition {
                value: positions,
                actions: vec![],
            })
        })
    }

    pub fn update_bounds_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
        bounds: ByteRange,
    ) -> Result<EvolvingTransition, ValidationError> {
        if state
            .guards
            .is_false(state.reachable())
            .map_err(guard_error)?
        {
            return Ok(EvolvingTransition::default());
        }
        self.evolving_transaction(state, |engine, state| {
            let positions = engine.resolve_evolving(state, source, true)?;
            let when = state.reachable();
            for (under, position) in positions
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let position = position.as_ref().unwrap();
                for component in state.child_fields(position) {
                    let present = state
                        .relevant_child_when(position, component)
                        .map_err(invalid)?;
                    let mut child = position.clone();
                    child.path.push(component);
                    let free = state
                        .position_unmasked_when(&child, engine.ids)
                        .map_err(invalid)?;
                    let masked = state.guards.not(free).map_err(guard_error)?;
                    let masked = state.guards.and(masked, present).map_err(guard_error)?;
                    let masked = state.guards.and(masked, under).map_err(guard_error)?;
                    if state.guards.is_false(masked).map_err(guard_error)? {
                        continue;
                    }
                    let covered = state
                        .position(&child)
                        .unwrap()
                        .bounds
                        .clone()
                        .predicate(&mut state.guards, |child| {
                            child.bounds.known().is_some_and(|r| bounds.contains(r))
                        })
                        .map_err(guard_error)?;
                    if !state.guards.implies(masked, covered).map_err(guard_error)? {
                        return Err(ValidationError::OverlappingRegions);
                    }
                }
                state.set_reachable(under).map_err(invalid)?;
                engine.map_evolving_bounds(state, position, |old| old.update(bounds))?;
            }
            state.set_reachable(when).map_err(invalid)?;
            let action = engine.evolving_action(state, ActionKind::Mutate, positions.clone())?;
            Ok(EvolvingTransition {
                value: positions,
                actions: vec![action],
            })
        })
    }

    pub(super) fn insert_evolving_projection(
        &mut self,
        state: &mut EvolvingScopeState,
        parent: &OwnershipPosition,
        component: Component,
        shape: &ValueShape,
    ) -> Result<OwnershipPosition, ValidationError> {
        let when = state.reachable();
        self.evolving_siblings(state, parent, component, when)?;
        let storage =
            self.evolving_storage(state, &ConditionalFact::known(Some(parent.clone())), when)?;
        let mut position = parent.clone();
        position.path.push(component);
        for (under, address) in storage
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            let address = address.ok_or_else(|| ValidationError::DanglingTarget(parent.clone()))?;
            // This allocates a saved static schema identity, never an object
            // reconstructed from the current conditional ownership fields.
            let tree = self.ids.component_tree(address, component, shape)?;
            state.set_reachable(under).map_err(invalid)?;
            self.install_evolving_birth(state, &position, &tree)?;
            state
                .update_structural(
                    parent.clone(),
                    StructuralField::Child(component),
                    ConditionalFact::known(StructuralValue::Flag(true)),
                )
                .map_err(invalid)?;
        }
        state.set_reachable(when).map_err(invalid)?;
        // Creation owns the lexical evaluation record, including literal
        // intervals that have no separate dynamic-coordinate instruction.
        if let Component::Selected(selection) | Component::Interval(_, selection) = component {
            let node = self.ids.selection_origin(selection).ok_or_else(|| {
                ValidationError::ImplementationGap(
                    "projection has no saved evaluation origin".into(),
                )
            })?;
            state
                .save_projection(node, Some(component))
                .map_err(invalid)?;
        }
        Ok(position)
    }

    pub fn select_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
        selection: SelectionId,
        shape: &ValueShape,
    ) -> Result<EvolvingTransition, ValidationError> {
        if state
            .guards
            .is_false(state.reachable())
            .map_err(guard_error)?
        {
            return Ok(EvolvingTransition::default());
        }
        self.evolving_transaction(state, |engine, state| {
            engine.ids.selection_origin(selection).ok_or_else(|| {
                ValidationError::ImplementationGap("unknown saved selection".into())
            })?;
            let parents = engine.resolve_evolving_parent(state, source)?;
            let when = state.reachable();
            let mut selected = ConditionalFact::known(None);
            for (under, parent) in parents
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                state.set_reachable(under).map_err(invalid)?;
                let position = engine.insert_evolving_projection(
                    state,
                    parent.as_ref().unwrap(),
                    Component::Selected(selection),
                    shape,
                )?;
                selected = ConditionalFact::select(
                    &state.guards,
                    under,
                    &ConditionalFact::known(Some(position)),
                    &selected,
                )
                .map_err(guard_error)?;
            }
            state.set_reachable(when).map_err(invalid)?;
            let action =
                engine.evolving_action(state, ActionKind::SaveSelection, selected.clone())?;
            Ok(EvolvingTransition {
                value: selected,
                actions: vec![action],
            })
        })
    }

    pub fn interval_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
        interval: ByteRange,
        selection: SelectionId,
    ) -> Result<EvolvingTransition, ValidationError> {
        if state
            .guards
            .is_false(state.reachable())
            .map_err(guard_error)?
        {
            return Ok(EvolvingTransition::default());
        }
        self.evolving_transaction(state,|engine,state| {
            engine.ids.record_selection_region(selection,SelectionRegion::Bytes(Some(interval)))?;
            let parents = engine.resolve_evolving_parent(state,source)?;
            let when = state.reachable();
            let storage = engine.evolving_storage(state,&parents,when)?;
            let ty = engine.evolving_storage_type(state,&storage,when)?;
            let Some(Type::Sequence(element)) = engine.types.get(ty) else { return Err(ValidationError::InvalidType(ty)); };
            let bytes = matches!(engine.types.get(*element),Some(Type::Builtin(crate::ast::BuiltinTypeKind::U8)));
            let mut selected = ConditionalFact::known(None);
            for (under,parent) in parents.guarded_values(&mut state.guards,when).map_err(guard_error)? {
                let parent = parent.as_ref().unwrap();
                if bytes {
                    let outside = state.structural(parent,StructuralField::InitializedElements).predicate(&mut state.guards,|v| matches!(v,StructuralValue::Count(Some(len)) if interval.end > *len)).map_err(guard_error)?;
                    let outside = state.guards.and(under,outside).map_err(guard_error)?;
                    if !state.guards.is_false(outside).map_err(guard_error)? { return Err(ValidationError::Bounds(BoundsError::OutOfBounds)); }
                }
                let bounds = state.position(parent).unwrap().bounds.clone();
                state.set_reachable(under).map_err(invalid)?;
                let position = engine.insert_evolving_projection(state,parent,Component::Interval(interval,selection),&ValueShape::leaf(ty))?;
                let mut narrowed = ConditionalFact::known(PositionBounds::unknown(position.address));
                for (bounds_when,bounds) in bounds.guarded_values(&mut state.guards,under).map_err(guard_error)? {
                    let bounds = bounds.narrow(interval).map_err(ValidationError::Bounds)?;
                    narrowed = ConditionalFact::select(&state.guards,bounds_when,&ConditionalFact::known(bounds),&narrowed).map_err(guard_error)?;
                }
                let mut facts = state.position(&position).unwrap().clone(); facts.bounds = narrowed;
                state.update_position(position.clone(),facts).map_err(invalid)?;
                selected = ConditionalFact::select(&state.guards,under,&ConditionalFact::known(Some(position)),&selected).map_err(guard_error)?;
            }
            state.set_reachable(when).map_err(invalid)?;
            let saved = engine.evolving_action(state,ActionKind::SaveSelection,selected.clone())?;
            let mut interval = saved.clone(); interval.kind = ActionKind::CreateInterval;
            Ok(EvolvingTransition { value:selected,actions:vec![saved,interval] })
        })
    }

    pub fn expand_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
        shape: &ValueShape,
    ) -> Result<EvolvingTransition, ValidationError> {
        if state
            .guards
            .is_false(state.reachable())
            .map_err(guard_error)?
        {
            return Ok(EvolvingTransition::default());
        }
        self.evolving_transaction(state,|engine,state| {
            let positions = engine.resolve_evolving_schema(state,source)?;
            let when = state.reachable();
            let storage = engine.evolving_storage(state,&positions,when)?;
            let actual = engine.evolving_storage_type(state,&storage,when)?;
            if matches!(engine.types.get(actual),Some(Type::Partial { base,.. }) if *base == shape.ty) { return Ok(EvolvingTransition { value:positions,actions:vec![] }); }
            if actual != shape.ty { return Err(ValidationError::TypeMismatch { expected:actual,actual:shape.ty }); }
            for (under,position) in positions.guarded_values(&mut state.guards,when).map_err(guard_error)? {
                let position = position.as_ref().unwrap();
                for (&component,child) in &shape.children {
                    let present = state.structural_flag(position,StructuralField::Child(component)).map_err(invalid)?;
                    let absent = state.guards.not(present).map_err(guard_error)?;
                    let missing = state.guards.and(under,absent).map_err(guard_error)?;
                    if state.guards.is_false(missing).map_err(guard_error)? { continue; }
                    state.set_reachable(missing).map_err(invalid)?;
                    // Existing schema is not an access; adding structure must
                    // still pass the ordinary whole-value validation.
                    engine.resolve_evolving(state,source,false)?;
                    engine.insert_evolving_projection(state,position,component,child)?;
                }
                if !shape.opaque {
                    state.set_reachable(under).map_err(invalid)?;
                    state.update_structural(position.clone(),StructuralField::Opaque,ConditionalFact::known(StructuralValue::Flag(false))).map_err(invalid)?;
                }
            }
            state.set_reachable(when).map_err(invalid)?;
            Ok(EvolvingTransition { value:positions,actions:vec![] })
        })
    }
}
