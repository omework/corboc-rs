use super::*;

fn enter(f: &mut Fixture) {
    let child = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    f.state
        .enter_scope(
            &f.symbols,
            child,
            InstructionCursor {
                block: BlockId(0),
                instruction: 1,
            },
        )
        .unwrap();
}

#[test]
fn cancellation_restitutes_in_its_context_without_restituting_the_running_acquisition() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    enter(&mut f);
    let borrowed = position(&f.acquire(
        Region::whole(a),
        b,
        ParameterContract {
            read: true,
            ..ACQUIRE
        },
    ));
    let activation = f.state.activation();
    let cursor = f.state.cursor().clone();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let proof = engine
        .cancellation_evolving(&mut f.state, 1, &EffectTable::default(), |_, state, _| {
            state.take_changed_resources().unwrap();
            Ok(None)
        })
        .unwrap();
    assert_eq!(
        proof.actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![ActionKind::Restore]
    );
    assert_eq!(proof.exits.len(), 1);
    assert_eq!(f.state.activation(), activation);
    assert_eq!(f.state.cursor(), &cursor);
    assert!(matches!(
        engine.resolve_evolving(&mut f.state, &Region::whole(b), true),
        Err(ValidationError::ReadOnly(_))
    ));
    assert_eq!(f.available(&original), f.state.guards.falsehood());
    assert_eq!(f.available(&borrowed), f.state.guards.truth());
    let changes = f.state.take_changed_resources().unwrap();
    assert!(changes.contains(&ResourceChange::Position(borrowed.clone())));
    assert!(changes.contains(&ResourceChange::Binding(b)));
    f.restore(Region::whole(b));
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn cancellation_narrows_only_its_scope_context_to_the_actual_suspension_guard() {
    let mut f = Fixture::new();
    enter(&mut f);
    let a = f.label(0);
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    let activation = f.state.activation();
    let g = f.state.guards.new_predicate();
    f.state.set_reachable(g).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let proof = engine
        .cancellation_evolving(&mut f.state, 1, &EffectTable::default(), |_, _, _| Ok(None))
        .unwrap();
    assert!(
        proof
            .actions
            .iter()
            .all(|action| f.state.guards.implies(action.when, g).unwrap())
    );
    assert_eq!(proof.exits, vec![(activation, g)]);
    assert_eq!(f.state.activation(), activation);
    assert_eq!(f.state.reachable(), g);
    assert_eq!(f.available(&original), f.state.guards.truth());
    let other = f.state.guards.not(g).unwrap();
    f.state.set_reachable(other).unwrap();
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn failing_to_dispatch_a_cancellation_clean_rejects_and_restores_the_running_context() {
    let mut f = Fixture::new();
    enter(&mut f);
    let a = f.label(0);
    let ty = f.tuple;
    let original = f.birth(a, &ValueShape::leaf(ty));
    let activation = f.state.activation();
    let effects = super::finalization_tests::cleanup(&mut f, ty);
    f.state.take_changed_resources().unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let result = engine.cancellation_evolving(&mut f.state, 1, &effects, |_, state, _| {
        state.take_changed_resources().unwrap();
        Ok(None)
    });
    assert!(
        matches!(result,Err(ValidationError::ImplementationGap(message)) if message.contains("clean body was not executed"))
    );
    assert_eq!(f.state.activation(), activation);
    assert_eq!(f.available(&original), f.state.guards.truth());
    assert!(
        f.state
            .take_changed_resources()
            .unwrap()
            .contains(&ResourceChange::Position(original))
    );
}

#[test]
fn cancellation_preserves_the_running_boolean_version_and_keeps_distinct_witness_identities() {
    let mut f = Fixture::new();
    let bit = f
        .types
        .intern(Type::Builtin(BuiltinTypeKind::Bool))
        .unwrap();
    let [a, b] = [f.label(0), f.label(1)];
    f.birth(a, &ValueShape::leaf(bit));
    f.birth(b, &ValueShape::leaf(bit));
    enter(&mut f);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .set_boolean_evolving(&mut f.state, &Region::whole(a), true)
        .unwrap();
    engine
        .set_boolean_evolving(&mut f.state, &Region::whole(b), false)
        .unwrap();
    let before = f.state.value_predicates().len();
    let next = engine
        .ids
        .fresh_label(LabelOrigin::Temporary(NodeId::new(8)));
    let canceled = f
        .state
        .suspension_context(|state| {
            engine.write_evolving(state, &Region::whole(a), &Region::whole(b))?;
            let made = engine.create_evolving(state, next, &ValueShape::leaf(bit), false)?;
            state.take_changed_resources().unwrap();
            Ok(made.value.as_known().unwrap().as_ref().unwrap().clone())
        })
        .unwrap();
    assert_eq!(
        engine
            .boolean_evolving(&mut f.state, &Region::whole(a))
            .unwrap(),
        f.state.guards.truth()
    );
    assert!(f.state.binding(next).is_none());
    assert_eq!(
        f.state.position_present_when(&canceled).unwrap(),
        f.state.guards.falsehood()
    );
    assert!(f.state.value_predicates().len() > before);
    assert!(
        f.state
            .take_changed_resources()
            .unwrap()
            .contains(&ResourceChange::Binding(next))
    );
    let normal = engine
        .create_evolving(&mut f.state, next, &ValueShape::leaf(bit), false)
        .unwrap();
    assert_ne!(
        normal.value.as_known().unwrap().as_ref().unwrap().address,
        canceled.address
    );
}
