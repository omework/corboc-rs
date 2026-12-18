use super::*;
fn bytes(h: &mut Harness) -> LabelId {
    let byte = h.types.intern(Type::Builtin(BuiltinTypeKind::U8)).unwrap();
    let ty = h.types.intern(Type::Sequence(byte)).unwrap();
    let label = h.create(ty);
    h.apply(Operation::BindAddressRange {
        source: Region::whole(label),
        address_range: ByteRange::new(0, 32).unwrap(),
        bounds: ByteRange::new(0, 12).unwrap(),
    })
    .unwrap();
    label
}
fn portion(h: &mut Harness, source: LabelId, start: u64, end: u64) -> LabelId {
    let interval = ByteRange::new(start, end).unwrap();
    let selection = h.ids.fresh_selection(NodeId::new(0));
    h.apply(Operation::SelectInterval {
        source: Region::whole(source),
        interval,
        selection,
    })
    .unwrap();
    h.take(
        Region::whole(source).component(Component::Interval(interval, selection)),
        TEMP,
    )
}
#[test]
fn labels_preserve_storage_identity_while_bounds_change_and_grow() {
    let mut h = Harness::new();
    let source = bytes(&mut h);
    let before = h.state.address_range(source).unwrap();
    h.apply(Operation::UpdateBounds {
        source: Region::whole(source),
        bounds: ByteRange::new(0, 20).unwrap(),
    })
    .unwrap();
    let after = h.state.address_range(source).unwrap();
    assert_eq!(before.storage, after.storage);
    assert_eq!(before.address_range, after.address_range);
    assert_eq!(after.bounds.end, Some(20));
    h.assert_rollback(Operation::UpdateBounds {
        source: Region::whole(source),
        bounds: ByteRange::new(0, 33).unwrap(),
    });
}
#[test]
fn same_type_intervals_share_storage_and_restore_exact_predecessors() {
    let mut h = Harness::new();
    let source = bytes(&mut h);
    let storage = h.state.address_range(source).unwrap().storage;
    let first = portion(&mut h, source, 2, 5);
    let second = portion(&mut h, source, 5, 8);
    for (label, start, end) in [(first, 2, 5), (second, 5, 8)] {
        let position = h.state.address_range(label).unwrap();
        assert_eq!(position.storage, storage);
        assert_eq!(
            position.bounds.known(),
            Some(ByteRange::new(start, end).unwrap())
        );
    }
    assert!(h.access(source).is_err());
    let selection = h.ids.fresh_selection(NodeId::new(0));
    assert_eq!(
        h.assert_rollback(Operation::SelectInterval {
            source: Region::whole(source),
            interval: ByteRange::new(4, 6).unwrap(),
            selection
        }),
        ValidationError::OverlappingRegions
    );
    h.assert_rollback(Operation::UpdateBounds {
        source: Region::whole(first),
        bounds: ByteRange::new(2, 6).unwrap(),
    });
    h.finalize(second).unwrap();
    assert!(h.access(source).is_err());
    h.finalize(first).unwrap();
    h.access(source).unwrap();
}
#[test]
fn nested_ranges_rebase_and_empty_ranges_do_not_mask_source_bytes() {
    let mut h = Harness::new();
    let source = bytes(&mut h);
    let empty = portion(&mut h, source, 4, 4);
    h.access(source).unwrap();
    h.finalize(empty).unwrap();
    let first = portion(&mut h, source, 2, 8);
    let child = portion(&mut h, first, 1, 3);
    assert_eq!(
        h.state.address_range(child).unwrap().bounds.known(),
        Some(ByteRange::new(3, 5).unwrap())
    );
    h.finalize(child).unwrap();
    h.finalize(first).unwrap();
    h.access(source).unwrap();
}
#[test]
fn intervals_validate_initialized_extent_read_and_retain_contracts_transactionally() {
    let mut h = Harness::new();
    let source = bytes(&mut h);
    let selection = h.ids.fresh_selection(NodeId::new(0));
    assert_eq!(
        h.assert_rollback(Operation::SelectInterval {
            source: Region::whole(source),
            interval: ByteRange::new(0, 13).unwrap(),
            selection
        }),
        ValidationError::Bounds(BoundsError::OutOfBounds)
    );
    let part = portion(&mut h, source, 1, 4);
    let dest = h.label();
    h.assert_rollback(Operation::Transfer {
        source: Region::whole(part),
        destination: dest,
        contract: RETAIN,
    });
    h.finalize(part).unwrap();
    h.access(source).unwrap();
    let read = h.take(Region::whole(source), READ);
    h.assert_rollback(Operation::UpdateBounds {
        source: Region::whole(read),
        bounds: ByteRange::new(0, 16).unwrap(),
    });
}

#[test]
fn empty_intervals_have_distinct_restitution_links_and_pin_their_destination() {
    let mut h = Harness::new();
    let source = bytes(&mut h);
    let first = portion(&mut h, source, 4, 4);
    let second = portion(&mut h, source, 4, 4);
    h.access(source).unwrap();
    h.assert_rollback(Operation::UpdateBounds {
        source: Region::whole(source),
        bounds: ByteRange::new(0, 2).unwrap(),
    });
    h.assert_rollback(Operation::Finalize {
        source: Region::whole(source),
    });
    h.finalize(second).unwrap();
    h.assert_rollback(Operation::Finalize {
        source: Region::whole(source),
    });
    h.finalize(first).unwrap();
    h.finalize(source).unwrap();
}

#[test]
fn interval_acquisitions_inherit_read_restrictions_and_use_checked_offsets() {
    let mut h = Harness::new();
    let source = bytes(&mut h);
    let read = h.take(Region::whole(source), READ);
    let part = portion(&mut h, read, 1, 3);
    h.assert_rollback(Operation::Access {
        source: Region::whole(part),
        write: true,
    });
    h.finalize(part).unwrap();
    h.finalize(read).unwrap();
    let bounds = PositionBounds {
        storage: h.state.address_range(source).unwrap().storage,
        address_range: AddressExtent {
            start: u64::MAX - 2,
            end: None,
        },
        bounds: AddressExtent {
            start: u64::MAX - 2,
            end: None,
        },
        derived: false,
    };
    assert_eq!(
        bounds.narrow(ByteRange::new(1, 4).unwrap()),
        Err(BoundsError::Overflow)
    );
}

#[test]
fn unknown_extents_never_authorize_unchecked_numeric_growth() {
    let mut h = Harness::new();
    let source = bytes(&mut h);
    let mut bounds = h.state.address_range(source).unwrap();
    bounds.address_range.end = None;
    assert_eq!(
        bounds.update(ByteRange::new(0, 100).unwrap()),
        Err(BoundsError::OutOfBounds)
    );
    bounds.derived = true;
    bounds.bounds.end = None;
    assert_eq!(
        bounds.update(ByteRange::new(0, 100).unwrap()),
        Err(BoundsError::OutOfBounds)
    );
}
