use super::*;

fn contracts(h: &Harness) -> EffectTable {
    let mut table = EffectTable::default();
    let shape = ValueShape {
        ty: h.pair,
        opaque: false,
        children: BTreeMap::from([
            (Component::Index(0), ValueShape::leaf(h.text)),
            (Component::Index(1), ValueShape::opaque(h.pair)),
        ]),
    };
    table.finalizers.insert(
        h.pair,
        FinalizationContract {
            element: None,
            ty: h.pair,
            shape,
            children: BTreeMap::from([
                (Component::Index(0), h.text),
                (Component::Index(1), h.pair),
            ]),
            cleanup: None,
            mutates: false,
            proved: true,
        },
    );
    table
}
fn finalize(h: &mut Harness, table: &EffectTable, label: LabelId) -> Result<FlowResult, FlowError> {
    let mut state = FlowState::new(h.state.clone());
    state.bindings.insert(SlotId(0), label);
    let graph = FlowGraph {
        entry: BlockId(0),
        blocks: vec![FlowBlock {
            instructions: vec![LocatedInstruction {
                node: NodeId::new(1),
                instruction: FlowInstruction::Finalize(Place::whole(SlotId(0))),
            }],
            terminator: Terminator::Exit {
                unwind: 0,
                value: None,
            },
        }],
    };
    FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types))
        .with_effects(table)
        .run(&graph, state)
}

#[test]
fn opaque_finalization_requires_a_contract_and_emits_one_recursive_action() {
    let mut h = Harness::new();
    let label = h.label();
    h.apply(Operation::Create {
        destination: label,
        shape: ValueShape::opaque(h.pair),
    })
    .unwrap();
    let before = h.state.clone();
    let ids = format!("{:?}", h.ids);
    assert!(finalize(&mut h, &EffectTable::default(), label).is_err());
    assert_eq!(h.state, before);
    assert_eq!(format!("{:?}", h.ids), ids);
    let table = contracts(&h);
    let proof = finalize(&mut h, &table, label).unwrap();
    let history = &proof.exits[0].evidence.actions;
    assert_eq!(
        history
            .iter()
            .filter(|a| a.kind == ActionKind::FinalizeRecursive)
            .count(),
        1
    );
    assert!(
        !history
            .iter()
            .any(|a| matches!(a.kind, ActionKind::Clean | ActionKind::Destroy))
    );
    assert!(
        proof.exits[0]
            .state
            .path
            .lookup(label)
            .unwrap()
            .owners
            .unwrap()
            .stack
            .active()
            .is_none()
    );
}

#[test]
fn temporary_opaque_values_restore_without_invoking_a_finalizer_contract() {
    let mut h = Harness::new();
    let label = h.label();
    h.apply(Operation::Create {
        destination: label,
        shape: ValueShape::opaque(h.pair),
    })
    .unwrap();
    let acquired = h.take(Region::whole(label), TEMP);
    let proof = finalize(&mut h, &EffectTable::default(), acquired).unwrap();
    assert!(
        proof.exits[0]
            .evidence
            .actions
            .iter()
            .any(|a| a.kind == ActionKind::Restore)
    );
    assert!(
        !proof.exits[0]
            .evidence
            .actions
            .iter()
            .any(|a| a.kind == ActionKind::FinalizeRecursive)
    );
    let path = &proof.exits[0].state.path;
    assert_eq!(
        path.lookup(label)
            .unwrap()
            .owners
            .unwrap()
            .stack
            .active()
            .unwrap()
            .label(),
        label
    );
}

#[test]
fn known_loans_are_reified_and_restored_before_opaque_storage_is_released() {
    let mut h = Harness::new();
    let source = h.create(h.text);
    let loan = h.take(Region::whole(source), TEMP);
    let recursive = h.label();
    h.apply(Operation::Create {
        destination: recursive,
        shape: ValueShape::opaque(h.pair),
    })
    .unwrap();
    let wrapper = h.label();
    let position = h
        .apply(Operation::Compose {
            destination: wrapper,
            ty: h.pair,
            components: BTreeMap::from([
                (Component::Index(0), Region::whole(loan)),
                (Component::Index(1), Region::whole(recursive)),
            ]),
        })
        .unwrap()
        .value
        .unwrap();
    Engine::new(&mut h.ids, &h.symbols, &h.types)
        .owner_tree_mut(&mut h.state, &position)
        .unwrap()
        .set_opaque(&[], true)
        .unwrap();
    let table = contracts(&h);
    let proof = finalize(&mut h, &table, wrapper).unwrap();
    let state = &proof.exits[0].state;
    assert_eq!(
        state
            .path
            .lookup(source)
            .unwrap()
            .owners
            .unwrap()
            .stack
            .active()
            .unwrap()
            .label(),
        source
    );
    assert!(state.path.obligations().is_empty());
    let actions = &proof.exits[0].evidence.actions;
    let clean = actions
        .iter()
        .position(|a| a.kind == ActionKind::Clean && a.ty == h.pair)
        .unwrap();
    let restore = actions
        .iter()
        .position(|a| a.kind == ActionKind::Restore)
        .unwrap();
    let release = actions
        .iter()
        .rposition(|a| a.kind == ActionKind::Destroy && a.ty == h.pair)
        .unwrap();
    assert!(clean < restore && restore < release);
    assert_eq!(
        actions
            .iter()
            .filter(|a| a.kind == ActionKind::FinalizeRecursive)
            .count(),
        1
    );
}

#[test]
fn recursive_contract_mutation_respects_inherited_read_restrictions() {
    let mut h = Harness::new();
    let root = h.label();
    h.apply(Operation::Create {
        destination: root,
        shape: ValueShape {
            ty: h.pair,
            opaque: false,
            children: BTreeMap::from([(Component::Index(1), ValueShape::opaque(h.pair))]),
        },
    })
    .unwrap();
    let readonly = h.take(
        Region::whole(root),
        ParameterContract {
            send: false,
            read: true,
            retain: true,
        },
    );
    let mut table = contracts(&h);
    table.finalizers.get_mut(&h.pair).unwrap().mutates = true;
    assert!(matches!(
        finalize(&mut h, &table, readonly).unwrap_err().error,
        ValidationError::ReadOnly(_)
    ));
    h.access(readonly).unwrap();
}
