use super::*;
use crate::{ast, types::Type};

#[test]
fn compiler_bounds_narrow_without_overflow_or_widening() {
    let mut table = AddressTable::default();
    let root = table
        .declare(
            StoragePlace {
                base: StorageBase::Input(0),
                offset: 0,
            },
            AddressSize::Known(32),
            8,
        )
        .unwrap();
    assert_eq!(table.check(root, 24, 8, 8), Ok(BoundsProof::Proven));
    assert_eq!(table.check(root, 32, 1, 1), Err(AddressError::OutOfBounds));
    assert_eq!(
        table.check(root, u64::MAX, 8, 1),
        Err(AddressError::Overflow)
    );
    assert_eq!(table.check(root, 1, 8, 8), Err(AddressError::Misaligned));
    let field = table.derive(root, 8, 8, 8).unwrap();
    assert_eq!(table.check(field, 0, 8, 8), Ok(BoundsProof::Proven));
    assert_eq!(table.derive(field, 0, 9, 1), Err(AddressError::OutOfBounds));
    assert_eq!(table.get(field).unwrap().size.fixed(), Some(8));
}

#[test]
fn virtual_bindings_compute_addresses_and_enforce_derived_bounds() {
    let mut cursor = CursorModel::new(1024);
    let padding = cursor.reserve(Layout { size: 8, align: 8 }).unwrap();
    let storage = cursor.reserve_guarded(32, 8, 16).unwrap();
    let root = cursor.bounded_address(storage).unwrap();
    assert_eq!(root.bounds(), 8..40);
    let mut table = AddressTable::default();
    let id = table
        .declare(
            StoragePlace {
                base: StorageBase::Input(0),
                offset: 0,
            },
            AddressSize::Known(32),
            8,
        )
        .unwrap();
    let field = table.derive(id, 16, 8, 8).unwrap();
    let mut bindings = AddressBindings::default();
    bindings.bind(StorageBase::Input(0), root);
    assert_eq!(bindings.access(&table, field, &mut cursor, 0, 8, 8), Ok(24));
    assert_eq!(
        bindings.access(&table, field, &mut cursor, 8, 1, 1),
        Err(AddressError::OutOfBounds)
    );
    assert_eq!(
        bindings.access(&table, id, &mut cursor, 32, 1, 1),
        Err(AddressError::OutOfBounds)
    );
    assert_eq!(
        bindings.access(&table, id, &mut cursor, 1, 8, 8),
        Err(AddressError::Misaligned)
    );
    cursor.release(storage).unwrap();
    assert_eq!(
        bindings.access(&table, field, &mut cursor, 0, 1, 1),
        Err(AddressError::DeadAllocation)
    );
    cursor.release(padding).unwrap();
}

#[test]
fn inherited_bounds_require_real_bindings_and_cannot_use_another_allocations_tail() {
    let mut table = AddressTable::default();
    let id = table
        .declare(
            StoragePlace {
                base: StorageBase::Result,
                offset: 0,
            },
            AddressSize::Capacity(RegionCapacity::Inherited { fallback: None }),
            8,
        )
        .unwrap();
    assert_eq!(table.check(id, 0, 8, 8), Ok(BoundsProof::RuntimeCheck));
    let mut cursor = CursorModel::new(128);
    let allocation = cursor.reserve_guarded(16, 8, 16).unwrap();
    let next = cursor.reserve(Layout { size: 16, align: 8 }).unwrap();
    let mut bindings = AddressBindings::default();
    assert_eq!(
        bindings.resolve(&table, id, &cursor),
        Err(AddressError::Unbound)
    );
    bindings.bind(
        StorageBase::Result,
        cursor.bounded_address(allocation).unwrap(),
    );
    assert_eq!(bindings.access(&table, id, &mut cursor, 8, 8, 8), Ok(8));
    assert_eq!(cursor.reserved_bounds(allocation), Ok(0..32));
    assert_eq!(cursor.address(next), Ok(32));
    assert_eq!(
        bindings.access(&table, id, &mut cursor, 32, 1, 1),
        Err(AddressError::OutOfBounds)
    );
}

#[test]
fn live_guarded_reservations_block_reset_and_stale_tokens_never_reactivate() {
    let mut cursor = CursorModel::new(128);
    let scope = cursor.enter();
    let first = cursor.reserve_guarded(16, 8, 16).unwrap();
    let address = cursor.bounded_address(first).unwrap();
    assert_eq!(cursor.reset(scope), Err(ModelError::LiveReset));
    cursor.release(first).unwrap();
    cursor.reset(scope).unwrap();
    let second = cursor.reserve_guarded(16, 8, 16).unwrap();
    assert_eq!(cursor.address(second), Ok(address.start()));
    assert_ne!(first, second);
    assert_eq!(
        cursor.access_address(address, 0, 1, 1),
        Err(AddressError::DeadAllocation)
    );
    let before = cursor.cursor;
    assert_eq!(
        cursor.reserve_guarded(u64::MAX, 8, 16),
        Err(ModelError::Overflow)
    );
    assert_eq!(cursor.cursor, before);
    let unit = cursor.reserve(Layout { size: 0, align: 1 }).unwrap();
    assert_eq!(
        cursor.require_tail(cursor.bounded_address(unit).unwrap(), 1),
        Err(AddressError::InvalidSize)
    );
}

#[test]
fn source_names_resolve_to_saved_bounded_addresses_in_the_current_state() {
    let p = super::tests::planned("fn run(){let value=1;let other=value;}");
    let memory = p.memory().unwrap();
    let body = memory.bodies().next().unwrap();
    let table = p.addresses().unwrap().body(&body.key).unwrap();
    let symbol = p
        .symbols()
        .symbols()
        .iter()
        .find(|s| s.name == "value")
        .unwrap()
        .id;
    let resolved = table
        .coverage()
        .locations()
        .find_map(|location| {
            table
                .resolve_symbol(symbol, location, CoverageSide::After)
                .ok()
        })
        .unwrap();
    assert_eq!(resolved.size.fixed(), Some(8));
    assert!(matches!(resolved.location, AddressLocation::Storage(_)));
}

#[test]
fn region_relationships_use_ordinary_reservations_and_bounded_dependency_edges() {
    let p = super::tests::planned(
        "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}fn run(){let value=Bytes::new();}",
    );
    let memory = p.memory().unwrap();
    let body = memory
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .is::<ast::FunctionDefinition>()
        })
        .unwrap();
    let table = p.addresses().unwrap().body(&body.key).unwrap();
    assert_eq!(body.regions.len(), 1);
    let region = &body.regions[0];
    let reservation = &body.reservations[region.reservation.0];
    assert!(matches!(reservation.kind, ReservationKind::Backing { .. }));
    assert_eq!(reservation.size.fixed(), Some(1024));
    assert!(reservation.forbidden_tail > 0);
    assert!(reservation.layout.unwrap().size > 1024);
    assert_eq!(
        table.get(reservation.address).unwrap().size.fixed(),
        Some(1024)
    );
    assert!(
        table
            .dependencies()
            .iter()
            .any(|(_, target)| *target == reservation.address)
    );
    assert_eq!(
        memory
            .layouts
            .iter()
            .find(|(_, l)| l.kind == LayoutKind::Sequence)
            .unwrap()
            .1
            .layout
            .size,
        16
    );
}

#[test]
fn async_owned_regions_are_instantiated_before_the_future_and_use_normal_events() {
    let p = super::tests::planned(
        "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}async fn work(){let value=Bytes::new();yield;}fn run(){let task=work();}",
    );
    let memory = p.memory().unwrap();
    let run = memory
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::FunctionDefinition>()
                .is_some_and(|f| f.header.name.text == "run")
        })
        .unwrap();
    assert!(!run.owned_bindings.is_empty());
    for binding in &run.owned_bindings {
        let backing = &run.reservations[binding.reservation.0];
        assert!(backing.owner.is_some());
        assert_eq!(backing.size.fixed(), Some(1024));
        let reserve = run
            .steps
            .iter()
            .find(|s| s.events.contains(&MemoryEvent::Reserve(backing.id)))
            .unwrap();
        let owner = backing.owner.unwrap();
        let a = reserve
            .events
            .iter()
            .position(|e| *e == MemoryEvent::Reserve(owner))
            .unwrap();
        let b = reserve
            .events
            .iter()
            .position(|e| *e == MemoryEvent::Reserve(backing.id))
            .unwrap();
        assert!(a < b);
        let body = memory.body(&binding.body).unwrap();
        assert!(!body.cancellations.is_empty());
        assert!(body.cancellations.iter().all(|c| {
            c.suspension < body.suspension_live.len()
                && c.events.iter().all(|event| {
                    matches!(event, MemoryEvent::Release(_) | MemoryEvent::Reset { .. })
                })
        }));
    }
    assert!(p.types().iter().any(|(_, t)| matches!(t, Type::Future(_))));
}

#[test]
fn derived_unknown_bounds_keep_the_runtime_requirement() {
    let mut table = AddressTable::default();
    let root = table
        .declare(
            StoragePlace {
                base: StorageBase::Result,
                offset: 0,
            },
            AddressSize::Capacity(RegionCapacity::Inherited { fallback: None }),
            8,
        )
        .unwrap();
    let child = table.derive(root, 16, 8, 8).unwrap();
    assert_eq!(table.check(child, 0, 8, 8), Ok(BoundsProof::RuntimeCheck));
    let mut cursor = CursorModel::new(128);
    let allocation = cursor.reserve_guarded(16, 8, 16).unwrap();
    let mut bindings = AddressBindings::default();
    bindings.bind(
        StorageBase::Result,
        cursor.bounded_address(allocation).unwrap(),
    );
    assert_eq!(
        bindings.resolve(&table, child, &cursor),
        Err(AddressError::OutOfBounds)
    );
}

#[test]
fn unavailable_source_names_do_not_fall_back_to_an_older_owner() {
    let p = super::tests::planned("fn run(value:i64){let temporary:=value;}");
    let memory = p.memory().unwrap();
    let body = memory.bodies().next().unwrap();
    let table = p.addresses().unwrap().body(&body.key).unwrap();
    let symbol = p
        .symbols()
        .symbols()
        .iter()
        .find(|s| s.name == "value")
        .unwrap()
        .id;
    assert!(
        table
            .coverage()
            .locations()
            .any(
                |location| table.resolve_symbol(symbol, location, CoverageSide::After)
                    == Err(AddressError::Unavailable)
            )
    );
}

#[test]
fn async_backing_addresses_survive_child_scope_resets_without_reallocation() {
    let p = super::tests::planned(
        "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}async fn work(){let value=Bytes::new();yield;}fn run(){let task=work();}",
    );
    let memory = p.memory().unwrap();
    let caller = memory
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::FunctionDefinition>()
                .is_some_and(|f| f.header.name.text == "run")
        })
        .unwrap();
    let caller_table = p.addresses().unwrap().body(&caller.key).unwrap();
    let binding = &caller.owned_bindings[0];
    let callee = memory.body(&binding.body).unwrap();
    let callee_table = p.addresses().unwrap().body(&callee.key).unwrap();
    let mut cursor = CursorModel::new(8192);
    let enclosing = cursor.enter();
    let mut bindings = AddressBindings::default();
    let mut live = Vec::new();
    let reserve = caller
        .steps
        .iter()
        .find(|s| {
            s.events
                .contains(&MemoryEvent::Reserve(binding.reservation))
        })
        .unwrap();
    for event in &reserve.events {
        if let MemoryEvent::Reserve(id) = event {
            let record = &caller.reservations[id.0];
            let instance = cursor.reserve_record(record, None).unwrap();
            bindings.bind(
                StorageBase::Reservation(*id),
                cursor.bounded_address(instance).unwrap(),
            );
            live.push(instance);
        }
    }
    let mut frame = AddressBindings::default();
    bindings
        .forward_owned(
            caller,
            caller_table,
            binding,
            callee,
            callee_table,
            &cursor,
            &mut frame,
        )
        .unwrap();
    let required = callee.reservations[binding.requirement.0].address;
    let before = frame.resolve(callee_table, required, &cursor).unwrap();
    assert_eq!(cursor.committed_bytes(), 0);
    assert_eq!(
        frame.access(callee_table, required, &mut cursor, 0, 8, 8),
        Ok(before.start())
    );
    let committed = cursor.committed_ranges().to_vec();
    let driving = cursor.enter();
    let scratch = cursor.reserve(Layout { size: 8, align: 8 }).unwrap();
    cursor.release(scratch).unwrap();
    cursor.reset(driving).unwrap();
    assert_eq!(cursor.reclaim_pages(), 0);
    assert_eq!(cursor.committed_ranges(), committed);
    let after = frame.resolve(callee_table, required, &cursor).unwrap();
    assert_eq!(before, after);
    assert_eq!(after.size(), 1024);
    assert_eq!(
        frame.access(callee_table, required, &mut cursor, 1024, 1, 1),
        Err(AddressError::OutOfBounds)
    );
    assert_eq!(cursor.reset(enclosing), Err(ModelError::LiveReset));
    for instance in live.into_iter().rev() {
        cursor.release(instance).unwrap();
    }
    cursor.reset(enclosing).unwrap();
    assert!(cursor.reclaim_pages() > 0);
    assert_eq!(cursor.committed_bytes(), 0);
    assert_eq!(
        frame.resolve(callee_table, required, &cursor),
        Err(AddressError::DeadAllocation)
    );
}

#[test]
fn nested_futures_forward_shared_reservation_requirements_transitively() {
    let p = super::tests::planned(
        "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}async fn child(){let value=Bytes::new();yield;}async fn parent(){child().await;}fn run(){let task=parent();}",
    );
    let memory = p.memory().unwrap();
    let run = memory
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::FunctionDefinition>()
                .is_some_and(|f| f.header.name.text == "run")
        })
        .unwrap();
    assert!(!run.owned_bindings.is_empty());
    assert!(
        run.reservations
            .iter()
            .any(|r| r.kind != ReservationKind::Value && r.owner.is_some())
    );
}

#[test]
fn result_forwarding_reuses_the_same_ordinary_region_and_rejects_missing_guard() {
    let p = super::tests::planned(
        "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}fn run(){let value=Bytes::new();}",
    );
    let memory = p.memory().unwrap();
    let caller = memory
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .is::<ast::FunctionDefinition>()
        })
        .unwrap();
    let callee = memory
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .is::<ast::ConstructorDefinition>()
        })
        .unwrap();
    let caller_table = p.addresses().unwrap().body(&caller.key).unwrap();
    let callee_table = p.addresses().unwrap().body(&callee.key).unwrap();
    let value = caller
        .reservations
        .iter()
        .find(|r| {
            r.kind == ReservationKind::Value
                && matches!(
                    p.types().get(caller.sites[r.site.0].key.ty),
                    Some(Type::Struct { .. })
                )
        })
        .unwrap();
    let region = &caller.reservations[caller.regions[0].reservation.0];
    let mut cursor = CursorModel::new(8192);
    let mut bindings = AddressBindings::default();
    for r in caller
        .reservations
        .iter()
        .filter(|r| matches!(r.place.base,StorageBase::Reservation(id) if id==r.id))
    {
        let instance = cursor.reserve_record(r, None).unwrap();
        bindings.bind(
            StorageBase::Reservation(r.id),
            cursor.bounded_address(instance).unwrap(),
        );
    }
    let mut result = AddressBindings::default();
    bindings
        .forward_result(
            caller,
            caller_table,
            value.witness,
            callee,
            callee_table,
            &cursor,
            &mut result,
        )
        .unwrap();
    let required = callee.reservations[callee.regions[0].reservation.0].address;
    assert_eq!(cursor.committed_bytes(), 0);
    assert_eq!(
        result.resolve(callee_table, required, &cursor).unwrap(),
        bindings
            .resolve(caller_table, region.address, &cursor)
            .unwrap()
    );
    result
        .access(callee_table, required, &mut cursor, 0, 8, 8)
        .unwrap();
    let committed = cursor.committed_ranges().to_vec();
    let unguarded = cursor
        .reserve(Layout {
            size: 1024,
            align: 8,
        })
        .unwrap();
    bindings.bind(
        region.place.base.clone(),
        cursor.bounded_address(unguarded).unwrap(),
    );
    let before = result.clone();
    assert_eq!(
        bindings.forward_result(
            caller,
            caller_table,
            value.witness,
            callee,
            callee_table,
            &cursor,
            &mut result
        ),
        Err(AddressError::InvalidSize)
    );
    assert_eq!(result, before);
    assert_eq!(cursor.committed_ranges(), committed);
}

#[test]
fn weaker_static_alignment_generates_a_runtime_check_instead_of_rejecting_valid_address() {
    let mut cursor = CursorModel::new(128);
    cursor.reserve(Layout { size: 7, align: 1 }).unwrap();
    let storage = cursor.reserve_guarded(24, 1, 16).unwrap();
    let mut table = AddressTable::default();
    let root = table
        .declare(
            StoragePlace {
                base: StorageBase::Input(0),
                offset: 0,
            },
            AddressSize::Known(24),
            1,
        )
        .unwrap();
    assert_eq!(table.check(root, 1, 8, 8), Ok(BoundsProof::RuntimeCheck));
    let field = table.derive(root, 1, 8, 8).unwrap();
    let mut bindings = AddressBindings::default();
    bindings.bind(
        StorageBase::Input(0),
        cursor.bounded_address(storage).unwrap(),
    );
    assert_eq!(bindings.access(&table, field, &mut cursor, 0, 8, 8), Ok(8));
}

#[test]
fn compiler_address_resource_is_transactional_and_invalidates_with_upstream_work() {
    let mut p = super::tests::planned("fn run(){let value=1;}");
    let old = p.clone();
    let ptr = p.addresses().unwrap() as *const _;
    assert!(
        MemoryPlanner {
            abi: Abi {
                pointer_size: 3,
                pointer_align: 2
            },
            optimize: true
        }
        .plan(&mut p)
        .is_err()
    );
    assert_eq!(p.addresses().unwrap() as *const _, ptr);
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    assert!(p.addresses().is_none());
    assert!(old.addresses().is_some());
}

#[test]
fn owner_creation_context_and_body_local_overrides_configure_ordinary_async_reservations() {
    let p = super::tests::planned(
        "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}async fn work(){let value=Bytes::new();yield;}fn run(){#(stack_region:max_size=8K){let task=work();}}",
    );
    let run = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::FunctionDefinition>()
                .is_some_and(|f| f.header.name.text == "run")
        })
        .unwrap();
    assert!(
        run.reservations
            .iter()
            .filter(|r| r.kind != ReservationKind::Value)
            .all(|r| r.size.fixed() == Some(8192))
    );
    let p = super::tests::planned(
        "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}async fn work(){#(stack_region:max_size=2K){let value=Bytes::new();yield;}}fn run(){#(stack_region:max_size=8K){let task=work();}}",
    );
    let run = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::FunctionDefinition>()
                .is_some_and(|f| f.header.name.text == "run")
        })
        .unwrap();
    assert!(
        run.reservations
            .iter()
            .filter(|r| r.kind != ReservationKind::Value)
            .all(|r| r.size.fixed() == Some(2048))
    );
}

#[test]
fn moving_into_a_later_owner_keeps_existing_storage_bounds_and_capacity() {
    let p = super::tests::planned(
        "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}struct Holder{bytes:Bytes;new(value:retain Bytes) #(return: value) {self.bytes=value;}}fn run(){let first=Bytes::new();#(stack_region:max_size=8K){let held=Holder::new(first);}}",
    );
    let memory = p.memory().unwrap();
    let run = memory
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .is::<ast::FunctionDefinition>()
        })
        .unwrap();
    assert_eq!(run.regions.len(), 1);
    let backing = &run.reservations[run.regions[0].reservation.0];
    assert_eq!(backing.size.fixed(), Some(1024));
    let table = p.addresses().unwrap().body(&run.key).unwrap();
    assert_eq!(table.get(backing.address).unwrap().bounds(), Some(0..1024));
}

#[test]
fn independent_datastacks_and_divergent_snapshots_cannot_reuse_address_tokens() {
    let mut first = CursorModel::new(128);
    let mut second = CursorModel::new(128);
    let a = first.reserve_guarded(16, 8, 8).unwrap();
    let b = second.reserve_guarded(16, 8, 8).unwrap();
    assert_ne!(a, b);
    let token = first.bounded_address(a).unwrap();
    assert_eq!(
        second.access_address(token, 0, 1, 1),
        Err(AddressError::DeadAllocation)
    );
    let mut snapshot = first.clone();
    let later = first.reserve_guarded(16, 8, 8).unwrap();
    let other = snapshot.reserve_guarded(16, 8, 8).unwrap();
    assert_ne!(later, other);
    assert_eq!(
        snapshot.access_address(first.bounded_address(later).unwrap(), 0, 1, 1),
        Err(AddressError::DeadAllocation)
    );
}

#[test]
fn memory_locations_keep_calls_exits_and_specializations_separate() {
    let program = super::tests::planned(concat!(
        "#(type:T)fn id(value:T)T #(return:value){return value;}",
        "fn main(){let a=id<i64>(1);let b=id<i64>(2);let c=id<u8>(3);}"
    ));
    let memory = program.memory().unwrap();
    let main = memory.bodies().find(|plan| plan.calls.len() >= 3).unwrap();
    let calls = main
        .calls
        .iter()
        .map(|call| call.point)
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(calls.len(), 3);
    let coverage = program
        .addresses()
        .unwrap()
        .body(&main.key)
        .unwrap()
        .coverage();
    for (block, index) in calls {
        assert!(coverage.locations().any(|loc| loc.body == main.key
            && loc.block == block
            && loc.instruction == Some(index)
            && loc.calls.is_empty()));
    }
    let symbol = program
        .symbols()
        .symbols()
        .iter()
        .find(|s| s.name == "value")
        .unwrap()
        .id;
    let mut instances = memory
        .bodies()
        .filter(|plan| !plan.key.arguments.is_empty());
    let first = instances.next().unwrap();
    let second = instances.next().unwrap();
    assert_eq!(first.key.declaration, second.key.declaration);
    assert_ne!(first.key.arguments, second.key.arguments);
    let table = program.addresses().unwrap().body(&first.key).unwrap();
    let point = table
        .coverage()
        .locations()
        .find(|loc| {
            table
                .resolve_symbol(symbol, loc, CoverageSide::Before)
                .is_ok()
        })
        .unwrap();
    let foreign = program.addresses().unwrap().body(&second.key).unwrap();
    assert_eq!(
        foreign.resolve_symbol(symbol, point, CoverageSide::Before),
        Err(AddressError::UnknownAddress)
    );
    let mut absent = point.clone();
    absent.visit = usize::MAX;
    assert_eq!(
        table.resolve_symbol(symbol, &absent, CoverageSide::Before),
        Err(AddressError::UnknownAddress)
    );
    assert!(
        table
            .coverage()
            .locations()
            .any(|loc| loc.instruction.is_none())
    );
}
