//! Saved-CFG integration tests for the replacement traversal. Source/native
//! cutover still has its own acceptance checks; these do not substitute for it.
use super::*;
use std::sync::Arc;
fn block(instructions: Vec<FlowInstruction>, terminator: Terminator) -> FlowBlock {
    FlowBlock {
        instructions: instructions
            .into_iter()
            .enumerate()
            .map(|(index, instruction)| LocatedInstruction {
                node: NodeId::new(100 + index),
                instruction,
            })
            .collect(),
        terminator,
    }
}
fn code(
    f: &mut Fixture,
    node: usize,
    return_type: TypeId,
    parameters: Vec<EffectParameter>,
    blocks: Vec<FlowBlock>,
) -> CallableEffects {
    let scope = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    CallableEffects {
        key: crate::body_typer::BodyKey {
            declaration: NodeId::new(node),
            arguments: vec![],
        },
        parameter_scope: scope,
        parameters,
        return_type,
        graph: FlowGraph {
            entry: BlockId(0),
            blocks,
        },
        origins: Default::default(),
        captures: vec![],
        is_async: false,
        return_contract: None,
    }
}
fn fresh(slot: usize, ty: TypeId) -> FlowInstruction {
    FlowInstruction::Bind {
        slot: SlotId(slot),
        origin: LabelOrigin::Temporary(NodeId::new(slot + 10)),
        value: ValueInit::Fresh(ValueShape::leaf(ty)),
    }
}
fn acquire(slot: usize, source: usize) -> FlowInstruction {
    FlowInstruction::Bind {
        slot: SlotId(slot),
        origin: LabelOrigin::Temporary(NodeId::new(slot + 20)),
        value: ValueInit::Acquire {
            source: Place::whole(SlotId(source)),
            contract: ACQUIRE,
        },
    }
}
pub(super) fn choice(f: &mut Fixture, read_masked: bool) -> (CallableEffects, ShapeTable) {
    let bit = f
        .types
        .intern(Type::Builtin(BuiltinTypeKind::Bool))
        .unwrap();
    let unit = f.types.intern(Type::Unit).unwrap();
    let parameter = EffectParameter {
        slot: SlotId(0),
        origin: LabelOrigin::Temporary(NodeId::new(0)),
        ty: bit,
        contract: ParameterContract {
            read: true,
            ..ACQUIRE
        },
        descriptor: false,
    };
    let ending = if read_masked {
        FlowInstruction::Access {
            source: Place::whole(SlotId(1)),
            write: false,
        }
    } else {
        FlowInstruction::Finalize(Place::whole(SlotId(3)))
    };
    let code = code(
        f,
        0,
        unit,
        vec![parameter],
        vec![
            block(
                vec![fresh(1, f.scalar), fresh(2, f.scalar)],
                Terminator::TestBoolean {
                    source: Place::whole(SlotId(0)),
                    yes: Edge::direct(BlockId(1)),
                    no: Edge::direct(BlockId(2)),
                },
            ),
            block(
                vec![acquire(3, 1)],
                Terminator::Jump(Edge::direct(BlockId(3))),
            ),
            block(
                vec![acquire(3, 2)],
                Terminator::Jump(Edge::direct(BlockId(3))),
            ),
            block(
                vec![ending],
                Terminator::Exit {
                    unwind: 1,
                    value: None,
                },
            ),
        ],
    );
    let mut shapes = ShapeTable::default();
    shapes.shapes.insert(bit, ValueShape::leaf(bit));
    (code, shapes)
}

#[test]
fn a_saved_cfg_joins_both_restitution_origins_and_runs_its_common_suffix_once() {
    let mut f = Fixture::new();
    let (code, shapes) = choice(&mut f, false);
    let effects = EffectTable::default();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let entry = engine.body_entry_evolving(&code, &shapes).unwrap();
    let mut observations = vec![];
    let mut runner = EvolvingFlowRunner::new(
        &effects,
        |_: &Engine<'_>,
         _: &mut EvolvingScopeState,
         point: &EvolvingFlowPoint,
         _saved: StoragePointId,
         event: EvolvingFlowEvent| {
            observations.push((point.clone(), event));
            Ok(())
        },
    );
    let proof = runner.run(&mut engine, &code, entry.state).unwrap();
    drop(runner);
    let begins = observations
        .iter()
        .filter(|(point, event)| {
            point.block == BlockId(3)
                && point.instruction == Some(0)
                && matches!(event, EvolvingFlowEvent::Before)
        })
        .count();
    assert_eq!(begins, 1);
    let restores: Vec<_> = observations
        .iter()
        .filter_map(|(point, event)| match event {
            EvolvingFlowEvent::Action(action)
                if point.block == BlockId(3)
                    && point.instruction == Some(0)
                    && action.kind == ActionKind::Restore =>
            {
                Some(action)
            }
            _ => None,
        })
        .collect();
    assert_eq!(restores.len(), 2);
    assert!(
        !proof
            .guards
            .compatible(restores[0].when, restores[1].when)
            .unwrap()
    );
    assert_eq!(proof.returns.len(), 1);
    assert!(proof.guards.is_true(proof.continuing).unwrap());
    assert_eq!(proof.visited, 9);
}

#[test]
fn one_invalid_guard_rejects_the_saved_cfg_instead_of_selecting_a_valid_case() {
    let mut f = Fixture::new();
    let (code, shapes) = choice(&mut f, true);
    let effects = EffectTable::default();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let entry = engine.body_entry_evolving(&code, &shapes).unwrap();
    let mut runner = EvolvingFlowRunner::new(
        &effects,
        |_: &Engine<'_>,
         _: &mut EvolvingScopeState,
         _: &EvolvingFlowPoint,
         _: StoragePointId,
         _: EvolvingFlowEvent| Ok(()),
    );
    let error = runner.run(&mut engine, &code, entry.state).unwrap_err();
    assert!(
        matches!(
            error.error,
            ValidationError::Inactive(_) | ValidationError::Unavailable(_)
        ),
        "{error:?}"
    );
    assert_eq!(error.block, BlockId(3));
}

#[test]
fn a_finalizer_executes_the_actual_saved_clean_graph_and_preserves_its_invocation_provenance() {
    let mut f = Fixture::new();
    let unit = f.types.intern(Type::Unit).unwrap();
    let tuple = f.tuple;
    let shape = ValueShape {
        ty: tuple,
        children: BTreeMap::from([
            (Component::Index(0), ValueShape::leaf(f.scalar)),
            (Component::Index(1), ValueShape::leaf(f.scalar)),
        ]),
        opaque: false,
    };
    let clean = code(
        &mut f,
        30,
        unit,
        vec![EffectParameter {
            slot: SlotId(0),
            origin: LabelOrigin::Temporary(NodeId::new(30)),
            ty: tuple,
            contract: ACQUIRE,
            descriptor: false,
        }],
        vec![block(
            vec![FlowInstruction::Write {
                target: Place::whole(SlotId(0)).component(Component::Index(0)),
                source: Place::whole(SlotId(0)).component(Component::Index(1)),
            }],
            Terminator::Exit {
                unwind: 1,
                value: None,
            },
        )],
    );
    let main = code(
        &mut f,
        0,
        unit,
        vec![],
        vec![block(
            vec![
                FlowInstruction::Bind {
                    slot: SlotId(0),
                    origin: LabelOrigin::Temporary(NodeId::new(0)),
                    value: ValueInit::Fresh(shape),
                },
                FlowInstruction::Finalize(Place::whole(SlotId(0))),
            ],
            Terminator::Exit {
                unwind: 1,
                value: None,
            },
        )],
    );
    let mut effects = EffectTable::default();
    effects.cleanups.insert(tuple, clean.key.clone());
    effects
        .entries
        .insert(clean.key.clone(), Arc::new(clean.clone()));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let entry = engine
        .body_entry_evolving(&main, &ShapeTable::default())
        .unwrap();
    let mut mutations = vec![];
    let mut boundaries = vec![];
    let mut runner = EvolvingFlowRunner::new(
        &effects,
        |_engine: &Engine<'_>,
         _state: &mut EvolvingScopeState,
         point: &EvolvingFlowPoint,
         _saved: StoragePointId,
         event: EvolvingFlowEvent| {
            match event {
                EvolvingFlowEvent::Action(action) if action.kind == ActionKind::Mutate => {
                    mutations.push((point.clone(), action))
                }
                EvolvingFlowEvent::Cleanup {
                    key,
                    source,
                    completed,
                    ..
                } => boundaries.push((key, source, completed)),
                _ => {}
            }
            Ok(())
        },
    );
    let proof = runner.run(&mut engine, &main, entry.state).unwrap();
    drop(runner);
    let resources = proof.resources;
    assert!(!resources.points.is_empty());
    assert!(proof.guards.is_true(proof.continuing).unwrap());
    assert_eq!(mutations.len(), 1);
    assert_eq!(mutations[0].0.body, clean.key);
    assert_eq!(mutations[0].0.calls, vec![NodeId::new(101)]);
    assert_eq!(
        mutations[0]
            .1
            .position
            .as_known()
            .unwrap()
            .as_ref()
            .unwrap()
            .path,
        vec![Component::Index(0)]
    );
    assert_eq!(boundaries.len(), 2);
    assert!(!boundaries[0].2);
    assert!(boundaries[1].2);
    assert_eq!(boundaries[0].1, boundaries[1].1);
}

#[test]
fn an_async_saved_cfg_records_cancellation_and_resumed_destruction_in_distinct_contexts() {
    let mut f = Fixture::new();
    let unit = f.types.intern(Type::Unit).unwrap();
    let scalar = f.scalar;
    let mut code = code(
        &mut f,
        0,
        unit,
        vec![],
        vec![block(
            vec![
                fresh(0, scalar),
                FlowInstruction::Suspend,
                FlowInstruction::Finalize(Place::whole(SlotId(0))),
            ],
            Terminator::Exit {
                unwind: 1,
                value: None,
            },
        )],
    );
    code.is_async = true;
    let effects = EffectTable::default();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let entry = engine
        .body_entry_evolving(&code, &ShapeTable::default())
        .unwrap();
    let mut destroys = vec![];
    let mut runner = EvolvingFlowRunner::new(
        &effects,
        |_engine: &Engine<'_>,
         _state: &mut EvolvingScopeState,
         point: &EvolvingFlowPoint,
         _saved: StoragePointId,
         event: EvolvingFlowEvent| {
            if let EvolvingFlowEvent::Action(action) = event {
                if action.kind == ActionKind::Destroy && action.ty == scalar {
                    destroys.push((point.clone(), action));
                }
            }
            Ok(())
        },
    );
    let proof = runner.run(&mut engine, &code, entry.state).unwrap();
    drop(runner);
    let resources = proof.resources;
    assert!(!resources.points.is_empty());
    assert!(proof.guards.is_true(proof.continuing).unwrap());
    assert_eq!(destroys.len(), 2);
    assert!(matches!(
        destroys[0].0.mode,
        EvolvingFlowMode::Cancellation(_)
    ));
    assert_eq!(destroys[1].0.mode, EvolvingFlowMode::Running);
    assert_eq!(destroys[0].1.region, destroys[1].1.region);
    assert!(
        resources
            .points
            .iter()
            .any(|point| matches!(point.source.mode, EvolvingFlowMode::Cancellation(_)))
    );
}

#[test]
fn a_saved_call_keeps_both_return_origins_in_one_caller_binding_without_scalar_argument_copies() {
    let mut f = Fixture::new();
    let bit = f
        .types
        .intern(Type::Builtin(BuiltinTypeKind::Bool))
        .unwrap();
    let unit = f.types.intern(Type::Unit).unwrap();
    let scalar = f.scalar;
    let parameters = (0..3)
        .map(|index| EffectParameter {
            slot: SlotId(index),
            origin: LabelOrigin::Temporary(NodeId::new(30 + index)),
            ty: if index == 0 { bit } else { scalar },
            contract: ACQUIRE,
            descriptor: false,
        })
        .collect();
    let callee = code(
        &mut f,
        30,
        scalar,
        parameters,
        vec![
            block(
                vec![],
                Terminator::TestBoolean {
                    source: Place::whole(SlotId(0)),
                    yes: Edge::direct(BlockId(1)),
                    no: Edge::direct(BlockId(2)),
                },
            ),
            block(
                vec![acquire(3, 1)],
                Terminator::Exit {
                    unwind: 1,
                    value: Some(SlotId(3)),
                },
            ),
            block(
                vec![acquire(4, 2)],
                Terminator::Exit {
                    unwind: 1,
                    value: Some(SlotId(4)),
                },
            ),
        ],
    );
    let caller = code(
        &mut f,
        0,
        unit,
        vec![],
        vec![block(
            vec![
                fresh(0, bit),
                fresh(1, scalar),
                fresh(2, scalar),
                acquire(3, 0),
                acquire(4, 1),
                acquire(5, 2),
                FlowInstruction::Invoke {
                    callee: callee.key.clone(),
                    arguments: vec![
                        Place::whole(SlotId(3)),
                        Place::whole(SlotId(4)),
                        Place::whole(SlotId(5)),
                    ],
                    descriptor: None,
                    output: SlotId(6),
                    cleanup: vec![SlotId(3), SlotId(4), SlotId(5)],
                },
                FlowInstruction::Finalize(Place::whole(SlotId(6))),
            ],
            Terminator::Exit {
                unwind: 1,
                value: None,
            },
        )],
    );
    let mut effects = EffectTable::default();
    effects
        .entries
        .insert(callee.key.clone(), Arc::new(callee.clone()));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let entry = engine
        .body_entry_evolving(&caller, &ShapeTable::default())
        .unwrap();
    let activation = entry.state.activation();
    let mut copies = 0;
    let mut returns = vec![];
    let mut before_finalization = None;
    let mut runner = EvolvingFlowRunner::new(
        &effects,
        |_engine: &Engine<'_>,
         _state: &mut EvolvingScopeState,
         point: &EvolvingFlowPoint,
         saved: StoragePointId,
         event: EvolvingFlowEvent| {
            match event {
                EvolvingFlowEvent::Action(action) if action.kind == ActionKind::Copy => copies += 1,
                EvolvingFlowEvent::Return(returned) if point.body == callee.key => {
                    returns.push(returned)
                }
                EvolvingFlowEvent::Before
                    if point.body == caller.key && point.instruction == Some(7) =>
                {
                    before_finalization = Some(saved)
                }
                _ => {}
            }
            Ok(())
        },
    );
    let proof = runner.run(&mut engine, &caller, entry.state).unwrap();
    drop(runner);
    assert_eq!(copies, 0);
    assert_eq!(returns.len(), 2);
    assert!(
        !proof
            .guards
            .compatible(returns[0].point.when, returns[1].point.when)
            .unwrap()
    );
    let resources = proof.resources;
    let point = before_finalization.unwrap();
    let all = resources.guards.truth();
    let outputs = resources
        .slots
        .at(&resources.guards, &(activation, SlotId(6)), point, all)
        .unwrap();
    assert_eq!(outputs.len(), 2);
    for (guard, value) in outputs {
        let SavedSlotValue::Owned(position) = value else {
            panic!("owned return")
        };
        assert_eq!(
            resources
                .predecessor
                .at(&resources.guards, position, point, guard)
                .unwrap()
                .len(),
            1
        );
    }
    for slot in [3, 4, 5] {
        assert!(
            resources
                .slots
                .at(&resources.guards, &(activation, SlotId(slot)), point, all)
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn guarded_body_recorder_publishes_ordered_effects_and_saved_operand_resources() {
    let mut f = Fixture::new();
    let (code, shapes) = choice(&mut f, false);
    let effects = EffectTable::default();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let entry = engine.body_entry_evolving(&code, &shapes).unwrap();
    let namespace = entry.state.activation();
    let body = GuardedBodyProof::run(&mut engine, &effects, &code, entry).unwrap();
    assert_eq!(body.visited, 9);
    let guards = &body.resources.guards;
    let restore = body
        .events
        .iter()
        .filter_map(|event| match &event.witness {
            GuardedWitness::Action(action)
                if action.kind == ActionKind::Restore
                    && body.resources.points[event.point.ordinal()].source.block == BlockId(3)
                    && body.resources.points[event.point.ordinal()]
                        .source
                        .instruction
                        == Some(0) =>
            {
                Some(action)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(restore.len(), 2);
    assert!(!guards.compatible(restore[0].when, restore[1].when).unwrap());
    for action in restore {
        assert_eq!(action.position.len(), 1);
        assert_eq!(action.related.len(), 1);
        assert!(guards.implies(action.position[0].0, action.when).unwrap());
    }
    let joined = body
        .events
        .iter()
        .find(|event| {
            let point = &body.resources.points[event.point.ordinal()].source;
            point.block == BlockId(3)
                && point.instruction == Some(0)
                && matches!(
                    event.witness,
                    GuardedWitness::Flow(EvolvingFlowEvent::Before)
                )
        })
        .unwrap();
    let positions = body
        .resources
        .place_at(
            namespace,
            &Place::whole(SlotId(3)),
            joined.point,
            guards.truth(),
        )
        .unwrap();
    assert_eq!(positions.len(), 2);
    let returns = body
        .events
        .iter()
        .filter(|event| matches!(event.witness, GuardedWitness::Return { .. }))
        .count();
    assert_eq!(returns, 1);
    assert!(guards.is_true(body.continuing).unwrap());
    let witnessed_actions = body
        .steps
        .iter()
        .flat_map(|step| step.actions.iter().copied())
        .collect::<std::collections::BTreeSet<_>>();
    let action_indices = body
        .events
        .iter()
        .enumerate()
        .filter_map(|(index, event)| {
            matches!(event.witness, GuardedWitness::Action(_)).then_some(index)
        })
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(witnessed_actions, action_indices);
    assert_eq!(
        body.steps
            .iter()
            .map(|step| step.actions.len())
            .sum::<usize>(),
        action_indices.len()
    );
    for step in &body.steps {
        let before = &body.resources.points[step.before.ordinal()].source;
        assert_eq!(before, &step.source);
        for &index in &step.actions {
            let action = &body.resources.points[body.events[index].point.ordinal()].source;
            assert_eq!(action.body, step.source.body);
            assert_eq!(action.block, step.source.block);
            assert_eq!(action.instruction, step.source.instruction);
            assert_eq!(action.calls, step.source.calls);
            assert_eq!(action.mode, step.source.mode);
        }
    }
}

#[test]
fn cleanup_during_opening_cannot_release_the_pending_execution_descriptor() {
    let mut f = Fixture::new();
    let unit = f.types.intern(Type::Unit).unwrap();
    let tuple = f.tuple;
    let scalar = f.scalar;
    let clean = code(
        &mut f,
        30,
        unit,
        vec![EffectParameter {
            slot: SlotId(0),
            origin: LabelOrigin::Temporary(NodeId::new(30)),
            ty: tuple,
            contract: ACQUIRE,
            descriptor: false,
        }],
        vec![block(
            vec![],
            Terminator::Exit {
                unwind: 1,
                value: None,
            },
        )],
    );
    let target = code(
        &mut f,
        40,
        unit,
        (0..2)
            .map(|index| EffectParameter {
                slot: SlotId(index),
                origin: LabelOrigin::Temporary(NodeId::new(40 + index)),
                ty: scalar,
                contract: ACQUIRE,
                descriptor: false,
            })
            .collect(),
        vec![block(
            vec![],
            Terminator::Exit {
                unwind: 1,
                value: None,
            },
        )],
    );
    let mut main = code(
        &mut f,
        0,
        unit,
        vec![],
        vec![block(
            vec![
                fresh(0, scalar),
                fresh(1, scalar),
                FlowInstruction::Capture {
                    ty: tuple,
                    operands: vec![Place::whole(SlotId(0)), Place::whole(SlotId(1))],
                    output: SlotId(2),
                    origin: LabelOrigin::Temporary(NodeId::new(2)),
                },
                FlowInstruction::OpenCapture {
                    source: Place::whole(SlotId(2)),
                    outputs: vec![SlotId(3), SlotId(4)],
                    origin: LabelOrigin::Temporary(NodeId::new(3)),
                },
                FlowInstruction::Invoke {
                    callee: target.key.clone(),
                    arguments: vec![Place::whole(SlotId(3)), Place::whole(SlotId(4))],
                    descriptor: None,
                    output: SlotId(5),
                    cleanup: vec![SlotId(3), SlotId(4)],
                },
            ],
            Terminator::Exit {
                unwind: 1,
                value: None,
            },
        )],
    );
    // OpenCapture and its Invoke are two primitives lowered from one await
    // expression, retaining that same original invocation NodeId.
    main.graph.blocks[0].instructions[4].node = main.graph.blocks[0].instructions[3].node;
    let mut effects = EffectTable::default();
    effects.cleanups.insert(tuple, clean.key.clone());
    effects
        .entries
        .insert(clean.key.clone(), Arc::new(clean.clone()));
    effects.entries.insert(target.key.clone(), Arc::new(target));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let entry = engine
        .body_entry_evolving(&main, &ShapeTable::default())
        .unwrap();
    let body = GuardedBodyProof::run(&mut engine, &effects, &main, entry).unwrap();
    let body = crate::backend::operands::prepare_proof(
        &body, &main, engine.ids, engine.types, &effects);
    let descriptor = &body.descriptors[0];
    assert_eq!(descriptor.releases.len(), 1);
    assert_eq!(body.cleanups.len(), 1);
    let cleanup = &body.cleanups[0];
    assert_eq!(cleanup.key, clean.key);
    assert!(
        body.resources
            .guards
            .is_true(cleanup.completed.unwrap().0)
            .unwrap()
    );
    let operands = cleanup.operands.as_ref().unwrap();
    assert_eq!(operands.len(), 1);
    assert_eq!(operands[0].value.1, Place::whole(SlotId(2)));
    let release = &body.resources.points[descriptor.releases[0].1.ordinal()].source;
    assert_eq!(release.instruction, Some(4));
    let cleaned = body
        .events
        .iter()
        .find(|event| {
            matches!(&event.witness,
        GuardedWitness::Flow(EvolvingFlowEvent::CallEnd { key, .. }) if key == &clean.key)
        })
        .unwrap();
    let query = crate::ownership::guarded_lifetimes::GuardedLifetimes::new(&body);
    assert!(
        query
            .may_live(
                descriptor.storage[0].1,
                cleaned.point,
                body.resources.guards.truth()
            )
            .unwrap()
    );
}
