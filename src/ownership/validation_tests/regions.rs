use super::*;

fn sequence(h: &mut Harness, element: TypeId) -> LabelId {
    let ty = h.types.intern(Type::Sequence(element)).unwrap();
    h.create(ty)
}
fn bytes(h: &mut Harness) -> (LabelId, TypeId) {
    let ty = h.types.intern(Type::Builtin(BuiltinTypeKind::U8)).unwrap();
    let label = sequence(h, ty);
    (label, ty)
}
fn select(h: &mut Harness, source: LabelId, index: Option<u64>, ty: TypeId) -> Region {
    select_shape(h, source, index, ValueShape::leaf(ty))
}
fn select_shape(h: &mut Harness, source: LabelId, index: Option<u64>, shape: ValueShape) -> Region {
    let selection = h.ids.fresh_selection(NodeId::new(700));
    let value = h
        .apply(Operation::SelectElement {
            source: Region::whole(source),
            index,
            selection,
            shape,
        })
        .unwrap()
        .value
        .unwrap();
    Region {
        label: source,
        path: value.path,
    }
}
fn interval(h: &mut Harness, source: LabelId, start: u64, end: u64) -> Region {
    let selection = h.ids.fresh_selection(NodeId::new(701));
    let value = h
        .apply(Operation::SelectInterval {
            source: Region::whole(source),
            interval: ByteRange::new(start, end).unwrap(),
            selection,
        })
        .unwrap()
        .value
        .unwrap();
    Region {
        label: source,
        path: value.path,
    }
}

#[test]
fn scalar_copies_from_element_regions_leave_no_restitution_or_duplicate_destruction() {
    let mut h = Harness::new();
    let scalar = h.scalar;
    let source = sequence(&mut h, scalar);
    for index in [Some(0), Some(0), None] {
        let element = select(&mut h, source, index, scalar);
        let destination = h.label();
        let copy = h
            .apply(Operation::Copy {
                source: element.clone(),
                destination,
            })
            .unwrap();
        let copied = copy.value.unwrap();
        assert_ne!(
            copied.address,
            h.apply(Operation::Access {
                source: element,
                write: false
            })
            .unwrap()
            .value
            .unwrap()
            .address
        );
        assert_eq!(
            h.state.position(&copied).unwrap().possession(),
            &Possession::Definitive
        );
        h.access(source).unwrap();
        assert!(h.state.obligations().is_empty());
        h.finalize(destination).unwrap();
    }
    let ended = h.finalize(source).unwrap();
    assert_eq!(
        ended
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::FinalizeElements)
            .count(),
        1
    );
    assert_eq!(
        ended
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Destroy)
            .count(),
        1
    );
}

#[test]
fn disjoint_elements_and_intervals_restore_only_their_own_regions() {
    let mut h = Harness::new();
    let (source, byte) = bytes(&mut h);
    let first_region = select(&mut h, source, Some(0), byte);
    let first = h.take(first_region.clone(), TEMP);
    let middle_region = interval(&mut h, source, 1, 3);
    let middle = h.take(middle_region.clone(), TEMP);
    let last = select(&mut h, source, Some(3), byte);
    h.apply(Operation::Access {
        source: last,
        write: true,
    })
    .unwrap();
    let selection = h.ids.fresh_selection(NodeId::new(702));
    assert_eq!(
        h.assert_rollback(Operation::SelectElement {
            source: Region::whole(source),
            index: Some(2),
            selection,
            shape: ValueShape::leaf(byte),
        }),
        ValidationError::OverlappingRegions
    );
    assert!(matches!(
        h.access(source),
        Err(ValidationError::Unavailable(_))
    ));
    let restored = h.finalize(first).unwrap();
    assert_eq!(
        restored.actions[0].related.as_ref().unwrap().path,
        first_region.path
    );
    select(&mut h, source, Some(0), byte);
    assert!(h.access(source).is_err());
    let restored = h.finalize(middle).unwrap();
    assert_eq!(
        restored.actions[0].related.as_ref().unwrap().path,
        middle_region.path
    );
    h.access(source).unwrap();
    assert!(h.state.obligations().is_empty());
}

#[test]
fn overlapping_elements_and_ranges_are_rejected_in_both_orders_transactionally() {
    for range_first in [false, true] {
        let mut h = Harness::new();
        let (source, byte) = bytes(&mut h);
        if range_first {
            let region = interval(&mut h, source, 2, 5);
            let held = h.take(region, TEMP);
            let selection = h.ids.fresh_selection(NodeId::new(703));
            assert_eq!(
                h.assert_rollback(Operation::SelectElement {
                    source: Region::whole(source),
                    index: Some(4),
                    selection,
                    shape: ValueShape::leaf(byte),
                }),
                ValidationError::OverlappingRegions
            );
            h.finalize(held).unwrap();
        } else {
            let region = select(&mut h, source, Some(4), byte);
            let held = h.take(region, TEMP);
            let selection = h.ids.fresh_selection(NodeId::new(704));
            assert_eq!(
                h.assert_rollback(Operation::SelectInterval {
                    source: Region::whole(source),
                    interval: ByteRange::new(2, 5).unwrap(),
                    selection,
                }),
                ValidationError::OverlappingRegions
            );
            h.finalize(held).unwrap();
        }
        h.access(source).unwrap();
    }
}

#[test]
fn empty_intervals_mask_no_element_but_keep_their_own_live_target() {
    let mut h = Harness::new();
    let (source, byte) = bytes(&mut h);
    let element = select(&mut h, source, Some(2), byte);
    let held = h.take(element, TEMP);
    let empty = interval(&mut h, source, 2, 2);
    let empty = h.take(empty, TEMP);
    h.finalize(held).unwrap();
    h.access(source).unwrap();
    assert_eq!(h.state.obligations().len(), 1);
    h.assert_rollback(Operation::Finalize {
        source: Region::whole(source),
    });
    h.finalize(empty).unwrap();
    h.finalize(source).unwrap();
}

#[test]
fn selection_ids_never_prove_unknown_indices_disjoint_and_coordinates_are_frozen() {
    let mut h = Harness::new();
    let (source, byte) = bytes(&mut h);
    let selected = select(&mut h, source, None, byte);
    let held = h.take(selected, TEMP);
    for index in [None, Some(1)] {
        let selection = h.ids.fresh_selection(NodeId::new(705));
        let error = h.assert_rollback(Operation::SelectElement {
            source: Region::whole(source),
            index,
            selection,
            shape: ValueShape::leaf(byte),
        });
        assert!(
            matches!(error, ValidationError::ImplementationGap(m) if m.contains("disjointness"))
        );
        assert_eq!(h.ids.selection_region(selection), None);
    }
    h.finalize(held).unwrap();
    let region = select(&mut h, source, Some(2), byte);
    let Component::Selected(selection) = region.path[0] else {
        panic!()
    };
    assert_eq!(
        h.ids.selection_region(selection),
        Some(SelectionRegion::Element(Some(2)))
    );
    h.assert_rollback(Operation::SelectElement {
        source: Region::whole(source),
        index: Some(3),
        selection,
        shape: ValueShape::leaf(byte),
    });
    let held = h.take(region.clone(), TEMP);
    let effects = h.finalize(held).unwrap();
    assert_eq!(
        effects.actions[0].related.as_ref().unwrap().path,
        region.path
    );
    assert_eq!(
        h.ids.selection_region(selection),
        Some(SelectionRegion::Element(Some(2)))
    );
}

#[test]
fn selected_bytes_inherit_narrowed_bounds_and_known_empty_storage_has_no_element() {
    let mut h = Harness::new();
    let (source, byte) = bytes(&mut h);
    h.apply(Operation::BindAddressRange {
        source: Region::whole(source),
        address_range: ByteRange::new(0, 32).unwrap(),
        bounds: ByteRange::new(0, 8).unwrap(),
    })
    .unwrap();
    let region = interval(&mut h, source, 2, 5);
    let part = h.take(region, TEMP);
    let selected = select(&mut h, part, Some(2), byte);
    let position = h
        .apply(Operation::Access {
            source: selected,
            write: false,
        })
        .unwrap()
        .value
        .unwrap();
    let bounds = h.state.position(&position).unwrap().bounds();
    assert_eq!(
        bounds.storage,
        h.state.address_range(source).unwrap().storage
    );
    assert_eq!(bounds.bounds.known(), Some(ByteRange::new(4, 5).unwrap()));
    let selection = h.ids.fresh_selection(NodeId::new(706));
    assert_eq!(
        h.assert_rollback(Operation::SelectElement {
            source: Region::whole(part),
            index: Some(3),
            selection,
            shape: ValueShape::leaf(byte)
        }),
        ValidationError::Bounds(BoundsError::OutOfBounds)
    );
    h.finalize(part).unwrap();
    h.access(source).unwrap();
    let empty = interval(&mut h, source, 1, 1);
    let empty = h.take(empty, TEMP);
    let selection = h.ids.fresh_selection(NodeId::new(707));
    assert_eq!(
        h.assert_rollback(Operation::SelectElement {
            source: Region::whole(empty),
            index: Some(0),
            selection,
            shape: ValueShape::leaf(byte)
        }),
        ValidationError::Bounds(BoundsError::OutOfBounds)
    );
}

#[test]
fn scalar_element_copies_respect_read_access_without_inheriting_it() {
    let mut h = Harness::new();
    let (source, byte) = bytes(&mut h);
    let source = h.take(Region::whole(source), READ);
    let element = select(&mut h, source, Some(0), byte);
    h.assert_rollback(Operation::Access {
        source: element.clone(),
        write: true,
    });
    let copy = h.label();
    h.apply(Operation::Copy {
        source: element,
        destination: copy,
    })
    .unwrap();
    h.apply(Operation::Access {
        source: Region::whole(copy),
        write: true,
    })
    .unwrap();
}

#[test]
fn known_stored_items_keep_addresses_and_contained_restitution_targets() {
    let mut h = Harness::new();
    let ty = h.types.intern(Type::Sequence(h.pair)).unwrap();
    let source = h.label();
    h.apply(Operation::Reserve {
        destination: source,
        shape: ValueShape::leaf(ty),
    })
    .unwrap();
    h.apply(Operation::InitializeSequence {
        source: Region::whole(source),
    })
    .unwrap();
    let target = h.create(h.text);
    let acquired = h.take(Region::whole(target), TEMP);
    let other = h.create(h.text);
    let item = h.label();
    h.apply(Operation::Compose {
        destination: item,
        ty: h.pair,
        components: BTreeMap::from([
            (Component::Index(0), Region::whole(acquired)),
            (Component::Index(1), Region::whole(other)),
        ]),
    })
    .unwrap();
    let selection = h.ids.fresh_selection(NodeId::new(708));
    let original = h
        .apply(Operation::AppendSequence {
            sequence: Region::whole(source),
            item: Region::whole(item),
            selection,
        })
        .unwrap()
        .value
        .unwrap();
    let tree = h.state.position(&original).unwrap().clone();
    let shape = ValueShape {
        ty: h.pair,
        opaque: false,
        children: BTreeMap::from([
            (Component::Index(0), ValueShape::leaf(h.text)),
            (Component::Index(1), ValueShape::leaf(h.text)),
        ]),
    };
    let selected = select_shape(&mut h, source, Some(0), shape.clone());
    assert_eq!(selected.path, original.path);
    let held = h.take(selected, TEMP);
    assert_eq!(h.state.lookup(held).unwrap().address, tree.address());
    assert_eq!(
        h.state
            .obligations()
            .iter()
            .filter(|o| o.target.position.address == h.state.lookup(target).unwrap().address)
            .count(),
        1
    );
    let selection = h.ids.fresh_selection(NodeId::new(709));
    assert!(
        matches!(h.assert_rollback(Operation::SelectElement { source: Region::whole(source), index: None, selection, shape }), ValidationError::ImplementationGap(m) if m.contains("exact stored item identity"))
    );
    h.finalize(held).unwrap();
    h.finalize(source).unwrap();
    h.access(target).unwrap();
    assert!(h.state.obligations().is_empty());
}

#[test]
fn read_restitution_discards_new_free_projections_but_keeps_predecessor_receipts() {
    let mut h = Harness::new();
    let (source, byte) = bytes(&mut h);
    let prior = select(&mut h, source, Some(0), byte);
    let owner = h.take(Region::whole(source), READ);
    let projected = select(&mut h, owner, None, byte);
    let copy = h.label();
    h.apply(Operation::Copy {
        source: projected,
        destination: copy,
    })
    .unwrap();
    h.finalize(copy).unwrap();
    h.finalize(owner).unwrap();
    let position = h.access(source).unwrap().value.unwrap();
    assert_eq!(
        h.state
            .position(&position)
            .unwrap()
            .children()
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        prior.path
    );
    h.apply(Operation::Access {
        source: prior,
        write: true,
    })
    .unwrap();
}

#[test]
fn read_restitution_preserves_new_projection_paths_pinned_by_empty_descendants() {
    let mut h = Harness::new();
    let byte = h.types.intern(Type::Builtin(BuiltinTypeKind::U8)).unwrap();
    let inner = h.types.intern(Type::Sequence(byte)).unwrap();
    let source = sequence(&mut h, inner);
    let owner = h.take(Region::whole(source), READ);
    let selected = select(&mut h, owner, Some(0), inner);
    let child = h.take(selected, TEMP);
    let empty = interval(&mut h, child, 0, 0);
    let empty = h.take(empty, TEMP);
    h.finalize(child).unwrap();
    h.finalize(owner).unwrap();
    assert_eq!(h.state.obligations().len(), 1);
    let target = &h.state.obligations()[0].target.position;
    assert!(h.state.position(target).is_some());
    h.finalize(empty).unwrap();
    assert!(h.state.obligations().is_empty());
    h.access(source).unwrap();
}
