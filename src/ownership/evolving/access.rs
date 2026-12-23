//! Guarded operand resolution for the shared primitive kernel. A query visits
//! distinct bindings of this operand, never complete environments or products
//! of independent fields. This is the new-state kernel boundary under migration.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    Value,
    ReservedStorage,
    AssignmentDestination,
    SelectionParent,
    Schema,
}

pub(super) fn invalid(error: EvolvingError) -> ValidationError {
    match error {
        EvolvingError::UnknownLabel(label) => ValidationError::UnknownLabel(label),
        EvolvingError::State(error) => ValidationError::State(error),
        other => ValidationError::ImplementationGap(format!(
            "invalid evolving ownership resource: {other:?}"
        )),
    }
}
pub(super) fn guard_error(error: GuardError) -> ValidationError {
    invalid(EvolvingError::Guard(error))
}

impl Engine<'_> {
    /// Resolve a single operand resource under its guards. This does not
    /// combine it with any other operand or materialize an environment.
    pub(super) fn resolve_evolving_regions(
        &self,
        state: &mut EvolvingScopeState,
        sources: &ConditionalFact<Option<Region>>,
        write: bool,
    ) -> Result<ConditionalFact<Option<OwnershipPosition>>, ValidationError> {
        state.transaction(|state| {
            let when = state.reachable();
            let mut result = ConditionalFact::known(None);
            for (under, source) in sources
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let source = source.as_ref().ok_or_else(|| {
                    ValidationError::ImplementationGap("missing guarded operand".into())
                })?;
                state.set_reachable(under).map_err(invalid)?;
                let selected = self.resolve_evolving(state, source, write)?;
                result = ConditionalFact::select(&state.guards, under, &selected, &result)
                    .map_err(guard_error)?;
            }
            state.set_reachable(when).map_err(invalid)?;
            Ok(result)
        })
    }

    /// Resolve one guarded primitive operand from the evolving ledger. The
    /// result is a field of logical positions, not a vector of path states.
    /// No concrete owner tree or previous ownership pass is materialized.
    pub fn resolve_evolving(
        &self,
        state: &mut EvolvingScopeState,
        source: &Region,
        write: bool,
    ) -> Result<ConditionalFact<Option<OwnershipPosition>>, ValidationError> {
        self.resolve_evolving_with(state, source, write, Access::Value)
    }

    /// Storage-phase operations share ordinary label, lifetime, path and mask
    /// checks. They may inspect reserved storage, without making it readable.
    pub(super) fn resolve_evolving_storage(
        &self,
        state: &mut EvolvingScopeState,
        source: &Region,
        write: bool,
    ) -> Result<ConditionalFact<Option<OwnershipPosition>>, ValidationError> {
        self.resolve_evolving_with(state, source, write, Access::ReservedStorage)
    }

    pub(super) fn resolve_evolving_parent(
        &self,
        state: &mut EvolvingScopeState,
        source: &Region,
    ) -> Result<ConditionalFact<Option<OwnershipPosition>>, ValidationError> {
        self.resolve_evolving_with(state, source, false, Access::SelectionParent)
    }

    pub(super) fn resolve_evolving_assignment(
        &self,
        state: &mut EvolvingScopeState,
        source: &Region,
    ) -> Result<ConditionalFact<Option<OwnershipPosition>>, ValidationError> {
        self.resolve_evolving_with(state, source, false, Access::AssignmentDestination)
    }

    pub(super) fn resolve_evolving_schema(
        &self,
        state: &mut EvolvingScopeState,
        source: &Region,
    ) -> Result<ConditionalFact<Option<OwnershipPosition>>, ValidationError> {
        self.resolve_evolving_with(state, source, false, Access::Schema)
    }

    fn resolve_evolving_with(
        &self,
        state: &mut EvolvingScopeState,
        source: &Region,
        write: bool,
        access: Access,
    ) -> Result<ConditionalFact<Option<OwnershipPosition>>, ValidationError> {
        let reachable = state.reachable();
        if state.guards.is_false(reachable).map_err(guard_error)? {
            return Ok(ConditionalFact::known(None));
        }
        let binding = state
            .binding(source.label)
            .ok_or(ValidationError::UnknownLabel(source.label))?
            .clone();
        let active = state.active_when(source.label).map_err(invalid)?;
        if !state
            .guards
            .implies(reachable, active)
            .map_err(guard_error)?
        {
            return Err(ValidationError::Inactive(source.clone()));
        }
        let mut result = ConditionalFact::known(None);
        for (when, binding) in binding
            .guarded_values(&mut state.guards, reachable)
            .map_err(guard_error)?
        {
            let EncounteredBinding::Position { position: base, .. } = binding else {
                return Err(ValidationError::Inactive(source.clone()));
            };
            if self.ids.owner_label(base.owner) != Some(source.label) {
                return Err(ValidationError::Inactive(source.clone()));
            }
            let alive = state.owner_live_when(base.owner).map_err(invalid)?;
            if !state.guards.implies(when, alive).map_err(guard_error)? {
                return Err(ValidationError::DanglingTarget(base.clone()));
            }
            let mut position = base.clone();
            for &component in &source.path {
                let parent_active = state.position_active_when(&position).map_err(invalid)?;
                if access != Access::Schema
                    && !state
                        .guards
                        .implies(when, parent_active)
                        .map_err(guard_error)?
                {
                    return Err(ValidationError::Unavailable(source.clone()));
                }
                let present = state
                    .structural_flag(&position, StructuralField::Child(component))
                    .map_err(invalid)?;
                if !state.guards.implies(when, present).map_err(guard_error)? {
                    return Err(StateError::UnknownPath(source.path.clone()).into());
                }
                if access != Access::Schema {
                    self.evolving_siblings(state, &position, component, when)?;
                }
                if let Component::Alternative(tag, _) = component
                    && matches!(
                        access,
                        Access::Value | Access::ReservedStorage | Access::AssignmentDestination
                    )
                {
                    let allowed = state
                        .structural_flag(&position, StructuralField::Alternative(tag))
                        .map_err(invalid)?;
                    if !state.guards.implies(when, allowed).map_err(guard_error)? {
                        return Err(ValidationError::ImplementationGap(
                            "alternative presence requires a control-flow proof".into(),
                        ));
                    }
                    // A possible alternative alone is not a unique selection.
                    // Check all declared tags, including payload-free variants.
                    let storages = state.structural(&position, StructuralField::Storage);
                    for (storage_when, storage) in storages
                        .guarded_values(&mut state.guards, when)
                        .map_err(guard_error)?
                    {
                        let StructuralValue::Storage(Some(address)) = storage else {
                            return Err(ValidationError::DanglingTarget(position.clone()));
                        };
                        let ty = self
                            .ids
                            .address(*address)
                            .ok_or(StateError::InvalidAddress(*address))?
                            .ty;
                        let tags = self.declared_variant_tags(ty)?;
                        for other in tags.into_iter().filter(|other| *other != tag) {
                            let possible = state
                                .structural_flag(&position, StructuralField::Alternative(other))
                                .map_err(invalid)?;
                            let overlap = state
                                .guards
                                .and(storage_when, possible)
                                .map_err(guard_error)?;
                            if !state.guards.is_false(overlap).map_err(guard_error)? {
                                return Err(ValidationError::ImplementationGap(
                                    "alternative presence requires a control-flow proof".into(),
                                ));
                            }
                        }
                    }
                }
                position.path.push(component);
            }
            let phase = state
                .position(&position)
                .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?
                .initializing;
            let initializing = state.guards.and(when, phase).map_err(guard_error)?;
            if matches!(access, Access::Value | Access::SelectionParent)
                && !state.guards.is_false(initializing).map_err(guard_error)?
            {
                return Err(ValidationError::InitializationInProgress(source.clone()));
            }
            let available = match access {
                Access::Value => state.position_available_when(&position, self.ids),
                Access::ReservedStorage => state.position_unmasked_when(&position, self.ids),
                Access::AssignmentDestination => {
                    let exists = state
                        .position(&position)
                        .unwrap()
                        .initialization
                        .clone()
                        .predicate(&mut state.guards, |i| *i != Initialization::Ended)
                        .map_err(guard_error)?;
                    let active = state.position_active_when(&position).map_err(invalid)?;
                    Ok(state.guards.and(exists, active).map_err(guard_error)?)
                }
                Access::SelectionParent => {
                    let initialized = state
                        .position(&position)
                        .unwrap()
                        .initialization
                        .clone()
                        .predicate(&mut state.guards, |i| *i == Initialization::Initialized)
                        .map_err(guard_error)?;
                    let active = state.position_active_when(&position).map_err(invalid)?;
                    Ok(state.guards.and(initialized, active).map_err(guard_error)?)
                }
                Access::Schema => Ok(state.guards.truth()),
            }
            .map_err(invalid)?;
            if !state.guards.implies(when, available).map_err(guard_error)? {
                return Err(ValidationError::Unavailable(source.clone()));
            }
            if write && self.permissions {
                let read = state
                    .position_read_when(&position, self.ids, self.types)
                    .map_err(invalid)?;
                let forbidden = state.guards.and(when, read).map_err(guard_error)?;
                if !state.guards.is_false(forbidden).map_err(guard_error)? {
                    return Err(ValidationError::ReadOnly(source.clone()));
                }
            }
            result = ConditionalFact::select(
                &state.guards,
                when,
                &ConditionalFact::known(Some(position)),
                &result,
            )
            .map_err(guard_error)?;
        }
        Ok(result)
    }

    pub(super) fn evolving_siblings(
        &self,
        state: &mut EvolvingScopeState,
        parent: &OwnershipPosition,
        requested: Component,
        when: GuardId,
    ) -> Result<(), ValidationError> {
        for component in state
            .child_fields(parent)
            .into_iter()
            .filter(|c| *c != requested)
        {
            let present = state
                .structural_flag(parent, StructuralField::Child(component))
                .map_err(invalid)?;
            let mut child = parent.clone();
            child.path.push(component);
            let unmasked = state
                .position_unmasked_when(&child, self.ids)
                .map_err(invalid)?;
            let masked = state.guards.not(unmasked).map_err(guard_error)?;
            let blocked = state.guards.and(present, masked).map_err(guard_error)?;
            let blocked = state.guards.and(when, blocked).map_err(guard_error)?;
            if state.guards.is_false(blocked).map_err(guard_error)? {
                continue;
            }
            let storage = state.structural(parent, StructuralField::Storage);
            for (_, storage) in storage
                .guarded_values(&mut state.guards, blocked)
                .map_err(guard_error)?
            {
                let StructuralValue::Storage(Some(address)) = storage else {
                    return Err(ValidationError::DanglingTarget(parent.clone()));
                };
                let ty = self
                    .ids
                    .address(*address)
                    .ok_or(StateError::InvalidAddress(*address))?
                    .ty;
                self.check_region_pair_type(ty, requested, component)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ast::{BuiltinTypeKind, NodeId},
        symbol::SymbolTable,
        types::{Type, TypeTable},
    };
    use std::collections::BTreeMap;

    fn install(state: &mut EvolvingScopeState, p: &OwnershipPosition, tree: &OwnershipTree) {
        state
            .register_owner_origin(p.owner, state.activation())
            .unwrap();
        state
            .update_position(
                p.clone(),
                EvolvingPositionFacts {
                    initialization: ConditionalFact::known(tree.initialization()),
                    initializing: state.guards.falsehood(),
                    read: state.guards.falsehood(),
                    bounds: ConditionalFact::known(tree.bounds()),
                },
            )
            .unwrap();
        let region = StackRegion::whole(tree.address());
        for (field, value) in [
            (
                StructuralField::Storage,
                StructuralValue::Storage(Some(tree.address())),
            ),
            (
                StructuralField::Region,
                StructuralValue::Region(Some(region.clone())),
            ),
        ] {
            state
                .update_structural(p.clone(), field, ConditionalFact::known(value))
                .unwrap();
        }
        let previous = state.stack(&region).unwrap_or(state.stacks.empty());
        let root = state
            .stacks
            .push_when(&mut state.guards, previous, p.clone(), state.reachable)
            .unwrap();
        state.update_stack(region, root).unwrap();
        for (&component, child) in tree.children() {
            state
                .update_structural(
                    p.clone(),
                    StructuralField::Child(component),
                    ConditionalFact::known(StructuralValue::Flag(true)),
                )
                .unwrap();
            let mut selected = p.clone();
            selected.path.push(component);
            install(state, &selected, child);
        }
    }
    fn context() -> (
        SymbolTable,
        TypeTable,
        OwnershipIdentities,
        EvolvingScopeState,
        LabelId,
        OwnershipPosition,
        OwnershipTree,
    ) {
        let symbols = SymbolTable::new();
        let mut types = TypeTable::new();
        let scalar = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let tuple = types.intern(Type::Tuple(vec![scalar, scalar])).unwrap();
        let mut ids = OwnershipIdentities::new();
        let label = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(0)));
        let tree = ids.tree(&ValueShape {
            ty: tuple,
            opaque: false,
            children: BTreeMap::from([
                (Component::Index(0), ValueShape::leaf(scalar)),
                (Component::Index(1), ValueShape::leaf(scalar)),
            ]),
        });
        let p = ids
            .owner(symbols.root_scope(), label, tree.clone())
            .unwrap()
            .position();
        let mut state = EvolvingScopeState::new(&symbols);
        install(&mut state, &p, &tree);
        state
            .declare(
                label,
                ConditionalFact::known(EncounteredBinding::Position {
                    position: p.clone(),
                    region: StackRegion::whole(p.address),
                }),
            )
            .unwrap();
        (symbols, types, ids, state, label, p, tree)
    }

    #[test]
    fn shared_kernel_resolves_a_conditional_receiver_without_materializing_scope_cases() {
        let (symbols, types, mut ids, mut state, label, parent, tree) = context();
        let g = state.guards.new_predicate();
        let not_g = state.guards.not(g).unwrap();
        let always = state.guards.truth();
        let receiver = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(1)));
        let mut positions = vec![];
        for (i, when) in [g, not_g].into_iter().enumerate() {
            let tree = tree.children().get(&Component::Index(i as u64)).unwrap();
            let p = ids
                .owner(state.scope(), receiver, tree.clone())
                .unwrap()
                .position();
            state.set_reachable(when).unwrap();
            install(&mut state, &p, tree);
            positions.push(p);
        }
        state.set_reachable(always).unwrap();
        let binding = ConditionalFact::select(
            &state.guards,
            g,
            &ConditionalFact::known(EncounteredBinding::Position {
                position: positions[0].clone(),
                region: StackRegion::whole(positions[0].address),
            }),
            &ConditionalFact::known(EncounteredBinding::Position {
                position: positions[1].clone(),
                region: StackRegion::whole(positions[1].address),
            }),
        )
        .unwrap();
        state.declare(receiver, binding).unwrap();
        let engine = Engine::new(&mut ids, &symbols, &types);
        let selected = engine
            .resolve_evolving(&mut state, &Region::whole(receiver), false)
            .unwrap();
        assert_eq!(
            selected
                .predicate(&mut state.guards, |p| p.as_ref() == Some(&positions[0]))
                .unwrap(),
            g
        );
        assert_eq!(
            selected
                .predicate(&mut state.guards, |p| p.as_ref() == Some(&positions[1]))
                .unwrap(),
            not_g
        );
        assert!(matches!(
            engine.resolve_evolving(&mut state, &Region::whole(label), false),
            Err(ValidationError::Unavailable(_))
        ));
        state.set_reachable(g).unwrap();
        let sibling = engine
            .resolve_evolving(
                &mut state,
                &Region::whole(label).component(Component::Index(1)),
                false,
            )
            .unwrap();
        let mut expected = parent;
        expected.path.push(Component::Index(1));
        assert_eq!(
            sibling
                .predicate(&mut state.guards, |p| p.as_ref() == Some(&expected))
                .unwrap(),
            g
        );
        assert!(state.stacks.node_count() < 16);
        assert_eq!(state.suspended_parents(), 0);
    }

    #[test]
    fn guarded_read_checks_keep_initialization_masking_and_inherited_read_distinct() {
        let (symbols, types, mut ids, mut state, label, parent, _) = context();
        let g = state.guards.new_predicate();
        let not_g = state.guards.not(g).unwrap();
        let mut child = parent.clone();
        child.path.push(Component::Index(0));
        let mut facts = state.position(&child).unwrap().clone();
        facts.initialization = ConditionalFact::known(Initialization::Uninitialized);
        state.update_position(child.clone(), facts).unwrap();
        assert_eq!(
            state.position_unmasked_when(&parent, &ids).unwrap(),
            state.guards.truth()
        );
        assert_eq!(
            state.position_available_when(&parent, &ids).unwrap(),
            state.guards.falsehood()
        );
        let mut facts = state.position(&parent).unwrap().clone();
        facts.read = g;
        state.update_position(parent, facts).unwrap();
        let engine = Engine::new(&mut ids, &symbols, &types);
        let target = Region::whole(label).component(Component::Index(1));
        engine.resolve_evolving(&mut state, &target, false).unwrap();
        assert!(matches!(
            engine.resolve_evolving(&mut state, &target, true),
            Err(ValidationError::ReadOnly(_))
        ));
        state.set_reachable(not_g).unwrap();
        engine.resolve_evolving(&mut state, &target, true).unwrap();
        assert!(matches!(
            engine.resolve_evolving(
                &mut state,
                &Region::whole(label).component(Component::Index(0)),
                false
            ),
            Err(ValidationError::Unavailable(_))
        ));
        state.set_reachable(state.guards.falsehood()).unwrap();
        let absent = engine.resolve_evolving(&mut state, &target, true).unwrap();
        assert_eq!(absent.as_known(), Some(&None));
    }
    #[test]
    fn guarded_kernel_rejects_a_second_label_without_an_acquisition() {
        let (symbols, types, mut ids, mut state, _, parent, _) = context();
        let alias = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(9)));
        state
            .declare(
                alias,
                ConditionalFact::known(EncounteredBinding::Position {
                    position: parent.clone(),
                    region: StackRegion::whole(parent.address),
                }),
            )
            .unwrap();
        let engine = Engine::new(&mut ids, &symbols, &types);
        assert_eq!(
            engine.resolve_evolving(&mut state, &Region::whole(alias), false),
            Err(ValidationError::Inactive(Region::whole(alias)))
        );
    }

    #[test]
    fn payload_access_requires_a_unique_tag_including_payload_free_alternatives() {
        let (mut symbols, mut types, mut ids, mut state, _, _, original) = context();
        let root = symbols.root_scope();
        let enumeration = symbols
            .declare(
                root,
                "Maybe",
                crate::symbol::SymbolKind::Enum,
                NodeId::new(10),
            )
            .unwrap();
        let namespace = symbols.create_scope(root).unwrap();
        symbols.attach_member_scope(enumeration, namespace);
        let some = symbols
            .declare(
                namespace,
                "Some",
                crate::symbol::SymbolKind::Variant,
                NodeId::new(11),
            )
            .unwrap();
        let none = symbols
            .declare(
                namespace,
                "None",
                crate::symbol::SymbolKind::Variant,
                NodeId::new(12),
            )
            .unwrap();
        let ty = types
            .intern(Type::Enum {
                symbol: enumeration,
                arguments: vec![],
            })
            .unwrap();
        let scalar = ids
            .address(original.children()[&Component::Index(0)].address())
            .unwrap()
            .ty;
        let label = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(13)));
        let component = Component::Alternative(some, 0);
        let tree = ids.tree(&ValueShape {
            ty,
            opaque: false,
            children: BTreeMap::from([(component, ValueShape::leaf(scalar))]),
        });
        let p = ids.owner(root, label, tree.clone()).unwrap().position();
        install(&mut state, &p, &tree);
        state
            .declare(
                label,
                ConditionalFact::known(EncounteredBinding::Position {
                    position: p.clone(),
                    region: StackRegion::whole(p.address),
                }),
            )
            .unwrap();
        for tag in [some, none] {
            state
                .update_structural(
                    p.clone(),
                    StructuralField::Alternative(tag),
                    ConditionalFact::known(StructuralValue::Flag(true)),
                )
                .unwrap();
        }
        let engine = Engine::new(&mut ids, &symbols, &types);
        let source = Region::whole(label).component(component);
        assert!(matches!(
            engine.resolve_evolving(&mut state, &source, false),
            Err(ValidationError::ImplementationGap(_))
        ));
        let g = state.guards.new_predicate();
        let not_g = state.guards.not(g).unwrap();
        for (tag, when) in [(some, not_g), (none, g)] {
            let flag = ConditionalFact::select(
                &state.guards,
                when,
                &ConditionalFact::known(StructuralValue::Flag(true)),
                &ConditionalFact::known(StructuralValue::Flag(false)),
            )
            .unwrap();
            state
                .update_structural(p.clone(), StructuralField::Alternative(tag), flag)
                .unwrap();
        }
        state.set_reachable(not_g).unwrap();
        engine.resolve_evolving(&mut state, &source, false).unwrap();
        state.set_reachable(g).unwrap();
        // Historical payload fields of an excluded variant are not live
        // requirements of the currently selected payload-free value.
        let mut payload = p.clone();
        payload.path.push(component);
        let mut facts = state.position(&payload).unwrap().clone();
        facts.initialization = ConditionalFact::known(Initialization::Uninitialized);
        state.update_position(payload, facts).unwrap();
        let available = state.position_available_when(&p, engine.ids).unwrap();
        assert!(state.guards.implies(g, available).unwrap());
        assert!(matches!(
            engine.resolve_evolving(&mut state, &source, false),
            Err(ValidationError::ImplementationGap(_))
        ));
    }
}
