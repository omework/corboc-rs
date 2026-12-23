use super::*;

fn four() -> (Harness, ConditionalStates, [LabelId; 6]) {
    let mut h = Harness::new();
    let a = h.create(h.text);
    let b = h.create(h.text);
    let c = h.create(h.text);
    let d = h.create(h.text);
    let x = h.label();
    let y = h.label();
    let labels = [a, b, c, d, x, y];
    let inputs = labels[..4]
        .iter()
        .map(|label| h.state.lookup(*label).unwrap().address)
        .collect::<Vec<_>>();
    let mut states = vec![];
    for (left, right) in [(a, c), (a, d), (b, c), (b, d)] {
        let mut path = h.state.clone();
        let mut engine = Engine::new(&mut h.ids, &h.symbols, &h.types);
        for (source, destination) in [(left, x), (right, y)] {
            engine
                .apply(
                    &mut path,
                    &Operation::Transfer {
                        source: Region::whole(source),
                        destination,
                        contract: TEMP,
                    },
                )
                .unwrap();
        }
        let mut state = FlowState::new(path);
        state.bindings = labels
            .iter()
            .enumerate()
            .map(|(i, &label)| (SlotId(i), label))
            .collect();
        state.inputs = inputs.clone().into();
        states.push(state);
    }
    let conditional = ConditionalStates::from_states(&states).unwrap();
    for (case, state) in states.iter().enumerate() {
        assert_eq!(&conditional.case(case).unwrap(), state);
    }
    (h, conditional, labels)
}
fn availability(state: &ConditionalStates, slot: usize) -> &CanBe<Availability> {
    &state
        .position(&Place::whole(SlotId(slot)))
        .unwrap()
        .availability
}
fn targets(state: &ConditionalStates, slot: usize) -> &CanBe<Option<RestitutionTarget>> {
    let acquisition = state
        .position(&Place::whole(SlotId(slot)))
        .unwrap()
        .acquisition
        .unwrap();
    &state.acquisitions()[acquisition].predecessor
}

#[test]
fn mixed_availability_keeps_shared_acquisition_correlations_and_exact_targets() {
    let (h, state, [a, b, c, d, _, _]) = four();
    assert!(availability(&state, 0).as_known().is_none());
    assert!(!availability(&state, 0).all(|s| *s == Availability::Transferred));
    assert_eq!(
        availability(&state, 4).as_known(),
        Some(&Availability::Available)
    );
    assert_eq!(
        availability(&state, 5).as_known(),
        Some(&Availability::Available)
    );
    assert_eq!(targets(&state, 4).node_count(), 3);
    assert_eq!(targets(&state, 5).node_count(), 3);
    let exclusivity = availability(&state, 0)
        .zip(availability(&state, 1), |a, b| {
            matches!(
                (a, b),
                (Availability::Available, Availability::Transferred)
                    | (Availability::Transferred, Availability::Available)
            )
        })
        .unwrap();
    assert!(exclusivity.all(|valid| *valid));
    for (case, (left, right)) in [(a, c), (a, d), (b, c), (b, d)].into_iter().enumerate() {
        let condition = state.domain().condition(case).unwrap();
        for (slot, label) in [(4, left), (5, right)] {
            let expected = h
                .state
                .lookup(label)
                .unwrap()
                .owners
                .unwrap()
                .stack
                .active()
                .unwrap()
                .position();
            assert_eq!(
                targets(&state, slot)
                    .evaluate(&condition)
                    .unwrap()
                    .as_ref()
                    .unwrap()
                    .position,
                expected
            );
        }
    }
}

#[test]
fn ending_x_restitutes_its_selected_source_and_preserves_y_and_all_witnesses() {
    let (mut h, state, [_, _, _, _, x, y]) = four();
    let old_y = targets(&state, 5).clone();
    let mut engine = Engine::new(&mut h.ids, &h.symbols, &h.types);
    let (after, actions) = state
        .apply(
            &mut engine,
            &Operation::Finalize {
                source: Region::whole(x),
            },
            &ChoiceCondition::default(),
        )
        .unwrap();
    assert_eq!(after.domain().choices(), state.domain().choices());
    assert_eq!(
        availability(&after, 0).as_known(),
        Some(&Availability::Available)
    );
    assert_eq!(
        availability(&after, 1).as_known(),
        Some(&Availability::Available)
    );
    assert!(
        after
            .position(&Place::whole(SlotId(4)))
            .unwrap()
            .acquisition
            .is_none()
    );
    assert_eq!(targets(&after, 5), &old_y);
    assert!(actions.all(|transition| {
        transition
            .actions
            .iter()
            .any(|a| a.kind == ActionKind::Restore)
    }));
    for case in 0..4 {
        assert_eq!(after.case(case).unwrap().path.obligations().len(), 1);
        assert!(
            after
                .case(case)
                .unwrap()
                .evidence
                .actions
                .iter()
                .any(|a| a.kind == ActionKind::Restore)
        );
    }
    let (ended, _) = after
        .apply(
            &mut engine,
            &Operation::Finalize {
                source: Region::whole(y),
            },
            &ChoiceCondition::default(),
        )
        .unwrap();
    for slot in 0..4 {
        assert_eq!(
            availability(&ended, slot).as_known(),
            Some(&Availability::Available)
        );
    }
    for case in 0..4 {
        assert!(ended.case(case).unwrap().path.obligations().is_empty());
    }
    assert!(ended.acquisitions().is_empty());
    assert_eq!(state.case(0).unwrap().path.obligations().len(), 2);
}

#[test]
fn unconditional_access_rejects_mixed_availability_but_a_proved_condition_selects_available_arms() {
    let (mut h, state, [a, _, _, _, _, _]) = four();
    let saved = state.clone();
    let ids = format!("{:?}", h.ids);
    let mut engine = Engine::new(&mut h.ids, &h.symbols, &h.types);
    assert!(matches!(
        state.apply(
            &mut engine,
            &Operation::Access {
                source: Region::whole(a),
                write: false
            },
            &ChoiceCondition::default()
        ),
        Err(ValidationError::Inactive(_))
    ));
    assert_eq!(state, saved);
    assert_eq!(format!("{:?}", engine.ids), ids);
    let g_false = ChoiceCondition::branch(state.domain().choices()[0], false);
    let (selected, _) = state
        .apply(
            &mut engine,
            &Operation::Access {
                source: Region::whole(a),
                write: false,
            },
            &g_false,
        )
        .unwrap();
    assert_eq!(selected.domain().case_count(), 2);
    assert_eq!(selected.domain().choices(), state.domain().choices());
    assert_eq!(
        availability(&selected, 0).as_known(),
        Some(&Availability::Available)
    );
    for case in 0..2 {
        assert!(
            selected
                .case(case)
                .unwrap()
                .effects
                .reads
                .contains(&InputRegion {
                    parameter: 0,
                    path: vec![]
                })
        );
    }
}

#[test]
fn one_failed_case_rolls_back_successful_predecessor_cases_and_fresh_identity_allocations() {
    let mut h = Harness::new();
    let destination = h.label();
    let empty = FlowState::new(h.state.clone());
    let mut occupied = empty.clone();
    Engine::new(&mut h.ids, &h.symbols, &h.types)
        .apply(
            &mut occupied.path,
            &Operation::Create {
                destination,
                shape: ValueShape::leaf(h.scalar),
            },
        )
        .unwrap();
    let cases = ConditionalStates::from_states(&[empty, occupied]).unwrap();
    let saved = cases.clone();
    let ids = format!("{:?}", h.ids);
    let result = cases.apply(
        &mut Engine::new(&mut h.ids, &h.symbols, &h.types),
        &Operation::Create {
            destination,
            shape: ValueShape::leaf(h.scalar),
        },
        &ChoiceCondition::default(),
    );
    assert!(result.is_err());
    assert_eq!(cases, saved);
    assert_eq!(format!("{:?}", h.ids), ids);
}

#[test]
fn boolean_copy_snapshots_keep_value_correlations_but_writing_original_detaches_storage() {
    let mut h = Harness::new();
    let boolean = h
        .types
        .intern(Type::Builtin(BuiltinTypeKind::Bool))
        .unwrap();
    let original = h.create(boolean);
    let address = h.state.lookup(original).unwrap().address;
    let mut state = FlowState::new(h.state.clone());
    state.bindings.insert(SlotId(0), original);
    state.inputs.push(address);
    let located = |node, instruction| LocatedInstruction {
        node: NodeId::new(node),
        instruction,
    };
    let graph = FlowGraph {
        entry: BlockId(0),
        blocks: vec![FlowBlock {
            instructions: vec![
                located(
                    1,
                    FlowInstruction::Bind {
                        slot: SlotId(1),
                        origin: LabelOrigin::Temporary(NodeId::new(1)),
                        value: ValueInit::Copy(Place::whole(SlotId(0))),
                    },
                ),
                located(
                    2,
                    FlowInstruction::Bind {
                        slot: SlotId(2),
                        origin: LabelOrigin::Temporary(NodeId::new(2)),
                        value: ValueInit::Copy(Place::whole(SlotId(1))),
                    },
                ),
                located(
                    3,
                    FlowInstruction::Bind {
                        slot: SlotId(3),
                        origin: LabelOrigin::Temporary(NodeId::new(3)),
                        value: ValueInit::Boolean(ValueShape::leaf(boolean), false),
                    },
                ),
                located(
                    4,
                    FlowInstruction::Write {
                        target: Place::whole(SlotId(0)),
                        source: Place::whole(SlotId(3)),
                    },
                ),
                located(
                    5,
                    FlowInstruction::RestrictBoolean {
                        source: Place::whole(SlotId(1)),
                        value: true,
                    },
                ),
                located(6, FlowInstruction::Finalize(Place::whole(SlotId(1)))),
                located(
                    7,
                    FlowInstruction::RestrictBoolean {
                        source: Place::whole(SlotId(2)),
                        value: true,
                    },
                ),
            ],
            terminator: Terminator::Exit {
                unwind: 0,
                value: None,
            },
        }],
    };
    let result = FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types))
        .run(&graph, state)
        .unwrap();
    let exit = &result.exits[0];
    let copy = exit
        .state
        .path
        .lookup(exit.state.bindings[&SlotId(2)])
        .unwrap()
        .address;
    assert_ne!(copy, address);
    assert_eq!(exit.state.booleans[&address], 1);
    assert_eq!(exit.state.booleans[&copy], 2);
    assert!(exit.state.path.obligations().is_empty());
    assert_eq!(exit.state.effects.writes.len(), 1);
    assert!(
        exit.evidence
            .actions
            .iter()
            .any(|a| a.kind == ActionKind::Copy && a.copied_from == Some(address))
    );
}
