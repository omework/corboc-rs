use super::*;

fn drain(f: &mut Fixture, label: LabelId, effects: &EffectTable) -> Vec<EvolvingAction> {
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_finalization_evolving(&mut f.state, &Region::whole(label))
        .unwrap();
    let mut actions = vec![];
    loop {
        match cursor.next(&mut engine, &mut f.state, effects).unwrap() {
            FinalizationEvent::Action(action) => actions.push(action),
            FinalizationEvent::Done { continuing } => {
                assert_eq!(f.state.reachable(), continuing);
                return actions;
            }
            event => panic!("a callback must be executed, never skipped: {event:?}"),
        }
    }
}

#[test]
fn a_temporary_finalization_restores_instead_of_cleaning_or_destroying_the_value() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    f.acquire(Region::whole(a), b, ACQUIRE);
    let actions = drain(&mut f, b, &EffectTable::default());
    assert_eq!(
        actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![ActionKind::Restore]
    );
    assert_eq!(actions[0].related.as_known(), Some(&Some(original.clone())));
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn clean_precedes_reverse_child_finalization_and_parent_destruction() {
    let mut f = Fixture::new();
    let a = f.label(0);
    let shape = ValueShape {
        ty: f.tuple,
        children: BTreeMap::from([
            (Component::Index(0), ValueShape::leaf(f.scalar)),
            (Component::Index(1), ValueShape::leaf(f.scalar)),
        ]),
        opaque: false,
    };
    f.birth(a, &shape);
    let actions = drain(&mut f, a, &EffectTable::default());
    let effects: Vec<_> = actions
        .iter()
        .map(|a| {
            (
                a.kind,
                a.position
                    .as_known()
                    .unwrap()
                    .as_ref()
                    .unwrap()
                    .path
                    .clone(),
            )
        })
        .collect();
    assert_eq!(
        effects,
        vec![
            (ActionKind::Clean, vec![]),
            (ActionKind::Clean, vec![Component::Index(1)]),
            (ActionKind::Destroy, vec![Component::Index(1)]),
            (ActionKind::Clean, vec![Component::Index(0)]),
            (ActionKind::Destroy, vec![Component::Index(0)]),
            (ActionKind::Destroy, vec![]),
        ]
    );
    assert!(matches!(
        f.state.binding(a).unwrap().as_known(),
        Some(EncounteredBinding::Ended)
    ));
}

#[test]
fn cancelled_initialization_finalizes_only_constructed_children_then_releases_storage() {
    let mut f = Fixture::new();
    let sequence = f.types.intern(Type::Sequence(f.scalar)).unwrap();
    let ty = f
        .types
        .intern(Type::Tuple(vec![sequence, f.scalar]))
        .unwrap();
    let shape = ValueShape {
        ty,
        children: BTreeMap::from([
            (Component::Index(0), ValueShape::leaf(sequence)),
            (Component::Index(1), ValueShape::leaf(f.scalar)),
        ]),
        opaque: false,
    };
    let a = f.label(0);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .create_evolving(&mut f.state, a, &shape, true)
        .unwrap();
    engine
        .begin_initialization_evolving(&mut f.state, &Region::whole(a))
        .unwrap();
    let actions = drain(&mut f, a, &EffectTable::default());
    assert_eq!(
        actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![
            ActionKind::Release,
            ActionKind::Clean,
            ActionKind::FinalizeElements,
            ActionKind::Destroy,
            ActionKind::Release
        ]
    );
    let untouched = actions
        .iter()
        .filter(|a| {
            a.position.as_known().unwrap().as_ref().unwrap().path == vec![Component::Index(1)]
        })
        .collect::<Vec<_>>();
    assert_eq!(untouched.len(), 1);
    assert_eq!(
        untouched[0].kind,
        ActionKind::Release,
        "uninitialized placeholder retirement must not construct, clean or destroy its value"
    );
}

pub(super) fn cleanup(f: &mut Fixture, ty: TypeId) -> EffectTable {
    let unit = f.types.intern(Type::Unit).unwrap();
    let key = crate::body_typer::BodyKey {
        declaration: NodeId::new(1),
        arguments: vec![],
    };
    let mut table = EffectTable::default();
    table.cleanups.insert(ty, key.clone());
    table.entries.insert(
        key.clone(),
        std::sync::Arc::new(CallableEffects {
            key,
            parameter_scope: f.symbols.root_scope(),
            parameters: vec![EffectParameter {
                slot: SlotId(0),
                origin: LabelOrigin::Temporary(NodeId::new(1)),
                ty,
                contract: ACQUIRE,
                descriptor: false,
            }],
            return_type: unit,
            graph: FlowGraph {
                entry: BlockId(0),
                blocks: vec![FlowBlock {
                    instructions: vec![],
                    terminator: Terminator::Exit {
                        unwind: 0,
                        value: None,
                    },
                }],
            },
            origins: Default::default(),
            captures: vec![],
            is_async: false,
            return_contract: None,
        }),
    );
    table
}

#[test]
fn callback_suspension_retains_only_the_continuation_and_reloads_structure_after_return() {
    let mut f = Fixture::new();
    let a = f.label(0);
    let ty = f.tuple;
    f.birth(a, &ValueShape::leaf(ty));
    let effects = cleanup(&mut f, ty);
    let child = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_finalization_evolving(&mut f.state, &Region::whole(a))
        .unwrap();
    assert!(matches!(
        cursor.next(&mut engine, &mut f.state, &effects).unwrap(),
        FinalizationEvent::Action(EvolvingAction {
            kind: ActionKind::Clean,
            ..
        })
    ));
    let FinalizationEvent::Clean { when, .. } =
        cursor.next(&mut engine, &mut f.state, &effects).unwrap()
    else {
        panic!("clean call required")
    };
    assert!(cursor.next(&mut engine, &mut f.state, &effects).is_err());
    f.state
        .enter_scope(&f.symbols, child, f.state.cursor().clone())
        .unwrap();
    assert!(cursor.resume(&mut f.state, when).is_err());
    f.state.finish_child(&Default::default(), when).unwrap();
    let shape = ValueShape {
        ty,
        children: BTreeMap::from([
            (Component::Index(0), ValueShape::leaf(f.scalar)),
            (Component::Index(1), ValueShape::leaf(f.scalar)),
        ]),
        opaque: false,
    };
    engine
        .expand_evolving(&mut f.state, &Region::whole(a), &shape)
        .unwrap();
    cursor.resume(&mut f.state, when).unwrap();
    assert!(cursor.resume(&mut f.state, when).is_err());
    let mut destroyed = vec![];
    loop {
        match cursor.next(&mut engine, &mut f.state, &effects).unwrap() {
            FinalizationEvent::Action(a) => {
                if a.kind == ActionKind::Destroy {
                    destroyed.push(
                        a.position
                            .as_known()
                            .unwrap()
                            .as_ref()
                            .unwrap()
                            .path
                            .clone(),
                    );
                }
            }
            FinalizationEvent::Done { .. } => break,
            event => panic!("unexpected callback {event:?}"),
        }
    }
    assert_eq!(
        destroyed,
        vec![vec![Component::Index(1)], vec![Component::Index(0)], vec![]]
    );
}

#[test]
fn recursive_finalization_requires_its_saved_contract_and_respects_read_effects() {
    let mut f = Fixture::new();
    let a = f.label(0);
    let p = f.birth(a, &ValueShape::opaque(f.tuple));
    let mut facts = f.state.position(&p).unwrap().clone();
    facts.read = f.state.guards.truth();
    f.state.update_position(p.clone(), facts).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_finalization_evolving(&mut f.state, &Region::whole(a))
        .unwrap();
    assert!(matches!(
        cursor.next(&mut engine, &mut f.state, &EffectTable::default()),
        Err(ValidationError::ImplementationGap(_))
    ));
    let mut table = EffectTable::default();
    table.finalizers.insert(
        f.tuple,
        FinalizationContract {
            ty: f.tuple,
            shape: ValueShape::leaf(f.tuple),
            children: Default::default(),
            cleanup: None,
            element: None,
            mutates: true,
            proved: true,
        },
    );
    let mut cursor = engine
        .begin_finalization_evolving(&mut f.state, &Region::whole(a))
        .unwrap();
    assert!(matches!(
        cursor.next(&mut engine, &mut f.state, &table),
        Err(ValidationError::ReadOnly(_))
    ));
    assert_eq!(
        f.state.position(&p).unwrap().initialization.as_known(),
        Some(&Initialization::Initialized)
    );
    table.finalizers.get_mut(&f.tuple).unwrap().mutates = false;
    let actions = drain(&mut f, a, &table);
    assert_eq!(
        actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![ActionKind::FinalizeRecursive]
    );
}

#[test]
fn a_nonreturning_clean_cannot_destroy_or_release_its_still_running_value() {
    let mut f = Fixture::new();
    let a = f.label(0);
    let ty = f.tuple;
    let p = f.birth(a, &ValueShape::leaf(ty));
    let effects = cleanup(&mut f, ty);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_finalization_evolving(&mut f.state, &Region::whole(a))
        .unwrap();
    cursor.next(&mut engine, &mut f.state, &effects).unwrap();
    assert!(matches!(
        cursor.next(&mut engine, &mut f.state, &effects).unwrap(),
        FinalizationEvent::Clean { .. }
    ));
    let none = f.state.guards.falsehood();
    cursor.resume(&mut f.state, none).unwrap();
    assert!(
        matches!(cursor.next(&mut engine,&mut f.state,&effects).unwrap(),FinalizationEvent::Done { continuing } if continuing == none)
    );
    assert_eq!(
        f.state.position(&p).unwrap().initialization.as_known(),
        Some(&Initialization::Initialized)
    );
}

pub(super) fn choice(
    f: &mut Fixture,
) -> (
    TypeId,
    crate::symbol::SymbolId,
    crate::symbol::SymbolId,
    ValueShape,
) {
    let root = f.symbols.root_scope();
    let symbol = f
        .symbols
        .declare(
            root,
            "Choice",
            crate::symbol::SymbolKind::Enum,
            NodeId::new(0),
        )
        .unwrap();
    let members = f.symbols.create_scope(root).unwrap();
    f.symbols.attach_member_scope(symbol, members);
    let left = f
        .symbols
        .declare(
            members,
            "Left",
            crate::symbol::SymbolKind::Variant,
            NodeId::new(1),
        )
        .unwrap();
    let right = f
        .symbols
        .declare(
            members,
            "Right",
            crate::symbol::SymbolKind::Variant,
            NodeId::new(2),
        )
        .unwrap();
    let ty = f
        .types
        .intern(Type::Enum {
            symbol,
            arguments: vec![],
        })
        .unwrap();
    let shape = ValueShape {
        ty,
        children: BTreeMap::from([
            (Component::Alternative(left, 0), ValueShape::leaf(f.scalar)),
            (Component::Alternative(right, 0), ValueShape::leaf(f.scalar)),
        ]),
        opaque: false,
    };
    (ty, left, right, shape)
}

#[test]
fn independent_enum_finalizers_keep_guarded_children_without_four_complete_outcomes() {
    let mut f = Fixture::new();
    let (ty, _, _, choice) = choice(&mut f);
    let tuple = f.types.intern(Type::Tuple(vec![ty, ty])).unwrap();
    let a = f.label(0);
    f.birth(
        a,
        &ValueShape {
            ty: tuple,
            children: BTreeMap::from([
                (Component::Index(0), choice.clone()),
                (Component::Index(1), choice),
            ]),
            opaque: false,
        },
    );
    let table = EffectTable::default();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_finalization_evolving(&mut f.state, &Region::whole(a))
        .unwrap();
    let mut decisions = 0;
    let mut actions = vec![];
    loop {
        match cursor.next(&mut engine, &mut f.state, &table).unwrap() {
            FinalizationEvent::Action(action) => actions.push(action),
            FinalizationEvent::Alternatives { position, when } => {
                decisions += 1;
                engine
                    .partition_evolving_alternatives(&mut f.state, &position)
                    .unwrap();
                cursor.resume(&mut f.state, when).unwrap();
            }
            FinalizationEvent::Done { continuing } => {
                assert_eq!(continuing, f.state.guards.truth());
                break;
            }
            event => panic!("unexpected user call {event:?}"),
        }
    }
    assert_eq!(decisions, 2);
    assert_eq!(actions.len(), 14);
    let mut root_destructions = 0;
    let mut payload_destructions = 0;
    for action in actions.iter().filter(|a| a.kind == ActionKind::Destroy) {
        let values = action
            .position
            .guarded_values(&mut f.state.guards, action.when)
            .unwrap();
        let path = &values[0].1.as_ref().unwrap().path;
        root_destructions += usize::from(path.is_empty());
        payload_destructions += usize::from(path.len() == 2);
    }
    assert_eq!(root_destructions, 1);
    assert_eq!(payload_destructions, 4);
}
