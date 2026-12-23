use super::*;

fn seed(h: &Harness, label: LabelId) -> FlowState {
    let mut state = FlowState::new(h.state.clone());
    state.bindings.insert(SlotId(0), label);
    state.inputs.push(h.state.lookup(label).unwrap().address);
    state
}

#[test]
fn transfer_then_restitution_reduces_to_available_with_no_outstanding_relation() {
    let mut h = Harness::new();
    let a = h.pair();
    let before = seed(&h, a).checkpoint();
    let key = super::super::canonical::key(&before, &h.ids).unwrap();
    let temporary = h.take(Region::whole(a), TEMP);
    assert!(h.access(a).is_err());
    assert_eq!(h.state.obligations().len(), 1);
    let restored = h.finalize(temporary).unwrap();
    assert!(
        restored
            .actions
            .iter()
            .any(|a| a.kind == ActionKind::Restore)
    );
    assert!(h.state.obligations().is_empty());
    assert!(h.access(a).is_ok());
    let after = seed(&h, a).checkpoint();
    assert_eq!(super::super::canonical::key(&after, &h.ids).unwrap(), key);
    assert!(before.path.obligations().is_empty());
    assert_eq!(
        before
            .path
            .position(&h.access(a).unwrap().value.unwrap())
            .unwrap()
            .initialization(),
        Initialization::Initialized
    );
    assert!(h.access(temporary).is_err()); // Consumed is not an empty new binding.
}

#[test]
fn restitution_cancels_the_debt_but_not_write_effects_or_required_operations() {
    let mut h = Harness::new();
    let a = h.create(h.scalar);
    let state = seed(&h, a);
    let graph = FlowGraph {
        entry: BlockId(0),
        blocks: vec![FlowBlock {
            instructions: vec![
                LocatedInstruction {
                    node: NodeId::new(1),
                    instruction: FlowInstruction::Bind {
                        slot: SlotId(1),
                        origin: LabelOrigin::Temporary(NodeId::new(1)),
                        value: ValueInit::Acquire {
                            source: Place::whole(SlotId(0)),
                            contract: TEMP,
                        },
                    },
                },
                LocatedInstruction {
                    node: NodeId::new(2),
                    instruction: FlowInstruction::Access {
                        source: Place::whole(SlotId(1)),
                        write: true,
                    },
                },
                LocatedInstruction {
                    node: NodeId::new(3),
                    instruction: FlowInstruction::Finalize(Place::whole(SlotId(1))),
                },
            ],
            terminator: Terminator::Exit {
                unwind: 0,
                value: None,
            },
        }],
    };
    let proof = FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types))
        .run(&graph, state)
        .unwrap();
    let exit = &proof.exits[0];
    assert!(exit.state.path.obligations().is_empty());
    assert_eq!(exit.state.effects.writes.len(), 1);
    assert_eq!(exit.state.effects.reads.len(), 1);
    assert!(
        exit.evidence
            .actions
            .iter()
            .any(|a| a.kind == ActionKind::Mutate)
    );
    assert!(
        exit.evidence
            .actions
            .iter()
            .any(|a| a.kind == ActionKind::Restore)
    );
    assert!(matches!(
        proof.steps[1].operation,
        Some(ProofOperation::Instruction(LocatedInstruction {
            instruction: FlowInstruction::Access { write: true, .. },
            ..
        }))
    ));
    let owner = exit
        .state
        .path
        .lookup(a)
        .unwrap()
        .owners
        .unwrap()
        .stack
        .active()
        .unwrap();
    assert_eq!(owner.label(), a);
    assert_eq!(owner.tree().availability(), Availability::Available);
}

#[test]
fn snapshots_share_unchanged_facts_and_isolate_partial_bounds_restrictions_and_debts() {
    let mut h = Harness::new();
    let a = h.pair();
    let base = seed(&h, a).checkpoint();
    let sibling = base.clone();
    // Scope-entry contexts isolate their transaction handles while sharing
    // immutable resource maps. No instruction needs a frame-vector snapshot.
    assert!(
        base.path.scopes()[0]
            .ownership()
            .owners
            .shares_with(&sibling.path.scopes()[0].ownership().owners)
    );
    let mut fork = base.facts.path.clone();
    let temporary = h.label();
    Engine::new(&mut h.ids, &h.symbols, &h.types)
        .apply(
            &mut fork,
            &Operation::Transfer {
                source: Region::whole(a).component(Component::Index(0)),
                destination: temporary,
                contract: READ,
            },
        )
        .unwrap();
    assert!(!std::ptr::eq(
        base.path.scopes().as_ptr(),
        fork.scopes().as_ptr()
    ));
    assert!(base.path.obligations().is_empty());
    assert_eq!(fork.obligations().len(), 1);
    let root = base
        .path
        .lookup(a)
        .unwrap()
        .owners
        .unwrap()
        .stack
        .active()
        .unwrap()
        .position();
    assert_eq!(
        base.path.position(&root).unwrap().availability(),
        Availability::Available
    );
    assert_eq!(
        fork.position(&root).unwrap().availability(),
        Availability::Partial
    );
    let mut isolated_tree = base.path.position(&root).unwrap().clone();
    assert!(isolated_tree.shares_facts_with(base.path.position(&root).unwrap()));
    let old_child = base
        .path
        .position(&root)
        .unwrap()
        .at(&[Component::Index(1)])
        .unwrap();
    isolated_tree
        .set_read(&[Component::Index(1)], true)
        .unwrap();
    isolated_tree
        .set_opaque(&[Component::Index(1)], true)
        .unwrap();
    isolated_tree
        .set_bounds(
            &[Component::Index(1)],
            PositionBounds {
                storage: old_child.address(),
                address_range: AddressExtent {
                    start: 0,
                    end: Some(8),
                },
                bounds: AddressExtent {
                    start: 0,
                    end: Some(8),
                },
                derived: false,
            },
        )
        .unwrap();
    assert!(!isolated_tree.shares_facts_with(base.path.position(&root).unwrap()));
    assert!(!old_child.is_read());
    assert!(!old_child.is_opaque());
    assert_eq!(base, sibling);
    let saved = fork.clone();
    let result = Engine::new(&mut h.ids, &h.symbols, &h.types).apply(
        &mut fork,
        &Operation::Access {
            source: Region::whole(a),
            write: true,
        },
    );
    assert!(result.is_err());
    assert_eq!(fork, saved);
    assert_eq!(base, sibling);
}

#[test]
fn opened_capture_is_current_evidence_and_closing_it_removes_the_pin() {
    let h = Harness::new();
    let mut state = FlowState::new(h.state.clone());
    let node = NodeId::new(11);
    let source = Place::whole(SlotId(0));
    state.record_trace(TraceStep::Instruction(LocatedInstruction {
        node,
        instruction: FlowInstruction::OpenCapture {
            source: source.clone(),
            outputs: vec![],
            origin: LabelOrigin::Temporary(node),
        },
    }));
    let opened = state.checkpoint();
    assert_eq!(opened.open_captures.get(&node), Some(&source));
    state.record_trace(TraceStep::Call {
        node,
        instruction: FlowInstruction::Invoke {
            callee: crate::body_typer::BodyKey {
                declaration: node,
                arguments: vec![],
            },
            arguments: vec![],
            descriptor: None,
            output: SlotId(1),
            cleanup: vec![],
        },
        body: std::sync::Arc::new(EffectTrace::default()),
    });
    assert!(state.open_captures.is_empty());
    assert_eq!(opened.open_captures.get(&node), Some(&source));
    assert_eq!(state.evidence.trace.steps.len(), 2); // Required order remains outside facts.
}
