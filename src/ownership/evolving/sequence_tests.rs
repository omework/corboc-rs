use super::*;

fn sequence(f: &mut Fixture) -> (LabelId, OwnershipPosition) {
    let ty = f.types.intern(Type::Sequence(f.scalar)).unwrap();
    let label = f.label(50);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let made = engine
        .create_evolving(&mut f.state, label, &ValueShape::leaf(ty), true)
        .unwrap();
    engine
        .initialize_sequence_evolving(&mut f.state, &Region::whole(label))
        .unwrap();
    (label, position(&made))
}
fn push(f: &mut Fixture, receiver: LabelId, item: LabelId) -> EvolvingTransition {
    let selection = f.ids.fresh_selection(NodeId::new(1));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_insertion_evolving(
            &mut f.state,
            &Region::whole(receiver),
            &Region::whole(item),
            selection,
        )
        .unwrap();
    let mut actions = vec![];
    loop {
        match cursor
            .next(&mut engine, &mut f.state, &EffectTable::default())
            .unwrap()
        {
            InsertionEvent::Effect(FinalizationEvent::Action(action)) => actions.push(action),
            InsertionEvent::Done { value, .. } => return EvolvingTransition { value, actions },
            event => panic!("a callback must not be skipped: {event:?}"),
        }
    }
}

#[test]
fn retained_scalar_arguments_are_copied_into_cells_and_finalized_before_attachment() {
    let mut f = Fixture::new();
    let (receiver, root) = sequence(&mut f);
    let item = f.label(1);
    let source = f.birth(item, &ValueShape::leaf(f.scalar));
    let inserted = push(&mut f, receiver, item);
    let cell = position(&inserted);
    let storage = f.state.structural(&cell, StructuralField::Storage);
    assert_ne!(
        storage.as_known(),
        Some(&StructuralValue::Storage(Some(source.address)))
    );
    assert_eq!(
        f.predecessor(&cell).as_known(),
        Some(&ConditionalTop::Empty)
    );
    assert_eq!(
        inserted.actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![
            ActionKind::Retain,
            ActionKind::Read,
            ActionKind::Copy,
            ActionKind::Clean,
            ActionKind::Destroy,
            ActionKind::Move,
            ActionKind::Mutate
        ]
    );
    assert_eq!(
        f.state
            .structural(&root, StructuralField::InitializedElements)
            .as_known(),
        Some(&StructuralValue::Count(Some(1)))
    );
    assert_eq!(
        f.state
            .structural(&root, StructuralField::IncomingElements)
            .as_known(),
        Some(&StructuralValue::Count(Some(0)))
    );
    assert_eq!(f.available(&source), f.state.guards.falsehood());
}

#[test]
fn independent_conditional_pushes_share_length_and_cell_facts_without_contents_worlds() {
    let mut f = Fixture::new();
    let (receiver, root) = sequence(&mut f);
    let [a, b] = [f.label(0), f.label(1)];
    f.birth(a, &ValueShape::leaf(f.scalar));
    f.birth(b, &ValueShape::leaf(f.scalar));
    let g = f.state.guards.new_predicate();
    let h = f.state.guards.new_predicate();
    f.state.set_reachable(g).unwrap();
    push(&mut f, receiver, a);
    f.state.set_reachable(h).unwrap();
    push(&mut f, receiver, b);
    let length = f
        .state
        .structural(&root, StructuralField::InitializedElements);
    let both = f.state.guards.and(g, h).unwrap();
    assert_eq!(
        length
            .predicate(&mut f.state.guards, |v| *v
                == StructuralValue::Count(Some(2)))
            .unwrap(),
        both
    );
    let either = f.state.guards.or(g, h).unwrap();
    let none = f.state.guards.not(either).unwrap();
    assert_eq!(
        length
            .predicate(&mut f.state.guards, |v| *v
                == StructuralValue::Count(Some(0)))
            .unwrap(),
        none
    );
    assert_eq!(
        f.state
            .structural_flag(&root, StructuralField::Child(Component::Index(0)))
            .unwrap(),
        either
    );
    assert_eq!(
        f.state
            .structural_flag(&root, StructuralField::Child(Component::Index(1)))
            .unwrap(),
        both
    );
    let always = f.state.guards.truth();
    f.state.set_reachable(always).unwrap();
    assert_eq!(f.available(&root), always);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_finalization_evolving(&mut f.state, &Region::whole(receiver))
        .unwrap();
    let mut destroyed = f.state.guards.falsehood();
    loop {
        match cursor
            .next(&mut engine, &mut f.state, &EffectTable::default())
            .unwrap()
        {
            FinalizationEvent::Action(action) => {
                if action.kind == ActionKind::Destroy {
                    let roots = action
                        .position
                        .predicate(&mut f.state.guards, |p| p.as_ref() == Some(&root))
                        .unwrap();
                    destroyed = f.state.guards.or(destroyed, roots).unwrap();
                }
            }
            FinalizationEvent::Done { continuing } => {
                assert_eq!(continuing, always);
                break;
            }
            event => panic!("unexpected callback {event:?}"),
        }
    }
    assert_eq!(destroyed, always);
}

#[test]
fn insertion_does_not_turn_an_existing_argument_loan_into_retain() {
    let mut f = Fixture::new();
    let (receiver, root) = sequence(&mut f);
    let [a, b] = [f.label(0), f.label(1)];
    f.birth(a, &ValueShape::leaf(f.scalar));
    let loan = position(&f.acquire(Region::whole(a), b, ACQUIRE));
    let selection = f.ids.fresh_selection(NodeId::new(0));
    let before = format!("{:?}", f.ids);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(matches!(
        engine.begin_insertion_evolving(
            &mut f.state,
            &Region::whole(receiver),
            &Region::whole(b),
            selection
        ),
        Err(ValidationError::ExistingObligation(_))
    ));
    assert_eq!(format!("{:?}", f.ids), before);
    assert_eq!(f.available(&loan), f.state.guards.truth());
    assert_eq!(
        f.state
            .structural(&root, StructuralField::InitializedElements)
            .as_known(),
        Some(&StructuralValue::Count(Some(0)))
    );
}

#[test]
fn retained_aggregate_items_keep_contained_debts_until_element_finalization() {
    let mut f = Fixture::new();
    let ty = f.types.intern(Type::Sequence(f.tuple)).unwrap();
    let [a, b, c, item, receiver] = [f.label(0), f.label(1), f.label(2), f.label(3), f.label(4)];
    let origin = f.birth(a, &ValueShape::leaf(f.scalar));
    f.acquire(Region::whole(a), b, ACQUIRE);
    f.birth(c, &ValueShape::leaf(f.scalar));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let original_item = position(
        &engine
            .compose_evolving(
                &mut f.state,
                item,
                f.tuple,
                &BTreeMap::from([
                    (Component::Index(0), Region::whole(b)),
                    (Component::Index(1), Region::whole(c)),
                ]),
            )
            .unwrap(),
    );
    engine
        .create_evolving(&mut f.state, receiver, &ValueShape::leaf(ty), true)
        .unwrap();
    engine
        .initialize_sequence_evolving(&mut f.state, &Region::whole(receiver))
        .unwrap();
    let inserted = push(&mut f, receiver, item);
    let cell = position(&inserted);
    assert_eq!(
        f.state
            .structural(&cell, StructuralField::Storage)
            .as_known(),
        Some(&StructuralValue::Storage(Some(original_item.address)))
    );
    let mut child = cell.clone();
    child.path.push(Component::Index(0));
    assert_eq!(
        f.predecessor(&child).as_known(),
        Some(&ConditionalTop::Owner(origin.clone()))
    );
    assert_eq!(f.available(&origin), f.state.guards.falsehood());
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_finalization_evolving(&mut f.state, &Region::whole(receiver))
        .unwrap();
    let mut restitutions = 0;
    loop {
        match cursor
            .next(&mut engine, &mut f.state, &EffectTable::default())
            .unwrap()
        {
            FinalizationEvent::Action(action) => {
                restitutions += usize::from(action.kind == ActionKind::Restore)
            }
            FinalizationEvent::Done { .. } => break,
            event => panic!("unexpected callback {event:?}"),
        }
    }
    assert_eq!(restitutions, 1);
    assert_eq!(f.available(&origin), f.state.guards.truth());
}

#[test]
fn a_narrowed_empty_interval_cannot_acquire_growth_authority_by_push() {
    let mut f = Fixture::new();
    let (receiver, root) = sequence(&mut f);
    let item = f.label(1);
    let source = f.birth(item, &ValueShape::leaf(f.scalar));
    let range = f.ids.fresh_selection(NodeId::new(0));
    let insertion = f.ids.fresh_selection(NodeId::new(1));
    let empty = ByteRange::new(0, 0).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .interval_evolving(&mut f.state, &Region::whole(receiver), empty, range)
        .unwrap();
    let before = format!("{:?}", engine.ids);
    assert!(matches!(
        engine.begin_insertion_evolving(
            &mut f.state,
            &Region::whole(receiver).component(Component::Interval(empty, range)),
            &Region::whole(item),
            insertion
        ),
        Err(ValidationError::Bounds(BoundsError::OutOfBounds))
    ));
    assert_eq!(format!("{:?}", f.ids), before);
    assert_eq!(f.available(&source), f.state.guards.truth());
    assert_eq!(f.available(&root), f.state.guards.truth());
}
