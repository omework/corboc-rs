use super::*;

fn run(f: &mut Fixture, instruction: FlowInstruction) -> Vec<EvolvingAction> {
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_instruction_evolving(&mut f.state, &instruction)
        .unwrap()
        .unwrap();
    let mut actions = vec![];
    loop {
        match cursor
            .next(&mut engine, &mut f.state, &EffectTable::default())
            .unwrap()
        {
            InstructionEvent::Effect(FinalizationEvent::Action(action)) => actions.push(action),
            InstructionEvent::Done { continuing, .. } => {
                assert_eq!(continuing, f.state.reachable());
                return actions;
            }
            event => panic!("effect must run: {event:?}"),
        }
    }
}
fn constant(f: &mut Fixture) -> ConstantValue {
    let symbol = f
        .symbols
        .declare(
            f.symbols.root_scope(),
            "N",
            crate::symbol::SymbolKind::Constant,
            NodeId::new(1),
        )
        .unwrap();
    ConstantValue {
        origin: ConstantOrigin::Symbol(symbol),
        ty: f.scalar,
    }
}
fn bind(f: &mut Fixture, slot: usize, label: LabelId) {
    f.state.bind_slot(SlotId(slot), Some(label)).unwrap();
}
fn callable(f: &mut Fixture) -> TypeId {
    f.types
        .intern(Type::Callable(crate::types::CallableType {
            declaration: NodeId::new(10),
            parameters: vec![],
            contracts: vec![],
            partial_parameters: vec![],
            return_type: f.scalar,
            generic_parameters: vec![],
            arguments: vec![],
            is_async: false,
            return_contract: None,
        }))
        .unwrap()
}

#[test]
fn assignment_instruction_keeps_independent_source_and_target_facts() {
    let mut f = Fixture::new();
    let labels = [f.label(0), f.label(1), f.label(2), f.label(3)];
    for &label in &labels {
        f.birth(label, &ValueShape::leaf(f.scalar));
    }
    let g = f.state.guards.new_predicate();
    let h = f.state.guards.new_predicate();
    let ng = f.state.guards.not(g).unwrap();
    let nh = f.state.guards.not(h).unwrap();
    for (guard, slot, label) in [
        (g, 0, labels[0]),
        (ng, 0, labels[1]),
        (h, 1, labels[2]),
        (nh, 1, labels[3]),
    ] {
        f.state.set_reachable(guard).unwrap();
        bind(&mut f, slot, label);
    }
    let all = f.state.guards.truth();
    f.state.set_reachable(all).unwrap();
    let actions = run(
        &mut f,
        FlowInstruction::Assign {
            target: Place::whole(SlotId(0)),
            source: Place::whole(SlotId(1)),
            effect: AssignmentEffect::Definitive,
            acquired: false,
        },
    );
    assert_eq!(
        actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![ActionKind::Read, ActionKind::Mutate]
    );
    let mutation = &actions[1];
    assert_eq!(
        mutation
            .position
            .guarded_values(&mut f.state.guards, all)
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        mutation
            .copied_from
            .guarded_values(&mut f.state.guards, all)
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn constant_assignment_materializes_and_finalizes_only_its_explicit_scalar_temporary() {
    let mut f = Fixture::new();
    let c = constant(&mut f);
    let a = f.label(0);
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    bind(&mut f, 0, a);
    run(
        &mut f,
        FlowInstruction::Bind {
            slot: SlotId(1),
            origin: LabelOrigin::Temporary(NodeId::new(1)),
            value: ValueInit::Constant(c),
        },
    );
    let actions = run(
        &mut f,
        FlowInstruction::Assign {
            target: Place::whole(SlotId(0)),
            source: Place::whole(SlotId(1)),
            effect: AssignmentEffect::Definitive,
            acquired: false,
        },
    );
    assert_eq!(
        actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![
            ActionKind::Materialize,
            ActionKind::Read,
            ActionKind::Mutate,
            ActionKind::Clean,
            ActionKind::Destroy
        ]
    );
    assert_eq!(f.available(&original), f.state.guards.truth());
    assert_eq!(
        f.state.slot(SlotId(1)).unwrap().as_known(),
        Some(&SlotValue::Constant(c))
    );
}

#[test]
fn a_lexical_exit_carries_owned_or_constant_results_without_fictitious_constant_storage() {
    let mut f = Fixture::new();
    let c = constant(&mut f);
    let parent = f.state.activation();
    let child = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    run(&mut f, FlowInstruction::EnterScope(child));
    let g = f.state.guards.new_predicate();
    let other = f.state.guards.not(g).unwrap();
    f.state.set_reachable(g).unwrap();
    let a = f.label(0);
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    bind(&mut f, 0, a);
    f.state.set_reachable(other).unwrap();
    run(
        &mut f,
        FlowInstruction::Bind {
            slot: SlotId(0),
            origin: LabelOrigin::Temporary(NodeId::new(1)),
            value: ValueInit::Constant(c),
        },
    );
    let all = f.state.guards.truth();
    f.state.set_reachable(all).unwrap();
    let actions = run(
        &mut f,
        FlowInstruction::LeaveScope {
            carry: Some(SlotId(0)),
        },
    );
    assert_eq!(f.state.activation(), parent);
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].kind, ActionKind::Move);
    assert_eq!(actions[0].when, g);
    let operands = Engine::new(&mut f.ids, &f.symbols, &f.types)
        .operand_evolving(&mut f.state, &Place::whole(SlotId(0)))
        .unwrap();
    assert_eq!(
        operands.guarded_values(&mut f.state.guards, other).unwrap(),
        vec![(other, &Some(Operand::Constant(c)))]
    );
    let output = actions[0]
        .position
        .guarded_values(&mut f.state.guards, g)
        .unwrap()[0]
        .1
        .as_ref()
        .unwrap()
        .clone();
    assert_eq!(output.address, original.address);
    assert_ne!(output.owner, original.owner);
    assert_eq!(f.state.owner_activation(output.owner), Some(parent));
}

#[test]
fn rebinding_an_inherited_slot_keeps_its_original_activation_after_cleanup() {
    let mut f = Fixture::new();
    let parent = f.state.activation();
    let a = f.label(0);
    let old = f.birth(a, &ValueShape::leaf(f.scalar));
    bind(&mut f, 0, a);
    let child = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    run(&mut f, FlowInstruction::EnterScope(child));
    let scalar = f.scalar;
    run(
        &mut f,
        FlowInstruction::Rebind {
            slot: SlotId(0),
            origin: LabelOrigin::Temporary(NodeId::new(2)),
            value: ValueInit::Fresh(ValueShape::leaf(scalar)),
        },
    );
    run(&mut f, FlowInstruction::LeaveScope { carry: None });
    assert_eq!(f.state.activation(), parent);
    assert_eq!(f.available(&old), f.state.guards.falsehood());
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let source = engine
        .owned_regions_evolving(&mut f.state, &Place::whole(SlotId(0)))
        .unwrap();
    let result = engine
        .resolve_evolving_regions(&mut f.state, &source, false)
        .unwrap();
    let current = result.as_known().unwrap().as_ref().unwrap();
    assert_ne!(current.address, old.address);
    assert_eq!(f.state.owner_activation(current.owner), Some(parent));
}

#[test]
fn stored_constant_and_owned_capture_alternatives_survive_whole_descriptor_transfer() {
    let mut f = Fixture::new();
    let c = constant(&mut f);
    let ty = callable(&mut f);
    let g = f.state.guards.new_predicate();
    let other = f.state.guards.not(g).unwrap();
    f.state.set_reachable(g).unwrap();
    let a = f.label(0);
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    bind(&mut f, 0, a);
    f.state.set_reachable(other).unwrap();
    run(
        &mut f,
        FlowInstruction::Bind {
            slot: SlotId(0),
            origin: LabelOrigin::Temporary(NodeId::new(1)),
            value: ValueInit::Constant(c),
        },
    );
    let all = f.state.guards.truth();
    f.state.set_reachable(all).unwrap();
    let captured = run(
        &mut f,
        FlowInstruction::Capture {
            ty,
            operands: vec![Place::whole(SlotId(0))],
            output: SlotId(1),
            origin: LabelOrigin::Temporary(NodeId::new(2)),
        },
    );
    let moves: Vec<_> = captured
        .iter()
        .filter(|a| a.kind == ActionKind::Move)
        .collect();
    assert_eq!(moves.len(), 1);
    assert_eq!(moves[0].when, g);
    run(
        &mut f,
        FlowInstruction::Bind {
            slot: SlotId(2),
            origin: LabelOrigin::Temporary(NodeId::new(3)),
            value: ValueInit::Move(Place::whole(SlotId(1))),
        },
    );
    run(
        &mut f,
        FlowInstruction::OpenCapture {
            source: Place::whole(SlotId(2)),
            outputs: vec![SlotId(3)],
            origin: LabelOrigin::Temporary(NodeId::new(4)),
        },
    );
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let values = engine
        .operand_evolving(&mut f.state, &Place::whole(SlotId(3)))
        .unwrap();
    assert_eq!(
        values.guarded_values(&mut f.state.guards, other).unwrap(),
        vec![(other, &Some(Operand::Constant(c)))]
    );
    let regions = engine.owned_regions_evolving(&mut f.state, &Place::whole(SlotId(3)));
    assert!(matches!(
        regions,
        Err(ValidationError::ConstantAssignment(_))
    ));
    f.state.set_reachable(g).unwrap();
    let regions = engine
        .owned_regions_evolving(&mut f.state, &Place::whole(SlotId(3)))
        .unwrap();
    let output = engine
        .resolve_evolving_regions(&mut f.state, &regions, false)
        .unwrap();
    assert_eq!(
        output.guarded_values(&mut f.state.guards, g).unwrap()[0]
            .1
            .as_ref()
            .unwrap()
            .address,
        original.address
    );
}

#[test]
fn an_omitted_stored_constant_output_fails_before_consuming_the_capture() {
    let mut f = Fixture::new();
    let c = constant(&mut f);
    let ty = callable(&mut f);
    run(
        &mut f,
        FlowInstruction::Bind {
            slot: SlotId(0),
            origin: LabelOrigin::Temporary(NodeId::new(1)),
            value: ValueInit::Constant(c),
        },
    );
    run(
        &mut f,
        FlowInstruction::Capture {
            ty,
            operands: vec![Place::whole(SlotId(0))],
            output: SlotId(1),
            origin: LabelOrigin::Temporary(NodeId::new(2)),
        },
    );
    f.state.take_changed_resources().unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(
        engine
            .begin_instruction_evolving(
                &mut f.state,
                &FlowInstruction::OpenCapture {
                    source: Place::whole(SlotId(1)),
                    outputs: vec![],
                    origin: LabelOrigin::Temporary(NodeId::new(3))
                }
            )
            .is_err()
    );
    assert!(f.state.take_changed_resources().unwrap().is_empty());
    let regions = engine
        .owned_regions_evolving(&mut f.state, &Place::whole(SlotId(1)))
        .unwrap();
    assert!(
        engine
            .resolve_evolving_regions(&mut f.state, &regions, false)
            .is_ok()
    );
}

#[test]
fn invoke_waits_for_the_shared_call_return_then_finishes_original_argument_receipts() {
    let mut f = Fixture::new();
    let scalar = f.scalar;
    let code = super::callable_tests::code(&mut f, scalar, ACQUIRE);
    let [a, b] = [f.label(0), f.label(1)];
    let original = f.birth(a, &ValueShape::leaf(scalar));
    f.acquire(Region::whole(a), b, ACQUIRE);
    bind(&mut f, 0, a);
    bind(&mut f, 1, b);
    let all = f.state.guards.truth();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut instruction = engine
        .begin_instruction_evolving(
            &mut f.state,
            &FlowInstruction::Invoke {
                callee: code.key.clone(),
                arguments: vec![Place::whole(SlotId(1))],
                descriptor: None,
                output: SlotId(2),
                cleanup: vec![SlotId(1)],
            },
        )
        .unwrap()
        .unwrap();
    assert!(instruction.resume(&mut f.state, all).is_err());
    let InstructionEvent::Request(InstructionRequest::Call {
        arguments,
        descriptor,
        output,
        ..
    }) = instruction
        .next(&mut engine, &mut f.state, &EffectTable::default())
        .unwrap()
    else {
        panic!("call request")
    };
    assert!(
        instruction
            .next(&mut engine, &mut f.state, &EffectTable::default())
            .is_err()
    );
    assert!(instruction.resume(&mut f.state, all).is_err());
    engine
        .enter_call_evolving(
            &mut f.state,
            &code,
            &arguments,
            descriptor.as_ref(),
            InstructionCursor {
                block: BlockId(0),
                instruction: 1,
            },
        )
        .unwrap();
    assert!(instruction.resume(&mut f.state, all).is_err());
    let mut returned = engine
        .begin_call_return_evolving(&mut f.state, &code, NodeId::new(4), Some(SlotId(0)))
        .unwrap();
    super::callable_tests::settle(&mut f, &mut returned.settlement);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .bind_call_output_evolving(&mut f.state, output, &returned.output)
        .unwrap();
    instruction.resume(&mut f.state, all).unwrap();
    assert!(instruction.resume(&mut f.state, all).is_err());
    assert!(
        matches!(instruction.next(&mut engine,&mut f.state,&EffectTable::default()).unwrap(),InstructionEvent::Done {continuing,..} if continuing==all)
    );
    assert_eq!(
        f.state.slot(SlotId(1)).unwrap().as_known(),
        Some(&SlotValue::Vacant)
    );
    assert_eq!(
        f.state.slot(SlotId(0)).unwrap().as_known(),
        Some(&SlotValue::Owned(a))
    );
    let output = engine
        .owned_regions_evolving(&mut f.state, &Place::whole(SlotId(2)))
        .unwrap();
    let regions = output.as_known().unwrap().as_ref().unwrap().clone();
    engine.restore_evolving(&mut f.state, &regions).unwrap();
    assert_eq!(f.available(&original), all);
}

#[test]
fn suspension_requests_require_the_whole_running_guard_to_resume_after_cancellation_analysis() {
    let mut f = Fixture::new();
    let child = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    run(&mut f, FlowInstruction::EnterScope(child));
    let a = f.label(0);
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    let all = f.state.guards.truth();
    let half = f.state.guards.new_predicate();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_instruction_evolving(&mut f.state, &FlowInstruction::Suspend)
        .unwrap()
        .unwrap();
    assert!(
        matches!(cursor.next(&mut engine,&mut f.state,&EffectTable::default()).unwrap(),InstructionEvent::Request(InstructionRequest::Suspension {when}) if when==all)
    );
    assert!(
        cursor
            .next(&mut engine, &mut f.state, &EffectTable::default())
            .is_err()
    );
    assert!(cursor.resume(&mut f.state, half).is_err());
    engine
        .cancellation_evolving(&mut f.state, 1, &EffectTable::default(), |_, _, _| Ok(None))
        .unwrap();
    cursor.resume(&mut f.state, all).unwrap();
    assert!(
        matches!(cursor.next(&mut engine,&mut f.state,&EffectTable::default()).unwrap(),InstructionEvent::Done {continuing,..} if continuing==all)
    );
    assert_eq!(f.available(&original), all);
}

#[test]
fn partial_scope_completion_reports_the_parent_guard_without_resuming_inside_the_child() {
    let mut f = Fixture::new();
    let parent = f.state.activation();
    let child = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    run(&mut f, FlowInstruction::EnterScope(child));
    let a = f.label(0);
    f.birth(a, &ValueShape::leaf(f.scalar));
    bind(&mut f, 0, a);
    let g = f.state.guards.new_predicate();
    let other = f.state.guards.not(g).unwrap();
    let all = f.state.guards.truth();
    for (guard, expected_pending) in [(g, true), (other, false)] {
        f.state.set_reachable(guard).unwrap();
        let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
        let mut cursor = engine
            .begin_instruction_evolving(
                &mut f.state,
                &FlowInstruction::LeaveScope {
                    carry: Some(SlotId(0)),
                },
            )
            .unwrap()
            .unwrap();
        let mut seen = false;
        loop {
            match cursor
                .next(&mut engine, &mut f.state, &EffectTable::default())
                .unwrap()
            {
                InstructionEvent::Effect(FinalizationEvent::Action(action)) => {
                    assert_eq!(action.when, guard);
                    assert_eq!(action.kind, ActionKind::Move);
                    seen = true;
                }
                InstructionEvent::Done { continuing, scope } => {
                    assert_eq!(continuing, guard);
                    assert!(seen);
                    if expected_pending {
                        assert_eq!(scope, Some(ScopeSettlement::Pending { remaining: other }));
                        assert_ne!(f.state.activation(), parent);
                        assert_eq!(f.state.reachable(), other);
                    } else {
                        assert_eq!(
                            scope,
                            Some(ScopeSettlement::Complete {
                                resume: all,
                                terminated: f.state.guards.falsehood()
                            })
                        );
                        assert_eq!(f.state.activation(), parent);
                        assert_eq!(f.state.reachable(), all);
                    }
                    break;
                }
                event => panic!("unexpected {event:?}"),
            }
        }
    }
}
