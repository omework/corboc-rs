use super::*;

fn drain(f: &mut Fixture, instruction: FlowInstruction) -> Vec<EvolvingAction> {
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_ending_instruction_evolving(&mut f.state, &instruction)
        .unwrap()
        .unwrap();
    let mut actions = vec![];
    loop {
        match cursor
            .next(&mut engine, &mut f.state, &EffectTable::default())
            .unwrap()
        {
            EndingInstructionEvent::Effect(FinalizationEvent::Action(action)) => {
                actions.push(action)
            }
            EndingInstructionEvent::Done { continuing } => {
                assert_eq!(continuing, f.state.reachable());
                assert!(
                    cursor
                        .next(&mut engine, &mut f.state, &EffectTable::default())
                        .is_err()
                );
                return actions;
            }
            event => panic!("effect must run: {event:?}"),
        }
    }
}

#[test]
fn finish_includes_a_masked_slot_and_rebases_its_surviving_holder() {
    let mut f = Fixture::new();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    let middle = position(&f.acquire(Region::whole(a), b, ACQUIRE));
    let output = position(&f.acquire(Region::whole(b), c, ACQUIRE));
    f.state.bind_slot(SlotId(0), Some(b)).unwrap();
    f.state.bind_slot(SlotId(1), Some(c)).unwrap();
    let actions = drain(
        &mut f,
        FlowInstruction::Finish {
            slots: vec![SlotId(0)],
            survivors: vec![Place::whole(SlotId(1))],
        },
    );
    assert_eq!(
        actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![ActionKind::Rebase]
    );
    assert_eq!(
        f.predecessor(&output).as_known(),
        Some(&ConditionalTop::Owner(original.clone()))
    );
    assert_eq!(f.available(&middle), f.state.guards.falsehood());
    assert_eq!(
        f.state.slot(SlotId(0)).unwrap().as_known(),
        Some(&SlotValue::Vacant)
    );
    f.restore(Region::whole(c));
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn finish_clears_a_slot_only_where_the_instruction_runs() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let pa = f.birth(a, &ValueShape::leaf(f.scalar));
    let pb = f.birth(b, &ValueShape::leaf(f.scalar));
    let g = f.state.guards.new_predicate();
    let other = f.state.guards.not(g).unwrap();
    f.state.set_reachable(g).unwrap();
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    f.state.set_reachable(other).unwrap();
    f.state.bind_slot(SlotId(0), Some(b)).unwrap();
    f.state.set_reachable(g).unwrap();
    drain(
        &mut f,
        FlowInstruction::Finish {
            slots: vec![SlotId(0)],
            survivors: vec![],
        },
    );
    assert_eq!(f.available(&pa), other);
    f.state.set_reachable(other).unwrap();
    assert_eq!(f.available(&pb), f.state.guards.truth());
    let values = f.state.slot(SlotId(0)).unwrap().clone();
    assert_eq!(
        values.guarded_values(&mut f.state.guards, other).unwrap(),
        vec![(other, &SlotValue::Owned(b))]
    );
}

#[test]
fn a_cleanup_request_cannot_be_silently_finished_or_resumed_in_another_scope() {
    let mut f = Fixture::new();
    let a = f.label(0);
    let ty = f.tuple;
    f.birth(a, &ValueShape::leaf(ty));
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    let effects = super::finalization_tests::cleanup(&mut f, ty);
    let child = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_ending_instruction_evolving(
            &mut f.state,
            &FlowInstruction::Finalize(Place::whole(SlotId(0))),
        )
        .unwrap()
        .unwrap();
    assert!(matches!(
        cursor.next(&mut engine, &mut f.state, &effects).unwrap(),
        EndingInstructionEvent::Effect(FinalizationEvent::Action(_))
    ));
    let EndingInstructionEvent::Effect(FinalizationEvent::Clean { when, .. }) =
        cursor.next(&mut engine, &mut f.state, &effects).unwrap()
    else {
        panic!("clean required")
    };
    assert!(cursor.next(&mut engine, &mut f.state, &effects).is_err());
    f.state
        .enter_scope(&f.symbols, child, f.state.cursor().clone())
        .unwrap();
    assert!(cursor.resume(&mut f.state, when).is_err());
    f.state.finish_child(&Default::default(), when).unwrap();
    cursor.resume(&mut f.state, when).unwrap();
    assert!(matches!(
        cursor.next(&mut engine, &mut f.state, &effects).unwrap(),
        EndingInstructionEvent::Effect(FinalizationEvent::Action(EvolvingAction {
            kind: ActionKind::Destroy,
            ..
        }))
    ));
    assert!(matches!(
        cursor.next(&mut engine, &mut f.state, &effects).unwrap(),
        EndingInstructionEvent::Done { .. }
    ));
    assert_eq!(
        f.state.slot(SlotId(0)).unwrap().as_known(),
        Some(&SlotValue::Vacant)
    );
}
