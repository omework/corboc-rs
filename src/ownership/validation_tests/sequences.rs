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
    assert!(
        restored
            .actions
            .iter()
            .all(|a| a.kind != ActionKind::FinalizeElements && a.kind != ActionKind::Destroy)
    );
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
    assert!(
        h.finalize(label)
            .unwrap()
            .actions
            .iter()
            .any(|a| a.kind == ActionKind::FinalizeElements)
    );
}

fn sequence(h: &mut Harness, element: TypeId, empty: bool) -> LabelId {
    let ty = h.types.intern(Type::Sequence(element)).unwrap();
    if !empty {
        return h.create(ty);
    }
    let label = h.label();
    h.apply(Operation::Reserve {
        destination: label,
        shape: ValueShape::leaf(ty),
    })
    .unwrap();
    h.apply(Operation::InitializeSequence {
        source: Region::whole(label),
    })
    .unwrap();
    label
}

fn append(h: &mut Harness, seq: LabelId, item: LabelId) -> Transition {
    let selection = h.ids.fresh_selection(NodeId::new(1));
    h.apply(Operation::AppendSequence {
        sequence: Region::whole(seq),
        item: Region::whole(item),
        selection,
    })
    .unwrap()
}

fn tree(h: &Harness, label: LabelId) -> &OwnershipTree {
    h.state
        .lookup(label)
        .unwrap()
        .owners
        .unwrap()
        .stack
        .active()
        .unwrap()
        .tree()
}

fn item_with_debt(h: &mut Harness, target: LabelId) -> LabelId {
    let acquired = h.take(Region::whole(target), TEMP);
    let definitive = h.create(h.text);
    let item = h.label();
    h.apply(Operation::Compose {
        destination: item,
        ty: h.pair,
        components: BTreeMap::from([
            (Component::Index(0), Region::whole(acquired)),
            (Component::Index(1), Region::whole(definitive)),
        ]),
    })
    .unwrap();
    item
}

#[test]
fn append_initializes_an_independent_scalar_copy_under_the_retain_contract() {
    let mut h = Harness::new();
    let scalar = h.scalar;
    let seq = sequence(&mut h, scalar, true);
    let item = h.create(scalar);
    let original = tree(&h, item).clone();
    let result = append(&mut h, seq, item);
    let inserted = result.value.unwrap();
    assert_eq!(inserted.path, [Component::Index(0)]);
    let copied = h.state.position(&inserted).unwrap().address();
    assert_ne!(copied, original.address());
    assert!(
        result
            .actions
            .iter()
            .any(|a| a.kind == ActionKind::Copy && a.region == copied)
    );
    assert_eq!(
        result
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Destroy && a.region == original.address())
            .count(),
        1
    );
    assert!(matches!(
        h.access(item),
        Err(ValidationError::Unavailable(_))
    ));
    assert_eq!(tree(&h, seq).initialized_elements(), Some(1));
    assert_eq!(
        tree(&h, seq).sequence_contents().unwrap().inserted()[0].component,
        Component::Index(0)
    );
    let finalized = h.finalize(seq).unwrap();
    assert_eq!(
        finalized
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Destroy && a.region == copied)
            .count(),
        1
    );
    assert!(
        !finalized
            .actions
            .iter()
            .any(|a| a.kind == ActionKind::FinalizeElements)
    );
}

#[test]
fn inserted_item_preserves_contained_debts_and_finalizes_exactly_once() {
    let mut h = Harness::new();
    let pair = h.pair;
    let seq = sequence(&mut h, pair, true);
    let target = h.create(h.text);
    let item = item_with_debt(&mut h, target);
    let original = tree(&h, item).clone();
    let inserted = append(&mut h, seq, item).value.unwrap();
    let debts = h.state.obligations();
    assert_eq!(debts.len(), 1);
    assert_eq!(
        debts[0].holder.path,
        [Component::Index(0), Component::Index(0)]
    );
    assert_eq!(h.state.position(&inserted), Some(&original));
    let saved_target = debts[0].target.position.clone();
    assert!(h.access(target).is_err());
    let result = h.finalize(seq).unwrap();
    h.access(target).unwrap();
    assert!(h.state.obligations().is_empty());
    assert_eq!(
        result
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Restore && a.related.as_ref() == Some(&saved_target))
            .count(),
        1
    );
    assert_eq!(
        result
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Clean && a.region == original.address())
            .count(),
        1
    );
    assert_eq!(
        result
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Destroy && a.region == original.address())
            .count(),
        1
    );
    assert!(
        !result
            .actions
            .iter()
            .any(|a| a.kind == ActionKind::FinalizeElements)
    );
}

#[test]
fn sequence_acquisition_and_boundary_transfer_preserve_inserted_debts() {
    let mut h = Harness::new();
    let pair = h.pair;
    let seq = sequence(&mut h, pair, true);
    let target = h.create(h.text);
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let acquired_seq = h.take(Region::whole(seq), TEMP);
    let item = item_with_debt(&mut h, target);
    append(&mut h, acquired_seq, item);
    let restored = h.finalize(acquired_seq).unwrap();
    assert!(
        restored
            .actions
            .iter()
            .all(|a| a.kind != ActionKind::Destroy)
    );
    h.exit(&[]).unwrap();
    h.access(seq).unwrap();
    assert!(h.access(target).is_err());
    assert_eq!(
        tree(&h, seq).sequence_contents().unwrap().inserted().len(),
        1
    );
    let transferred = h.take(Region::whole(seq), RETAIN);
    assert!(h.access(seq).is_err());
    h.finalize(transferred).unwrap();
    h.access(target).unwrap();
    assert!(h.state.obligations().is_empty());
}

#[test]
fn several_insertions_keep_distinct_targets_and_reverse_finalization_order() {
    let mut h = Harness::new();
    let pair = h.pair;
    let seq = sequence(&mut h, pair, true);
    let first = h.create(h.text);
    let second = h.create(h.text);
    let a = item_with_debt(&mut h, first);
    let a_address = tree(&h, a).address();
    append(&mut h, seq, a);
    let b = item_with_debt(&mut h, second);
    let b_address = tree(&h, b).address();
    append(&mut h, seq, b);
    assert_eq!(h.state.obligations().len(), 2);
    let result = h.finalize(seq).unwrap();
    let destroyed = result
        .actions
        .iter()
        .filter(|a| a.kind == ActionKind::Destroy)
        .map(|a| a.region)
        .collect::<Vec<_>>();
    assert!(
        destroyed.iter().position(|a| *a == b_address).unwrap()
            < destroyed.iter().position(|a| *a == a_address).unwrap()
    );
    h.access(first).unwrap();
    h.access(second).unwrap();
}

#[test]
fn append_rejects_temporary_partial_read_and_derived_inputs_transactionally() {
    let mut h = Harness::new();
    let scalar = h.scalar;
    let seq = sequence(&mut h, scalar, true);
    let value = h.create(scalar);
    let temporary = h.take(Region::whole(value), TEMP);
    let selection = h.ids.fresh_selection(NodeId::new(0));
    assert!(matches!(
        h.assert_rollback(Operation::AppendSequence {
            sequence: Region::whole(seq),
            item: Region::whole(temporary),
            selection,
        }),
        ValidationError::ExistingObligation(_)
    ));
    h.finalize(temporary).unwrap();
    let read = h.take(Region::whole(seq), READ);
    assert!(matches!(
        h.assert_rollback(Operation::AppendSequence {
            sequence: Region::whole(read),
            item: Region::whole(value),
            selection,
        }),
        ValidationError::ReadOnly(_)
    ));
    h.finalize(read).unwrap();
    let pair = h.pair();
    assert!(matches!(
        h.assert_rollback(Operation::AppendSequence {
            sequence: Region::whole(seq),
            item: Region::whole(pair),
            selection,
        }),
        ValidationError::TypeMismatch { .. }
    ));
    let byte = h
        .types
        .intern(Type::Builtin(crate::ast::BuiltinTypeKind::U8))
        .unwrap();
    let bytes = sequence(&mut h, byte, true);
    let selected = h.ids.fresh_selection(NodeId::new(1));
    let interval = h
        .apply(Operation::SelectInterval {
            source: Region::whole(bytes),
            interval: ByteRange::new(0, 0).unwrap(),
            selection: selected,
        })
        .unwrap()
        .value
        .unwrap();
    let item = h.create(byte);
    assert!(matches!(
        h.assert_rollback(Operation::AppendSequence {
            sequence: Region {
                label: bytes,
                path: interval.path
            },
            item: Region::whole(item),
            selection,
        }),
        ValidationError::Bounds(BoundsError::OutOfBounds)
    ));
}

#[test]
fn inserted_item_cannot_outlive_a_contained_restitution_destination() {
    let mut h = Harness::new();
    let pair = h.pair;
    let seq = sequence(&mut h, pair, true);
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let target = h.create(h.text);
    let item = item_with_debt(&mut h, target);
    append(&mut h, seq, item);
    let before = h.state.clone();
    assert!(h.exit(&[]).is_err());
    assert_eq!(h.state, before);
}

#[test]
fn unknown_prefix_keeps_insertions_and_declines_unproved_prefix_finalization() {
    let mut h = Harness::new();
    let scalar = h.scalar;
    let seq = sequence(&mut h, scalar, false);
    let first = h.create(scalar);
    let saved = h.ids.fresh_selection(NodeId::new(1));
    h.apply(Operation::AppendSequence {
        sequence: Region::whole(seq),
        item: Region::whole(first),
        selection: saved,
    })
    .unwrap();
    let contents = tree(&h, seq).sequence_contents().unwrap();
    assert_eq!(contents.incoming_elements(), None);
    assert_eq!(
        contents.inserted(),
        &[StoredElement {
            selection: saved,
            component: Component::Element(saved)
        }]
    );
    let second = h.create(scalar);
    assert!(matches!(
        h.assert_rollback(Operation::AppendSequence {
            sequence: Region::whole(seq),
            item: Region::whole(second),
            selection: saved
        }),
        ValidationError::ImplementationGap(_)
    ));
    let acquired = h.take(Region::whole(seq), TEMP);
    h.finalize(acquired).unwrap();
    let before = tree(&h, seq).clone();
    h.apply(Operation::PruneSelections).unwrap();
    assert_eq!(tree(&h, seq), &before);
    assert!(
        matches!(h.assert_rollback(Operation::Finalize { source: Region::whole(seq) }), ValidationError::ImplementationGap(message) if message.contains("incoming-prefix"))
    );
}

#[test]
fn append_partial_retain_and_duplicate_execution_identity_are_rejected() {
    let mut h = Harness::new();
    let text = h.text;
    let seq = sequence(&mut h, text, true);
    let pair = h.pair();
    let selection = h.ids.fresh_selection(NodeId::new(0));
    assert!(matches!(
        h.assert_rollback(Operation::AppendSequence {
            sequence: Region::whole(seq),
            item: Region::whole(pair).component(Component::Index(0)),
            selection,
        }),
        ValidationError::PartialRetain(_)
    ));
    let a = h.create(text);
    h.apply(Operation::AppendSequence {
        sequence: Region::whole(seq),
        item: Region::whole(a),
        selection,
    })
    .unwrap();
    let b = h.create(text);
    assert!(
        matches!(h.assert_rollback(Operation::AppendSequence { sequence: Region::whole(seq), item: Region::whole(b), selection }), ValidationError::ImplementationGap(message) if message.contains("reused"))
    );
}

#[test]
fn known_length_overflow_does_not_consume_the_item_or_erase_length_evidence() {
    let mut h = Harness::new();
    let scalar = h.scalar;
    let seq = sequence(&mut h, scalar, true);
    let position = h.access(seq).unwrap().value.unwrap();
    Engine::new(&mut h.ids, &h.symbols, &h.types)
        .owner_tree_mut(&mut h.state, &position)
        .unwrap()
        .set_initialized_elements(&[], Some(u64::MAX))
        .unwrap();
    let item = h.create(scalar);
    let selection = h.ids.fresh_selection(NodeId::new(0));
    assert_eq!(
        h.assert_rollback(Operation::AppendSequence {
            sequence: Region::whole(seq),
            item: Region::whole(item),
            selection
        }),
        ValidationError::Bounds(BoundsError::Overflow)
    );
    h.access(item).unwrap();
}

#[test]
fn dynamic_inserted_element_acquisition_masks_the_sequence_and_keeps_its_identity() {
    let mut h = Harness::new();
    let text = h.text;
    let seq = sequence(&mut h, text, false);
    let item = h.create(text);
    let inserted = append(&mut h, seq, item).value.unwrap();
    let original = h.state.position(&inserted).unwrap().clone();
    let selected = Region {
        label: seq,
        path: inserted.path.clone(),
    };
    let acquired = h.take(selected, TEMP);
    assert!(matches!(
        h.access(seq),
        Err(ValidationError::Unavailable(_))
    ));
    h.finalize(acquired).unwrap();
    h.apply(Operation::PruneSelections).unwrap();
    h.access(seq).unwrap();
    assert_eq!(h.state.position(&inserted), Some(&original));
}

#[test]
fn returning_a_sequence_rebases_inserted_links_to_the_surviving_owner() {
    let mut h = Harness::new();
    let target = h.create(h.text);
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let pair = h.pair;
    let seq = sequence(&mut h, pair, true);
    let item = item_with_debt(&mut h, target);
    let item_address = tree(&h, item).address();
    append(&mut h, seq, item);
    let returned = h.label();
    h.exit(&[Survivor {
        source: Region::whole(seq),
        destination: returned,
    }])
    .unwrap();
    assert_eq!(
        tree(&h, returned).children()[&Component::Index(0)].address(),
        item_address
    );
    assert!(h.access(target).is_err());
    h.finalize(returned).unwrap();
    h.access(target).unwrap();
    assert!(h.state.obligations().is_empty());
}
