use super::*;

fn boolean(f: &mut Fixture, n: usize, value: Option<bool>) -> (LabelId, OwnershipPosition) {
    let ty = f
        .types
        .intern(Type::Builtin(BuiltinTypeKind::Bool))
        .unwrap();
    let label = f.label(n);
    let position = f.birth(label, &ValueShape::leaf(ty));
    if let Some(value) = value {
        let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
        engine
            .set_boolean_evolving(&mut f.state, &Region::whole(label), value)
            .unwrap();
    }
    (label, position)
}
fn condition(f: &mut Fixture, label: LabelId) -> GuardId {
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .boolean_evolving(&mut f.state, &Region::whole(label))
        .unwrap()
}

#[test]
fn copies_share_boolean_contents_while_storage_and_ownership_remain_independent() {
    let mut f = Fixture::new();
    let (a, original) = boolean(&mut f, 0, None);
    let g = condition(&mut f, a);
    let b = f.label(1);
    let copied = position(&f.operation(&Operation::Copy {
        source: Region::whole(a),
        destination: b,
    }));
    assert_ne!(copied.address, original.address);
    assert_eq!(condition(&mut f, b), g);
    let (literal, _) = boolean(&mut f, 2, Some(false));
    f.operation(&Operation::Write {
        target: Region::whole(a),
        source: Region::whole(literal),
    });
    assert_eq!(condition(&mut f, a), f.state.guards.falsehood());
    assert_eq!(condition(&mut f, b), g);
    assert_eq!(f.available(&original), f.state.guards.truth());
    assert_eq!(
        f.predecessor(&copied).as_known(),
        Some(&ConditionalTop::Empty)
    );
}

#[test]
fn conditional_writes_update_the_value_expression_without_splitting_an_environment() {
    let mut f = Fixture::new();
    let (a, _) = boolean(&mut f, 0, None);
    let (literal, _) = boolean(&mut f, 1, Some(false));
    let g = condition(&mut f, a);
    let h = f.state.guards.new_predicate();
    f.state.set_reachable(h).unwrap();
    f.operation(&Operation::Write {
        target: Region::whole(a),
        source: Region::whole(literal),
    });
    let all = f.state.guards.truth();
    f.state.set_reachable(all).unwrap();
    let outside = f.state.guards.not(h).unwrap();
    let expected = f.state.guards.and(outside, g).unwrap();
    assert_eq!(condition(&mut f, a), expected);
    assert_eq!(f.state.encountered_here(), 2);
}

#[test]
fn mutation_through_a_loan_changes_the_restituted_value_not_a_copy_of_its_flags() {
    let mut f = Fixture::new();
    let (a, original) = boolean(&mut f, 0, Some(true));
    let (literal, _) = boolean(&mut f, 1, Some(false));
    let b = f.label(2);
    f.acquire(Region::whole(a), b, ACQUIRE);
    f.operation(&Operation::Write {
        target: Region::whole(b),
        source: Region::whole(literal),
    });
    f.restore(Region::whole(b));
    assert_eq!(condition(&mut f, a), f.state.guards.falsehood());
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn rejected_or_rolled_back_mutations_cannot_change_a_saved_value_version() {
    let mut f = Fixture::new();
    let (a, _) = boolean(&mut f, 0, None);
    let g = condition(&mut f, a);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(matches!(
        engine.write_evolving(&mut f.state, &Region::whole(a), &Region::whole(a)),
        Err(ValidationError::SelfAssignment)
    ));
    let failure: Result<(), ValidationError> = f.state.transaction(|state| {
        engine.access_evolving(state, &Region::whole(a), true)?;
        Err(ValidationError::UnresolvedExit)
    });
    assert!(failure.is_err());
    assert_eq!(condition(&mut f, a), g);
}

#[test]
fn an_opaque_mutation_forgets_only_its_current_contained_boolean_values() {
    let mut f = Fixture::new();
    let (unrelated, _) = boolean(&mut f, 0, None);
    let unchanged = condition(&mut f, unrelated);
    let bit = f
        .types
        .intern(Type::Builtin(BuiltinTypeKind::Bool))
        .unwrap();
    let ty = f.types.intern(Type::Tuple(vec![bit, bit])).unwrap();
    let a = f.label(1);
    f.birth(
        a,
        &ValueShape {
            ty,
            children: BTreeMap::from([
                (Component::Index(0), ValueShape::leaf(bit)),
                (Component::Index(1), ValueShape::leaf(bit)),
            ]),
            opaque: false,
        },
    );
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let field = Region::whole(a).component(Component::Index(0));
    engine
        .set_boolean_evolving(&mut f.state, &field, true)
        .unwrap();
    let before = f.state.value_predicates().len();
    engine
        .access_evolving(&mut f.state, &Region::whole(a), true)
        .unwrap();
    let g = engine.boolean_evolving(&mut f.state, &field).unwrap();
    assert_ne!(g, f.state.guards.truth());
    assert_ne!(g, f.state.guards.falsehood());
    assert_eq!(f.state.value_predicates().len(), before + 2);
    assert_eq!(condition(&mut f, unrelated), unchanged);
}

#[test]
fn dynamic_sequence_writes_invalidate_potential_aliases_but_disjoint_writes_do_not() {
    let mut f = Fixture::new();
    let bit = f
        .types
        .intern(Type::Builtin(BuiltinTypeKind::Bool))
        .unwrap();
    let ty = f.types.intern(Type::Sequence(bit)).unwrap();
    let a = f.label(0);
    f.birth(
        a,
        &ValueShape {
            ty,
            children: BTreeMap::from([
                (Component::Index(0), ValueShape::leaf(bit)),
                (Component::Index(1), ValueShape::leaf(bit)),
            ]),
            opaque: false,
        },
    );
    let (literal, _) = boolean(&mut f, 1, Some(false));
    let selection = f.ids.fresh_selection(NodeId::new(1));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let zero = Region::whole(a).component(Component::Index(0));
    let one = Region::whole(a).component(Component::Index(1));
    engine
        .set_boolean_evolving(&mut f.state, &zero, true)
        .unwrap();
    engine
        .set_boolean_evolving(&mut f.state, &one, false)
        .unwrap();
    engine
        .write_evolving(&mut f.state, &zero, &Region::whole(literal))
        .unwrap();
    assert_eq!(
        engine.boolean_evolving(&mut f.state, &one).unwrap(),
        f.state.guards.falsehood()
    );
    engine
        .select_element_evolving(
            &mut f.state,
            &Region::whole(a),
            None,
            selection,
            &ValueShape::leaf(bit),
        )
        .unwrap();
    let selected = Region::whole(a).component(Component::Selected(selection));
    engine
        .write_evolving(&mut f.state, &selected, &Region::whole(literal))
        .unwrap();
    for other in [&zero, &one] {
        let value = engine.boolean_evolving(&mut f.state, other).unwrap();
        assert_ne!(value, f.state.guards.truth());
        assert_ne!(value, f.state.guards.falsehood());
    }
    assert_eq!(
        engine.boolean_evolving(&mut f.state, &selected).unwrap(),
        f.state.guards.falsehood()
    );
}

#[test]
fn enum_choices_follow_storage_through_acquisition_and_restitution() {
    let mut f = Fixture::new();
    let (_, left, right, shape) = finalization_tests::choice(&mut f);
    let [a, b] = [f.label(0), f.label(1)];
    let original = f.birth(a, &shape);
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let first = engine
        .partition_evolving_alternatives(&mut f.state, &original)
        .unwrap();
    assert_eq!(
        f.state.guards.or(first[&left], first[&right]).unwrap(),
        f.state.guards.truth()
    );
    assert_eq!(
        f.state.guards.and(first[&left], first[&right]).unwrap(),
        f.state.guards.falsehood()
    );
    let count = f.state.value_predicates().len();
    let loan = position(&f.acquire(Region::whole(a), b, ACQUIRE));
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert_eq!(
        engine
            .partition_evolving_alternatives(&mut f.state, &loan)
            .unwrap(),
        first
    );
    assert!(
        engine
            .partition_evolving_alternatives(&mut f.state, &original)
            .is_err()
    );
    f.restore(Region::whole(b));
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert_eq!(
        engine
            .partition_evolving_alternatives(&mut f.state, &original)
            .unwrap(),
        first
    );
    assert_eq!(f.state.value_predicates().len(), count);
}

#[test]
fn a_known_enum_tag_requires_no_new_unknown_decision() {
    let mut f = Fixture::new();
    let (_, left, right, shape) = finalization_tests::choice(&mut f);
    let a = f.label(0);
    let original = f.birth(a, &shape);
    f.operation(&Operation::RestrictAlternatives {
        source: Region::whole(a),
        allowed: [right].into(),
    });
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let choices = engine
        .partition_evolving_alternatives(&mut f.state, &original)
        .unwrap();
    assert_eq!(choices[&left], f.state.guards.falsehood());
    assert_eq!(choices[&right], f.state.guards.truth());
    assert!(f.state.value_predicates().is_empty());
}

#[test]
fn a_three_variant_value_has_exclusive_exhaustive_tag_guards_not_case_index_bits() {
    let mut f = Fixture::new();
    let (ty, _, _, shape) = finalization_tests::choice(&mut f);
    let Type::Enum { symbol, .. } = f.types.get(ty).unwrap() else {
        unreachable!()
    };
    let members = f.symbols.symbol(*symbol).unwrap().member_scope.unwrap();
    f.symbols
        .declare(
            members,
            "Empty",
            crate::symbol::SymbolKind::Variant,
            NodeId::new(4),
        )
        .unwrap();
    let a = f.label(0);
    let original = f.birth(a, &shape);
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let choices = engine
        .partition_evolving_alternatives(&mut f.state, &original)
        .unwrap();
    assert_eq!(choices.len(), 3);
    let mut covered = f.state.guards.falsehood();
    for &under in choices.values() {
        assert_eq!(
            f.state.guards.and(covered, under).unwrap(),
            f.state.guards.falsehood()
        );
        covered = f.state.guards.or(covered, under).unwrap();
    }
    assert_eq!(covered, f.state.guards.truth());
    assert_eq!(f.state.value_predicates().len(), 2);
    assert!(f.state.value_predicates().iter().all(|p| p.source
        == ValuePredicateSource::Storage(original.address)
        && matches!(p.test, ValueTest::Alternative(_))));
}

#[test]
fn twelve_independent_sum_values_finalize_with_twelve_shared_decisions_not_4096_worlds() {
    let mut f = Fixture::new();
    let (ty, _, _, shape) = finalization_tests::choice(&mut f);
    let count = 12;
    let tuple = f.types.intern(Type::Tuple(vec![ty; count])).unwrap();
    let a = f.label(0);
    f.birth(
        a,
        &ValueShape {
            ty: tuple,
            children: (0..count)
                .map(|i| (Component::Index(i as u64), shape.clone()))
                .collect(),
            opaque: false,
        },
    );
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_operation_evolving(
            &mut f.state,
            &Operation::Finalize {
                source: Region::whole(a),
            },
        )
        .unwrap();
    let mut actions = vec![];
    let mut decisions = 0;
    loop {
        match cursor
            .next(&mut engine, &mut f.state, &EffectTable::default())
            .unwrap()
        {
            OperationEvent::Effect(FinalizationEvent::Action(action)) => actions.push(action),
            OperationEvent::Effect(FinalizationEvent::Alternatives { position, when }) => {
                decisions += 1;
                engine
                    .partition_evolving_alternatives(&mut f.state, &position)
                    .unwrap();
                cursor.resume(&mut f.state, when).unwrap();
            }
            OperationEvent::Done { continuing, .. } => {
                assert_eq!(continuing, f.state.guards.truth());
                break;
            }
            event => panic!("unexpected user callback {event:?}"),
        }
    }
    assert_eq!(decisions, count);
    assert_eq!(f.state.value_predicates().len(), count);
    assert_eq!(actions.len(), 2 + 6 * count);
    // Both payload constructions/finalizations are retained for each value;
    // these are guarded witnesses, not a representative chosen outcome.
    let payloads = actions
        .iter()
        .filter(|a| a.kind == ActionKind::Destroy)
        .filter(|a| {
            a.position
                .as_known()
                .is_none_or(|p| p.as_ref().is_some_and(|p| p.path.len() == 2))
        })
        .filter(|a| {
            a.position
                .guarded_values(&mut f.state.guards, a.when)
                .unwrap()
                .iter()
                .all(|(_, p)| p.as_ref().unwrap().path.len() == 2)
        })
        .count();
    assert_eq!(payloads, 2 * count);
}

#[test]
fn a_projected_write_freezes_the_source_value_before_invalidating_may_alias_facts() {
    let mut f = Fixture::new();
    let bit = f
        .types
        .intern(Type::Builtin(BuiltinTypeKind::Bool))
        .unwrap();
    let ty = f.types.intern(Type::Sequence(bit)).unwrap();
    let a = f.label(0);
    f.birth(
        a,
        &ValueShape {
            ty,
            children: BTreeMap::from([(Component::Index(0), ValueShape::leaf(bit))]),
            opaque: false,
        },
    );
    let selection = f.ids.fresh_selection(NodeId::new(1));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let source = Region::whole(a).component(Component::Index(0));
    engine
        .set_boolean_evolving(&mut f.state, &source, true)
        .unwrap();
    engine
        .select_element_evolving(
            &mut f.state,
            &Region::whole(a),
            None,
            selection,
            &ValueShape::leaf(bit),
        )
        .unwrap();
    let target = Region::whole(a).component(Component::Selected(selection));
    engine
        .write_evolving(&mut f.state, &target, &source)
        .unwrap();
    assert_eq!(
        engine.boolean_evolving(&mut f.state, &target).unwrap(),
        f.state.guards.truth()
    );
}

fn boolean_constant(f: &mut Fixture) -> ConstantValue {
    let symbol = f
        .symbols
        .declare(
            f.symbols.root_scope(),
            "Flag",
            crate::symbol::SymbolKind::Constant,
            NodeId::new(0),
        )
        .unwrap();
    let ty = f
        .types
        .intern(Type::Builtin(BuiltinTypeKind::Bool))
        .unwrap();
    ConstantValue {
        origin: ConstantOrigin::Symbol(symbol),
        ty,
    }
}
#[test]
fn a_constant_boolean_has_a_saved_value_predicate_without_a_storage_identity() {
    let mut f = Fixture::new();
    let value = boolean_constant(&mut f);
    let ids = format!("{:?}", f.ids);
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .bind_constant_evolving(&mut f.state, SlotId(0), value)
        .unwrap();
    engine
        .bind_constant_evolving(&mut f.state, SlotId(1), value)
        .unwrap();
    let g = engine
        .assume_boolean_evolving(&mut f.state, &Place::whole(SlotId(0)), true)
        .unwrap();
    assert_eq!(
        engine
            .constant_boolean_evolving(&mut f.state, value)
            .unwrap(),
        g
    );
    assert_eq!(
        engine
            .assume_boolean_evolving(&mut f.state, &Place::whole(SlotId(1)), false)
            .unwrap(),
        f.state.guards.falsehood()
    );
    assert_eq!(f.state.encountered_here(), 0);
    assert_eq!(format!("{:?}", f.ids), ids);
    assert_eq!(f.state.value_predicates().len(), 1);
    assert_eq!(
        f.state.value_predicates()[0].source,
        ValuePredicateSource::Constant(value)
    );
    assert_eq!(f.state.value_predicates()[0].when, f.state.guards.truth());
}

#[test]
fn materializing_a_boolean_constant_preserves_its_contents_correlation_until_a_write() {
    let mut f = Fixture::new();
    let value = boolean_constant(&mut f);
    let [a, b] = [f.label(0), f.label(1)];
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let g = engine
        .constant_boolean_evolving(&mut f.state, value)
        .unwrap();
    engine
        .materialize_evolving(&mut f.state, value, a, &ValueShape::leaf(value.ty))
        .unwrap();
    assert_eq!(
        engine
            .boolean_evolving(&mut f.state, &Region::whole(a))
            .unwrap(),
        g
    );
    engine
        .create_evolving(&mut f.state, b, &ValueShape::leaf(value.ty), false)
        .unwrap();
    engine
        .set_boolean_evolving(&mut f.state, &Region::whole(b), false)
        .unwrap();
    engine
        .write_evolving(&mut f.state, &Region::whole(a), &Region::whole(b))
        .unwrap();
    assert_eq!(
        engine
            .boolean_evolving(&mut f.state, &Region::whole(a))
            .unwrap(),
        f.state.guards.falsehood()
    );
    assert_eq!(
        engine
            .constant_boolean_evolving(&mut f.state, value)
            .unwrap(),
        g
    );
}

#[test]
fn rollback_discards_unpublished_constant_predicates_and_their_origin_rows() {
    let mut f = Fixture::new();
    let value = boolean_constant(&mut f);
    f.state.take_changed_resources().unwrap();
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut discarded = None;
    let failed: Result<(), ValidationError> = f.state.transaction(|state| {
        discarded = Some(engine.constant_boolean_evolving(state, value)?);
        Err(ValidationError::UnresolvedExit)
    });
    assert!(failed.is_err());
    assert!(f.state.value_predicates().is_empty());
    assert!(f.state.take_changed_resources().unwrap().is_empty());
    let g = engine
        .constant_boolean_evolving(&mut f.state, value)
        .unwrap();
    assert_ne!(Some(g), discarded);
    assert_eq!(f.state.value_predicates().len(), 1);
}

#[test]
fn guarded_signature_refresh_reopens_only_the_written_reach_and_preserves_the_owner() {
    let mut f = Fixture::new();
    let (_, left, right, shape) = finalization_tests::choice(&mut f);
    let [a, b] = [f.label(0), f.label(1)];
    let original = f.birth(a, &shape);
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let first = engine
        .partition_evolving_alternatives(&mut f.state, &original)
        .unwrap();
    let all = f.state.guards.truth();
    let write = f.state.guards.new_predicate();
    let skip = f.state.guards.not(write).unwrap();
    let loan = position(&f.acquire(Region::whole(a), b, ACQUIRE));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    f.state.set_reachable(write).unwrap();
    engine
        .refresh_alternatives(&mut f.state, &loan, &shape, &mut vec![])
        .unwrap();
    f.state.set_reachable(all).unwrap();
    f.restore(Region::whole(b));
    assert_eq!(f.available(&original), all);
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let now = engine
        .partition_evolving_alternatives(&mut f.state, &original)
        .unwrap();
    assert_eq!(f.state.guards.or(now[&left], now[&right]).unwrap(), all);
    for tag in [left, right] {
        assert_eq!(
            f.state.guards.and(skip, first[&tag]).unwrap(),
            f.state.guards.and(skip, now[&tag]).unwrap()
        );
        let before = f.state.guards.and(write, first[&tag]).unwrap();
        for other in [left, right] {
            let both = f.state.guards.and(before, now[&other]).unwrap();
            assert_ne!(both, f.state.guards.falsehood());
        }
    }
}
