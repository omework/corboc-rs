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
fn a_constant_slot_has_no_fictitious_owner_or_address() {
    let mut f = Fixture::new();
    let value = constant(&mut f);
    f.state.take_changed_resources().unwrap();
    let before = format!("{:?}", f.ids);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .bind_constant_evolving(&mut f.state, SlotId(2), value)
        .unwrap();
    let operand = engine
        .operand_evolving(&mut f.state, &Place::whole(SlotId(2)))
        .unwrap();
    assert_eq!(operand.as_known(), Some(&Some(Operand::Constant(value))));
    assert!(matches!(
        engine.begin_operation_evolving(
            &mut f.state,
            &Operation::AccessOperand {
                source: Operand::Constant(value),
                write: true
            }
        ),
        Err(ValidationError::ConstantReadOnly(_))
    ));
    assert_eq!(format!("{:?}", f.ids), before);
    assert_eq!(f.state.encountered_here(), 0);
    assert_eq!(
        f.state.take_changed_resources().unwrap(),
        [ResourceChange::Slot(SlotId(2))].into()
    );
}

#[test]
fn an_operand_can_be_owned_or_constant_without_a_product_of_other_variables() {
    let mut f = Fixture::new();
    let value = constant(&mut f);
    let a = f.label(0);
    f.birth(a, &ValueShape::leaf(f.scalar));
    let g = f.state.guards.new_predicate();
    let opposite = f.state.guards.not(g).unwrap();
    f.state.set_reachable(g).unwrap();
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    f.state.set_reachable(opposite).unwrap();
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .bind_constant_evolving(&mut f.state, SlotId(0), value)
        .unwrap();
    let all = f.state.guards.truth();
    f.state.set_reachable(all).unwrap();
    let operand = engine
        .operand_evolving(&mut f.state, &Place::whole(SlotId(0)))
        .unwrap();
    assert_eq!(
        operand.guarded_values(&mut f.state.guards, g).unwrap(),
        vec![(g, &Some(Operand::Owned(Region::whole(a))))]
    );
    assert_eq!(
        operand
            .guarded_values(&mut f.state.guards, opposite)
            .unwrap(),
        vec![(opposite, &Some(Operand::Constant(value)))]
    );
    let child = Place::whole(SlotId(0)).component(Component::Index(0));
    f.state.set_reachable(g).unwrap();
    assert!(engine.operand_evolving(&mut f.state, &child).is_ok());
    f.state.set_reachable(opposite).unwrap();
    assert!(matches!(
        engine.operand_evolving(&mut f.state, &child),
        Err(ValidationError::ConstantAssignment(_))
    ));
}

#[test]
fn saved_component_tokens_keep_their_guards_and_call_namespace() {
    let mut f = Fixture::new();
    let a = f.label(0);
    f.birth(a, &ValueShape::leaf(f.tuple));
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    let node = NodeId::new(2);
    let g = f.state.guards.new_predicate();
    let opposite = f.state.guards.not(g).unwrap();
    f.state.set_reachable(g).unwrap();
    f.state
        .save_projection(node, Some(Component::Index(0)))
        .unwrap();
    f.state.set_reachable(opposite).unwrap();
    f.state
        .save_projection(node, Some(Component::Index(1)))
        .unwrap();
    let all = f.state.guards.truth();
    f.state.set_reachable(all).unwrap();
    let source = Place {
        slot: SlotId(0),
        path: vec![Projection::Saved(node)],
    };
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let operand = engine.operand_evolving(&mut f.state, &source).unwrap();
    let is_first = operand
        .predicate(&mut f.state.guards, |value| {
            *value
                == Some(Operand::Owned(
                    Region::whole(a).component(Component::Index(0)),
                ))
        })
        .unwrap();
    assert_eq!(is_first, g);
    let callee = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    f.state
        .enter_call_scope(&f.symbols, callee, f.state.cursor().clone())
        .unwrap();
    assert!(f.state.projection(node).is_none());
    assert!(f.state.slot(SlotId(0)).is_none());
    f.state.finish_child(&Default::default(), all).unwrap();
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert_eq!(
        engine.operand_evolving(&mut f.state, &source).unwrap(),
        operand
    );
}

#[test]
fn an_absent_saved_selection_is_rejected_only_where_it_is_reachable() {
    let mut f = Fixture::new();
    let a = f.label(0);
    f.birth(a, &ValueShape::leaf(f.scalar));
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    let node = NodeId::new(3);
    let g = f.state.guards.new_predicate();
    f.state.set_reachable(g).unwrap();
    f.state
        .save_projection(node, Some(Component::Index(0)))
        .unwrap();
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let source = Place {
        slot: SlotId(0),
        path: vec![Projection::Saved(node)],
    };
    assert!(engine.operand_evolving(&mut f.state, &source).is_ok());
    let all = f.state.guards.truth();
    f.state.set_reachable(all).unwrap();
    assert!(engine.operand_evolving(&mut f.state, &source).is_err());
}

#[test]
fn a_lexical_constant_result_keeps_its_guard_and_never_becomes_owned_storage() {
    let mut f = Fixture::new();
    let value = constant(&mut f);
    let child = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    f.state
        .enter_scope(&f.symbols, child, f.state.cursor().clone())
        .unwrap();
    let g = f.state.guards.new_predicate();
    let opposite = f.state.guards.not(g).unwrap();
    f.state.set_reachable(g).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .bind_constant_evolving(&mut f.state, SlotId(8), value)
        .unwrap();
    let mut first = engine
        .begin_scope_exit_values_evolving(&mut f.state, &[], &[SlotId(8)])
        .unwrap();
    assert!(matches!(
        first
            .next(&mut engine, &mut f.state, &EffectTable::default())
            .unwrap(),
        SettlementEvent::Done {
            scope: Some(ScopeSettlement::Pending { .. }),
            ..
        }
    ));
    assert_eq!(f.state.reachable(), opposite);
    let mut second = engine.begin_scope_exit_evolving(&mut f.state, &[]).unwrap();
    assert!(matches!(
        second
            .next(&mut engine, &mut f.state, &EffectTable::default())
            .unwrap(),
        SettlementEvent::Done {
            scope: Some(ScopeSettlement::Complete { .. }),
            ..
        }
    ));
    f.state.set_reachable(g).unwrap();
    assert_eq!(
        engine
            .operand_evolving(&mut f.state, &Place::whole(SlotId(8)))
            .unwrap()
            .guarded_values(&mut f.state.guards, g)
            .unwrap(),
        vec![(g, &Some(Operand::Constant(value)))]
    );
    f.state.set_reachable(opposite).unwrap();
    assert!(
        engine
            .operand_evolving(&mut f.state, &Place::whole(SlotId(8)))
            .is_err()
    );
    assert_eq!(f.state.encountered_here(), 0);
}

#[test]
fn failing_operand_and_slot_updates_roll_back_their_dirty_keys() {
    let mut f = Fixture::new();
    let value = constant(&mut f);
    f.state.take_changed_resources().unwrap();
    let node = NodeId::new(1);
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let failed: Result<(), ValidationError> = f.state.transaction(|state| {
        state
            .save_projection(node, Some(Component::Index(0)))
            .map_err(super::super::access::invalid)?;
        engine.bind_constant_evolving(state, SlotId(0), value)?;
        engine.operand_evolving(
            state,
            &Place::whole(SlotId(0)).component(Component::Index(0)),
        )?;
        Ok(())
    });
    assert!(failed.is_err());
    assert!(f.state.slot(SlotId(0)).is_none());
    assert!(f.state.projection(node).is_none());
    assert!(f.state.take_changed_resources().unwrap().is_empty());
}

#[test]
fn scalar_constant_materialization_is_explicit_and_keeps_its_saved_value_origin() {
    let mut f = Fixture::new();
    let value = constant(&mut f);
    let label = f.label(0);
    let materialized = f.operation(&Operation::Materialize {
        source: value,
        destination: label,
        shape: ValueShape::leaf(f.scalar),
    });
    assert_eq!(materialized.actions.len(), 1);
    assert_eq!(materialized.actions[0].kind, ActionKind::Materialize);
    assert_eq!(materialized.actions[0].constant, Some(value));
    let owned = position(&materialized);
    assert_eq!(
        f.predecessor(&owned).as_known(),
        Some(&ConditionalTop::Empty)
    );
    assert_eq!(f.state.encountered_here(), 1);
}

#[test]
fn new_lexical_operand_coordinates_end_but_inherited_edits_resume_in_the_parent() {
    let mut f = Fixture::new();
    let inherited = NodeId::new(700);
    let local = NodeId::new(701);
    f.state
        .save_projection(inherited, Some(Component::Index(0)))
        .unwrap();
    let child = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    f.state
        .enter_scope(&f.symbols, child, f.state.cursor().clone())
        .unwrap();
    f.state
        .save_projection(inherited, Some(Component::Index(1)))
        .unwrap();
    f.state
        .save_projection(local, Some(Component::Index(2)))
        .unwrap();
    f.state
        .settle_child_outputs(
            &HashSet::new(),
            &HashSet::new(),
            f.state.guards.truth(),
            f.state.guards.falsehood(),
        )
        .unwrap();
    assert_eq!(
        f.state.projection(inherited).unwrap().as_known(),
        Some(&Some(Component::Index(1)))
    );
    assert!(f.state.projection(local).is_none());
}
