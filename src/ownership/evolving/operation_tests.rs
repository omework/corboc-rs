use super::*;

#[test]
fn destroy_cannot_erase_a_loan_while_finalize_restitutes_it() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    let holder = position(&f.acquire(Region::whole(a), b, ACQUIRE));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(matches!(
        engine.begin_operation_evolving(
            &mut f.state,
            &Operation::Destroy {
                source: Region::whole(b)
            }
        ),
        Err(ValidationError::ExistingObligation(_))
    ));
    assert_eq!(
        f.predecessor(&holder).as_known(),
        Some(&ConditionalTop::Owner(original.clone()))
    );
    let finished = f.operation(&Operation::Finalize {
        source: Region::whole(b),
    });
    assert_eq!(
        finished.actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![ActionKind::Restore]
    );
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn internal_replacement_moves_an_evaluated_named_loan_without_copying_or_retaining_it() {
    let mut f = Fixture::new();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    let shape = ValueShape {
        ty: f.tuple,
        children: BTreeMap::from([
            (Component::Index(0), ValueShape::leaf(f.scalar)),
            (Component::Index(1), ValueShape::leaf(f.scalar)),
        ]),
        opaque: false,
    };
    let root = f.birth(a, &shape);
    let original = f.birth(b, &ValueShape::leaf(f.scalar));
    f.acquire(Region::whole(b), c, ACQUIRE);
    let result = f.operation(&Operation::Replace {
        target: Region::whole(a).component(Component::Index(0)),
        source: Region::whole(c),
    });
    let mut field = root.clone();
    field.path.push(Component::Index(0));
    assert_eq!(position(&result), field);
    assert_eq!(
        f.predecessor(&field).as_known(),
        Some(&ConditionalTop::Owner(original.clone()))
    );
    assert!(
        result
            .actions
            .iter()
            .all(|a| !matches!(a.kind, ActionKind::Copy | ActionKind::Retain))
    );
    assert!(matches!(
        f.state.binding(c).unwrap().as_known(),
        Some(EncounteredBinding::Consumed)
    ));
    f.operation(&Operation::Finalize {
        source: Region::whole(a),
    });
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn the_operation_cursor_exposes_cleanup_instead_of_exploring_it_in_a_cloned_state() {
    let mut f = Fixture::new();
    let a = f.label(0);
    let ty = f.tuple;
    f.birth(a, &ValueShape::leaf(ty));
    let effects = finalization_tests::cleanup(&mut f, ty);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_operation_evolving(
            &mut f.state,
            &Operation::Finalize {
                source: Region::whole(a),
            },
        )
        .unwrap();
    assert!(matches!(
        cursor.next(&mut engine, &mut f.state, &effects).unwrap(),
        OperationEvent::Effect(FinalizationEvent::Action(EvolvingAction {
            kind: ActionKind::Clean,
            ..
        }))
    ));
    let OperationEvent::Effect(FinalizationEvent::Clean { when, .. }) =
        cursor.next(&mut engine, &mut f.state, &effects).unwrap()
    else {
        panic!("missing callback")
    };
    assert!(cursor.next(&mut engine, &mut f.state, &effects).is_err());
    cursor.resume(&mut f.state, when).unwrap();
    assert!(matches!(
        cursor.next(&mut engine, &mut f.state, &effects).unwrap(),
        OperationEvent::Effect(FinalizationEvent::Action(EvolvingAction {
            kind: ActionKind::Destroy,
            ..
        }))
    ));
    assert!(matches!(
        cursor.next(&mut engine, &mut f.state, &effects).unwrap(),
        OperationEvent::Done { .. }
    ));
    assert!(cursor.next(&mut engine, &mut f.state, &effects).is_err());
    assert!(cursor.resume(&mut f.state, when).is_err());
}

#[test]
fn scope_entry_uses_the_instruction_continuation_instead_of_an_environment_checkpoint() {
    let mut f = Fixture::new();
    let child = f.symbols.create_scope(f.state.scope()).unwrap();
    f.state.set_cursor(InstructionCursor {
        block: BlockId(3),
        instruction: 5,
    });
    f.operation(&Operation::EnterScope(child));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut exit = engine.begin_scope_exit_evolving(&mut f.state, &[]).unwrap();
    assert!(matches!(
        exit.next(&mut engine, &mut f.state, &EffectTable::default())
            .unwrap(),
        SettlementEvent::Done { .. }
    ));
    assert_eq!(
        f.state.cursor(),
        &InstructionCursor {
            block: BlockId(3),
            instruction: 6
        }
    );
}
