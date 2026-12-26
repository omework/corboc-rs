//! Guarded birth of a value. Operands of an effect remain separate conditional
//! fields; this representation never stores a tuple of complete path states.
use super::access::{guard_error, invalid};
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvolvingAction {
    pub when: GuardId,
    pub kind: ActionKind,
    pub position: ConditionalFact<Option<OwnershipPosition>>,
    pub related: ConditionalFact<Option<OwnershipPosition>>,
    /// An abstract declared-input endpoint stays explicit until call binding.
    pub external: ConditionalFact<Option<InputRegion>>,
    pub ty: crate::types::TypeId,
    pub region: ConditionalFact<Option<AddressId>>,
    pub guards: ConditionalFact<Vec<(OwnershipPosition, crate::symbol::SymbolId)>>,
    pub constant: Option<ConstantValue>,
    pub copied_from: ConditionalFact<Option<AddressId>>,
}
impl EvolvingAction {
    pub(super) fn from_known(
        arena: &GuardArena,
        when: GuardId,
        action: Action,
    ) -> Result<Self, ValidationError> {
        fn operand<T: Eq>(
            arena: &GuardArena,
            when: GuardId,
            value: Option<T>,
        ) -> Result<ConditionalFact<Option<T>>, ValidationError> {
            ConditionalFact::select(
                arena,
                when,
                &ConditionalFact::known(value),
                &ConditionalFact::known(None),
            )
            .map_err(guard_error)
        }
        Ok(Self {
            when,
            kind: action.kind,
            position: operand(arena, when, Some(action.position))?,
            related: operand(arena, when, action.related)?,
            external: ConditionalFact::known(None),
            ty: action.ty,
            region: operand(arena, when, Some(action.region))?,
            guards: ConditionalFact::known(action.guards),
            constant: action.constant,
            copied_from: operand(arena, when, action.copied_from)?,
        })
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvolvingTransition {
    pub value: ConditionalFact<Option<OwnershipPosition>>,
    pub actions: Vec<EvolvingAction>,
}
impl Default for EvolvingTransition {
    fn default() -> Self {
        Self {
            value: ConditionalFact::known(None),
            actions: vec![],
        }
    }
}

impl Engine<'_> {
    pub fn materialize_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: ConstantValue,
        destination: LabelId,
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
            engine.check_constant(source)?;
            if source.ty != shape.ty {
                return Err(ValidationError::TypeMismatch {
                    expected: source.ty,
                    actual: shape.ty,
                });
            }
            let mut made = engine.create_evolving(state, destination, shape, false)?;
            if matches!(
                engine.types.get(source.ty),
                Some(crate::types::Type::Builtin(
                    crate::ast::BuiltinTypeKind::Bool
                ))
            ) && !state
                .guards
                .is_false(state.reachable())
                .map_err(guard_error)?
            {
                let condition = engine.constant_boolean_evolving(state, source)?;
                engine.install_evolving_boolean_contents(
                    state,
                    &made.actions[0].region,
                    &ConditionalFact::known(Some(condition)),
                )?;
            }
            for action in &mut made.actions {
                action.kind = ActionKind::Materialize;
                action.constant = Some(source);
            }
            Ok(made)
        })
    }

    pub(super) fn evolving_destination(
        &self,
        state: &mut EvolvingScopeState,
        destination: LabelId,
    ) -> Result<(), ValidationError> {
        if self.ids.label_origin(destination).is_none() {
            return Err(StateError::InvalidLabel(destination).into());
        }
        if let Some(binding) = state.binding(destination).cloned() {
            let declared = binding
                .predicate(&mut state.guards, |binding| {
                    *binding != EncounteredBinding::Absent
                })
                .map_err(guard_error)?;
            let overlap = state
                .guards
                .and(state.reachable(), declared)
                .map_err(guard_error)?;
            if !state.guards.is_false(overlap).map_err(guard_error)? {
                return Err(StateError::LabelAlreadyBound(destination).into());
            }
        }
        Ok(())
    }
    /// Register the saved static shape of newly born storage, not a projection
    /// of an existing ownership environment. Reserve and initialized birth keep
    /// the same distinction as the concrete kernel during this migration.
    pub fn create_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        destination: LabelId,
        shape: &ValueShape,
        reserved: bool,
    ) -> Result<EvolvingTransition, ValidationError> {
        self.create_at(state, destination, shape, reserved, None)
    }

    pub(super) fn create_at(
        &mut self,
        state: &mut EvolvingScopeState,
        destination: LabelId,
        shape: &ValueShape,
        reserved: bool,
        binding: Option<AddressId>,
    ) -> Result<EvolvingTransition, ValidationError> {
        if state
            .guards
            .is_false(state.reachable())
            .map_err(guard_error)?
        {
            return Ok(EvolvingTransition::default());
        }
        let checkpoint = self.ids.checkpoint();
        let result = state.transaction(|state| {
            self.evolving_destination(state, destination)?;
            for ty in super::super::engine::shape_types(shape) {
                self.types.get(ty).ok_or(ValidationError::InvalidType(ty))?;
            }
            let mut tree = match binding {
                Some(parent) => self.ids.component_tree(parent, Component::Target, shape)?,
                None => self.ids.tree(shape),
            };
            if reserved {
                tree.reserve();
            }
            let owner = self.ids.owner(state.scope(), destination, tree.clone())?;
            let position = owner.position();
            state
                .register_owner_origin(position.owner, state.activation())
                .map_err(invalid)?;
            self.install_evolving_birth(state, &position, &tree)?;
            state
                .declare(
                    destination,
                    ConditionalFact::known(EncounteredBinding::Position {
                        position: position.clone(),
                        region: StackRegion::whole(tree.address()),
                    }),
                )
                .map_err(invalid)?;
            let when = state.reachable();
            let action = self.action(
                if reserved {
                    ActionKind::Reserve
                } else {
                    ActionKind::Create
                },
                position.clone(),
                None,
                &tree,
            )?;
            Ok(EvolvingTransition {
                value: ConditionalFact::select(
                    &state.guards,
                    when,
                    &ConditionalFact::known(Some(position)),
                    &ConditionalFact::known(None),
                )
                .map_err(guard_error)?,
                actions: vec![EvolvingAction::from_known(&state.guards, when, action)?],
            })
        });
        match result {
            Ok(result) => {
                self.ids.commit(checkpoint);
                Ok(result)
            }
            Err(error) => {
                self.ids.rollback(checkpoint);
                Err(error)
            }
        }
    }

    pub(super) fn install_evolving_birth(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
        tree: &OwnershipTree,
    ) -> Result<(), ValidationError> {
        self.birth_evolving_boolean(state, tree.address())?;
        state
            .update_position(
                position.clone(),
                EvolvingPositionFacts {
                    initialization: ConditionalFact::known(tree.initialization()),
                    initializing: state.guards.falsehood(),
                    read: state.guards.falsehood(),
                    bounds: ConditionalFact::known(tree.bounds()),
                },
            )
            .map_err(invalid)?;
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
            (
                StructuralField::Opaque,
                StructuralValue::Flag(tree.is_opaque()),
            ),
            (
                StructuralField::InitializedElements,
                StructuralValue::Count(tree.initialized_elements()),
            ),
        ] {
            state
                .update_structural(position.clone(), field, ConditionalFact::known(value))
                .map_err(invalid)?;
        }
        if matches!(
            self.types.get(self.type_of(tree)?),
            Some(crate::types::Type::Enum { .. })
        ) {
            for tag in self.declared_variant_tags(self.type_of(tree)?)? {
                state
                    .update_structural(
                        position.clone(),
                        StructuralField::Alternative(tag),
                        ConditionalFact::known(StructuralValue::Flag(true)),
                    )
                    .map_err(invalid)?;
            }
        }
        if let Some(contents) = tree.sequence_contents() {
            state
                .update_structural(
                    position.clone(),
                    StructuralField::SequenceContents,
                    ConditionalFact::known(StructuralValue::Flag(true)),
                )
                .map_err(invalid)?;
            state
                .update_structural(
                    position.clone(),
                    StructuralField::IncomingElements,
                    ConditionalFact::known(StructuralValue::Count(contents.incoming_elements())),
                )
                .map_err(invalid)?;
            for entry in contents.inserted() {
                state
                    .update_structural(
                        position.clone(),
                        StructuralField::Insertion(entry.selection),
                        ConditionalFact::known(StructuralValue::Insertion(Some(entry.component))),
                    )
                    .map_err(invalid)?;
            }
        }
        let previous = state.stack(&region).unwrap_or(state.stacks.empty());
        let root = state
            .stacks
            .push_when(
                &mut state.guards,
                previous,
                position.clone(),
                state.reachable,
            )
            .map_err(|e| invalid(e.into()))?;
        state.update_stack(region, root).map_err(invalid)?;
        for (&component, child) in tree.children() {
            state
                .update_structural(
                    position.clone(),
                    StructuralField::Child(component),
                    ConditionalFact::known(StructuralValue::Flag(true)),
                )
                .map_err(invalid)?;
            let mut p = position.clone();
            p.path.push(component);
            self.install_evolving_birth(state, &p, child)?;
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
    #[test]
    fn birth_under_a_guard_has_one_storage_identity_and_no_fictitious_other_arm() {
        let symbols = SymbolTable::new();
        let mut types = TypeTable::new();
        let ty = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let mut ids = OwnershipIdentities::new();
        let label = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(0)));
        let mut state = EvolvingScopeState::new(&symbols);
        let g = state.guards.new_predicate();
        state.set_reachable(g).unwrap();
        let mut engine = Engine::new(&mut ids, &symbols, &types);
        let made = engine
            .create_evolving(&mut state, label, &ValueShape::leaf(ty), false)
            .unwrap();
        assert_eq!(made.actions.len(), 1);
        assert_eq!(made.actions[0].when, g);
        let position = made.value.guarded_values(&mut state.guards, g).unwrap()[0]
            .1
            .as_ref()
            .unwrap()
            .clone();
        assert_eq!(
            made.value
                .predicate(&mut state.guards, Option::is_some)
                .unwrap(),
            g
        );
        assert_eq!(
            state.owner_activation(position.owner),
            Some(state.activation())
        );
        assert_eq!(
            state
                .position_available_when(&position, engine.ids)
                .unwrap(),
            g
        );
        engine
            .resolve_evolving(&mut state, &Region::whole(label), false)
            .unwrap();
        let not_g = state.guards.not(g).unwrap();
        state.set_reachable(not_g).unwrap();
        assert!(matches!(
            engine.resolve_evolving(&mut state, &Region::whole(label), false),
            Err(ValidationError::Inactive(_))
        ));
    }
    #[test]
    fn reserve_is_uninitialized_and_a_failed_birth_restores_ids_and_only_touched_entries() {
        let symbols = SymbolTable::new();
        let mut types = TypeTable::new();
        let ty = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let mut ids = OwnershipIdentities::new();
        let label = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(0)));
        let second = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(1)));
        let mut state = EvolvingScopeState::new(&symbols);
        let mut engine = Engine::new(&mut ids, &symbols, &types);
        let made = engine
            .create_evolving(&mut state, label, &ValueShape::leaf(ty), true)
            .unwrap();
        let p = made.value.as_known().unwrap().as_ref().unwrap();
        assert_eq!(
            state.position_unmasked_when(p, engine.ids).unwrap(),
            state.guards.truth()
        );
        assert_eq!(
            state.position_available_when(p, engine.ids).unwrap(),
            state.guards.falsehood()
        );
        assert!(matches!(
            engine.resolve_evolving(&mut state, &Region::whole(label), false),
            Err(ValidationError::Unavailable(_))
        ));
        let before = format!("{:?}", engine.ids);
        let checkpoint = engine.ids.checkpoint();
        let mut abandoned = None;
        let failure = state.transaction(|state| {
            let made = engine.create_evolving(state, second, &ValueShape::leaf(ty), false)?;
            abandoned = made.value.as_known().unwrap().clone();
            Err::<(), _>(ValidationError::SelfAssignment)
        });
        assert_eq!(failure, Err(ValidationError::SelfAssignment));
        engine.ids.rollback(checkpoint);
        assert_eq!(format!("{:?}", engine.ids), before);
        let abandoned = abandoned.unwrap();
        assert!(state.binding(second).is_none());
        assert!(state.position(&abandoned).is_none());
        assert!(state.owner_activation(abandoned.owner).is_none());
        assert!(
            state
                .stack(&StackRegion::whole(abandoned.address))
                .is_none()
        );
        assert_eq!(state.encountered_here(), 1);
    }
}
