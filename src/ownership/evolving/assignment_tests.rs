use super::*;

fn reserve(f: &mut Fixture, label: LabelId, ty: TypeId) -> OwnershipPosition {
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    position(
        &engine
            .create_evolving(&mut f.state, label, &ValueShape::leaf(ty), true)
            .unwrap(),
    )
}
fn assign(
    f: &mut Fixture,
    target: AssignmentTarget,
    source: Region,
    effect: AssignmentEffect,
) -> EvolvingTransition {
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_assignment_evolving(&mut f.state, &target, &source, effect)
        .unwrap();
    let mut actions = vec![];
    loop {
        match cursor
            .next(&mut engine, &mut f.state, &EffectTable::default())
            .unwrap()
        {
            AssignmentEvent::Effect(FinalizationEvent::Action(action)) => actions.push(action),
            AssignmentEvent::Done { value, continuing } => {
                assert_eq!(f.state.reachable(), continuing);
                return EvolvingTransition { value, actions };
            }
            event => panic!("a callback must be executed: {event:?}"),
        }
    }
}
fn target(label: LabelId) -> AssignmentTarget {
    AssignmentTarget::Position(Region::whole(label))
}

#[test]
fn scalar_initialization_copies_once_and_initialized_assignment_writes_the_existing_identity() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let source = f.birth(a, &ValueShape::leaf(f.scalar));
    let scalar = f.scalar;
    let reserved = reserve(&mut f, b, scalar);
    let copied = assign(
        &mut f,
        target(b),
        Region::whole(a),
        AssignmentEffect::Definitive,
    );
    let first = position(&copied);
    assert_ne!(first.address, source.address);
    assert_ne!(first.address, reserved.address);
    assert_eq!(
        f.predecessor(&first).as_known(),
        Some(&ConditionalTop::Empty)
    );
    assert_eq!(
        copied.actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![ActionKind::Read, ActionKind::Copy, ActionKind::Move]
    );
    let written = assign(
        &mut f,
        target(b),
        Region::whole(a),
        AssignmentEffect::Definitive,
    );
    assert_eq!(position(&written), first);
    assert_eq!(
        written.actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![ActionKind::Read, ActionKind::Mutate]
    );
    assert_eq!(f.available(&source), f.state.guards.truth());
}

#[test]
fn temporary_initialization_acquires_the_named_origin_instead_of_copying_a_scalar() {
    let mut f = Fixture::new();
    let symbol = f
        .symbols
        .declare(
            f.symbols.root_scope(),
            "source",
            crate::symbol::SymbolKind::Variable,
            NodeId::new(0),
        )
        .unwrap();
    let a = f.ids.fresh_label(LabelOrigin::Binding(symbol));
    let b = f.label(1);
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    let scalar = f.scalar;
    reserve(&mut f, b, scalar);
    let assigned = assign(
        &mut f,
        target(b),
        Region::whole(a),
        AssignmentEffect::Temporary,
    );
    let loan = position(&assigned);
    assert_eq!(loan.address, original.address);
    assert_eq!(
        f.predecessor(&loan).as_known(),
        Some(&ConditionalTop::Owner(original.clone()))
    );
    assert!(!assigned.actions.iter().any(|a| a.kind == ActionKind::Copy));
    f.restore(Region::whole(b));
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn replacing_a_temporary_binding_restitutes_its_old_value_before_installing_a_definitive_one() {
    let mut f = Fixture::new();
    let text = f.types.intern(Type::Builtin(BuiltinTypeKind::Str)).unwrap();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    let original = f.birth(a, &ValueShape::leaf(text));
    f.acquire(Region::whole(a), b, ACQUIRE);
    let fresh = f.birth(c, &ValueShape::leaf(text));
    let assigned = assign(
        &mut f,
        target(b),
        Region::whole(c),
        AssignmentEffect::Definitive,
    );
    let replacement = position(&assigned);
    assert_eq!(replacement.address, fresh.address);
    assert_eq!(
        f.predecessor(&replacement).as_known(),
        Some(&ConditionalTop::Empty)
    );
    assert_eq!(f.available(&original), f.state.guards.truth());
    assert_eq!(
        assigned.actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![
            ActionKind::Retain,
            ActionKind::Rebind,
            ActionKind::Restore,
            ActionKind::Move
        ]
    );
}

#[test]
fn definitive_replacement_cleans_the_old_value_before_attaching_the_new_storage() {
    let mut f = Fixture::new();
    let text = f.types.intern(Type::Builtin(BuiltinTypeKind::Str)).unwrap();
    let [a, b] = [f.label(0), f.label(1)];
    let old = f.birth(a, &ValueShape::leaf(text));
    let new = f.birth(b, &ValueShape::leaf(text));
    let assigned = assign(
        &mut f,
        target(a),
        Region::whole(b),
        AssignmentEffect::Definitive,
    );
    assert_eq!(position(&assigned).address, new.address);
    assert_eq!(f.available(&old), f.state.guards.falsehood());
    assert_eq!(
        assigned.actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![
            ActionKind::Retain,
            ActionKind::Rebind,
            ActionKind::Clean,
            ActionKind::Destroy,
            ActionKind::Move
        ]
    );
    assert!(matches!(
        f.state.binding(b).unwrap().as_known(),
        Some(EncounteredBinding::Consumed)
    ));
}

#[test]
fn produced_acquisitions_preserve_their_return_obligation_through_initialization() {
    let mut f = Fixture::new();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    f.acquire(Region::whole(a), b, ACQUIRE);
    let scalar = f.scalar;
    reserve(&mut f, c, scalar);
    let assigned = assign(
        &mut f,
        target(c),
        Region::whole(b),
        AssignmentEffect::Produced,
    );
    let loan = position(&assigned);
    assert_eq!(loan.address, original.address);
    assert_eq!(
        f.predecessor(&loan).as_known(),
        Some(&ConditionalTop::Owner(original.clone()))
    );
    assert!(!assigned.actions.iter().any(|a| a.kind == ActionKind::Copy));
    f.restore(Region::whole(c));
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn rejecting_a_fresh_temporary_source_leaves_source_destination_and_identities_unchanged() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    let scalar = f.scalar;
    let reserved = reserve(&mut f, b, scalar);
    let before = format!("{:?}", f.ids);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(matches!(
        engine.begin_assignment_evolving(
            &mut f.state,
            &target(b),
            &Region::whole(a),
            AssignmentEffect::Temporary
        ),
        Err(ValidationError::NoRestitutionOrigin(_))
    ));
    assert_eq!(format!("{:?}", f.ids), before);
    assert_eq!(
        f.state
            .position(&reserved)
            .unwrap()
            .initialization
            .as_known(),
        Some(&Initialization::Uninitialized)
    );
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn conditional_produced_storage_keeps_both_original_identities_without_a_join_identity() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let g = f.state.guards.new_predicate();
    let not_g = f.state.guards.not(g).unwrap();
    f.state.set_reachable(g).unwrap();
    let left = f.birth(a, &ValueShape::leaf(f.scalar));
    f.state.set_reachable(not_g).unwrap();
    let right = f.birth(a, &ValueShape::leaf(f.scalar));
    let always = f.state.guards.truth();
    f.state.set_reachable(always).unwrap();
    let scalar = f.scalar;
    reserve(&mut f, b, scalar);
    let assigned = assign(
        &mut f,
        target(b),
        Region::whole(a),
        AssignmentEffect::Produced,
    );
    assert_eq!(
        assigned
            .value
            .predicate(&mut f.state.guards, |p| p
                .as_ref()
                .is_some_and(|p| p.address == left.address))
            .unwrap(),
        g
    );
    assert_eq!(
        assigned
            .value
            .predicate(&mut f.state.guards, |p| p
                .as_ref()
                .is_some_and(|p| p.address == right.address))
            .unwrap(),
        not_g
    );
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .resolve_evolving(&mut f.state, &Region::whole(b), false)
        .unwrap();
}

#[test]
fn assignment_through_an_acquired_scalar_restitutes_the_receipt_then_writes_its_origin() {
    let mut f = Fixture::new();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    f.acquire(Region::whole(a), b, ACQUIRE);
    f.birth(c, &ValueShape::leaf(f.scalar));
    let assigned = assign(
        &mut f,
        AssignmentTarget::Acquired(Region::whole(b)),
        Region::whole(c),
        AssignmentEffect::Definitive,
    );
    assert_eq!(position(&assigned), original);
    assert_eq!(
        assigned.actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![ActionKind::Restore, ActionKind::Read, ActionKind::Mutate]
    );
    assert!(matches!(
        f.state.binding(b).unwrap().as_known(),
        Some(EncounteredBinding::Ended)
    ));
}

#[test]
fn replacing_a_borrowed_component_restitutes_it_without_disturbing_its_sibling() {
    let mut f = Fixture::new();
    let text = f.types.intern(Type::Builtin(BuiltinTypeKind::Str)).unwrap();
    let ty = f.types.intern(Type::Tuple(vec![text, text])).unwrap();
    let [a, b, c, d, e] = [f.label(0), f.label(1), f.label(2), f.label(3), f.label(4)];
    let original = f.birth(a, &ValueShape::leaf(text));
    f.acquire(Region::whole(a), b, ACQUIRE);
    let sibling = f.birth(c, &ValueShape::leaf(text));
    let fresh = f.birth(e, &ValueShape::leaf(text));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let aggregate = position(
        &engine
            .compose_evolving(
                &mut f.state,
                d,
                ty,
                &BTreeMap::from([
                    (Component::Index(0), Region::whole(b)),
                    (Component::Index(1), Region::whole(c)),
                ]),
            )
            .unwrap(),
    );
    let assigned = assign(
        &mut f,
        AssignmentTarget::Position(Region::whole(d).component(Component::Index(0))),
        Region::whole(e),
        AssignmentEffect::Definitive,
    );
    let field = position(&assigned);
    assert_eq!(field.owner, aggregate.owner);
    assert_eq!(
        f.state
            .structural(&field, StructuralField::Storage)
            .as_known(),
        Some(&StructuralValue::Storage(Some(fresh.address)))
    );
    assert_eq!(
        f.predecessor(&field).as_known(),
        Some(&ConditionalTop::Empty)
    );
    let mut other = aggregate.clone();
    other.path.push(Component::Index(1));
    assert_eq!(
        f.state
            .structural(&other, StructuralField::Storage)
            .as_known(),
        Some(&StructuralValue::Storage(Some(sibling.address)))
    );
    assert_eq!(f.available(&original), f.state.guards.truth());
    assert_eq!(f.available(&aggregate), f.state.guards.truth());
}

#[test]
fn a_read_receipt_cannot_be_restituted_to_bypass_its_read_contract_for_assignment() {
    let mut f = Fixture::new();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    f.birth(a, &ValueShape::leaf(f.scalar));
    let loan = position(&f.acquire(
        Region::whole(a),
        b,
        ParameterContract {
            read: true,
            ..ACQUIRE
        },
    ));
    f.birth(c, &ValueShape::leaf(f.scalar));
    let before = format!("{:?}", f.ids);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(matches!(
        engine.begin_assignment_evolving(
            &mut f.state,
            &AssignmentTarget::Acquired(Region::whole(b)),
            &Region::whole(c),
            AssignmentEffect::Definitive
        ),
        Err(ValidationError::ReadOnly(_))
    ));
    assert_eq!(format!("{:?}", f.ids), before);
    assert_eq!(f.available(&loan), f.state.guards.truth());
}

#[test]
fn constructor_field_initialization_closes_read_privilege_at_publication() {
    let mut f = Fixture::new();
    let root = f.symbols.root_scope();
    let symbol = f
        .symbols
        .declare(
            root,
            "Config",
            crate::symbol::SymbolKind::Struct,
            NodeId::new(0),
        )
        .unwrap();
    let members = f.symbols.create_scope(root).unwrap();
    f.symbols.attach_member_scope(symbol, members);
    let field = f
        .symbols
        .declare(
            members,
            "value",
            crate::symbol::SymbolKind::Field,
            NodeId::new(1),
        )
        .unwrap();
    let ty = f
        .types
        .intern(Type::Struct {
            symbol,
            arguments: vec![],
        })
        .unwrap();
    f.types.declare_read(symbol, NodeId::new(0));
    let [a, b] = [f.label(0), f.label(1)];
    f.birth(b, &ValueShape::leaf(f.scalar));
    let shape = ValueShape {
        ty,
        children: BTreeMap::from([(Component::Field(field), ValueShape::leaf(f.scalar))]),
        opaque: false,
    };
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .create_evolving(&mut f.state, a, &shape, true)
        .unwrap();
    engine
        .begin_initialization_evolving(&mut f.state, &Region::whole(a))
        .unwrap();
    let field_target =
        AssignmentTarget::Position(Region::whole(a).component(Component::Field(field)));
    // A produced scalar can still carry a receipt. Rejection must leave
    // both the reserved field and the temporary's predecessor intact.
    let loan = f.label(2);
    let acquired = position(&f.acquire(Region::whole(b), loan, ACQUIRE));
    let previous = f.predecessor(&acquired);
    let before = format!("{:?}", f.ids);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(matches!(
        engine.begin_assignment_evolving(
            &mut f.state,
            &field_target,
            &Region::whole(loan),
            AssignmentEffect::Produced
        ),
        Err(ValidationError::FieldRestitution(id)) if id == field
    ));
    assert_eq!(format!("{:?}", f.ids), before);
    assert_eq!(f.predecessor(&acquired), previous);
    assert_eq!(f.available(&acquired), f.state.guards.truth());
    f.restore(Region::whole(loan));
    assign(
        &mut f,
        field_target.clone(),
        Region::whole(b),
        AssignmentEffect::Definitive,
    );
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .complete_initialization_evolving(&mut f.state, &Region::whole(a))
        .unwrap();
    assert!(matches!(
        engine.begin_assignment_evolving(
            &mut f.state,
            &field_target,
            &Region::whole(b),
            AssignmentEffect::Definitive
        ),
        Err(ValidationError::ReadOnly(_))
    ));
}

#[test]
fn replacing_reserved_components_retires_nested_placeholder_regions_without_cleanup() {
    let mut f = Fixture::new();
    let [a,b] = [f.label(0),f.label(1)];
    let scalar = f.scalar;
    let pair = f.types.intern(Type::Tuple(vec![scalar,scalar])).unwrap();
    let shape = ValueShape { ty: pair, children: std::collections::BTreeMap::from([(Component::Index(0),ValueShape::leaf(scalar)),(Component::Index(1),ValueShape::leaf(scalar))]), opaque: false };
    let reserved = {
        let mut engine = Engine::new(&mut f.ids,&f.symbols,&f.types);
        position(&engine.create_evolving(&mut f.state,b,&shape,true).unwrap())
    };
    let mut old_child = reserved.clone(); old_child.path.push(Component::Index(0));
    let old_region = match f.state.structural(&old_child,StructuralField::Region).as_known().unwrap() { StructuralValue::Region(Some(region)) => region.clone(), _ => panic!() };
    let source = f.birth(a,&shape);
    let installed = assign(&mut f,target(b),Region::whole(a),AssignmentEffect::Produced);
    assert!(installed.actions.iter().any(|action| action.kind == ActionKind::Release));
    assert!(installed.actions.iter().all(|action| !matches!(action.kind,ActionKind::Clean|ActionKind::Destroy)));
    let root = f.state.stack(&old_region).unwrap();
    assert!(f.state.stacks.entries(&mut f.state.guards,root,f.state.reachable).unwrap().is_empty());
    assert_eq!(position(&installed).address,source.address);
    assert_eq!(f.available(&position(&installed)),f.state.guards.truth());
}

#[test]
fn core07_composition_checks_only_the_selected_owner_stack() {
    use crate::symbol::SymbolKind;
    let mut f = Fixture::new();
    let scope = f.symbols.root_scope();
    let symbol = f
        .symbols
        .declare(scope, "Holder", SymbolKind::Struct, NodeId::new(0))
        .unwrap();
    let field = f
        .symbols
        .declare(scope, "data", SymbolKind::Field, NodeId::new(1))
        .unwrap();
    let ty = f
        .types
        .intern(Type::Struct {
            symbol,
            arguments: vec![],
        })
        .unwrap();
    let [original, source, result] = [f.label(0), f.label(1), f.label(2)];
    let leaf = ValueShape::leaf(f.scalar);
    f.birth(original, &leaf);
    let borrowed = f.state.guards.new_predicate();
    let owned = f.state.guards.not(borrowed).unwrap();
    f.state.set_reachable(borrowed).unwrap();
    f.acquire(Region::whole(original), source, ACQUIRE);
    f.state.set_reachable(owned).unwrap();
    f.birth(source, &leaf);
    let always = f.state.guards.truth();
    f.state.set_reachable(always).unwrap();

    let parts = BTreeMap::from([(Component::Field(field), Region::whole(source))]);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(matches!(
        engine.compose_evolving(&mut f.state, result, ty, &parts),
        Err(ValidationError::FieldRestitution(id)) if id == field
    ));
    f.state.set_reachable(owned).unwrap();
    engine
        .compose_evolving(&mut f.state, result, ty, &parts)
        .unwrap();
    f.state.set_reachable(borrowed).unwrap();
    engine
        .restore_evolving(&mut f.state, &Region::whole(source))
        .unwrap();
}
