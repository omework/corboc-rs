use super::*;

fn tuple_shape(f: &Fixture) -> ValueShape {
    ValueShape {
        ty: f.tuple,
        children: BTreeMap::from([
            (Component::Index(0), ValueShape::leaf(f.scalar)),
            (Component::Index(1), ValueShape::leaf(f.scalar)),
        ]),
        opaque: false,
    }
}
fn unpack(
    f: &mut Fixture,
    label: LabelId,
    destinations: BTreeMap<Component, LabelId>,
) -> EvolvingTransition {
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_unpack_evolving(&mut f.state, &Region::whole(label), &destinations)
        .unwrap();
    let mut actions = vec![];
    loop {
        match cursor
            .next(&mut engine, &mut f.state, &EffectTable::default())
            .unwrap()
        {
            UnpackEvent::Effect(FinalizationEvent::Action(action)) => actions.push(action),
            UnpackEvent::Done { value, .. } => return EvolvingTransition { value, actions },
            event => panic!("callback cannot be skipped: {event:?}"),
        }
    }
}

#[test]
fn consuming_a_wrapper_moves_selected_fields_and_finalizes_only_remaining_ones() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let wrapper = f.birth(a, &tuple_shape(&f));
    let mut selected = wrapper.clone();
    selected.path.push(Component::Index(0));
    let storage = f.state.structural(&selected, StructuralField::Storage);
    let result = unpack(&mut f, a, BTreeMap::from([(Component::Index(0), b)]));
    let output = position(&result);
    assert_eq!(
        f.state.structural(&output, StructuralField::Storage),
        storage
    );
    assert_eq!(
        f.predecessor(&output).as_known(),
        Some(&ConditionalTop::Empty)
    );
    assert!(matches!(
        f.state.binding(a).unwrap().as_known(),
        Some(EncounteredBinding::Ended)
    ));
    assert_eq!(
        result.actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![
            ActionKind::Clean,
            ActionKind::Move,
            ActionKind::Clean,
            ActionKind::Destroy,
            ActionKind::Destroy
        ]
    );
    assert!(!result.actions.iter().any(|a| a.kind == ActionKind::Destroy
        && a.position.as_known().unwrap().as_ref().unwrap().path == vec![Component::Index(0)]));
}

#[test]
fn unpacking_a_temporary_wrapper_keeps_field_loans_until_they_are_restituted() {
    let mut f = Fixture::new();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    let original = f.birth(a, &tuple_shape(&f));
    let borrowed = position(&f.acquire(Region::whole(a), b, ACQUIRE));
    let result = unpack(&mut f, b, BTreeMap::from([(Component::Index(0), c)]));
    let output = position(&result);
    let mut predecessor = borrowed.clone();
    predecessor.path.push(Component::Index(0));
    assert_eq!(
        f.predecessor(&output).as_known(),
        Some(&ConditionalTop::Owner(predecessor))
    );
    assert_eq!(
        result.actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![ActionKind::Acquire]
    );
    f.restore(Region::whole(c));
    assert_eq!(f.available(&borrowed), f.state.guards.truth());
    f.restore(Region::whole(b));
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn extracted_values_keep_their_existing_external_debts_after_the_wrapper_dies() {
    let mut f = Fixture::new();
    let [a, b, c, d, e] = [f.label(0), f.label(1), f.label(2), f.label(3), f.label(4)];
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    f.acquire(Region::whole(a), b, ACQUIRE);
    f.birth(c, &ValueShape::leaf(f.scalar));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .compose_evolving(
            &mut f.state,
            d,
            f.tuple,
            &BTreeMap::from([
                (Component::Index(0), Region::whole(b)),
                (Component::Index(1), Region::whole(c)),
            ]),
        )
        .unwrap();
    let output = position(&unpack(
        &mut f,
        d,
        BTreeMap::from([(Component::Index(0), e)]),
    ));
    assert_eq!(
        f.predecessor(&output).as_known(),
        Some(&ConditionalTop::Owner(original.clone()))
    );
    assert_eq!(f.available(&original), f.state.guards.falsehood());
    f.restore(Region::whole(e));
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn the_wrapper_clean_is_called_once_before_extraction_and_not_again_for_remaining_fields() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let wrapper = f.birth(a, &tuple_shape(&f));
    let ty = f.tuple;
    let effects = super::finalization_tests::cleanup(&mut f, ty);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_unpack_evolving(
            &mut f.state,
            &Region::whole(a),
            &BTreeMap::from([(Component::Index(0), b)]),
        )
        .unwrap();
    let mut calls = 0;
    let mut wrapper_cleans = 0;
    loop {
        match cursor.next(&mut engine, &mut f.state, &effects).unwrap() {
            UnpackEvent::Effect(FinalizationEvent::Action(action)) => {
                if action.kind == ActionKind::Clean
                    && action.position.as_known().unwrap().as_ref().unwrap() == &wrapper
                {
                    wrapper_cleans += 1;
                }
            }
            UnpackEvent::Effect(FinalizationEvent::Clean { when, .. }) => {
                calls += 1;
                assert!(cursor.next(&mut engine, &mut f.state, &effects).is_err());
                cursor.resume(&mut f.state, when).unwrap();
            }
            UnpackEvent::Done { .. } => break,
            event => panic!("unexpected event {event:?}"),
        }
    }
    assert_eq!(calls, 1);
    assert_eq!(wrapper_cleans, 1);
}
