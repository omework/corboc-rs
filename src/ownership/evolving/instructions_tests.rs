use super::*;

#[test]
fn saved_binding_and_boolean_restriction_instructions_update_one_ledger() {
    let mut f = Fixture::new();
    let bit = f
        .types
        .intern(Type::Builtin(BuiltinTypeKind::Bool))
        .unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .immediate_instruction_evolving(
            &mut f.state,
            &FlowInstruction::Bind {
                slot: SlotId(0),
                origin: LabelOrigin::Temporary(NodeId::new(0)),
                value: ValueInit::Boolean(ValueShape::leaf(bit), true),
            },
        )
        .unwrap()
        .unwrap();
    engine
        .immediate_instruction_evolving(
            &mut f.state,
            &FlowInstruction::RestrictBoolean {
                source: Place::whole(SlotId(0)),
                value: true,
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(f.state.reachable(), f.state.guards.truth());
    engine
        .immediate_instruction_evolving(
            &mut f.state,
            &FlowInstruction::RestrictBoolean {
                source: Place::whole(SlotId(0)),
                value: false,
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(f.state.reachable(), f.state.guards.falsehood());
    let scopes = f.state.suspended_parents();
    engine
        .immediate_instruction_evolving(
            &mut f.state,
            &FlowInstruction::Reserve {
                slot: SlotId(9),
                origin: LabelOrigin::Temporary(NodeId::new(1)),
                shape: ValueShape::leaf(bit),
            },
        )
        .unwrap()
        .unwrap();
    assert!(f.state.slot(SlotId(9)).is_none());
    assert_eq!(f.state.suspended_parents(), scopes);
}

#[test]
fn sequence_index_instructions_consume_the_frozen_receiver_and_publish_the_saved_component() {
    let mut f = Fixture::new();
    let sequence = f.types.intern(Type::Sequence(f.scalar)).unwrap();
    let a = f.label(0);
    f.birth(a, &ValueShape::leaf(sequence));
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    let b = f.label(1);
    f.birth(b, &ValueShape::leaf(f.scalar));
    f.state.bind_slot(SlotId(1), Some(b)).unwrap();
    let node = NodeId::new(3);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .immediate_instruction_evolving(
            &mut f.state,
            &FlowInstruction::CaptureRegion {
                source: Place::whole(SlotId(0)),
                selection: node,
            },
        )
        .unwrap()
        .unwrap();
    let selected = engine
        .immediate_instruction_evolving(
            &mut f.state,
            &FlowInstruction::SequenceIndex {
                source: Place::whole(SlotId(0)),
                index: Place::whole(SlotId(1)),
                known_index: Some(2),
                selection: node,
                shape: ValueShape::leaf(f.scalar),
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(selected.actions[0].kind, ActionKind::Read);
    assert_eq!(selected.actions[1].kind, ActionKind::SaveSelection);
    let path = selected
        .value
        .as_known()
        .unwrap()
        .as_ref()
        .unwrap()
        .path
        .clone();
    assert_eq!(
        f.state.projection(node).unwrap().as_known(),
        Some(&path.last().copied())
    );
    assert!(
        engine
            .take_receiver_evolving(&mut f.state, &Place::whole(SlotId(0)), node)
            .is_err()
    );
}

#[test]
fn computed_scalar_instructions_validate_saved_operand_types_before_publishing_a_result() {
    let mut f = Fixture::new();
    let a = f.label(0);
    f.birth(a, &ValueShape::leaf(f.scalar));
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let computation = ScalarComputation {
        operator: crate::ast::BinaryOperatorKind::Add,
        operands: [
            ScalarOperand::Place(Place::whole(SlotId(0))),
            ScalarOperand::Bits(1),
        ],
        operand_types: [f.scalar, f.scalar],
        shape: ValueShape::leaf(f.scalar),
    };
    let result = engine
        .immediate_instruction_evolving(
            &mut f.state,
            &FlowInstruction::Compute {
                output: SlotId(1),
                origin: LabelOrigin::Temporary(NodeId::new(1)),
                computation,
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        result.actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![ActionKind::Read, ActionKind::Create]
    );
    assert!(matches!(
        f.state.slot(SlotId(1)).unwrap().as_known(),
        Some(SlotValue::Owned(_))
    ));
}

#[test]
fn immediate_scope_entry_keeps_the_permitted_scope_continuation() {
    let mut f = Fixture::new();
    let child = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    f.state.set_cursor(InstructionCursor {
        block: BlockId(2),
        instruction: 3,
    });
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .immediate_instruction_evolving(&mut f.state, &FlowInstruction::EnterScope(child))
        .unwrap()
        .unwrap();
    assert_eq!(f.state.scope(), child);
    let mut ending = engine.begin_scope_exit_evolving(&mut f.state, &[]).unwrap();
    assert!(matches!(
        ending
            .next(&mut engine, &mut f.state, &EffectTable::default())
            .unwrap(),
        SettlementEvent::Done { .. }
    ));
    assert_eq!(
        f.state.cursor(),
        &InstructionCursor {
            block: BlockId(2),
            instruction: 4
        }
    );
}

#[test]
fn an_effectful_instruction_is_not_claimed_or_executed_by_the_immediate_port() {
    let mut f = Fixture::new();
    let a = f.label(0);
    let root = f.birth(a, &ValueShape::leaf(f.scalar));
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    f.state.take_changed_resources().unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(
        engine
            .immediate_instruction_evolving(
                &mut f.state,
                &FlowInstruction::Finalize(Place::whole(SlotId(0)))
            )
            .unwrap()
            .is_none()
    );
    assert!(f.state.take_changed_resources().unwrap().is_empty());
    assert_eq!(f.available(&root), f.state.guards.truth());
}

#[test]
fn a_write_keeps_target_and_source_facts_separate_instead_of_emitting_four_cases() {
    let mut f = Fixture::new();
    let bit = f
        .types
        .intern(Type::Builtin(BuiltinTypeKind::Bool))
        .unwrap();
    let [a, b, c, d] = [f.label(0), f.label(1), f.label(2), f.label(3)];
    for label in [a, b, c, d] {
        f.birth(label, &ValueShape::leaf(bit));
    }
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    for (label, value) in [(a, false), (b, false), (c, true), (d, false)] {
        engine
            .set_boolean_evolving(&mut f.state, &Region::whole(label), value)
            .unwrap();
    }
    let g = f.state.guards.new_predicate();
    let h = f.state.guards.new_predicate();
    let not_g = f.state.guards.not(g).unwrap();
    let not_h = f.state.guards.not(h).unwrap();
    for (under, slot, label) in [
        (g, SlotId(0), a),
        (not_g, SlotId(0), b),
        (h, SlotId(1), c),
        (not_h, SlotId(1), d),
    ] {
        f.state.set_reachable(under).unwrap();
        f.state.bind_slot(slot, Some(label)).unwrap();
    }
    let all = f.state.guards.truth();
    f.state.set_reachable(all).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let result = engine
        .immediate_instruction_evolving(
            &mut f.state,
            &FlowInstruction::Write {
                target: Place::whole(SlotId(0)),
                source: Place::whole(SlotId(1)),
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        result.actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![ActionKind::Read, ActionKind::Mutate]
    );
    assert_eq!(
        result.actions[1]
            .region
            .guarded_values(&mut f.state.guards, all)
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        result.actions[1]
            .copied_from
            .guarded_values(&mut f.state.guards, all)
            .unwrap()
            .len(),
        2
    );
    let expected_a = f.state.guards.and(g, h).unwrap();
    let expected_b = f.state.guards.and(not_g, h).unwrap();
    assert_eq!(
        engine
            .boolean_evolving(&mut f.state, &Region::whole(a))
            .unwrap(),
        expected_a
    );
    assert_eq!(
        engine
            .boolean_evolving(&mut f.state, &Region::whole(b))
            .unwrap(),
        expected_b
    );
}

#[test]
fn an_alias_on_one_guard_rejects_the_whole_write_and_rolls_back_other_guards() {
    let mut f = Fixture::new();
    let bit = f
        .types
        .intern(Type::Builtin(BuiltinTypeKind::Bool))
        .unwrap();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    for label in [a, b, c] {
        f.birth(label, &ValueShape::leaf(bit));
    }
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    for (label, value) in [(a, false), (b, false), (c, true)] {
        engine
            .set_boolean_evolving(&mut f.state, &Region::whole(label), value)
            .unwrap();
    }
    let g = f.state.guards.new_predicate();
    let h = f.state.guards.new_predicate();
    let not_g = f.state.guards.not(g).unwrap();
    let not_h = f.state.guards.not(h).unwrap();
    for (under, slot, label) in [
        (g, SlotId(0), a),
        (not_g, SlotId(0), b),
        (h, SlotId(1), a),
        (not_h, SlotId(1), c),
    ] {
        f.state.set_reachable(under).unwrap();
        f.state.bind_slot(slot, Some(label)).unwrap();
    }
    let all = f.state.guards.truth();
    f.state.set_reachable(all).unwrap();
    f.state.take_changed_resources().unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(matches!(
        engine.immediate_instruction_evolving(
            &mut f.state,
            &FlowInstruction::Write {
                target: Place::whole(SlotId(0)),
                source: Place::whole(SlotId(1))
            }
        ),
        Err(ValidationError::SelfAssignment)
    ));
    assert_eq!(
        engine
            .boolean_evolving(&mut f.state, &Region::whole(a))
            .unwrap(),
        f.state.guards.falsehood()
    );
    assert_eq!(
        engine
            .boolean_evolving(&mut f.state, &Region::whole(b))
            .unwrap(),
        f.state.guards.falsehood()
    );
    assert!(f.state.take_changed_resources().unwrap().is_empty());
}

#[test]
fn a_byte_range_instruction_derives_bounds_without_copying_backing_storage() {
    let mut f = Fixture::new();
    let byte = f.types.intern(Type::Builtin(BuiltinTypeKind::U8)).unwrap();
    let ty = f.types.intern(Type::Sequence(byte)).unwrap();
    let a = f.label(0);
    let root = f.birth(a, &ValueShape::leaf(ty));
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .bind_bounds_evolving(
            &mut f.state,
            &Region::whole(a),
            ByteRange::new(0, 32).unwrap(),
            ByteRange::new(0, 16).unwrap(),
        )
        .unwrap();
    let interval = ByteRange::new(2, 6).unwrap();
    let result = engine
        .immediate_instruction_evolving(
            &mut f.state,
            &FlowInstruction::ByteRange {
                source: Place::whole(SlotId(0)),
                interval: Some(interval),
                endpoints: None,
                output: SlotId(1),
                origin: LabelOrigin::Temporary(NodeId::new(2)),
                ty,
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        result.actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![
            ActionKind::SaveSelection,
            ActionKind::CreateInterval,
            ActionKind::Acquire
        ]
    );
    let output = position(&result);
    let bounds = f
        .state
        .position(&output)
        .unwrap()
        .bounds
        .as_known()
        .unwrap();
    assert_eq!(bounds.storage, root.address);
    assert!(bounds.derived);
    assert_eq!(bounds.bounds.known(), Some(interval));
}

#[test]
fn opaque_native_effects_invalidate_current_booleans_but_not_immutable_constant_values() {
    let mut f = Fixture::new();
    let bit = f
        .types
        .intern(Type::Builtin(BuiltinTypeKind::Bool))
        .unwrap();
    let a = f.label(0);
    f.birth(a, &ValueShape::leaf(bit));
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    let symbol = f
        .symbols
        .declare(
            f.symbols.root_scope(),
            "Flag",
            crate::symbol::SymbolKind::Constant,
            NodeId::new(3),
        )
        .unwrap();
    let value = ConstantValue {
        origin: ConstantOrigin::Symbol(symbol),
        ty: bit,
    };
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .set_boolean_evolving(&mut f.state, &Region::whole(a), true)
        .unwrap();
    let constant = engine
        .constant_boolean_evolving(&mut f.state, value)
        .unwrap();
    let result = engine
        .immediate_instruction_evolving(
            &mut f.state,
            &FlowInstruction::OpaqueEffect {
                operands: vec![Place::whole(SlotId(0))],
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(result.actions[0].kind, ActionKind::Read);
    let current = engine
        .boolean_evolving(&mut f.state, &Region::whole(a))
        .unwrap();
    assert_ne!(current, f.state.guards.truth());
    assert_ne!(current, f.state.guards.falsehood());
    assert_eq!(
        engine
            .constant_boolean_evolving(&mut f.state, value)
            .unwrap(),
        constant
    );
}

#[test]
fn finishing_scalar_projection_metadata_preserves_a_live_element_acquisition() {
    let mut f = Fixture::new();
    let ty = f.types.intern(Type::Sequence(f.scalar)).unwrap();
    let [a, index, loan] = [f.label(0), f.label(1), f.label(2)];
    f.birth(a, &ValueShape::leaf(ty));
    f.birth(index, &ValueShape::leaf(f.scalar));
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    f.state.bind_slot(SlotId(1), Some(index)).unwrap();
    let node = NodeId::new(4);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .immediate_instruction_evolving(
            &mut f.state,
            &FlowInstruction::CaptureRegion {
                source: Place::whole(SlotId(0)),
                selection: node,
            },
        )
        .unwrap()
        .unwrap();
    let selected = engine
        .immediate_instruction_evolving(
            &mut f.state,
            &FlowInstruction::SequenceIndex {
                source: Place::whole(SlotId(0)),
                index: Place::whole(SlotId(1)),
                known_index: Some(0),
                selection: node,
                shape: ValueShape::leaf(f.scalar),
            },
        )
        .unwrap()
        .unwrap();
    let selected = position(&selected);
    let acquired = engine
        .transfer_evolving(
            &mut f.state,
            &Region {
                label: a,
                path: selected.path.clone(),
            },
            loan,
            ACQUIRE,
        )
        .unwrap();
    let holder = position(&acquired);
    let projection = Place {
        slot: SlotId(0),
        path: vec![Projection::Saved(node)],
    };
    engine
        .immediate_instruction_evolving(
            &mut f.state,
            &FlowInstruction::FinishProjection(projection),
        )
        .unwrap()
        .unwrap();
    assert_eq!(f.available(&holder), f.state.guards.truth());
    assert_eq!(
        f.predecessor(&holder).as_known(),
        Some(&ConditionalTop::Owner(selected))
    );
}
