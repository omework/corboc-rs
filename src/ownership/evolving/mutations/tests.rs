//! These tests consume real AST deltas after successful shared frontend stages.
//! Their slot registrations are the saved-operand boundary, not a second parser
//! or a source-language ownership implementation.
use super::*;
use crate::{Program, ast::*, types::Type};

fn typed(source: &str) -> Program {
    crate::ownership::integration_tests::typed(source)
}

fn declaration<'a>(program: &'a Program, name: &str) -> &'a VariableDeclaration {
    program
        .node_ids()
        .find_map(|id| {
            let value = program
                .node(id)?
                .as_any()
                .downcast_ref::<VariableDeclaration>()?;
            matches!(&value.binding, Binding::Name(n) if n.text == name).then_some(value)
        })
        .unwrap()
}

fn node<T: crate::ast::Component + 'static>(program: &Program) -> &T {
    program
        .node_ids()
        .find_map(|id| program.node(id)?.as_any().downcast_ref::<T>())
        .unwrap()
}

fn site(state: &mut EvolvingScopeState, id: NodeId, slot: usize, ty: crate::types::TypeId) {
    state
        .register_ownership_node(
            id,
            Place::whole(SlotId(slot)),
            ValueShape::leaf(ty),
            LabelOrigin::Temporary(id),
        )
        .unwrap();
}

fn bind_sites(
    state: &mut EvolvingScopeState,
    declaration: &VariableDeclaration,
    source: usize,
    target: usize,
    ty: crate::types::TypeId,
) {
    site(
        state,
        declaration.initializer.node_id().unwrap(),
        source,
        ty,
    );
    site(state, declaration.binding.node_id().unwrap(), target, ty);
}

fn region(engine: &Engine<'_>, state: &mut EvolvingScopeState, slot: usize) -> Region {
    let values = engine
        .operand_evolving(state, &Place::whole(SlotId(slot)))
        .unwrap();
    let Some(Some(Operand::Owned(region))) = values.as_known() else {
        panic!("expected one owned value");
    };
    region.clone()
}

#[test]
fn decoded_boolean_delta_is_applied_to_the_live_state() {
    let program = typed("fn main(){let flag=true;}");
    let literal = node::<BooleanLiteral>(&program);
    let ty = program
        .types()
        .iter()
        .find(|(_, t)| **t == Type::Builtin(BuiltinTypeKind::Bool))
        .unwrap()
        .0;
    let mut ids = OwnershipIdentities::new();
    let mut state = EvolvingScopeState::for_mutations(program.symbols());
    site(&mut state, literal.node_id.unwrap(), 0, ty);
    let mut engine = Engine::new(&mut ids, program.symbols(), program.types());
    engine
        .apply_scope_mutation(&mut state, &literal.scope_mutation().unwrap())
        .unwrap();
    let source = region(&engine, &mut state, 0);
    let result = engine.boolean_evolving(&mut state, &source).unwrap();
    assert!(state.guards.is_true(result).unwrap());
    engine.resolve_evolving(&mut state, &source, false).unwrap();
    assert!(
        state.take_changed_resources().unwrap().is_empty(),
        "the mutation state has no proof-resource recording"
    );
}

#[test]
fn scalar_initialization_creates_an_independent_value_and_ends_its_temporary() {
    let program = typed("fn main(){let n=1;}");
    let variable = declaration(&program, "n");
    let ty = program
        .type_of(variable.initializer.node_id().unwrap())
        .unwrap();
    let mut ids = OwnershipIdentities::new();
    let mut state = EvolvingScopeState::for_mutations(program.symbols());
    bind_sites(&mut state, variable, 0, 1, ty);
    let mut engine = Engine::new(&mut ids, program.symbols(), program.types());
    engine
        .apply_scope_mutation(&mut state, &variable.initializer.scope_mutation().unwrap())
        .unwrap();
    let original = region(&engine, &mut state, 0);
    let original_position = engine
        .resolve_evolving(&mut state, &original, false)
        .unwrap()
        .as_known()
        .unwrap()
        .clone()
        .unwrap();
    engine
        .apply_scope_mutation(&mut state, &variable.scope_mutation().unwrap())
        .unwrap();
    let copied = region(&engine, &mut state, 1);
    let copied_position = engine
        .resolve_evolving(&mut state, &copied, false)
        .unwrap()
        .as_known()
        .unwrap()
        .clone()
        .unwrap();
    assert_ne!(original_position.address, copied_position.address);
    assert_eq!(
        state.binding(original.label).unwrap().as_known(),
        Some(&EncounteredBinding::Ended)
    );
    assert_eq!(
        state.slot(SlotId(0)).unwrap().as_known(),
        Some(&SlotValue::Vacant)
    );
    assert_eq!(
        state
            .position(&original_position)
            .unwrap()
            .initialization
            .as_known(),
        Some(&Initialization::Ended)
    );
}

#[test]
fn prepared_scalar_birth_preserves_the_named_source_and_refuses_an_occupied_receiver() {
    let program = typed("fn main(){let a=1;let b=a;}");
    let a = declaration(&program, "a");
    let b = declaration(&program, "b");
    let ty = program.type_of(a.initializer.node_id().unwrap()).unwrap();
    let mut ids = OwnershipIdentities::new();
    let mut state = EvolvingScopeState::for_mutations(program.symbols());
    bind_sites(&mut state, a, 0, 1, ty);
    let source_node = b.initializer.node_id().unwrap();
    let target_node = b.binding.node_id().unwrap();
    site(&mut state, source_node, 1, ty);
    site(&mut state, target_node, 2, ty);
    let mut engine = Engine::new(&mut ids, program.symbols(), program.types());
    engine
        .apply_scope_mutation(&mut state, &a.initializer.scope_mutation().unwrap())
        .unwrap();
    engine
        .apply_scope_mutation(&mut state, &a.scope_mutation().unwrap())
        .unwrap();
    let source = region(&engine, &mut state, 1);
    let update = OwnershipScopeMutation::CreateValueFrom {
        value_node_id: target_node,
        owner_binding_node_id: target_node,
        source_value_node_id: source_node,
    };
    let copied = engine.apply_scope_mutation(&mut state, &update).unwrap();
    assert_eq!(
        copied.actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![ActionKind::Read, ActionKind::Copy]
    );
    let output = region(&engine, &mut state, 2);
    assert_ne!(source.label, output.label);
    engine.resolve_evolving(&mut state, &source, false).unwrap();
    assert!(engine.apply_scope_mutation(&mut state, &update).is_err());
    assert_eq!(region(&engine, &mut state, 2), output);
    engine.resolve_evolving(&mut state, &source, false).unwrap();
}

#[test]
fn temporary_binding_masks_the_source_and_pop_restores_it() {
    let program = typed("fn main(){let source=1;let receiver:=source;}");
    let source = declaration(&program, "source");
    let receiver = declaration(&program, "receiver");
    let ty = program
        .type_of(source.initializer.node_id().unwrap())
        .unwrap();
    let mut ids = OwnershipIdentities::new();
    let mut state = EvolvingScopeState::for_mutations(program.symbols());
    bind_sites(&mut state, source, 0, 1, ty);
    // The source-use occurrence resolves to the already saved source slot.
    state
        .register_ownership_node(
            receiver.initializer.node_id().unwrap(),
            Place::whole(SlotId(1)),
            ValueShape::leaf(ty),
            LabelOrigin::Temporary(source.binding.node_id().unwrap()),
        )
        .unwrap();
    site(&mut state, receiver.binding.node_id().unwrap(), 2, ty);
    let mut engine = Engine::new(&mut ids, program.symbols(), program.types());
    engine
        .apply_scope_mutation(&mut state, &source.initializer.scope_mutation().unwrap())
        .unwrap();
    engine
        .apply_scope_mutation(&mut state, &source.scope_mutation().unwrap())
        .unwrap();
    let original = region(&engine, &mut state, 1);
    engine
        .apply_scope_mutation(&mut state, &receiver.scope_mutation().unwrap())
        .unwrap();
    assert!(
        engine
            .resolve_evolving(&mut state, &original, false)
            .is_err()
    );
    let borrowed = region(&engine, &mut state, 2);
    engine
        .resolve_evolving(&mut state, &borrowed, false)
        .unwrap();
    let value = receiver.binding.node_id().unwrap();
    engine
        .apply_scope_mutation(
            &mut state,
            &OwnershipScopeMutation::PopOwner {
                value_node_id: value,
                expected_binding_node_id: value,
            },
        )
        .unwrap();
    engine
        .resolve_evolving(&mut state, &original, false)
        .unwrap();
    assert_eq!(
        state.binding(borrowed.label).unwrap().as_known(),
        Some(&EncounteredBinding::Ended)
    );
}

#[test]
fn a_failed_later_update_rolls_back_the_whole_batch_and_identity_allocations() {
    let program = typed("fn main(){let flag=true;}");
    let literal = node::<BooleanLiteral>(&program);
    let id = literal.node_id.unwrap();
    let ty = program.type_of(id).unwrap();
    let mut ids = OwnershipIdentities::new();
    let mut state = EvolvingScopeState::for_mutations(program.symbols());
    site(&mut state, id, 0, ty);
    let before = format!("{ids:?}");
    let mut engine = Engine::new(&mut ids, program.symbols(), program.types());
    let mutation = OwnershipScopeMutation::Batch(vec![
        literal.scope_mutation().unwrap(),
        OwnershipScopeMutation::SetBindingState {
            binding_node_id: id,
            state: OwnershipBindingState::Consumed,
        },
    ]);
    assert!(engine.apply_scope_mutation(&mut state, &mutation).is_err());
    assert!(state.slot(SlotId(0)).is_none());
    assert_eq!(state.encountered_here(), 0);
    assert_eq!(format!("{:?}", engine.ids), before);
}

#[test]
fn unresolved_batch_is_rejected_before_its_first_birth() {
    let program = typed("fn main(){let n=1;let m=n;}");
    let first = declaration(&program, "n");
    let second = declaration(&program, "m");
    let ty = program
        .type_of(first.initializer.node_id().unwrap())
        .unwrap();
    let mut ids = OwnershipIdentities::new();
    let mut state = EvolvingScopeState::for_mutations(program.symbols());
    bind_sites(&mut state, first, 0, 1, ty);
    let mut engine = Engine::new(&mut ids, program.symbols(), program.types());
    let mutation = OwnershipScopeMutation::Batch(vec![
        first.initializer.scope_mutation().unwrap(),
        second.scope_mutation().unwrap(),
    ]);
    assert!(engine.apply_scope_mutation(&mut state, &mutation).is_err());
    assert_eq!(state.encountered_here(), 0);
}

#[test]
fn an_alias_without_its_owner_stack_edit_cannot_create_a_second_binding() {
    let program = typed("fn main(){let n=1;}");
    let variable = declaration(&program, "n");
    let ty = program
        .type_of(variable.initializer.node_id().unwrap())
        .unwrap();
    let mut ids = OwnershipIdentities::new();
    let mut state = EvolvingScopeState::for_mutations(program.symbols());
    bind_sites(&mut state, variable, 0, 1, ty);
    let mut engine = Engine::new(&mut ids, program.symbols(), program.types());
    engine
        .apply_scope_mutation(&mut state, &variable.initializer.scope_mutation().unwrap())
        .unwrap();
    assert!(
        engine
            .apply_scope_mutation(
                &mut state,
                &OwnershipScopeMutation::SetBinding {
                    binding_node_id: variable.binding.node_id().unwrap(),
                    value_node_id: variable.initializer.node_id().unwrap(),
                    state: OwnershipBindingState::Live,
                }
            )
            .is_err()
    );
    assert!(state.slot(SlotId(1)).is_none());
    let original = region(&engine, &mut state, 0);
    engine
        .resolve_evolving(&mut state, &original, false)
        .unwrap();
}

#[test]
fn ownership_copy_updates_do_not_check_write_permissions() {
    let program = typed("fn main(){let value=1;value=2;}");
    let variable = declaration(&program, "value");
    let assignment = node::<Assignment>(&program);
    let ty = program
        .type_of(variable.initializer.node_id().unwrap())
        .unwrap();
    let mut ids = OwnershipIdentities::new();
    let mut state = EvolvingScopeState::for_mutations(program.symbols());
    bind_sites(&mut state, variable, 0, 1, ty);
    state
        .register_ownership_node(
            assignment.target.node_id.unwrap(),
            Place::whole(SlotId(1)),
            ValueShape::leaf(ty),
            LabelOrigin::Temporary(variable.binding.node_id().unwrap()),
        )
        .unwrap();
    site(&mut state, assignment.value.node_id().unwrap(), 2, ty);
    let mut engine = Engine::new(&mut ids, program.symbols(), program.types());
    engine
        .apply_scope_mutation(&mut state, &variable.initializer.scope_mutation().unwrap())
        .unwrap();
    engine
        .apply_scope_mutation(&mut state, &variable.scope_mutation().unwrap())
        .unwrap();
    engine
        .apply_scope_mutation(
            &mut state,
            &OwnershipScopeMutation::SetReadRestriction {
                binding_node_id: assignment.target.node_id.unwrap(),
            },
        )
        .unwrap();
    let original = region(&engine, &mut state, 1);
    engine
        .apply_scope_mutation(&mut state, &assignment.value.scope_mutation().unwrap())
        .unwrap();
    engine
        .apply_scope_mutation(&mut state, &assignment.scope_mutation().unwrap())
        .unwrap();
    assert_eq!(region(&engine, &mut state, 1), original);
    assert!(
        engine
            .resolve_evolving(&mut state, &original, true)
            .is_err(),
        "the historical write-permission checker remains separate from the mutation consumer"
    );
}

fn enter_containing_scope(program: &Program, state: &mut EvolvingScopeState, node: NodeId) {
    let mut scope = program.scope_of(node).unwrap();
    let mut chain = vec![];
    while scope != state.scope() {
        chain.push(scope);
        scope = program.symbols().scope(scope).unwrap().parent.unwrap();
    }
    for scope in chain.into_iter().rev() {
        state
            .enter_scope(
                program.symbols(),
                scope,
                InstructionCursor {
                    block: BlockId(0),
                    instruction: 0,
                },
            )
            .unwrap();
    }
}

#[test]
fn with_header_enters_its_real_scope_and_preserves_the_parent_source() {
    let program = typed("fn main(){let source=1;with(source){}}");
    let source = declaration(&program, "source");
    let header = node::<WithInstruction>(&program);
    let WithBinding::Whole(binding) = &header.bindings[0] else {
        panic!()
    };
    let ty = program
        .type_of(source.initializer.node_id().unwrap())
        .unwrap();
    let mut ids = OwnershipIdentities::new();
    let mut state = EvolvingScopeState::for_mutations(program.symbols());
    enter_containing_scope(&program, &mut state, header.body.node_id.unwrap());
    bind_sites(&mut state, source, 0, 1, ty);
    let origin = LabelOrigin::Temporary(source.binding.node_id().unwrap());
    state
        .register_ownership_node(
            binding.target.node_id().unwrap(),
            Place::whole(SlotId(1)),
            ValueShape::leaf(ty),
            origin,
        )
        .unwrap();
    site(&mut state, binding.node_id.unwrap(), 2, ty);
    let scope = program.introduced_scopes(header.body.node_id.unwrap())[0];
    state
        .register_ownership_scope(header.body.node_id.unwrap(), scope)
        .unwrap();
    let mut engine = Engine::new(&mut ids, program.symbols(), program.types());
    engine
        .apply_scope_mutation(&mut state, &source.initializer.scope_mutation().unwrap())
        .unwrap();
    engine
        .apply_scope_mutation(&mut state, &source.scope_mutation().unwrap())
        .unwrap();
    let original = region(&engine, &mut state, 1);
    engine
        .apply_scope_mutation(&mut state, &header.scope_mutation().unwrap())
        .unwrap();
    assert_eq!(state.scope(), scope);
    assert!(
        engine
            .resolve_evolving(&mut state, &original, false)
            .is_err()
    );
    let receiving = region(&engine, &mut state, 2);
    engine
        .resolve_evolving(&mut state, &receiving, false)
        .unwrap();
    assert!(state.take_changed_resources().unwrap().is_empty());
}

#[test]
fn a_failed_with_header_rolls_back_its_new_scope_and_both_aliases() {
    let program = typed("fn main(){let source=1;with(source,source){}}");
    let source = declaration(&program, "source");
    let header = node::<WithInstruction>(&program);
    let ty = program
        .type_of(source.initializer.node_id().unwrap())
        .unwrap();
    let mut ids = OwnershipIdentities::new();
    let mut state = EvolvingScopeState::for_mutations(program.symbols());
    enter_containing_scope(&program, &mut state, header.body.node_id.unwrap());
    bind_sites(&mut state, source, 0, 1, ty);
    let origin = LabelOrigin::Temporary(source.binding.node_id().unwrap());
    for (index, binding) in header.bindings.iter().enumerate() {
        let WithBinding::Whole(binding) = binding else {
            panic!()
        };
        state
            .register_ownership_node(
                binding.target.node_id().unwrap(),
                Place::whole(SlotId(1)),
                ValueShape::leaf(ty),
                origin,
            )
            .unwrap();
        site(&mut state, binding.node_id.unwrap(), 2 + index, ty);
    }
    state
        .register_ownership_scope(
            header.body.node_id.unwrap(),
            program.introduced_scopes(header.body.node_id.unwrap())[0],
        )
        .unwrap();
    let mut engine = Engine::new(&mut ids, program.symbols(), program.types());
    engine
        .apply_scope_mutation(&mut state, &source.initializer.scope_mutation().unwrap())
        .unwrap();
    engine
        .apply_scope_mutation(&mut state, &source.scope_mutation().unwrap())
        .unwrap();
    let original = region(&engine, &mut state, 1);
    let scope = state.scope();
    let activation = state.activation();
    assert!(
        engine
            .apply_scope_mutation(&mut state, &header.scope_mutation().unwrap())
            .is_err()
    );
    assert_eq!(state.scope(), scope);
    assert_eq!(state.activation(), activation);
    assert!(state.slot(SlotId(2)).is_none());
    assert!(state.slot(SlotId(3)).is_none());
    engine
        .resolve_evolving(&mut state, &original, false)
        .unwrap();
    assert!(state.take_changed_resources().unwrap().is_empty());
}

#[test]
fn a_masked_source_cannot_be_consumed_as_if_it_had_ended() {
    let program = typed("fn main(){let source=1;let receiver:=source;}");
    let source = declaration(&program, "source");
    let receiver = declaration(&program, "receiver");
    let ty = program
        .type_of(source.initializer.node_id().unwrap())
        .unwrap();
    let mut ids = OwnershipIdentities::new();
    let mut state = EvolvingScopeState::for_mutations(program.symbols());
    bind_sites(&mut state, source, 0, 1, ty);
    state
        .register_ownership_node(
            receiver.initializer.node_id().unwrap(),
            Place::whole(SlotId(1)),
            ValueShape::leaf(ty),
            LabelOrigin::Temporary(source.binding.node_id().unwrap()),
        )
        .unwrap();
    site(&mut state, receiver.binding.node_id().unwrap(), 2, ty);
    let mut engine = Engine::new(&mut ids, program.symbols(), program.types());
    engine
        .apply_scope_mutation(&mut state, &source.initializer.scope_mutation().unwrap())
        .unwrap();
    engine
        .apply_scope_mutation(&mut state, &source.scope_mutation().unwrap())
        .unwrap();
    let original = region(&engine, &mut state, 1);
    engine
        .apply_scope_mutation(&mut state, &receiver.scope_mutation().unwrap())
        .unwrap();
    assert!(
        engine
            .apply_scope_mutation(
                &mut state,
                &OwnershipScopeMutation::SetBindingState {
                    binding_node_id: source.binding.node_id().unwrap(),
                    state: OwnershipBindingState::Consumed,
                }
            )
            .is_err()
    );
    assert!(matches!(
        state.binding(original.label).unwrap().as_known(),
        Some(EncounteredBinding::Position { .. })
    ));
    let receiving = receiver.binding.node_id().unwrap();
    engine
        .apply_scope_mutation(
            &mut state,
            &OwnershipScopeMutation::PopOwner {
                value_node_id: receiving,
                expected_binding_node_id: receiving,
            },
        )
        .unwrap();
    engine
        .resolve_evolving(&mut state, &original, false)
        .unwrap();
}

#[test]
fn distinct_field_acquisitions_preserve_holes_and_restitute_exact_components() {
    let program = typed(
        "struct Pair{a:i64;b:i64;new(){self.a=1;self.b=2;}}fn main(){let pair=Pair::new();let left:=pair.a;let right:=pair.b;}",
    );
    let pair = declaration(&program, "pair");
    let left = declaration(&program, "left");
    let right = declaration(&program, "right");
    let pair_id = pair.binding.node_id().unwrap();
    let ty = program
        .type_of(pair.initializer.node_id().unwrap())
        .unwrap();
    let mut types = program.types().clone();
    let mut builder = ShapeBuilder::new(&program, &mut types);
    let shape = builder.shape(ty).unwrap();
    let children = shape.children.keys().copied().collect::<Vec<_>>();
    assert_eq!(children.len(), 2);
    let mut ids = OwnershipIdentities::new();
    let mut state = EvolvingScopeState::for_mutations(program.symbols());
    state
        .register_ownership_node(
            pair_id,
            Place::whole(SlotId(0)),
            shape.clone(),
            LabelOrigin::Temporary(pair_id),
        )
        .unwrap();
    for (index, variable) in [left, right].into_iter().enumerate() {
        let component = children[index];
        state
            .register_ownership_node(
                variable.initializer.node_id().unwrap(),
                Place::whole(SlotId(0)).component(component),
                shape.children[&component].clone(),
                LabelOrigin::Temporary(pair_id),
            )
            .unwrap();
        site(
            &mut state,
            variable.binding.node_id().unwrap(),
            index + 1,
            shape.children[&component].ty,
        );
    }
    let mut engine = Engine::new(&mut ids, program.symbols(), &types);
    // The constructor-result boundary supplies its saved completed shape. This
    // supplements the source-delta cases above; it is not constructor cutover.
    engine
        .apply_scope_mutation(
            &mut state,
            &OwnershipScopeMutation::Batch(vec![
                OwnershipScopeMutation::CreateValue {
                    value_node_id: pair_id,
                    owner_binding_node_id: pair_id,
                },
                OwnershipScopeMutation::SetBinding {
                    binding_node_id: pair_id,
                    value_node_id: pair_id,
                    state: OwnershipBindingState::Live,
                },
            ]),
        )
        .unwrap();
    let original = region(&engine, &mut state, 0);
    engine
        .apply_scope_mutation(&mut state, &left.scope_mutation().unwrap())
        .unwrap();
    assert!(
        engine
            .resolve_evolving(&mut state, &original, false)
            .is_err()
    );
    engine
        .resolve_evolving(&mut state, &original.component(children[1]), false)
        .unwrap();
    engine
        .apply_scope_mutation(&mut state, &right.scope_mutation().unwrap())
        .unwrap();
    for variable in [left, right] {
        let receiving = variable.binding.node_id().unwrap();
        engine
            .apply_scope_mutation(
                &mut state,
                &OwnershipScopeMutation::PopOwner {
                    value_node_id: receiving,
                    expected_binding_node_id: receiving,
                },
            )
            .unwrap();
    }
    engine
        .resolve_evolving(&mut state, &original, false)
        .unwrap();
    assert!(state.take_changed_resources().unwrap().is_empty());
}
