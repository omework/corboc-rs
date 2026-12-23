use super::*;

#[test]
fn observing_a_read_does_not_create_dirty_fields_or_instruction_state_records() {
    let mut f = Fixture::new();
    let mut positions = vec![];
    for i in 0..24 {
        let a = f.label(i);
        positions.push((a, f.birth(a, &ValueShape::leaf(f.scalar))));
    }
    f.state.take_changed_resources().unwrap();
    for (a, _) in &positions {
        f.operation(&Operation::Access {
            source: Region::whole(*a),
            write: false,
        });
    }
    assert!(f.state.take_changed_resources().unwrap().is_empty());
    let b = f.label(25);
    f.acquire(Region::whole(positions[0].0), b, ACQUIRE);
    let changed = f.state.take_changed_resources().unwrap();
    assert!(changed.contains(&ResourceChange::Binding(b)));
    assert!(changed.contains(&ResourceChange::Stack(StackRegion::whole(
        positions[0].1.address
    ))));
    for (a, p) in &positions[1..] {
        assert!(!changed.contains(&ResourceChange::Binding(*a)));
        assert!(!changed.contains(&ResourceChange::Position(p.clone())));
        assert!(!changed.contains(&ResourceChange::Stack(StackRegion::whole(p.address))));
    }
    assert!(f.state.take_changed_resources().unwrap().is_empty());
}

#[test]
fn a_committed_inner_operation_is_not_published_if_its_enclosing_primitive_fails() {
    let mut f = Fixture::new();
    let ty = f
        .types
        .intern(Type::Builtin(BuiltinTypeKind::Bool))
        .unwrap();
    let [a, b] = [f.label(0), f.label(1)];
    f.birth(a, &ValueShape::leaf(ty));
    f.state.take_changed_resources().unwrap();
    let predicates = f.state.value_predicates().len();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let result: Result<(), ValidationError> =
        engine.evolving_transaction(&mut f.state, |engine, state| {
            engine.create_evolving(state, b, &ValueShape::leaf(ty), false)?;
            engine.access_evolving(state, &Region::whole(a), true)?;
            assert_eq!(
                state.take_changed_resources(),
                Err(EvolvingError::UncommittedPrimitive)
            );
            Err(ValidationError::UnresolvedExit)
        });
    assert_eq!(result, Err(ValidationError::UnresolvedExit));
    assert!(f.state.binding(b).is_none());
    assert_eq!(f.state.value_predicates().len(), predicates);
    assert!(f.state.take_changed_resources().unwrap().is_empty());
    f.birth(b, &ValueShape::leaf(ty));
    let changed = f.state.take_changed_resources().unwrap();
    assert!(changed.contains(&ResourceChange::Binding(b)));
    assert!(!changed.contains(&ResourceChange::Binding(a)));
}

#[test]
fn an_inner_failure_does_not_discard_previously_committed_dirty_keys() {
    let mut f = Fixture::new();
    let a = f.label(0);
    f.birth(a, &ValueShape::leaf(f.scalar));
    let first = f.state.take_changed_resources().unwrap();
    f.state.bind_slot(SlotId(4), Some(a)).unwrap();
    let failed: Result<(), EvolvingError> = f.state.transaction(|state| {
        state.bind_slot(SlotId(5), Some(a))?;
        Err(EvolvingError::InvalidStructuralField)
    });
    assert!(failed.is_err());
    let changed = f.state.take_changed_resources().unwrap();
    assert_eq!(changed, [ResourceChange::Slot(SlotId(4))].into());
    assert!(first.contains(&ResourceChange::Binding(a)));
}

#[test]
fn scope_exit_marks_context_and_removed_local_resources_without_copying_the_parent() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    let child = f.symbols.create_scope(f.state.scope()).unwrap();
    f.state
        .enter_scope(&f.symbols, child, f.state.cursor().clone())
        .unwrap();
    let activation = f.state.activation();
    f.birth(b, &ValueShape::leaf(f.scalar));
    f.state.bind_slot(SlotId(7), Some(b)).unwrap();
    f.state.take_changed_resources().unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine.begin_scope_exit_evolving(&mut f.state, &[]).unwrap();
    loop {
        match cursor
            .next(&mut engine, &mut f.state, &EffectTable::default())
            .unwrap()
        {
            SettlementEvent::Effect(FinalizationEvent::Action(_)) => {}
            SettlementEvent::Done { .. } => break,
            event => panic!("a callback must be executed: {event:?}"),
        }
    }
    let changes = f.state.take_changed_resources().unwrap();
    assert!(changes.contains(&ResourceChange::CurrentScope));
    assert!(changes.contains(&ResourceChange::Activation(activation)));
    assert!(changes.contains(&ResourceChange::Binding(b)));
    assert!(changes.contains(&ResourceChange::Slot(SlotId(7))));
    assert!(!changes.contains(&ResourceChange::Binding(a)));
    assert!(!changes.contains(&ResourceChange::Position(original.clone())));
    assert!(f.state.binding(b).is_none());
    assert!(f.state.slot(SlotId(7)).is_none());
    assert_eq!(f.available(&original), f.state.guards.truth());
}
