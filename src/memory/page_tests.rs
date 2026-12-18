use super::*;

#[test]
fn virtual_reservations_bindings_and_derivation_do_not_commit_payload() {
    let mut cursor = CursorModel::new(1 << 30);
    let region = cursor.reserve_guarded(1 << 28, 8, 4096).unwrap();
    let address = cursor.bounded_address(region).unwrap();
    let field = cursor.derive_address(address, 1 << 20, 128, 8).unwrap();
    assert_eq!(
        cursor.project(region, 0, Layout { size: 8, align: 8 }),
        Ok(0)
    );
    assert_eq!(cursor.check_address(field, 0, 8, 8), Ok(1 << 20));
    let mut table = AddressTable::default();
    let id = table
        .declare(
            StoragePlace {
                base: StorageBase::Input(0),
                offset: 0,
            },
            AddressSize::Known(1 << 28),
            8,
        )
        .unwrap();
    let mut bindings = AddressBindings::default();
    bindings.bind(StorageBase::Input(0), address);
    assert_eq!(bindings.resolve(&table, id, &cursor), Ok(address));
    assert_eq!(cursor.commit_address(address, address.size(), 0, 1), Ok(0));
    assert_eq!(cursor.committed_bytes(), 0);
    assert_eq!(cursor.capacity, 1 << 30);
    assert_eq!(
        cursor.require_committed_address(field, 0, 8, 8),
        Err(AddressError::Uncommitted)
    );
    assert_eq!(bindings.access(&table, id, &mut cursor, 0, 1, 1), Ok(0));
    assert_eq!(cursor.committed_bytes(), cursor.page_size());
}

#[test]
fn commitment_is_sparse_and_never_materializes_an_unused_prefix_or_whole_guard() {
    for page in [16, 4096, 16384] {
        let mut cursor = CursorModel::with_page_size(64 * page, page).unwrap();
        let region = cursor.reserve_guarded(8 * page, 8, 2 * page).unwrap();
        let next = cursor
            .reserve(Layout {
                size: page,
                align: 8,
            })
            .unwrap();
        let root = cursor.bounded_address(region).unwrap();
        let after = cursor.bounded_address(next).unwrap();
        assert_eq!(cursor.access_address(after, 3, 1, 1), Ok(10 * page + 3));
        assert_eq!(cursor.committed_ranges(), &[10 * page..11 * page]);
        assert_eq!(cursor.commit_address(root, 8 * page - 1, 1, 1), Ok(page));
        assert_eq!(
            cursor.committed_ranges(),
            &[7 * page..8 * page, 10 * page..11 * page]
        );
        let before = cursor.committed_ranges().to_vec();
        assert_eq!(
            cursor.access_address(root, 8 * page, 1, 1),
            Err(AddressError::OutOfBounds)
        );
        assert_eq!(
            cursor.commit_address(root, 10 * page, 1, 1),
            Err(AddressError::OutOfBounds)
        );
        assert_eq!(cursor.committed_ranges(), before);
        assert_eq!(cursor.reclaim_pages(), 0);
    }
}

#[test]
fn commitment_rounds_spans_and_coalesces_pages_without_double_charging() {
    let mut cursor = CursorModel::with_page_size(1024, 64).unwrap();
    let id = cursor.reserve_guarded(512, 8, 64).unwrap();
    let a = cursor.bounded_address(id).unwrap();
    assert_eq!(cursor.commit_address(a, 0, 1, 1), Ok(64));
    assert_eq!(cursor.commit_address(a, 63, 2, 1), Ok(64));
    assert_eq!(cursor.commit_address(a, 64, 64, 1), Ok(0));
    assert_eq!(cursor.commit_address(a, 193, 1, 1), Ok(64));
    assert_eq!(cursor.committed_ranges(), &[0..128, 192..256]);
    assert_eq!(cursor.commit_address(a, 128, 64, 8), Ok(64));
    assert_eq!(cursor.committed_ranges(), &[0..256]);
    assert_eq!(cursor.committed_bytes(), 256);
    assert_eq!(cursor.cursor, 576);
    assert_eq!(cursor.require_committed_address(a, 0, 256, 8), Ok(()));
    assert_eq!(
        cursor.require_committed_address(a, 255, 2, 1),
        Err(AddressError::Uncommitted)
    );
}

#[test]
fn failed_accesses_leave_cursor_commitment_and_bounds_unchanged() {
    let mut cursor = CursorModel::with_page_size(1024, 64).unwrap();
    let id = cursor.reserve_guarded(256, 8, 64).unwrap();
    let a = cursor.bounded_address(id).unwrap();
    cursor.access_address(a, 0, 1, 1).unwrap();
    let before = (cursor.cursor, cursor.committed_ranges().to_vec());
    for (offset, size, align, error) in [
        (1, 8, 8, AddressError::Misaligned),
        (0, 8, 3, AddressError::Misaligned),
        (255, 2, 1, AddressError::OutOfBounds),
        (u64::MAX, 2, 1, AddressError::Overflow),
    ] {
        assert_eq!(cursor.access_address(a, offset, size, align), Err(error));
        assert_eq!((cursor.cursor, cursor.committed_ranges().to_vec()), before);
        assert_eq!(cursor.bounded_address(id), Ok(a));
    }
    cursor.release(id).unwrap();
    let pages = cursor.committed_ranges().to_vec();
    assert_eq!(
        cursor.commit_address(a, 0, 1, 1),
        Err(AddressError::DeadAllocation)
    );
    assert_eq!(cursor.committed_ranges(), pages);
}

#[test]
fn reused_virtual_storage_decommits_complete_forbidden_tail_pages() {
    let mut cursor = CursorModel::with_page_size(1024, 64).unwrap();
    let old = cursor
        .reserve(Layout {
            size: 320,
            align: 8,
        })
        .unwrap();
    let stale = cursor.bounded_address(old).unwrap();
    cursor.commit_address(stale, 0, 320, 8).unwrap();
    cursor.release(old).unwrap();
    assert_eq!(cursor.committed_ranges(), &[0..320]);
    let first = cursor.reserve_guarded(64, 8, 128).unwrap();
    assert_eq!(cursor.committed_ranges(), &[0..64, 192..320]);
    let second = cursor.reserve_guarded(64, 8, 64).unwrap();
    assert_eq!(cursor.committed_ranges(), &[0..64, 192..256]);
    let a = cursor.bounded_address(first).unwrap();
    let b = cursor.bounded_address(second).unwrap();
    assert_eq!(cursor.require_tail(a, 128), Ok(()));
    assert_eq!(
        cursor.access_address(a, 64, 1, 1),
        Err(AddressError::OutOfBounds)
    );
    assert_eq!(cursor.access_address(b, 0, 64, 8), Ok(192));
    assert_eq!(
        cursor.commit_address(stale, 0, 1, 1),
        Err(AddressError::DeadAllocation)
    );
}

#[test]
fn subpage_tail_bytes_stay_forbidden_when_neighboring_payload_shares_backing() {
    let mut cursor = CursorModel::with_page_size(256, 64).unwrap();
    let first = cursor.reserve_guarded(20, 1, 12).unwrap();
    let second = cursor.reserve(Layout { size: 32, align: 8 }).unwrap();
    let a = cursor.bounded_address(first).unwrap();
    let b = cursor.bounded_address(second).unwrap();
    assert_eq!(cursor.commit_address(a, 0, 20, 1), Ok(64));
    assert_eq!(cursor.commit_address(b, 0, 32, 8), Ok(0));
    assert_eq!(cursor.committed_ranges(), &[0..64]);
    for offset in [20, 31, 32, 63] {
        assert_eq!(
            cursor.access_address(a, offset, 1, 1),
            Err(AddressError::OutOfBounds)
        );
        assert_eq!(
            cursor.require_committed_address(a, offset, 1, 1),
            Err(AddressError::OutOfBounds)
        );
    }
    assert_eq!(cursor.require_tail(a, 12), Ok(()));
}

#[test]
fn release_reset_and_page_reclamation_are_separate_and_preserve_live_boundary_pages() {
    let mut cursor = CursorModel::with_page_size(1024, 64).unwrap();
    let root = cursor.enter();
    let parent = cursor.reserve_guarded(74, 1, 0).unwrap();
    let a = cursor.bounded_address(parent).unwrap();
    cursor.commit_address(a, 0, 74, 1).unwrap();
    let mark = cursor.enter();
    let child = cursor.reserve_guarded(128, 1, 0).unwrap();
    let b = cursor.bounded_address(child).unwrap();
    cursor.commit_address(b, 0, 128, 1).unwrap();
    assert_eq!(cursor.committed_bytes(), 256);
    assert_eq!(cursor.reset(mark), Err(ModelError::LiveReset));
    cursor.release(child).unwrap();
    cursor.reset(mark).unwrap();
    assert_eq!(cursor.committed_bytes(), 256);
    assert_eq!(cursor.reclaim_pages(), 128);
    assert_eq!(cursor.committed_ranges(), &[0..128]);
    assert_eq!(cursor.bounded_address(parent), Ok(a));
    let replacement = cursor.reserve_guarded(128, 1, 0).unwrap();
    let c = cursor.bounded_address(replacement).unwrap();
    assert_eq!(c.start(), b.start());
    assert_ne!(c.instance(), b.instance());
    assert_eq!(cursor.committed_bytes(), 128);
    assert_eq!(cursor.commit_address(c, 0, 128, 1), Ok(128));
    assert_eq!(
        cursor.access_address(b, 0, 1, 1),
        Err(AddressError::DeadAllocation)
    );
    cursor.release(replacement).unwrap();
    cursor.release(parent).unwrap();
    cursor.reset(root).unwrap();
    assert_eq!(cursor.reclaim_pages(), 256);
    assert_eq!(cursor.capacity, 1024);
    assert_eq!(cursor.cursor, 0);
    assert_eq!(cursor.reclaim_pages(), 0);
}

#[test]
fn reclaim_does_not_index_or_reuse_ordinary_interior_holes() {
    let mut cursor = CursorModel::with_page_size(1024, 64).unwrap();
    let first = cursor.reserve(Layout { size: 64, align: 8 }).unwrap();
    let second = cursor.reserve(Layout { size: 64, align: 8 }).unwrap();
    cursor
        .commit_address(cursor.bounded_address(first).unwrap(), 0, 64, 8)
        .unwrap();
    cursor
        .commit_address(cursor.bounded_address(second).unwrap(), 0, 64, 8)
        .unwrap();
    cursor.release(first).unwrap();
    assert_eq!(cursor.reclaim_pages(), 0);
    assert_eq!(cursor.committed_ranges(), &[0..128]);
    let third = cursor.reserve(Layout { size: 64, align: 8 }).unwrap();
    assert_eq!(cursor.address(third), Ok(128));
    assert_eq!(cursor.committed_bytes(), 128);
    cursor.release(second).unwrap();
    assert_eq!(cursor.reclaim_pages(), 0);
    cursor.release(third).unwrap();
    assert_eq!(cursor.reclaim_pages(), 128);
}

#[test]
fn sequence_growth_demands_pages_before_recording_initialized_elements() {
    let mut cursor = CursorModel::with_page_size(1024, 64).unwrap();
    let region = cursor.reserve_guarded(128, 8, 64).unwrap();
    let a = cursor.bounded_address(region).unwrap();
    let mut sequence = SequenceBounds::new(a, Layout { size: 16, align: 8 }).unwrap();
    assert_eq!(sequence.next_offset(&cursor), Ok(0));
    assert_eq!(cursor.committed_bytes(), 0);
    assert_eq!(
        sequence.commit_initialization(&cursor, 0),
        Err(SequenceBoundsError::Address(AddressError::Uncommitted))
    );
    assert_eq!(sequence.initialized(), 0);
    cursor.commit_address(a, 0, 16, 8).unwrap();
    assert_eq!(sequence.initialized(), 0);
    for i in 0..8 {
        let offset = sequence.next_offset(&cursor).unwrap();
        assert_eq!(offset, i * 16);
        cursor.access_address(a, offset, 16, 8).unwrap();
        sequence.commit_initialization(&cursor, offset).unwrap();
    }
    let before = cursor.committed_ranges().to_vec();
    assert_eq!(before, vec![0..128]);
    assert_eq!(
        sequence.next_offset(&cursor),
        Err(SequenceBoundsError::RegionOverflow)
    );
    assert_eq!(
        cursor.access_address(a, 128, 16, 8),
        Err(AddressError::OutOfBounds)
    );
    assert_eq!(sequence.initialized(), 8);
    assert_eq!(cursor.committed_ranges(), before);
    assert_eq!(cursor.reclaim_pages(), 0);
    for i in (0..8).rev() {
        sequence.commit_removal(&cursor, i).unwrap();
    }
    cursor.release(region).unwrap();
    assert_eq!(cursor.reclaim_pages(), 128);
}

#[test]
fn numeric_page_configuration_and_rounding_failures_are_explicit_and_transactional() {
    for page in [0, 3, 4095] {
        assert!(matches!(
            CursorModel::with_page_size(1024, page),
            Err(ModelError::InvalidPageSize)
        ));
    }
    let mut cursor = CursorModel::new(u64::MAX);
    let region = cursor.reserve_guarded(u64::MAX, 1, 0).unwrap();
    let a = cursor.bounded_address(region).unwrap();
    assert_eq!(
        cursor.check_address(a, u64::MAX - 1, 1, 1),
        Ok(u64::MAX - 1)
    );
    assert_eq!(
        cursor.commit_address(a, u64::MAX - 1, 1, 1),
        Err(AddressError::Overflow)
    );
    assert_eq!(cursor.committed_bytes(), 0);
    assert_eq!(cursor.cursor, u64::MAX);
    assert_eq!(cursor.commit_address(a, u64::MAX, 0, 1), Ok(0));
    assert_eq!(cursor.commit_address(a, 0, 1, 1), Ok(4096));
    let before = cursor.committed_ranges().to_vec();
    assert_eq!(cursor.reserve_guarded(1, 1, 1), Err(ModelError::Overflow));
    assert_eq!(cursor.committed_ranges(), before);
}

#[test]
fn zero_sized_slots_and_final_partial_pages_keep_logical_bounds() {
    let mut cursor = CursorModel::with_page_size(67, 64).unwrap();
    let unit = cursor.reserve(Layout { size: 0, align: 1 }).unwrap();
    let empty = cursor.bounded_address(unit).unwrap();
    assert_eq!(cursor.access_address(empty, 0, 0, 1), Ok(0));
    assert_eq!(cursor.committed_bytes(), 0);
    assert_eq!(
        cursor.access_address(empty, 0, 1, 1),
        Err(AddressError::OutOfBounds)
    );
    let region = cursor.reserve_guarded(66, 1, 0).unwrap();
    let a = cursor.bounded_address(region).unwrap();
    assert_eq!(cursor.commit_address(a, 65, 1, 1), Ok(64));
    assert_eq!(cursor.committed_ranges(), &[64..128]);
    assert_eq!(cursor.capacity, 67);
    assert_eq!(
        cursor.access_address(a, 66, 1, 1),
        Err(AddressError::OutOfBounds)
    );
    assert_eq!(cursor.reclaim_pages(), 0);
    cursor.release(region).unwrap();
    assert_eq!(cursor.reclaim_pages(), 64);
    cursor.release(unit).unwrap();
}

#[test]
fn model_snapshots_do_not_share_page_commitment_mutations() {
    let mut first = CursorModel::with_page_size(1024, 64).unwrap();
    let region = first.reserve_guarded(256, 8, 64).unwrap();
    let a = first.bounded_address(region).unwrap();
    let mut second = first.clone();
    first.commit_address(a, 0, 1, 1).unwrap();
    second.commit_address(a, 192, 1, 1).unwrap();
    assert_eq!(first.committed_ranges(), &[0..64]);
    assert_eq!(second.committed_ranges(), &[192..256]);
    assert_eq!(
        first.bounded_address(region),
        second.bounded_address(region)
    );
}

#[test]
fn sequence_ranges_preserve_identity_stride_and_sparse_backing() {
    let mut cursor = CursorModel::with_page_size(1024, 64).unwrap();
    let region = cursor.reserve_guarded(256, 8, 64).unwrap();
    let address = cursor.bounded_address(region).unwrap();
    // The saved ABI layout includes content padding; use its full eight-byte stride.
    let mut bytes = SequenceBounds::new(address, Layout { size: 8, align: 4 }).unwrap();
    for _ in 0..4 {
        let offset = bytes.next_offset(&cursor).unwrap();
        cursor.access_address(address, offset, 8, 4).unwrap();
        bytes.commit_initialization(&cursor, offset).unwrap();
    }
    let committed = cursor.committed_ranges().to_vec();
    let part = bytes.range(&cursor, 1, 3).unwrap();
    assert_eq!(part.initialized(), 2);
    assert_eq!(part.address().size(), 16);
    assert_eq!(
        cursor.check_address(part.address(), 0, 16, 4).unwrap(),
        cursor.check_address(address, 8, 16, 4).unwrap()
    );
    let nested = part.range(&cursor, 1, 2).unwrap();
    assert_eq!(
        cursor.check_address(nested.address(), 0, 8, 4).unwrap(),
        cursor.check_address(address, 16, 8, 4).unwrap()
    );
    assert_eq!(bytes.range(&cursor, 4, 4).unwrap().address().size(), 0);
    assert!(bytes.range(&cursor, 0, 5).is_err()); // Capacity is not initialized extent.
    assert!(bytes.range(&cursor, 3, 2).is_err());
    assert!(part.range(&cursor, 0, 3).is_err()); // Never widen a derived possession.
    assert_eq!(cursor.committed_ranges(), committed);
    let next = bytes.next_offset(&cursor).unwrap();
    cursor.access_address(address, next, 8, 4).unwrap();
    bytes.commit_initialization(&cursor, next).unwrap();
    assert_eq!(bytes.address(), address);
    assert_eq!(part.initialized(), 2);
    cursor.release(region).unwrap();
    assert!(part.range(&cursor, 0, 1).is_err());
}
