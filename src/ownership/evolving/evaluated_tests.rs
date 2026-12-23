use super::*;

fn sequence(f: &mut Fixture, n: usize) -> (LabelId, OwnershipPosition) {
    let ty = f.types.intern(Type::Sequence(f.scalar)).unwrap();
    let label = f.label(n);
    let position = f.birth(label, &ValueShape::leaf(ty));
    (label, position)
}
#[test]
fn a_receiver_is_consumed_only_on_its_selected_guard() {
    let mut f = Fixture::new();
    let (a, _) = sequence(&mut f, 0);
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    let source = Place::whole(SlotId(0));
    let node = NodeId::new(1);
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .capture_receiver_evolving(&mut f.state, &source, node)
        .unwrap();
    let g = f.state.guards.new_predicate();
    let opposite = f.state.guards.not(g).unwrap();
    f.state.set_reachable(g).unwrap();
    assert_eq!(
        engine
            .take_receiver_evolving(&mut f.state, &source, node)
            .unwrap()
            .when,
        g
    );
    assert!(
        engine
            .take_receiver_evolving(&mut f.state, &source, node)
            .is_err()
    );
    f.state.set_reachable(opposite).unwrap();
    assert_eq!(
        engine
            .take_receiver_evolving(&mut f.state, &source, node)
            .unwrap()
            .when,
        opposite
    );
    let all = f.state.guards.truth();
    f.state.set_reachable(all).unwrap();
    assert!(
        engine
            .take_receiver_evolving(&mut f.state, &source, node)
            .is_err()
    );
    engine
        .capture_receiver_evolving(&mut f.state, &source, node)
        .unwrap();
}

#[test]
fn receiver_slot_rebinding_is_rejected_without_consuming_the_saved_operand() {
    let mut f = Fixture::new();
    let (a, _) = sequence(&mut f, 0);
    let (b, _) = sequence(&mut f, 1);
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    let source = Place::whole(SlotId(0));
    let node = NodeId::new(2);
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .capture_receiver_evolving(&mut f.state, &source, node)
        .unwrap();
    f.state.bind_slot(SlotId(0), Some(b)).unwrap();
    f.state.take_changed_resources().unwrap();
    assert!(matches!(
        engine.take_receiver_evolving(&mut f.state, &source, node),
        Err(ValidationError::Inactive(_))
    ));
    assert!(f.state.take_changed_resources().unwrap().is_empty());
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    engine
        .take_receiver_evolving(&mut f.state, &source, node)
        .unwrap();
}

#[test]
fn a_component_receivers_logical_position_cannot_hide_replaced_payload_storage() {
    let mut f = Fixture::new();
    let seq = f.types.intern(Type::Sequence(f.scalar)).unwrap();
    let tuple = f.types.intern(Type::Tuple(vec![seq, f.scalar])).unwrap();
    let a = f.label(0);
    f.birth(
        a,
        &ValueShape {
            ty: tuple,
            children: BTreeMap::from([
                (Component::Index(0), ValueShape::leaf(seq)),
                (Component::Index(1), ValueShape::leaf(f.scalar)),
            ]),
            opaque: false,
        },
    );
    let (b, _) = sequence(&mut f, 1);
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    let source = Place::whole(SlotId(0)).component(Component::Index(0));
    let node = NodeId::new(3);
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let captured = engine
        .capture_receiver_evolving(&mut f.state, &source, node)
        .unwrap();
    f.operation(&Operation::Replace {
        target: Region::whole(a).component(Component::Index(0)),
        source: Region::whole(b),
    });
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let current = engine
        .resolve_evolving_parent(
            &mut f.state,
            &Region::whole(a).component(Component::Index(0)),
        )
        .unwrap();
    assert_eq!(current, captured.positions);
    assert!(matches!(
        engine.take_receiver_evolving(&mut f.state, &source, node),
        Err(ValidationError::Inactive(_))
    ));
}

#[test]
fn consumption_in_a_child_scope_cannot_reveal_the_parents_old_capture() {
    let mut f = Fixture::new();
    let (a, _) = sequence(&mut f, 0);
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    let source = Place::whole(SlotId(0));
    let node = NodeId::new(4);
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .capture_receiver_evolving(&mut f.state, &source, node)
        .unwrap();
    let child = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    f.state
        .enter_scope(&f.symbols, child, f.state.cursor().clone())
        .unwrap();
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .take_receiver_evolving(&mut f.state, &source, node)
        .unwrap();
    let all = f.state.guards.truth();
    f.state.finish_child(&Default::default(), all).unwrap();
    assert!(
        engine
            .take_receiver_evolving(&mut f.state, &source, node)
            .is_err()
    );
}

#[test]
fn call_boundaries_isolate_captures_and_a_failed_transaction_leaves_none() {
    let mut f = Fixture::new();
    let (a, _) = sequence(&mut f, 0);
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    let source = Place::whole(SlotId(0));
    let node = NodeId::new(5);
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    f.state.take_changed_resources().unwrap();
    let failed: Result<(), ValidationError> = f.state.transaction(|state| {
        engine.capture_receiver_evolving(state, &source, node)?;
        Err(ValidationError::UnresolvedExit)
    });
    assert!(failed.is_err());
    assert!(f.state.evaluated_receiver(node).is_none());
    assert!(f.state.take_changed_resources().unwrap().is_empty());
    let receiver = engine
        .capture_receiver_evolving(&mut f.state, &source, node)
        .unwrap();
    let callee = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    f.state
        .enter_call_scope(&f.symbols, callee, f.state.cursor().clone())
        .unwrap();
    assert!(f.state.evaluated_receiver(node).is_none());
    let all = f.state.guards.truth();
    f.state.finish_child(&Default::default(), all).unwrap();
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert_eq!(
        engine
            .take_receiver_evolving(&mut f.state, &source, node)
            .unwrap(),
        receiver
    );
}
