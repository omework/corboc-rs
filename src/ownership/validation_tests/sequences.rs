use super::*;

fn reserved(h: &mut Harness) -> LabelId {
    let ty = h.types.intern(Type::Sequence(h.scalar)).unwrap();
    let label = h.label();
    h.apply(Operation::Reserve {
        destination: label,
        shape: ValueShape::leaf(ty),
    })
    .unwrap();
    label
}

#[test]
fn sequence_initialization_is_transactional_and_records_empty_contents() {
    let mut h = Harness::new();
    let label = reserved(&mut h);
    let result = h
        .apply(Operation::InitializeSequence {
            source: Region::whole(label),
        })
        .unwrap();
    assert_eq!(
        result.actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        [ActionKind::InitializeSequence]
    );
    let tree = h
        .state
        .lookup(label)
        .unwrap()
        .owners
        .unwrap()
        .stack
        .active()
        .unwrap()
        .tree();
    assert_eq!(tree.initialized_elements(), Some(0));
    assert_eq!(tree.initialization(), Initialization::Initialized);
    assert!(matches!(
        h.assert_rollback(Operation::InitializeSequence {
            source: Region::whole(label)
        }),
        ValidationError::DestinationState { .. }
    ));
}

#[test]
fn sequence_temporary_acquisition_restores_without_finalizing_elements() {
    let mut h = Harness::new();
    let label = reserved(&mut h);
    h.apply(Operation::InitializeSequence {
        source: Region::whole(label),
    })
    .unwrap();
    let address = h.state.lookup(label).unwrap().address;
    let receiver = h.take(Region::whole(label), TEMP);
    assert_eq!(h.state.lookup(receiver).unwrap().address, address);
    assert_eq!(
        h.state
            .lookup(receiver)
            .unwrap()
            .owners
            .unwrap()
            .stack
            .active()
            .unwrap()
            .tree()
            .initialized_elements(),
        Some(0)
    );
    let restored = h.finalize(receiver).unwrap();
    assert!(restored
        .actions
        .iter()
        .all(|a| a.kind != ActionKind::FinalizeElements && a.kind != ActionKind::Destroy));
    h.access(label).unwrap();
    let ended = h.finalize(label).unwrap();
    assert_eq!(
        ended
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::FinalizeElements)
            .count(),
        1
    );
    let contents = ended
        .actions
        .iter()
        .position(|a| a.kind == ActionKind::FinalizeElements)
        .unwrap();
    let destroy = ended
        .actions
        .iter()
        .position(|a| a.kind == ActionKind::Destroy)
        .unwrap();
    assert!(contents < destroy);
}

#[test]
fn unknown_sequence_contents_are_not_empty_and_sequences_are_not_copy_scalars() {
    let mut h = Harness::new();
    let ty = h.types.intern(Type::Sequence(h.scalar)).unwrap();
    let label = h.create(ty);
    assert_eq!(
        h.state
            .lookup(label)
            .unwrap()
            .owners
            .unwrap()
            .stack
            .active()
            .unwrap()
            .tree()
            .initialized_elements(),
        None
    );
    let destination = h.label();
    assert_eq!(
        h.assert_rollback(Operation::Copy {
            source: Region::whole(label),
            destination
        }),
        ValidationError::NotScalar(ty)
    );
    assert!(h
        .finalize(label)
        .unwrap()
        .actions
        .iter()
        .any(|a| a.kind == ActionKind::FinalizeElements));
}
