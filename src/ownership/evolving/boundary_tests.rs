use super::*;

fn pair(f: &Fixture) -> ValueShape {
    ValueShape {
        ty: f.tuple,
        children: BTreeMap::from([
            (Component::Index(0), ValueShape::leaf(f.scalar)),
            (Component::Index(1), ValueShape::leaf(f.scalar)),
        ]),
        opaque: false,
    }
}
#[test]
fn a_partial_temporary_owner_rebases_its_outgoing_child_to_the_original_scope() {
    let mut f = Fixture::new();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    let original = f.birth(a, &pair(&f));
    let ending = position(&f.acquire(Region::whole(a), b, ACQUIRE));
    let output = f.acquire(Region::whole(b).component(Component::Index(0)), c, ACQUIRE);
    let holder = position(&output);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let actions = engine
        .rebase_evolving_survivors(&mut f.state, &[ending.owner].into(), &[output.value])
        .unwrap();
    assert_eq!(
        actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![ActionKind::Rebase]
    );
    let mut target = original.clone();
    target.path.push(Component::Index(0));
    assert_eq!(
        f.predecessor(&holder).as_known(),
        Some(&ConditionalTop::Owner(target))
    );
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .resolve_evolving(
            &mut f.state,
            &Region::whole(a).component(Component::Index(1)),
            false,
        )
        .unwrap();
    f.restore(Region::whole(c));
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn whole_local_return_promotion_keeps_the_value_and_discards_only_its_ending_predecessor() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let local = f.birth(a, &pair(&f));
    let result = f.acquire(Region::whole(a), b, ACQUIRE);
    let holder = position(&result);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let actions = engine
        .rebase_evolving_survivors(&mut f.state, &[local.owner].into(), &[result.value])
        .unwrap();
    assert_eq!(
        actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![ActionKind::Retain]
    );
    assert_eq!(
        f.predecessor(&holder).as_known(),
        Some(&ConditionalTop::Empty)
    );
    assert_eq!(f.available(&holder), f.state.guards.truth());
    assert_eq!(f.available(&local), f.state.guards.falsehood());
}

#[test]
fn a_loan_of_a_local_ordinary_subobject_is_not_promoted_to_a_definitive_move() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let local = f.birth(a, &pair(&f));
    let result = f.acquire(Region::whole(a).component(Component::Index(0)), b, ACQUIRE);
    let holder = position(&result);
    let predecessor = f.predecessor(&holder);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(matches!(
        engine.rebase_evolving_survivors(&mut f.state, &[local.owner].into(), &[result.value]),
        Err(ValidationError::EscapingLocalTarget(_))
    ));
    assert_eq!(f.predecessor(&holder), predecessor);
    assert_eq!(f.available(&holder), f.state.guards.truth());
}

#[test]
fn independent_return_loans_rebase_without_crossing_their_guarded_origins() {
    let mut f = Fixture::new();
    let [a, b, c, d, e, g] = [
        f.label(0),
        f.label(1),
        f.label(2),
        f.label(3),
        f.label(4),
        f.label(5),
    ];
    let original_a = f.birth(a, &ValueShape::leaf(f.scalar));
    let original_b = f.birth(b, &ValueShape::leaf(f.scalar));
    let first = position(&f.acquire(Region::whole(a), c, ACQUIRE));
    let second = position(&f.acquire(Region::whole(b), d, ACQUIRE));
    let flag = f.state.guards.new_predicate();
    f.state.set_reachable(flag).unwrap();
    let one = f.acquire(Region::whole(c), e, ACQUIRE);
    let opposite = f.state.guards.not(flag).unwrap();
    f.state.set_reachable(opposite).unwrap();
    let two = f.acquire(Region::whole(d), g, ACQUIRE);
    let all = f.state.guards.truth();
    f.state.set_reachable(all).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let actions = engine
        .rebase_evolving_survivors(
            &mut f.state,
            &[first.owner, second.owner].into(),
            &[one.value.clone(), two.value.clone()],
        )
        .unwrap();
    assert_eq!(actions.len(), 2);
    f.state.set_reachable(flag).unwrap();
    let p = one.value.guarded_values(&mut f.state.guards, flag).unwrap()[0]
        .1
        .as_ref()
        .unwrap()
        .clone();
    assert_eq!(
        f.predecessor(&p)
            .guarded_values(&mut f.state.guards, flag)
            .unwrap(),
        vec![(flag, &ConditionalTop::Owner(original_a))]
    );
    f.state.set_reachable(opposite).unwrap();
    let p = two
        .value
        .guarded_values(&mut f.state.guards, opposite)
        .unwrap()[0]
        .1
        .as_ref()
        .unwrap()
        .clone();
    assert_eq!(
        f.predecessor(&p)
            .guarded_values(&mut f.state.guards, opposite)
            .unwrap(),
        vec![(opposite, &ConditionalTop::Owner(original_b))]
    );
}
