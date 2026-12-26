use super::*;

fn increment(ty: TypeId) -> FlowInstruction {
    FlowInstruction::Compute {
        output: SlotId(1),
        origin: LabelOrigin::Temporary(NodeId::new(1)),
        computation: ScalarComputation {
            operator: crate::ast::BinaryOperatorKind::Add,
            operands: [
                ScalarOperand::Place(Place::whole(SlotId(0))),
                ScalarOperand::Bits(1),
            ],
            operand_types: [ty, ty],
            shape: ValueShape::leaf(ty),
        },
    }
}

#[test]
fn scalar_computation_reads_without_acquiring_and_preserves_input_obligations() {
    let mut h = Harness::new();
    let source = h.create(h.scalar);
    let reader = h.take(Region::whole(source), READ);
    let mut state = FlowState::new(h.state.clone());
    state.bindings.insert(SlotId(0), reader);
    let before = format!("{:?}", state.path.obligations());
    let actions = FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types))
        .execute(&mut state, &increment(h.scalar))
        .unwrap();
    assert_eq!(format!("{:?}", state.path.obligations()), before);
    assert!(actions.iter().any(|a| a.kind == ActionKind::Read));
    assert!(actions.iter().any(|a| a.kind == ActionKind::Create));
    assert!(!actions.iter().any(|a| matches!(
        a.kind,
        ActionKind::Acquire | ActionKind::Move | ActionKind::Restore | ActionKind::Mutate
    )));
    let a = state.path.lookup(reader).unwrap();
    let b = state.path.lookup(state.bindings[&SlotId(1)]).unwrap();
    assert_ne!(a.address, b.address);
    assert_eq!(a.owners.unwrap().stack.active().unwrap().label(), reader);
    assert!(matches!(
        b.owners
            .unwrap()
            .stack
            .active()
            .unwrap()
            .tree()
            .possession(),
        Possession::Definitive
    ));
}

#[test]
fn scalar_computation_rejects_a_masked_input_without_creating_an_output() {
    let mut h = Harness::new();
    let source = h.create(h.scalar);
    let _reader = h.take(Region::whole(source), TEMP);
    let mut state = FlowState::new(h.state.clone());
    state.bindings.insert(SlotId(0), source);
    let before = state.clone();
    assert!(
        FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types))
            .execute(&mut state, &increment(h.scalar))
            .is_err()
    );
    assert_eq!(state, before);
    assert!(!state.bindings.contains_key(&SlotId(1)));
}

#[test]
fn scalar_computation_cannot_manufacture_a_composite_result() {
    let mut h = Harness::new();
    let mut state = FlowState::new(h.state.clone());
    let before = state.clone();
    assert_eq!(
        FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types))
            .execute(&mut state, &increment(h.text)),
        Err(ValidationError::NotScalar(h.text))
    );
    assert_eq!(state, before);
}

#[test]
fn native_address_formation_preserves_the_original_owner_and_obligations() {
    let mut h = Harness::new();
    let native = h.types.intern(Type::Address(h.scalar)).unwrap();
    let source = h.create(h.scalar);
    let reader = h.take(Region::whole(source), READ);
    let mut state = FlowState::new(h.state.clone());
    state.bindings.insert(SlotId(0), reader);
    let original = state.path.clone();
    let source_address = state.path.lookup(reader).unwrap().address;
    let actions = FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types))
        .execute(
            &mut state,
            &FlowInstruction::AddressOf {
                source: Place::whole(SlotId(0)),
                output: SlotId(1),
                origin: LabelOrigin::Temporary(NodeId::new(1)),
                shape: ValueShape::leaf(native),
            },
        )
        .unwrap();
    assert_eq!(
        format!("{:?}", state.path.obligations()),
        format!("{:?}", original.obligations())
    );
    assert_eq!(state.path.lookup(reader).unwrap().address, source_address);
    assert_eq!(
        state
            .path
            .lookup(reader)
            .unwrap()
            .owners
            .unwrap()
            .stack
            .active()
            .unwrap()
            .label(),
        reader
    );
    assert!(!actions.iter().any(|a| matches!(
        a.kind,
        ActionKind::Acquire | ActionKind::Move | ActionKind::Mutate | ActionKind::Restore
    )));
}

#[test]
fn opaque_effects_invalidate_scalar_facts_and_reject_unavailable_operands_transactionally() {
    let mut h = Harness::new();
    let source = h.create(h.scalar);
    let mut state = FlowState::new(h.state.clone());
    state.bindings.insert(SlotId(0), source);
    let address = state.path.lookup(source).unwrap().address;
    state.booleans.insert(address, 1);
    let path = state.path.clone();
    FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types))
        .execute(
            &mut state,
            &FlowInstruction::OpaqueEffect {
                operands: vec![Place::whole(SlotId(0))],
            },
        )
        .unwrap();
    assert!(state.booleans.is_empty());
    assert_eq!(state.path, path);
    let mut bad = FlowState::new(h.state.clone());
    bad.bindings.insert(SlotId(0), source);
    bad.booleans.insert(address, 1);
    let before = bad.clone();
    assert!(
        FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types))
            .execute(
                &mut bad,
                &FlowInstruction::OpaqueEffect {
                    operands: vec![Place::whole(SlotId(0)), Place::whole(SlotId(99))]
                }
            )
            .is_err()
    );
    assert_eq!(bad, before);
}
