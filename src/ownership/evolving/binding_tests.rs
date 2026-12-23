use super::*;

fn constant(f: &mut Fixture) -> ConstantValue {
    let symbol = f
        .symbols
        .declare(
            f.symbols.root_scope(),
            "N",
            crate::symbol::SymbolKind::Constant,
            NodeId::new(0),
        )
        .unwrap();
    ConstantValue {
        origin: ConstantOrigin::Symbol(symbol),
        ty: f.scalar,
    }
}
#[test]
fn a_saved_boolean_initializer_uses_the_common_birth_and_current_value_identity() {
    let mut f = Fixture::new();
    let ty = f
        .types
        .intern(Type::Builtin(BuiltinTypeKind::Bool))
        .unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let made = engine
        .bind_value_evolving(
            &mut f.state,
            SlotId(0),
            LabelOrigin::Temporary(NodeId::new(0)),
            &ValueInit::Boolean(ValueShape::leaf(ty), true),
        )
        .unwrap();
    let source = engine
        .operand_evolving(&mut f.state, &Place::whole(SlotId(0)))
        .unwrap();
    let Some(Operand::Owned(region)) = source.as_known().unwrap() else {
        panic!("owned literal")
    };
    assert_eq!(
        engine.boolean_evolving(&mut f.state, region).unwrap(),
        f.state.guards.truth()
    );
    assert_eq!(made.actions[0].kind, ActionKind::Create);
    assert!(matches!(
        engine.bind_value_evolving(
            &mut f.state,
            SlotId(0),
            LabelOrigin::Temporary(NodeId::new(1)),
            &ValueInit::Fresh(ValueShape::leaf(ty))
        ),
        Err(ValidationError::ImplementationGap(_))
    ));
}

#[test]
fn a_constant_copy_materializes_while_a_constant_move_remains_an_immutable_operand() {
    let mut f = Fixture::new();
    let value = constant(&mut f);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .bind_constant_evolving(&mut f.state, SlotId(0), value)
        .unwrap();
    let copied = engine
        .bind_value_evolving(
            &mut f.state,
            SlotId(1),
            LabelOrigin::Temporary(NodeId::new(1)),
            &ValueInit::Copy(Place::whole(SlotId(0))),
        )
        .unwrap();
    assert_eq!(copied.actions[0].kind, ActionKind::Materialize);
    assert_eq!(copied.actions[0].constant, Some(value));
    let moved = engine
        .bind_value_evolving(
            &mut f.state,
            SlotId(2),
            LabelOrigin::Temporary(NodeId::new(2)),
            &ValueInit::Move(Place::whole(SlotId(0))),
        )
        .unwrap();
    assert!(moved.actions.is_empty());
    assert_eq!(
        f.state.slot(SlotId(0)).unwrap().as_known(),
        Some(&SlotValue::Vacant)
    );
    assert_eq!(
        f.state.slot(SlotId(2)).unwrap().as_known(),
        Some(&SlotValue::Constant(value))
    );
    assert_eq!(f.state.encountered_here(), 1);
}

#[test]
fn conditional_copy_sources_share_the_destination_label_but_keep_their_distinct_storage() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let first = f.birth(a, &ValueShape::leaf(f.scalar));
    let second = f.birth(b, &ValueShape::leaf(f.scalar));
    let g = f.state.guards.new_predicate();
    let opposite = f.state.guards.not(g).unwrap();
    f.state.set_reachable(g).unwrap();
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    f.state.set_reachable(opposite).unwrap();
    f.state.bind_slot(SlotId(0), Some(b)).unwrap();
    let all = f.state.guards.truth();
    f.state.set_reachable(all).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let made = engine
        .bind_value_evolving(
            &mut f.state,
            SlotId(1),
            LabelOrigin::Temporary(NodeId::new(3)),
            &ValueInit::Copy(Place::whole(SlotId(0))),
        )
        .unwrap();
    assert!(matches!(
        f.state.slot(SlotId(1)).unwrap().as_known(),
        Some(SlotValue::Owned(_))
    ));
    let left = made.value.guarded_values(&mut f.state.guards, g).unwrap()[0]
        .1
        .as_ref()
        .unwrap()
        .clone();
    let right = made
        .value
        .guarded_values(&mut f.state.guards, opposite)
        .unwrap()[0]
        .1
        .as_ref()
        .unwrap()
        .clone();
    assert_ne!(left.address, right.address);
    assert_ne!(left.address, first.address);
    assert_ne!(right.address, second.address);
    assert_eq!(f.available(&first), all);
    assert_eq!(f.available(&second), all);
}

#[test]
fn a_late_source_failure_rolls_back_all_binding_edits_without_an_instruction_snapshot() {
    let mut f = Fixture::new();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    f.birth(b, &ValueShape::leaf(f.scalar));
    let g = f.state.guards.new_predicate();
    let opposite = f.state.guards.not(g).unwrap();
    f.state.set_reachable(g).unwrap();
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    f.state.set_reachable(opposite).unwrap();
    f.state.bind_slot(SlotId(0), Some(b)).unwrap();
    f.acquire(
        Region::whole(b),
        c,
        ParameterContract {
            retain: true,
            ..ACQUIRE
        },
    );
    let all = f.state.guards.truth();
    f.state.set_reachable(all).unwrap();
    f.state.take_changed_resources().unwrap();
    let ids = format!("{:?}", f.ids);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(
        engine
            .bind_value_evolving(
                &mut f.state,
                SlotId(1),
                LabelOrigin::Temporary(NodeId::new(4)),
                &ValueInit::Move(Place::whole(SlotId(0)))
            )
            .is_err()
    );
    assert!(f.state.slot(SlotId(1)).is_none());
    assert_eq!(f.available(&original), all);
    assert_eq!(format!("{:?}", f.ids), ids);
    assert!(f.state.take_changed_resources().unwrap().is_empty());
}

#[test]
fn aggregate_binding_factors_each_component_instead_of_building_four_environments() {
    let mut f = Fixture::new();
    let [a, b, c, d] = [f.label(0), f.label(1), f.label(2), f.label(3)];
    let originals = [a, b, c, d].map(|a| f.birth(a, &ValueShape::leaf(f.scalar)));
    let g = f.state.guards.new_predicate();
    let h = f.state.guards.new_predicate();
    let not_g = f.state.guards.not(g).unwrap();
    let not_h = f.state.guards.not(h).unwrap();
    for (under, slot, label) in [
        (g, SlotId(0), a),
        (not_g, SlotId(0), b),
        (h, SlotId(1), c),
        (not_h, SlotId(1), d),
    ] {
        f.state.set_reachable(under).unwrap();
        f.state.bind_slot(slot, Some(label)).unwrap();
    }
    let all = f.state.guards.truth();
    f.state.set_reachable(all).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let made = engine
        .bind_value_evolving(
            &mut f.state,
            SlotId(2),
            LabelOrigin::Temporary(NodeId::new(5)),
            &ValueInit::Aggregate {
                ty: f.tuple,
                components: BTreeMap::from([
                    (Component::Index(0), Place::whole(SlotId(0))),
                    (Component::Index(1), Place::whole(SlotId(1))),
                ]),
            },
        )
        .unwrap();
    let root = position(&made);
    assert_eq!(made.actions.len(), 3);
    for (component, under, storage) in [
        (Component::Index(0), g, originals[0].address),
        (Component::Index(0), not_g, originals[1].address),
        (Component::Index(1), h, originals[2].address),
        (Component::Index(1), not_h, originals[3].address),
    ] {
        let mut field = root.clone();
        field.path.push(component);
        let current = f.state.structural(&field, StructuralField::Storage);
        assert_eq!(
            current.guarded_values(&mut f.state.guards, under).unwrap(),
            vec![(under, &StructuralValue::Storage(Some(storage)))]
        );
    }
    assert_eq!(f.available(&root), all);
}
