use super::*;

fn drain(
    f: &mut Fixture,
    cursor: &mut EvolvingSettlement,
) -> (Vec<EvolvingAction>, Option<ScopeSettlement>) {
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut actions = vec![];
    loop {
        match cursor
            .next(&mut engine, &mut f.state, &EffectTable::default())
            .unwrap()
        {
            SettlementEvent::Effect(FinalizationEvent::Action(action)) => actions.push(action),
            SettlementEvent::Done { scope, .. } => return (actions, scope),
            event => panic!("a callback must be executed: {event:?}"),
        }
    }
}
fn enter(f: &mut Fixture) {
    let child = f.symbols.create_scope(f.state.scope()).unwrap();
    f.state
        .enter_scope(
            &f.symbols,
            child,
            InstructionCursor {
                block: BlockId(1),
                instruction: 7,
            },
        )
        .unwrap();
}

#[test]
fn dependency_order_settles_loans_before_their_older_owner_without_trial_state_clones() {
    let mut f = Fixture::new();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    let one = position(&f.acquire(Region::whole(a), b, ACQUIRE));
    let two = position(&f.acquire(Region::whole(b), c, ACQUIRE));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_finish_evolving(&mut f.state, &[original.owner, one.owner, two.owner], &[])
        .unwrap();
    let (actions, scope) = drain(&mut f, &mut cursor);
    assert!(scope.is_none());
    assert_eq!(
        actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![
            ActionKind::Restore,
            ActionKind::Restore,
            ActionKind::Clean,
            ActionKind::Destroy
        ]
    );
    assert_eq!(f.available(&original), f.state.guards.falsehood());
}

#[test]
fn a_surviving_subfield_is_rebased_before_other_ending_fields_are_restituted() {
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
    let original = f.birth(a, &shape);
    let ending = position(&f.acquire(Region::whole(a), b, ACQUIRE));
    let output = position(&f.acquire(Region::whole(b).component(Component::Index(0)), c, ACQUIRE));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_finish_evolving(&mut f.state, &[ending.owner], &[Region::whole(c)])
        .unwrap();
    let (actions, _) = drain(&mut f, &mut cursor);
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].kind, ActionKind::Rebase);
    let mut field = original.clone();
    field.path.push(Component::Index(0));
    assert_eq!(
        f.predecessor(&output).as_known(),
        Some(&ConditionalTop::Owner(field))
    );
    f.restore(Region::whole(c));
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn a_scope_result_gets_a_parent_owner_before_its_creator_scope_is_settled() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let parent = f.state.activation();
    enter(&mut f);
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_scope_exit_evolving(
            &mut f.state,
            &[Survivor {
                source: Region::whole(a),
                destination: b,
            }],
        )
        .unwrap();
    let (actions, scope) = drain(&mut f, &mut cursor);
    assert!(matches!(scope, Some(ScopeSettlement::Complete { .. })));
    assert_eq!(f.state.activation(), parent);
    assert_eq!(
        f.state.cursor(),
        &InstructionCursor {
            block: BlockId(1),
            instruction: 7
        }
    );
    assert_eq!(
        actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![ActionKind::Move]
    );
    let EncounteredBinding::Position { position, .. } =
        f.state.binding(b).unwrap().as_known().unwrap().clone()
    else {
        panic!("missing result")
    };
    assert_ne!(original.owner, position.owner);
    assert_eq!(original.address, position.address);
    assert_eq!(f.state.owner_activation(position.owner), Some(parent));
    assert_eq!(f.available(&position), f.state.guards.truth());
}

#[test]
fn conditional_scope_exits_edit_one_child_until_the_whole_entry_has_settled() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let parent = f.state.activation();
    enter(&mut f);
    f.birth(a, &ValueShape::leaf(f.scalar));
    let g = f.state.guards.new_predicate();
    f.state.set_reachable(g).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut first = engine
        .begin_scope_exit_evolving(
            &mut f.state,
            &[Survivor {
                source: Region::whole(a),
                destination: b,
            }],
        )
        .unwrap();
    let (_, scope) = drain(&mut f, &mut first);
    let opposite = f.state.guards.not(g).unwrap();
    assert_eq!(
        scope,
        Some(ScopeSettlement::Pending {
            remaining: opposite
        })
    );
    assert_ne!(f.state.activation(), parent);
    assert_eq!(f.state.reachable(), opposite);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut second = engine.begin_scope_exit_evolving(&mut f.state, &[]).unwrap();
    let (actions, scope) = drain(&mut f, &mut second);
    assert!(matches!(scope, Some(ScopeSettlement::Complete { .. })));
    assert_eq!(f.state.activation(), parent);
    assert!(actions.iter().all(|a| a.when == opposite));
    let result = f.state.binding(b).unwrap().clone();
    let lives = result
        .predicate(&mut f.state.guards, |b| {
            matches!(b, EncounteredBinding::Position { .. })
        })
        .unwrap();
    assert_eq!(lives, g);
}

#[test]
fn an_ending_parent_waits_for_a_live_empty_loan_even_though_no_bytes_are_masked() {
    let mut f = Fixture::new();
    let byte = f.types.intern(Type::Builtin(BuiltinTypeKind::U8)).unwrap();
    let ty = f.types.intern(Type::Sequence(byte)).unwrap();
    let [a, b] = [f.label(0), f.label(1)];
    let root = f.birth(a, &ValueShape::leaf(ty));
    let selection = f.ids.fresh_selection(NodeId::new(1));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let empty = ByteRange::new(0, 0).unwrap();
    engine
        .interval_evolving(&mut f.state, &Region::whole(a), empty, selection)
        .unwrap();
    let loan = position(
        &engine
            .transfer_evolving(
                &mut f.state,
                &Region::whole(a).component(Component::Interval(empty, selection)),
                b,
                ACQUIRE,
            )
            .unwrap(),
    );
    let mut cursor = engine
        .begin_finish_evolving(&mut f.state, &[root.owner, loan.owner], &[])
        .unwrap();
    let (actions, _) = drain(&mut f, &mut cursor);
    assert_eq!(actions.first().unwrap().kind, ActionKind::Restore);
    assert!(actions.iter().any(|a| a.kind == ActionKind::Destroy));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(
        engine
            .restore_evolving(&mut f.state, &Region::whole(b))
            .is_err()
    );
}

#[test]
fn a_nonreturning_clean_removes_only_its_guard_from_boundary_resumption() {
    let mut f = Fixture::new();
    let a = f.label(0);
    enter(&mut f);
    let root = f.birth(a, &ValueShape::leaf(f.tuple));
    let ty = f.tuple;
    let effects = finalization_tests::cleanup(&mut f, ty);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine.begin_scope_exit_evolving(&mut f.state, &[]).unwrap();
    let g = f.state.guards.new_predicate();
    let mut destroyed = f.state.guards.falsehood();
    loop {
        match cursor.next(&mut engine, &mut f.state, &effects).unwrap() {
            SettlementEvent::Effect(FinalizationEvent::Clean { when, .. }) => {
                assert_eq!(when, f.state.guards.truth());
                cursor.resume(&mut f.state, g).unwrap();
            }
            SettlementEvent::Effect(FinalizationEvent::Action(action)) => {
                if action.kind == ActionKind::Destroy {
                    destroyed = f.state.guards.or(destroyed, action.when).unwrap();
                }
            }
            SettlementEvent::Done {
                continuing, scope, ..
            } => {
                assert_eq!(continuing, g);
                assert!(matches!(scope, Some(ScopeSettlement::Complete { .. })));
                assert_eq!(destroyed, g);
                assert_eq!(f.state.reachable(), g);
                assert_eq!(f.available(&root), f.state.guards.falsehood());
                break;
            }
            event => panic!("unexpected effect: {event:?}"),
        }
    }
}

#[test]
fn guarded_finish_destroys_an_owner_only_where_its_lifetime_ends() {
    let mut f = Fixture::new();
    let a = f.label(0);
    let root = f.birth(a, &ValueShape::leaf(f.scalar));
    let g = f.state.guards.new_predicate();
    let opposite = f.state.guards.not(g).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_finish_memberships_evolving(&mut f.state, [(root.owner, g)].into(), vec![])
        .unwrap();
    let (actions, _) = drain(&mut f, &mut cursor);
    assert!(actions.iter().all(|a| a.when == g));
    assert_eq!(
        actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![ActionKind::Clean, ActionKind::Destroy]
    );
    assert_eq!(f.available(&root), opposite);
}

#[test]
fn ending_one_guard_does_not_rebase_a_surviving_loans_origin_on_the_other_guard() {
    let mut f = Fixture::new();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    let parent = position(&f.acquire(Region::whole(a), b, ACQUIRE));
    let g = f.state.guards.new_predicate();
    let opposite = f.state.guards.not(g).unwrap();
    f.state.set_reachable(opposite).unwrap();
    let output = f.acquire(Region::whole(b), c, ACQUIRE);
    let loan = output
        .value
        .guarded_values(&mut f.state.guards, opposite)
        .unwrap()[0]
        .1
        .as_ref()
        .unwrap()
        .clone();
    let all = f.state.guards.truth();
    f.state.set_reachable(all).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_finish_memberships_evolving(
            &mut f.state,
            [(parent.owner, g)].into(),
            vec![output.value],
        )
        .unwrap();
    let (actions, _) = drain(&mut f, &mut cursor);
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].kind, ActionKind::Restore);
    assert_eq!(actions[0].when, g);
    f.state.set_reachable(opposite).unwrap();
    assert_eq!(
        f.predecessor(&loan)
            .guarded_values(&mut f.state.guards, opposite)
            .unwrap(),
        vec![(opposite, &ConditionalTop::Owner(parent))]
    );
    f.restore(Region::whole(c));
    f.restore(Region::whole(b));
    let all = f.state.guards.truth();
    f.state.set_reachable(all).unwrap();
    assert_eq!(f.available(&original), all);
}

#[test]
fn the_same_holder_can_end_on_one_guard_and_survive_its_predecessor_on_another() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    let result = f.acquire(Region::whole(a), b, ACQUIRE);
    let holder = position(&result);
    let g = f.state.guards.new_predicate();
    let opposite = f.state.guards.not(g).unwrap();
    let output = ConditionalFact::select(
        &f.state.guards,
        opposite,
        &result.value,
        &ConditionalFact::known(None),
    )
    .unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_finish_memberships_evolving(
            &mut f.state,
            [(original.owner, opposite), (holder.owner, g)].into(),
            vec![output],
        )
        .unwrap();
    let (actions, _) = drain(&mut f, &mut cursor);
    assert_eq!(
        actions.iter().map(|a| (a.kind, a.when)).collect::<Vec<_>>(),
        vec![(ActionKind::Retain, opposite), (ActionKind::Restore, g)]
    );
    assert_eq!(f.available(&original), g);
    assert_eq!(f.available(&holder), opposite);
    f.state.set_reachable(opposite).unwrap();
    assert_eq!(
        f.predecessor(&holder)
            .guarded_values(&mut f.state.guards, opposite)
            .unwrap(),
        vec![(opposite, &ConditionalTop::Empty)]
    );
}

#[test]
fn a_foreign_guard_cannot_be_used_as_an_ending_membership() {
    let mut f = Fixture::new();
    let a = f.label(0);
    let root = f.birth(a, &ValueShape::leaf(f.scalar));
    let foreign = GuardArena::new().truth();
    f.state.take_changed_resources().unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(
        engine
            .begin_finish_memberships_evolving(&mut f.state, [(root.owner, foreign)].into(), vec![])
            .is_err()
    );
    assert!(f.state.take_changed_resources().unwrap().is_empty());
    assert_eq!(f.available(&root), f.state.guards.truth());
}
