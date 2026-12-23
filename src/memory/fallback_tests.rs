use super::*;
use crate::{Program, ast, types::Type};

const LEAF: &str = "struct Leaf{n:u64;new(n:u64){self.n=n;}}";
const HOLDER: &str = "struct Holder{leaf:Leaf;new(){self.leaf=Leaf::new(1);self.leaf=Leaf::new(2);self.leaf=Leaf::new(3);}}";

const BRANCHED_HOLDER: &str = "struct Holder{leaf:Leaf;new(flag:bool){self.leaf=Leaf::new(1);if flag {self.leaf=Leaf::new(2);}else {self.leaf=Leaf::new(3);}}}";
const SEQUENCES: &str = "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}struct Holder{bytes:Bytes;new(){self.bytes=Bytes::new();#(stack_region:max_size=2K){self.bytes=Bytes::new();}}}";

#[test]
fn linked_fallback_composes_across_results_helpers_scopes_branches_and_frames() {
    for (name, prefix, source) in [
        ("successive", format!("{LEAF}{HOLDER}"), "fn run(){let value=Holder::new();}"),
        ("nested", format!("{LEAF}{HOLDER}struct Outer{{inner:Holder;new(){{self.inner=Holder::new();}}}}"), "fn run(){let value=Outer::new();}"),
        ("helper", format!("{LEAF}{HOLDER}"), "fn replace(value:Holder){value.leaf=Leaf::new(4);}fn run(){let value=Holder::new();replace(value);}"),
        ("scope", format!("{LEAF}{HOLDER}"), "fn run(){let value=Holder::new();{value.leaf=Leaf::new(4);}}"),
        ("branch", format!("{LEAF}{HOLDER}"), "fn run(flag:bool){let value=Holder::new();if flag {value.leaf=Leaf::new(4);}else {value.leaf=Leaf::new(5);}}"),
        ("async", format!("{LEAF}{HOLDER}"), "async fn work(){let value=Holder::new();value.leaf=Leaf::new(4);yield;}fn run(){let task=work();}"),
        ("sequences", "#(datastack:region_size=1K)struct Leaf{data:[u8];new(){}}struct Holder{leaf:Leaf;new(){self.leaf=Leaf::new();self.leaf=Leaf::new();self.leaf=Leaf::new();}}".into(), "fn run(){let value=Holder::new();}"),
    ] {
        let mut p = super::tests::typed(&format!("{prefix}{source}"));
        let result = MemoryPlanner::new().plan(&mut p);
        assert!(result.is_ok(), "{name}: {result:?}");
    }
}

fn named<'a>(p: &'a Program, name: &str) -> &'a BodyMemoryPlan {
    p.memory()
        .unwrap()
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::FunctionDefinition>()
                .is_some_and(|f| f.header.name.text == name)
        })
        .unwrap()
}
fn root_type<'a>(p: &'a Program, b: &'a BodyMemoryPlan, name: &str) -> &'a Reservation {
    b.reservations.iter().find(|r| r.kind == ReservationKind::Value && r.owner.is_none()
        && matches!(r.place.base, StorageBase::Reservation(id) if id == r.id)
        && matches!(p.types().get(b.sites[r.site.0].key.ty), Some(Type::Struct { symbol, .. }) if p.symbols().symbol(*symbol).unwrap().name == name)).unwrap()
}
fn reserve_owner(
    b: &BodyMemoryPlan,
    owner: ReservationId,
    cursor: &mut CursorModel,
) -> (AddressBindings, Vec<InstanceId>) {
    let events = &b
        .steps
        .iter()
        .find(|s| s.events.contains(&MemoryEvent::Reserve(owner)))
        .unwrap()
        .events;
    let mut bindings = AddressBindings::default();
    let mut ids = BTreeSet::new();
    let mut live = vec![];
    for event in events {
        if let MemoryEvent::Reserve(id) = event {
            assert!(
                ids.insert(*id),
                "duplicate reservation in dependency expansion"
            );
            let r = &b.reservations[id.0];
            let instance = cursor.reserve_record(r, None).unwrap();
            bindings.bind(
                r.place.base.clone(),
                cursor.bounded_address(instance).unwrap(),
            );
            live.push(instance);
        }
    }
    assert_eq!(cursor.committed_bytes(), 0);
    (bindings, live)
}

#[test]
fn successive_replacements_have_distinct_bounded_buffers_and_preserve_saved_action_order() {
    let p = super::tests::planned(&format!(
        "{LEAF}{BRANCHED_HOLDER}fn run(flag:bool){{let value=Holder::new(flag);}}"
    ));
    let caller = named(&p, "run");
    let root = root_type(&p, caller, "Holder");
    let linked: Vec<_> = caller
        .reservations
        .iter()
        .filter(|r| {
            r.owner == Some(root.id)
                && matches!(r.kind, ReservationKind::Linked { .. })
                && caller.owned_bindings.iter().any(|b| {
                    b.owner == root.witness && b.reservation == r.id
                })
        })
        .collect();
    assert_eq!(linked.len(), 2);
    assert_ne!(linked[0].address, linked[1].address);
    assert_eq!(linked[0].holder, linked[1].holder);
    let callee = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| {
            b.returned.iter().any(|(address, place)| place.base == StorageBase::Result
                && p.ownership().unwrap().identities().address(*address).unwrap().ty
                    == caller.sites[root.site.0].key.ty)
                && b.reservations
                    .iter()
                    .filter(|r| {
                        r.holder.is_some()
                            && matches!(r.place.base,StorageBase::Attached(id) if id==r.id)
                    })
                    .count()
                    == 2
        })
        .unwrap();
    let caller_addresses = p.addresses().unwrap().body(&caller.key).unwrap();
    let callee_addresses = p.addresses().unwrap().body(&callee.key).unwrap();
    let mut cursor = CursorModel::with_page_size(8192, 64).unwrap();
    let (bindings, live) = reserve_owner(caller, root.id, &mut cursor);
    let mut result = AddressBindings::default();
    bindings
        .forward_result(
            caller,
            caller_addresses,
            root.witness,
            callee,
            callee_addresses,
            &cursor,
            &mut result,
        )
        .unwrap();
    assert_eq!(cursor.committed_bytes(), 0);
    let actual: Vec<_> = linked
        .iter()
        .map(|r| {
            bindings
                .resolve(caller_addresses, r.address, &cursor)
                .unwrap()
        })
        .collect();
    assert_ne!(actual[0].instance(), actual[1].instance());
    assert_ne!(actual[0].start(), actual[1].start());
    for address in &actual {
        cursor
            .access_address(*address, 0, address.size(), 8)
            .unwrap();
        assert_eq!(
            cursor.access_address(*address, address.size(), 1, 1),
            Err(AddressError::OutOfBounds)
        );
    }
    for b in [caller, callee] {
        let proof = &p.memory().unwrap().ownership().body(&b.key).unwrap().proof;
        for step in &b.steps {
            let indices: Vec<_> = step
                .events
                .iter()
                .filter_map(|e| match e {
                    MemoryEvent::OwnershipAction { step: s, action } => {
                        assert_eq!(*s, step.proof_step);
                        Some(*action)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(
                indices,
                (0..proof.steps[step.proof_step].actions.len()).collect::<Vec<_>>()
            );
            if let Some(bind) = step
                .events
                .iter()
                .position(|e| matches!(e, MemoryEvent::BindComponent { .. }))
            {
                assert!(
                    step.events[bind..]
                        .iter()
                        .all(|e| !matches!(e, MemoryEvent::OwnershipAction { .. }))
                );
            }
            if b.key == caller.key {
                if let Some(release) = step
                    .events
                    .iter()
                    .position(|e| *e == MemoryEvent::Release(root.id))
                {
                    for r in &linked {
                        assert!(step.events[..release].contains(&MemoryEvent::Release(r.id)));
                    }
                }
            }
        }
    }
    let before = actual.clone();
    let child = cursor.enter();
    let scratch = cursor
        .reserve(Layout {
            size: 128,
            align: 8,
        })
        .unwrap();
    cursor.release(scratch).unwrap();
    cursor.reset(child).unwrap();
    cursor.reclaim_pages();
    for (r, address) in linked.iter().zip(&before) {
        assert_eq!(
            bindings.resolve(caller_addresses, r.address, &cursor),
            Ok(*address)
        );
    }
    for instance in live.into_iter().rev() {
        cursor.release(instance).unwrap();
    }
    assert_eq!(cursor.cursor, 0);
    cursor.reclaim_pages();
    assert_eq!(cursor.committed_bytes(), 0);
}

#[test]
fn fallback_result_bindings_are_transactional_and_cannot_reuse_one_buffer_for_two_live_values() {
    let p = super::tests::planned(&format!(
        "{LEAF}{BRANCHED_HOLDER}fn run(flag:bool){{let value=Holder::new(flag);}}"
    ));
    let caller = named(&p, "run");
    let root = root_type(&p, caller, "Holder");
    let callee = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| {
            b.reservations
                .iter()
                .filter(|r| {
                    r.holder.is_some()
                        && matches!(r.place.base, StorageBase::Attached(id) if id==r.id)
                })
                .count()
                == 2
        })
        .unwrap();
    let ca = p.addresses().unwrap().body(&caller.key).unwrap();
    let cb = p.addresses().unwrap().body(&callee.key).unwrap();
    let mut cursor = CursorModel::new(8192);
    let (mut bindings, _) = reserve_owner(caller, root.id, &mut cursor);
    let linked: Vec<_> = caller
        .reservations
        .iter()
        .filter(|r| {
            r.owner == Some(root.id)
                && matches!(r.kind, ReservationKind::Linked { .. })
                && caller.owned_bindings.iter().any(|b| {
                    b.owner == root.witness && b.reservation == r.id
                })
        })
        .collect();
    let small = cursor.reserve(Layout { size: 8, align: 8 }).unwrap();
    bindings.bind(
        linked[1].place.base.clone(),
        cursor.bounded_address(small).unwrap(),
    );
    let mut target = AddressBindings::default();
    let before = target.clone();
    assert_eq!(
        bindings.forward_result(caller, ca, root.witness, callee, cb, &cursor, &mut target),
        Err(AddressError::OutOfBounds)
    );
    assert_eq!(target, before);
    assert_eq!(cursor.committed_bytes(), 0);
    let address = bindings.resolve(ca, linked[0].address, &cursor).unwrap();
    bindings.bind(linked[1].place.base.clone(), address);
    assert_eq!(
        bindings.forward_result(caller, ca, root.witness, callee, cb, &cursor, &mut target),
        Err(AddressError::ConflictingBinding)
    );
    assert_eq!(target, before);
    assert_eq!(cursor.committed_bytes(), 0);
}

#[test]
fn replacement_through_an_input_uses_the_same_requirement_forwarding() {
    let p = super::tests::planned(&format!(
        "{LEAF}{HOLDER}fn replace(value:Holder){{value.leaf=Leaf::new(4);}}fn run(){{let value=Holder::new();replace(value);}}"
    ));
    let caller = named(&p, "run");
    let callee = named(&p, "replace");
    let root = root_type(&p, caller, "Holder");
    let ca = p.addresses().unwrap().body(&caller.key).unwrap();
    let cb = p.addresses().unwrap().body(&callee.key).unwrap();
    let mut cursor = CursorModel::new(8192);
    let (bindings, _) = reserve_owner(caller, root.id, &mut cursor);
    let mut target = AddressBindings::default();
    bindings
        .forward_external(
            caller,
            ca,
            root.witness,
            p.memory().unwrap().ownership().body(&caller.key).unwrap().effects.graph.blocks.iter().flat_map(|b| &b.instructions).find(|i| matches!(&i.instruction, crate::ownership::FlowInstruction::Invoke {callee: key,..} if key == &callee.key)).unwrap().node,
            StorageBase::Input(0),
            callee,
            cb,
            &cursor,
            &mut target,
        )
        .unwrap();
    let requirements: Vec<_> = callee
        .reservations
        .iter()
        .filter(|r| {
            r.holder.is_some() && matches!(r.place.base,StorageBase::Attached(id) if id==r.id)
        })
        .collect();
    assert_eq!(requirements.len(), 1);
    let address = target
        .resolve(cb, requirements[0].address, &cursor)
        .unwrap();
    assert_eq!(cursor.committed_bytes(), 0);
    target
        .access(
            cb,
            requirements[0].address,
            &mut cursor,
            0,
            address.size(),
            8,
        )
        .unwrap();
}

#[test]
fn linked_sequence_components_forward_nested_regions_with_original_capacity_and_guards() {
    let p = super::tests::planned(&format!(
        "{SEQUENCES}fn run(){{#(stack_region:max_size=8K){{let value=Holder::new();}}}}"
    ));
    let caller = named(&p, "run");
    let root = root_type(&p, caller, "Holder");
    let callee = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| {
            b.returned.values().any(|p| p.base == StorageBase::Result)
                && b.reservations
                    .iter()
                    .any(|r| r.kind == ReservationKind::Value && r.holder.is_some())
        })
        .unwrap();
    let ca = p.addresses().unwrap().body(&caller.key).unwrap();
    let cb = p.addresses().unwrap().body(&callee.key).unwrap();
    let mut cursor = CursorModel::with_page_size(16384, 64).unwrap();
    let (bindings, live) = reserve_owner(caller, root.id, &mut cursor);
    let mut target = AddressBindings::default();
    bindings
        .forward_result(caller, ca, root.witness, callee, cb, &cursor, &mut target)
        .unwrap();
    assert_eq!(cursor.committed_bytes(), 0);
    let mut capacities = BTreeSet::new();
    for region in &callee.regions {
        let r = &callee.reservations[region.reservation.0];
        if !matches!(r.place.base, StorageBase::Attached(id) if id==r.id) {
            continue;
        }
        let address = target.resolve(cb, r.address, &cursor).unwrap();
        capacities.insert(address.size());
        cursor
            .require_tail(address, region.element_cell.charge())
            .unwrap();
        let mut sequence = SequenceBounds::new(address, region.element_cell).unwrap();
        let offset = sequence.next_offset(&cursor).unwrap();
        cursor
            .commit_address(
                address,
                offset,
                region.element_cell.size,
                region.element_cell.align,
            )
            .unwrap();
        sequence.commit_initialization(&cursor, offset).unwrap();
        assert_eq!(
            cursor.access_address(address, address.size(), 1, 1),
            Err(AddressError::OutOfBounds)
        );
        sequence.commit_removal(&cursor, 0).unwrap();
    }
    assert_eq!(capacities, BTreeSet::from([8192, 2048]));
    for instance in live.into_iter().rev() {
        cursor.release(instance).unwrap();
    }
    cursor.reclaim_pages();
    assert_eq!(cursor.cursor, 0);
    assert_eq!(cursor.committed_bytes(), 0);
}

#[test]
fn stored_frames_instantiate_linked_values_and_nested_backing_through_shared_dependencies() {
    let p = super::tests::planned(&format!(
        "{SEQUENCES}async fn work(){{let value=Holder::new();yield;}}fn run(){{let task=work();}}"
    ));
    let caller = named(&p, "run");
    let callee = named(&p, "work");
    assert!(!caller.owned_bindings.is_empty());
    assert!(
        caller
            .reservations
            .iter()
            .any(|r| matches!(r.kind, ReservationKind::Linked { .. }))
    );
    let binding = &caller.owned_bindings[0];
    let ca = p.addresses().unwrap().body(&caller.key).unwrap();
    let cb = p.addresses().unwrap().body(&callee.key).unwrap();
    let root = caller
        .reservations
        .iter()
        .find(|r| r.witness == binding.owner)
        .unwrap();
    let mut cursor = CursorModel::with_page_size(32768, 64).unwrap();
    let (bindings, live) = reserve_owner(caller, root.id, &mut cursor);
    let mut target = AddressBindings::default();
    bindings
        .forward_owned(caller, ca, binding, callee, cb, &cursor, &mut target)
        .unwrap();
    assert_eq!(cursor.committed_bytes(), 0);
    let mut addresses = vec![];
    for b in &caller.owned_bindings {
        let r = &callee.reservations[b.requirement.0];
        let address = target.resolve(cb, r.address, &cursor).unwrap();
        cursor
            .commit_address(address, 0, address.size().min(8), r.alignment)
            .unwrap();
        addresses.push((r.address, address));
    }
    let child = cursor.enter();
    let scratch = cursor
        .reserve(Layout {
            size: 128,
            align: 8,
        })
        .unwrap();
    cursor.release(scratch).unwrap();
    cursor.reset(child).unwrap();
    cursor.reclaim_pages();
    for (id, address) in &addresses {
        assert_eq!(target.resolve(cb, *id, &cursor), Ok(*address));
    }
    for instance in live.into_iter().rev() {
        cursor.release(instance).unwrap();
    }
    cursor.reclaim_pages();
    assert_eq!(cursor.committed_bytes(), 0);
    for (id, _) in &addresses {
        assert_eq!(
            target.resolve(cb, *id, &cursor),
            Err(AddressError::DeadAllocation)
        );
    }
}

#[test]
fn an_unbounded_repeated_site_is_not_collapsed_into_one_owner_buffer() {
    let mut p = super::tests::typed(&format!(
        "{LEAF}struct Holder{{leaf:Leaf;new(flag:bool){{self.leaf=Leaf::new(1);while flag {{self.leaf=Leaf::new(2);}}}}}}fn run(flag:bool){{let value=Holder::new(flag);}}"
    ));
    let errors = MemoryPlanner::new().plan(&mut p).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| matches!(e.kind, MemoryErrorKind::RepeatedEscape(_))),
        "{errors:?}"
    );
    assert!(p.memory().is_none());
    assert!(p.addresses().is_none());
    assert!(p.has_ownership_validation());
}

#[test]
fn concrete_generic_requirements_survive_an_additional_result_boundary() {
    let p = super::tests::planned(&format!(
        "#(datastack:region_size=1K){LEAF}#(type:T)struct Holder{{leaf:Leaf;data:[T];new(){{self.leaf=Leaf::new(1);self.leaf=Leaf::new(2);}}}}fn build()Holder<u8>{{return Holder<u8>::new();}}fn run(){{let value=build();}}"
    ));
    let caller = named(&p, "run");
    let root = root_type(&p, caller, "Holder");
    let callee = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| {
            !b.key.arguments.is_empty()
                && p.node(b.key.declaration)
                    .unwrap()
                    .as_any()
                    .is::<ast::ConstructorDefinition>()
        })
        .unwrap();
    let ca = p.addresses().unwrap().body(&caller.key).unwrap();
    let cb = p.addresses().unwrap().body(&callee.key).unwrap();
    let mut cursor = CursorModel::new(16384);
    let (bindings, _) = reserve_owner(caller, root.id, &mut cursor);
    let middle = named(&p, "build");
    let ma = p.addresses().unwrap().body(&middle.key).unwrap();
    let mut middle_bindings = AddressBindings::default();
    bindings
        .forward_result(
            caller,
            ca,
            root.witness,
            middle,
            ma,
            &cursor,
            &mut middle_bindings,
        )
        .unwrap();
    let result = *middle.returned.keys().next().unwrap();
    let mut target = AddressBindings::default();
    middle_bindings
        .forward_result(middle, ma, result, callee, cb, &cursor, &mut target)
        .unwrap();
    assert_eq!(cursor.committed_bytes(), 0);
    assert!(
        callee
            .reservations
            .iter()
            .any(|r| r.kind == ReservationKind::Value && r.holder.is_some())
    );
}

#[test]
fn composed_values_use_the_same_source_identity_when_contracts_are_replayed() {
    let p = super::tests::planned(
        "struct Holder{pair:(u64,u64);new(){self.pair=(1,2);self.pair=(3,4);}}fn run(){let value=Holder::new();}",
    );
    let caller = named(&p, "run");
    let root = root_type(&p, caller, "Holder");
    let callee = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .is::<ast::ConstructorDefinition>()
        })
        .unwrap();
    let ca = p.addresses().unwrap().body(&caller.key).unwrap();
    let cb = p.addresses().unwrap().body(&callee.key).unwrap();
    let mut cursor = CursorModel::new(8192);
    let (bindings, _) = reserve_owner(caller, root.id, &mut cursor);
    let mut target = AddressBindings::default();
    bindings
        .forward_result(caller, ca, root.witness, callee, cb, &cursor, &mut target)
        .unwrap();
    assert_eq!(cursor.committed_bytes(), 0);
}

#[test]
fn repeated_helper_calls_select_their_own_buffers_by_saved_invocation_path() {
    let p = super::tests::planned(&format!(
        "{LEAF}{HOLDER}fn replace(value:Holder){{value.leaf=Leaf::new(4);}}fn run(){{let value=Holder::new();replace(value);replace(value);}}"
    ));
    let caller = named(&p, "run");
    let callee = named(&p, "replace");
    let root = root_type(&p, caller, "Holder");
    let ca = p.addresses().unwrap().body(&caller.key).unwrap();
    let cb = p.addresses().unwrap().body(&callee.key).unwrap();
    let calls:Vec<_>=p.memory().unwrap().ownership().body(&caller.key).unwrap().effects.graph.blocks.iter().flat_map(|b|&b.instructions).filter(|i|matches!(&i.instruction,crate::ownership::FlowInstruction::Invoke {callee:key,..} if key==&callee.key)).map(|i|i.node).collect();
    assert_eq!(calls.len(), 2);
    let mut cursor = CursorModel::new(16384);
    let (bindings, _) = reserve_owner(caller, root.id, &mut cursor);
    let required = callee
        .reservations
        .iter()
        .find(|r| {
            r.holder.is_some() && matches!(r.place.base,StorageBase::Attached(id) if id==r.id)
        })
        .unwrap();
    let mut instances = BTreeSet::new();
    for call in calls {
        let mut target = AddressBindings::default();
        bindings
            .forward_external(
                caller,
                ca,
                root.witness,
                call,
                StorageBase::Input(0),
                callee,
                cb,
                &cursor,
                &mut target,
            )
            .unwrap();
        instances.insert(
            target
                .resolve(cb, required.address, &cursor)
                .unwrap()
                .instance(),
        );
    }
    assert_eq!(instances.len(), 2);
    assert_eq!(cursor.committed_bytes(), 0);
}

#[test]
fn forwarded_failure_uses_a_represented_call_ancestor_after_inner_wrappers_end() {
    let mut p = super::tests::typed(concat!(
        "enum Outcome<T,E>{Ok(T),#(?)Err(E)}enum Code{Failed}",
        "fn leaf(fail:read bool)Outcome<i64,Code>{if fail{return Outcome::Err(Code::Failed);}return Outcome::Ok(1);}",
        "fn middle(fail:read bool)Outcome<u64,Code>{let value=leaf(fail)?;return Outcome::Ok(2);}",
        "fn outer(fail:read bool)Outcome<(),Code>{let value=middle(fail)?;return Outcome::Ok(());}",
        "fn run(fail:read bool)Outcome<(),Code>{return outer(fail);}"
    ));
    let before = p.ownership_resource().unwrap();
    let result = MemoryPlanner::new().plan(&mut p);
    assert!(result.is_ok(), "{result:?}");
    assert!(std::sync::Arc::ptr_eq(
        &p.ownership_resource().unwrap(),
        &before
    ));
    let run = named(&p, "run");
    let outer = named(&p, "outer");
    let middle = named(&p, "middle");
    let leaf = named(&p, "leaf");
    let call = run.calls.iter().find(|c| c.callee == outer.key).unwrap();
    assert_eq!(call.destination.as_ref().unwrap().base, StorageBase::Result);
    for (body, callee) in [(outer, middle), (middle, leaf)] {
        let call = body.calls.iter().find(|c| c.callee == callee.key).unwrap();
        let StorageBase::Attached(id) = call.destination.as_ref().unwrap().base else {
            panic!("the propagated payload must outlive the wrapper")
        };
        assert_eq!(
            body.reservations[id.0].point,
            ReservationPoint::CallerResult
        );
        assert!(
            body.placements
                .iter()
                .any(|p| matches!(p.reason, PlacementReason::InlineComponent { .. }))
        );
    }
}

#[test]
fn repeated_input_replacement_requires_a_finite_storage_proof() {
    let mut p = super::tests::typed(&format!(
        "{LEAF}struct Holder{{leaf:Leaf;new(){{self.leaf=Leaf::new(1);}}}}\
         fn replace(value:Holder){{value.leaf=Leaf::new(2);}}\
         fn run(flag:bool){{let value=Holder::new();while flag{{replace(value);}}}}"
    ));
    let errors = MemoryPlanner::new().plan(&mut p).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| matches!(e.kind, MemoryErrorKind::RepeatedEscape(_))),
        "{errors:?}"
    );
    assert!(p.memory().is_none() && p.addresses().is_none());
    assert!(p.has_ownership_validation());
}
