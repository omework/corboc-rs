use super::*;

fn future(h: &mut Harness) -> TypeId {
    h.types
        .intern(Type::Future(crate::types::CallableType {
            declaration: NodeId::new(0),
            parameters: vec![h.text],
            partial_parameters: vec![],
            contracts: vec![TEMP],
            return_type: h.scalar,
            generic_parameters: vec![],
            arguments: vec![],
            is_async: true,
            return_contract: None,
        }))
        .unwrap()
}

#[test]
fn stored_operands_preserve_the_exact_temporary_obligation_until_finalization() {
    let mut h = Harness::new();
    let ty = future(&mut h);
    let source = h.create(h.text);
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let acquired = h.take(Region::whole(source), TEMP);
    let mut state = FlowState::new(h.state.clone());
    state.bindings.insert(SlotId(0), acquired);
    let mut runner = FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types));
    runner
        .execute(
            &mut state,
            &FlowInstruction::Capture {
                ty,
                operands: vec![Place::whole(SlotId(0))],
                output: SlotId(1),
                origin: LabelOrigin::Temporary(NodeId::new(1)),
            },
        )
        .unwrap();
    let source_tree = state
        .path
        .lookup(source)
        .unwrap()
        .owners
        .unwrap()
        .stack
        .active()
        .unwrap()
        .tree();
    assert_ne!(source_tree.availability(), Availability::Available);
    let actions = runner
        .execute(
            &mut state,
            &FlowInstruction::Finalize(Place::whole(SlotId(1))),
        )
        .unwrap();
    assert!(actions.iter().any(|a| a.kind == ActionKind::Restore));
    assert!(
        !actions
            .iter()
            .any(|a| a.kind == ActionKind::Destroy && a.ty == h.text)
    );
    let owner = state
        .path
        .lookup(source)
        .unwrap()
        .owners
        .unwrap()
        .stack
        .active()
        .unwrap();
    assert_eq!(owner.label(), source);
    assert_eq!(owner.tree().availability(), Availability::Available);
}

#[test]
fn opening_a_descriptor_moves_captures_without_copying_or_releasing_their_debt() {
    let mut h = Harness::new();
    let ty = future(&mut h);
    let source = h.create(h.text);
    let acquired = h.take(Region::whole(source), TEMP);
    let mut state = FlowState::new(h.state.clone());
    state.bindings.insert(SlotId(0), acquired);
    let mut runner = FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types));
    runner
        .execute(
            &mut state,
            &FlowInstruction::Capture {
                ty,
                operands: vec![Place::whole(SlotId(0))],
                output: SlotId(1),
                origin: LabelOrigin::Temporary(NodeId::new(1)),
            },
        )
        .unwrap();
    let actions = runner
        .execute(
            &mut state,
            &FlowInstruction::OpenCapture {
                source: Place::whole(SlotId(1)),
                outputs: vec![SlotId(2)],
                origin: LabelOrigin::Temporary(NodeId::new(2)),
            },
        )
        .unwrap();
    assert!(
        !actions
            .iter()
            .any(|a| matches!(a.kind, ActionKind::Copy | ActionKind::Restore))
    );
    assert!(matches!(
        state
            .path
            .lookup(state.bindings[&SlotId(2)])
            .unwrap()
            .owners
            .unwrap()
            .stack
            .active()
            .unwrap()
            .tree()
            .possession(),
        Possession::Temporary(_)
    ));
    runner
        .execute(
            &mut state,
            &FlowInstruction::Finalize(Place::whole(SlotId(2))),
        )
        .unwrap();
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
}

#[test]
fn a_suspension_checks_destruction_without_changing_the_resumption_state() {
    let mut h = Harness::new();
    let source = h.create(h.text);
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let acquired = h.take(Region::whole(source), READ);
    let mut state = FlowState::new(h.state.clone());
    state.bindings.insert(SlotId(0), acquired);
    let before = state.clone();
    let mut runner = FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types));
    runner.suspension_base = Some(1);
    let proof = runner.check_suspension(&state, NodeId::new(3)).unwrap();
    assert_eq!(state, before);
    assert_eq!(proof.state, before.checkpoint());
    assert_eq!(proof.destruction.len(), 1);
    let (destroyed, actions) = &proof.destruction[0];
    assert_eq!(destroyed.path.scopes().len(), 1);
    assert_eq!(
        destroyed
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
    assert!(actions.iter().any(|a| a.kind == ActionKind::Restore));
    assert!(
        !actions
            .iter()
            .any(|a| a.kind == ActionKind::Destroy && a.ty == h.text)
    );
}
