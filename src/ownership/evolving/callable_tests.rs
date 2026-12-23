use super::*;

pub(super) fn code(f: &mut Fixture, ty: TypeId, contract: ParameterContract) -> CallableEffects {
    let scope = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    CallableEffects {
        key: crate::body_typer::BodyKey {
            declaration: NodeId::new(0),
            arguments: vec![],
        },
        parameter_scope: scope,
        parameters: vec![EffectParameter {
            slot: SlotId(0),
            origin: LabelOrigin::Temporary(NodeId::new(0)),
            ty,
            contract,
            descriptor: false,
        }],
        return_type: ty,
        graph: FlowGraph {
            entry: BlockId(0),
            blocks: vec![FlowBlock {
                instructions: vec![],
                terminator: Terminator::Exit {
                    unwind: 1,
                    value: Some(SlotId(0)),
                },
            }],
        },
        origins: Default::default(),
        captures: vec![],
        is_async: false,
        return_contract: None,
    }
}
pub(super) fn settle(f: &mut Fixture, cursor: &mut EvolvingSettlement) -> Vec<EvolvingAction> {
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut actions = vec![];
    loop {
        match cursor
            .next(&mut engine, &mut f.state, &EffectTable::default())
            .unwrap()
        {
            SettlementEvent::Effect(FinalizationEvent::Action(action)) => actions.push(action),
            SettlementEvent::Done { scope, .. } => {
                assert!(matches!(scope, Some(ScopeSettlement::Complete { .. })));
                return actions;
            }
            event => panic!("effect must run: {event:?}"),
        }
    }
}

#[test]
fn saved_parameter_schemas_seed_concrete_caller_shadows_and_input_resources() {
    let mut f = Fixture::new();
    let ty = f.tuple;
    let code = code(
        &mut f,
        ty,
        ParameterContract {
            read: true,
            ..ACQUIRE
        },
    );
    let shape = ValueShape {
        ty,
        children: BTreeMap::from([
            (Component::Index(0), ValueShape::leaf(f.scalar)),
            (Component::Index(1), ValueShape::leaf(f.scalar)),
        ]),
        opaque: false,
    };
    let mut shapes = ShapeTable::default();
    shapes.shapes.insert(ty, shape);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let EvolvingBodyEntry {
        mut state,
        resources,
    } = engine.body_entry_evolving(&code, &shapes).unwrap();
    assert_eq!(resources.roots.len(), 1);
    assert_eq!(resources.origins.len(), 3);
    assert!(resources.metadata.is_empty());
    let metadata = crate::memory::ownership_consumers::prepare_entry_metadata(&resources, &code);
    assert_eq!(metadata.len(), 3);
    assert!(metadata[0].temporary);
    assert!(
        metadata
            .iter()
            .skip(1)
            .all(|value| !value.temporary)
    );
    let roots = engine
        .owned_regions_evolving(&mut state, &Place::whole(SlotId(0)))
        .unwrap();
    let positions = engine
        .resolve_evolving_regions(&mut state, &roots, false)
        .unwrap();
    let p = positions.as_known().unwrap().as_ref().unwrap();
    assert_eq!(p.address, resources.roots[0]);
    let region = state.structural(p, StructuralField::Region);
    let StructuralValue::Region(Some(region)) = region.as_known().unwrap() else {
        panic!("region")
    };
    let stack = state.stack(region).unwrap();
    let all = state.guards.truth();
    let predecessor = state
        .stacks
        .predecessor(&mut state.guards, stack, p, all)
        .unwrap();
    let Some(ConditionalTop::Owner(original)) = predecessor.as_known() else {
        panic!("real caller shadow required")
    };
    assert_ne!(original.owner, p.owner);
    assert!(matches!(
        engine.resolve_evolving(
            &mut state,
            roots.as_known().unwrap().as_ref().unwrap(),
            true
        ),
        Err(ValidationError::ReadOnly(_))
    ));
}

#[test]
fn a_call_reuses_the_scope_state_and_preserves_returned_temporary_obligations() {
    let mut f = Fixture::new();
    let ty = f.scalar;
    let code = code(&mut f, ty, ACQUIRE);
    let [a, b] = [f.label(0), f.label(1)];
    let original = f.birth(a, &ValueShape::leaf(ty));
    let receipt = position(&f.acquire(Region::whole(a), b, ACQUIRE));
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    let parent = f.state.activation();
    let arguments = vec![ConditionalFact::known(Some(Operand::Owned(Region::whole(
        b,
    ))))];
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let call = engine
        .enter_call_evolving(
            &mut f.state,
            &code,
            &arguments,
            None,
            InstructionCursor {
                block: BlockId(4),
                instruction: 3,
            },
        )
        .unwrap();
    assert_ne!(call.activation, parent);
    assert_eq!(call.actions.len(), 1);
    assert_eq!(call.actions[0].kind, ActionKind::Move);
    let incoming = call.inputs[0].as_known().unwrap().as_ref().unwrap();
    assert_eq!(incoming.address, receipt.address);
    let mut result = engine
        .begin_call_return_evolving(&mut f.state, &code, NodeId::new(2), Some(SlotId(0)))
        .unwrap();
    let actions = settle(&mut f, &mut result.settlement);
    assert_eq!(
        actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![ActionKind::Move]
    );
    assert_eq!(f.state.activation(), parent);
    assert_eq!(
        f.state.cursor(),
        &InstructionCursor {
            block: BlockId(4),
            instruction: 3
        }
    );
    assert_eq!(
        f.state.slot(SlotId(0)).unwrap().as_known(),
        Some(&SlotValue::Owned(a))
    );
    let output = result.output.as_known().unwrap().as_ref().unwrap();
    let Operand::Owned(output) = output else {
        panic!("owned return")
    };
    let value = Engine::new(&mut f.ids, &f.symbols, &f.types)
        .resolve_evolving(&mut f.state, output, false)
        .unwrap()
        .as_known()
        .unwrap()
        .as_ref()
        .unwrap()
        .clone();
    assert_eq!(value.address, original.address);
    assert_eq!(
        f.predecessor(&value).as_known(),
        Some(&ConditionalTop::Owner(original.clone()))
    );
    f.restore(output.clone());
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn call_entry_preserves_constants_and_scalar_return_materializes_only_the_constant_branch() {
    let mut f = Fixture::new();
    let ty = f.scalar;
    let code = code(&mut f, ty, ACQUIRE);
    let symbol = f
        .symbols
        .declare(
            f.symbols.root_scope(),
            "N",
            crate::symbol::SymbolKind::Constant,
            NodeId::new(1),
        )
        .unwrap();
    let constant = ConstantValue {
        origin: ConstantOrigin::Symbol(symbol),
        ty,
    };
    let g = f.state.guards.new_predicate();
    let other = f.state.guards.not(g).unwrap();
    f.state.set_reachable(g).unwrap();
    let [a, b] = [f.label(0), f.label(1)];
    f.birth(a, &ValueShape::leaf(ty));
    f.acquire(Region::whole(a), b, ACQUIRE);
    let all = f.state.guards.truth();
    f.state.set_reachable(all).unwrap();
    let argument = ConditionalFact::select(
        &f.state.guards,
        g,
        &ConditionalFact::known(Some(Operand::Owned(Region::whole(b)))),
        &ConditionalFact::known(Some(Operand::Constant(constant))),
    )
    .unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let call = engine
        .enter_call_evolving(
            &mut f.state,
            &code,
            &[argument],
            None,
            InstructionCursor {
                block: BlockId(0),
                instruction: 1,
            },
        )
        .unwrap();
    assert_eq!(call.actions.len(), 1);
    assert_eq!(call.actions[0].when, g);
    let mut result = engine
        .begin_call_return_evolving(&mut f.state, &code, NodeId::new(3), Some(SlotId(0)))
        .unwrap();
    let actions = settle(&mut f, &mut result.settlement);
    assert!(actions.iter().any(|action| action.kind == ActionKind::Materialize && action.when == other));
    assert!(actions.iter().filter(|action| action.when == g).all(|action| action.kind != ActionKind::Materialize));
    let output = result.output.guarded_values(&mut f.state.guards, other).unwrap();
    assert_eq!(output.len(), 1);
    assert!(matches!(output[0].1, Some(Operand::Owned(_))));

}

#[test]
fn a_bad_argument_type_fails_before_entering_a_call_activation() {
    let mut f = Fixture::new();
    let bit = f
        .types
        .intern(Type::Builtin(BuiltinTypeKind::Bool))
        .unwrap();
    let code = code(&mut f, bit, ACQUIRE);
    let scalar = f.scalar;
    let a = f.label(0);
    let original = f.birth(a, &ValueShape::leaf(scalar));
    let activation = f.state.activation();
    f.state.take_changed_resources().unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(matches!(
        engine.enter_call_evolving(
            &mut f.state,
            &code,
            &[ConditionalFact::known(Some(Operand::Owned(Region::whole(
                a
            ))))],
            None,
            InstructionCursor {
                block: BlockId(0),
                instruction: 0
            }
        ),
        Err(ValidationError::TypeMismatch { .. })
    ));
    assert_eq!(f.state.activation(), activation);
    assert!(f.state.take_changed_resources().unwrap().is_empty());
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn parametric_entry_keeps_stored_input_tails_as_independent_fields() {
    let mut f = Fixture::new();
    let ty = f.tuple;
    let code = code(&mut f, ty, ACQUIRE);
    let mut shapes = ShapeTable::default();
    shapes.shapes.insert(
        ty,
        ValueShape {
            ty,
            opaque: false,
            children: BTreeMap::from([
                (Component::Index(0), ValueShape::leaf(f.scalar)),
                (Component::Index(1), ValueShape::leaf(f.scalar)),
            ]),
        },
    );
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let EvolvingBodyEntry {
        mut state,
        resources,
    } = engine
        .body_entry_parametric_evolving(&code, &shapes)
        .unwrap();
    assert_eq!(resources.input_modes.len(), 2);
    let place = engine
        .owned_regions_evolving(&mut state, &Place::whole(SlotId(0)))
        .unwrap();
    let positions = engine
        .resolve_evolving_regions(&mut state, &place, false)
        .unwrap();
    let root = positions.as_known().unwrap().as_ref().unwrap();
    let all = state.guards.truth();
    for (input, mode) in &resources.input_modes {
        assert_eq!(input.parameter, 0);
        let mut position = root.clone();
        position.path.extend(&input.path);
        let region = state.structural(&position, StructuralField::Region);
        let Some(StructuralValue::Region(Some(region))) = region.as_known() else {
            panic!("missing region");
        };
        let stack = state.stack(region).unwrap();
        let tail = state
            .stacks
            .predecessor(&mut state.guards, stack, &position, all)
            .unwrap();
        let definite = tail
            .predicate(&mut state.guards, |value| {
                matches!(value, ConditionalTop::Empty)
            })
            .unwrap();
        assert_eq!(definite, *mode);
        let temporary = tail
            .predicate(&mut state.guards, |value| {
                value == &ConditionalTop::Input(input.clone())
            })
            .unwrap();
        assert_eq!(temporary, state.guards.not(*mode).unwrap());
    }
    let modes = resources.input_modes.values().copied().collect::<Vec<_>>();
    assert!(!state.guards.implies(modes[0], modes[1]).unwrap());
    assert!(!state.guards.implies(modes[1], modes[0]).unwrap());
    assert_eq!(
        state
            .value_predicates()
            .iter()
            .filter(|origin| matches!(origin.source, ValuePredicateSource::InputDisposition(_)))
            .count(),
        2
    );
}

#[test]
fn parametric_return_keeps_external_field_debts_and_runtime_dispositions() {
    let mut f = Fixture::new();
    let ty = f.tuple;
    let code = code(&mut f, ty, ACQUIRE);
    let mut shapes = ShapeTable::default();
    shapes.shapes.insert(
        ty,
        ValueShape {
            ty,
            opaque: false,
            children: BTreeMap::from([
                (Component::Index(0), ValueShape::leaf(f.scalar)),
                (Component::Index(1), ValueShape::leaf(f.scalar)),
            ]),
        },
    );
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let entry = engine
        .body_entry_parametric_evolving(&code, &shapes)
        .unwrap();
    let effects = EffectTable::default();
    assert!(entry.resources.metadata.is_empty());
    let metadata = crate::memory::ownership_consumers::prepare_entry_metadata(&entry.resources, &code);
    for value in metadata.iter()
        .filter(|value| !value.place.path.is_empty())
    {
        let origin = entry.resources.origins[&value.storage].clone();
        assert_eq!(
            entry.resources.metadata_mode(value, engine.ids, &effects),
            MetadataMode::Input(origin)
        );
    }
    let proof = GuardedBodyProof::run(&mut engine, &effects, &code, entry).unwrap();
    assert_eq!(proof.root_returns.len(), 1);
    let returned = &proof.events[proof.root_returns[0]];
    let debts = proof.restitution_facts_at(returned.point).unwrap();
    for (input, mode) in &proof.entry.input_modes {
        let inherited = debts
            .iter()
            .filter(|debt| debt.value.predecessor == SavedPredecessor::Input(input.clone()))
            .collect::<Vec<_>>();
        assert!(!inherited.is_empty(), "missing inherited debt {input:?}");
        for debt in inherited {
            let mut terms = debt.condition.terms().to_vec();
            terms.push(*mode);
            assert!(!proof.resources.guards.all_compatible(&terms).unwrap());
        }
    }
    assert!(proof.visited < 8);
    assert!(proof.resources.guards.node_count() < 64);
}
