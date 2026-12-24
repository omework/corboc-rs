use super::*;
use crate::{
    Program,
    ownership::{ActionKind, FlowInstruction},
};

const ITEM: &str = "struct Item{counter:i64;new(counter:i64){self.counter=counter;}fn clean(self){self.counter+=1;}}";
const STORE: &str = "struct Store{items:[Item];new(){}}";

fn named<'a>(p: &'a Program, name: &str) -> &'a BodyMemoryPlan {
    let declaration = p
        .symbols()
        .symbol(p.symbols().lookup(p.root_scope(), name).unwrap())
        .unwrap()
        .declaration;
    p.memory()
        .unwrap()
        .bodies()
        .find(|b| b.key.declaration == declaration)
        .unwrap()
}

// Cross-check the two published stages by execution location. Only this
// test needs to inspect the validator's own action and restitution records.
fn at<'a>(
    proof: &'a crate::ownership::GuardedBodyProof,
    location: &MemoryLocation,
) -> &'a crate::ownership::GuardedProofStep {
    let mut visits = std::collections::HashMap::new();
    proof
        .steps
        .iter()
        .find(|row| MemoryLocation::visit(&row.source, &mut visits) == *location)
        .unwrap()
}

fn returned_store() -> Program {
    let mut p = super::tests::typed(&format!(
        "#(datastack:region_size=1K){ITEM}{STORE}fn pack(counter:i64)Store{{let store=Store::new();store.items.push(Item::new(counter));return store;}}fn main(){{let counter=0;{{let store=pack(counter);}}let restored=counter;}}"
    ));
    let ownership = p.ownership_resource().unwrap();
    MemoryPlanner::new().plan(&mut p).unwrap();
    assert!(std::sync::Arc::ptr_eq(
        &ownership,
        &p.ownership_resource().unwrap()
    ));
    p
}

#[test]
fn returned_insertions_retain_existing_storage_without_field_debts() {
    let p = returned_store();
    let plan = named(&p, "pack");
    let inserted = plan
        .sequence_insertions
        .iter()
        .find(|i| i.location.calls.is_empty())
        .unwrap();
    assert_eq!(inserted.component, Component::Index(0));
    assert_eq!(inserted.field.as_ref().unwrap().link_offset, 0);
    assert_eq!(inserted.cell.align, 8);
    let StorageBase::Attached(id) = plan.place(inserted.item).unwrap().base else {
        panic!("the returned sequence must retain the original independent item slot")
    };
    let required = &plan.reservations[id.0];
    assert_eq!(required.point, ReservationPoint::CallerResult);
    assert_eq!(required.scope, None);
    assert!(matches!(
        required.retainer,
        Some(StoragePlace {
            base: StorageBase::Result,
            offset: 0
        })
    ));
    assert!(plan.placements.iter().any(|p| p.address == inserted.item
        && matches!(p.reason, PlacementReason::RetainedReservation { .. })));

    let proof = &p.ownership().unwrap().body(&plan.key).unwrap().proof;
    let row = at(proof, &inserted.location);
    let points = crate::ownership::StorageTransition {
        before: row.before,
        after: {
            assert_eq!(row.endings.len(), 1);
            row.endings[0].1
        },
    };
    for point in [points.before, points.after] {
        assert!(
            proof
                .owner_restitutions_at(point)
                .iter()
                .all(|debt| debt.holder.address != inserted.item)
        );
    }
    assert!(
        proof.actions(row)
            .all(|action| action.kind != ActionKind::Copy)
    );

    let caller = named(&p, "main");
    let bindings: Vec<_> = caller
        .owned_bindings
        .iter()
        .filter(|b| b.body == plan.key && b.requirement == id)
        .collect();
    assert_eq!(bindings.len(), 1);
    let supplied = &caller.reservations[bindings[0].reservation.0];
    assert_eq!(supplied.size, required.size);
    assert!(supplied.owner.is_some());
    assert_eq!(
        supplied.calls,
        [caller
            .calls
            .iter()
            .find(|call| call.callee == plan.key)
            .unwrap()
            .node]
    );
    assert!(
        caller
            .steps
            .iter()
            .any(|step| step.events.contains(&MemoryEvent::Reserve(supplied.id)))
    );
}

#[test]
fn caller_bound_item_address_survives_child_reset_without_payload_commitment() {
    let p = returned_store();
    let callee = named(&p, "pack");
    let caller = named(&p, "main");
    let insertion = callee
        .sequence_insertions
        .iter()
        .find(|i| i.location.calls.is_empty())
        .unwrap();
    let StorageBase::Attached(required) = callee.place(insertion.item).unwrap().base else {
        panic!()
    };
    let supplied = caller
        .owned_bindings
        .iter()
        .find(|b| b.body == callee.key && b.requirement == required)
        .unwrap();
    let anchor = caller.reservations[supplied.reservation.0].owner.unwrap();
    let events = &caller
        .steps
        .iter()
        .find(|s| s.events.contains(&MemoryEvent::Reserve(anchor)))
        .unwrap()
        .events;
    let mut cursor = CursorModel::with_page_size(16384, 64).unwrap();
    let mut bindings = AddressBindings::default();
    let mut live = vec![];
    for event in events {
        if let MemoryEvent::Reserve(id) = event {
            let record = &caller.reservations[id.0];
            let instance = cursor.reserve_record(record, None).unwrap();
            bindings.bind(
                record.place.base.clone(),
                cursor.bounded_address(instance).unwrap(),
            );
            live.push(instance);
        }
    }
    let caller_addresses = p.addresses().unwrap().body(&caller.key).unwrap();
    let callee_addresses = p.addresses().unwrap().body(&callee.key).unwrap();
    let mut forwarded = AddressBindings::default();
    bindings
        .forward_result(
            caller,
            caller_addresses,
            supplied.owner,
            callee,
            callee_addresses,
            &cursor,
            &mut forwarded,
        )
        .unwrap();
    let item_id = callee_addresses.value(insertion.item).unwrap().id;
    let actual = forwarded
        .resolve(callee_addresses, item_id, &cursor)
        .unwrap();
    let original = bindings
        .resolve(
            caller_addresses,
            caller.reservations[supplied.reservation.0].address,
            &cursor,
        )
        .unwrap();
    assert_eq!(actual, original);
    assert_eq!(cursor.committed_bytes(), 0);
    let mark = cursor.enter();
    let scratch = cursor.reserve(Layout { size: 96, align: 8 }).unwrap();
    cursor.release(scratch).unwrap();
    cursor.reset(mark).unwrap();
    assert_eq!(
        forwarded
            .resolve(callee_addresses, item_id, &cursor)
            .unwrap(),
        original
    );
    cursor
        .access_address(
            actual,
            0,
            actual.size(),
            callee_addresses.get(item_id).unwrap().alignment,
        )
        .unwrap();
    assert_eq!(
        cursor.access_address(actual, actual.size(), 1, 1),
        Err(AddressError::OutOfBounds)
    );
    for instance in live.into_iter().rev() {
        cursor.release(instance).unwrap();
    }
    assert_eq!(cursor.cursor, 0);
}

#[test]
fn child_scope_insertions_keep_storage_until_container_cleanup() {
    let p = super::tests::planned(&format!(
        "#(datastack:region_size=1K){ITEM}{STORE}fn run(){{let counter=0;{{let store=Store::new();{{let item=Item::new(counter);store.items.push(item);}}}}let restored=counter;}}"
    ));
    let plan = named(&p, "run");
    let insertion = plan
        .sequence_insertions
        .iter()
        .find(|i| i.location.calls.is_empty())
        .unwrap();
    let reservation = plan
        .reservations
        .iter()
        .find(|r| r.witness == insertion.item)
        .unwrap();
    let owner = reservation.owner.expect("shared lifetime holder");
    assert_eq!(reservation.scope, plan.reservations[owner.0].scope);
    assert!(
        plan.steps
            .iter()
            .any(|s| s.events.contains(&MemoryEvent::Reserve(owner))
                && s.events.contains(&MemoryEvent::Reserve(reservation.id)))
    );
    let proof = &p.ownership().unwrap().body(&plan.key).unwrap().proof;
    for step in &plan.steps {
        if plan.storage.is_live(step.after, insertion.item) {
            assert!(!step.events.contains(&MemoryEvent::Release(reservation.id)));
            assert!(!step.events.iter().any(
                |e| matches!(e, MemoryEvent::Reset { dead, .. } if dead.contains(&reservation.id))
            ));
        }
        if step.events.contains(&MemoryEvent::Release(reservation.id)) {
            assert!(
                proof
                    .regional_actions(at(proof, &step.location))
                    .iter()
                    .any(|(_, a)| a.kind == ActionKind::Clean && a.region == insertion.item)
            );
        }
    }
}

#[test]
fn finite_calls_preserve_distinct_items_and_dynamic_cell_witnesses() {
    let p = super::tests::planned(
        "#(datastack:region_size=1K)struct Store{items:[i64];new(){}}fn append(values:[i64],item:retain i64){values.push(item);}fn run(){let store=Store::new();append(store.items,1);append(store.items,2);}",
    );
    let caller = named(&p, "run");
    let callee = named(&p, "append");
    let calls = caller
        .calls
        .iter()
        .filter(|c| c.callee == callee.key)
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 2);
    assert_ne!(calls[0].node, calls[1].node);
    assert_eq!(calls[0].inputs[0], calls[1].inputs[0]);
    assert_eq!(calls[0].inputs[0].len(), 1);
    let inputs = calls
        .iter()
        .map(|call| {
            assert_eq!(call.inputs[1].len(), 1);
            *call.inputs[1].first().unwrap()
        })
        .collect::<Vec<_>>();
    assert_ne!(inputs[0], inputs[1]);
    assert_ne!(
        caller.place(inputs[0]).unwrap(),
        caller.place(inputs[1]).unwrap()
    );
    assert_eq!(callee.sequence_insertions.len(), 1);
    let insertion = &callee.sequence_insertions[0];
    assert!(matches!(insertion.component, Component::Element(_)));
    assert_eq!(
        callee.place(insertion.item).unwrap().base,
        StorageBase::Projection(insertion.sequence, insertion.component)
    );
    assert_eq!(insertion.cell, Layout { size: 16, align: 8 });
    let element = p
        .ownership()
        .unwrap()
        .identities()
        .address(insertion.item)
        .unwrap()
        .ty;
    let saved = p.memory().unwrap().layouts.sequence_cell(element).unwrap();
    assert_eq!(saved.cell, insertion.cell);
    assert_eq!(saved.field, insertion.field);
    let field = saved.field.as_ref().unwrap();
    assert_eq!(field.inline_offset, Some(8));
    assert_eq!(field.inline_layout.unwrap().size, 8);
}

#[test]
fn multiple_returned_items_keep_distinct_storage_and_owned_fields() {
    let p = super::tests::planned(&format!(
        "#(datastack:region_size=1K){ITEM}{STORE}fn pack(a:i64,b:i64)Store{{let store=Store::new();store.items.push(Item::new(a));store.items.push(Item::new(b));return store;}}fn run(){{let a=0;let b=0;{{let store=pack(a,b);}}let restored=(a,b);}}"
    ));
    let plan = named(&p, "pack");
    let insertions: Vec<_> = plan
        .sequence_insertions
        .iter()
        .filter(|i| i.location.calls.is_empty())
        .collect();
    assert_eq!(insertions.len(), 2);
    assert_ne!(
        plan.place(insertions[0].item),
        plan.place(insertions[1].item)
    );
    let proof = &p.ownership().unwrap().body(&plan.key).unwrap().proof;
    for insertion in &insertions {
        let row = at(proof, &insertion.location);
        assert!(
            proof
                .owner_restitutions_at(row.before)
                .iter()
                .all(|debt| debt.holder.address != insertion.item)
        );
    }
    let caller = named(&p, "run");
    let supplied: BTreeSet<_> = insertions
        .iter()
        .map(|insertion| {
            let StorageBase::Attached(id) = plan.place(insertion.item).unwrap().base else {
                panic!()
            };
            caller
                .owned_bindings
                .iter()
                .find(|b| b.body == plan.key && b.requirement == id)
                .unwrap()
                .reservation
        })
        .collect();
    assert_eq!(supplied.len(), 2);
    for id in supplied {
        let slot = &caller.reservations[id.0];
        assert!(slot.owner.is_some());
        assert!(
            caller
                .steps
                .iter()
                .any(|s| s.events.contains(&MemoryEvent::Reserve(id)))
        );
        assert!(
            caller
                .steps
                .iter()
                .any(|s| s.events.contains(&MemoryEvent::Release(id)))
        );
    }
}

#[test]
fn inserted_payload_lookup_keeps_actual_storage_and_typed_paths() {
    let p = super::tests::planned(
        "#(datastack:region_size=1K)struct Store{items:[i64];new(){}}fn run(){let store=Store::new();store.items.push(11);store.items.push(22);}",
    );
    let plan = named(&p, "run");
    let table = p.addresses().unwrap().body(&plan.key).unwrap();
    let proof = &p.ownership().unwrap().body(&plan.key).unwrap().proof;
    let last = plan.sequence_insertions.last().unwrap();
    let Some(crate::ownership::ProofOperation::Instruction(loc)) =
        at(proof, &last.location).operation.as_ref()
    else {
        panic!()
    };
    let FlowInstruction::AppendSequence { sequence, .. } = &loc.instruction else {
        panic!()
    };
    let bindings = p.bindings(&plan.key).unwrap();
    for insertion in &plan.sequence_insertions {
        let item = sequence.component(insertion.component);
        let actual = bindings
            .resolve(&last.location, BindingSide::After, &item)
            .unwrap();
        assert_eq!(Some(actual), table.value(insertion.item));
        assert_eq!(actual.size.fixed(), Some(8));
    }
    let bytes = |end| {
        bindings.range(
            &last.location,
            BindingSide::After,
            sequence,
            crate::ownership::ByteRange { start: 0, end },
        )
    };
    assert!(bytes(32).is_ok());
    assert_eq!(bytes(33), Err(AddressError::OutOfBounds));
}

#[test]
fn raw_byte_append_copies_into_a_checked_fresh_cell_without_relocating_the_source() {
    let mut p = super::tests::typed("fn append(values:[u8],item:retain u8){values.push(item);}");
    let ownership = p.ownership_resource().unwrap();
    MemoryPlanner::new().plan(&mut p).unwrap();
    let plan = named(&p, "append");
    let insertion = &plan.sequence_insertions[0];
    assert!(insertion.copy);
    assert_ne!(insertion.source, insertion.item);
    assert_eq!(insertion.field, None);
    assert_eq!(insertion.cell, Layout { size: 1, align: 1 });
    let element = p
        .ownership()
        .unwrap()
        .identities()
        .address(insertion.item)
        .unwrap()
        .ty;
    let saved = p.memory().unwrap().layouts.sequence_cell(element).unwrap();
    assert_eq!(saved.cell, insertion.cell);
    assert!(saved.field.is_none());
    let target = plan.place(insertion.item).unwrap();
    assert_eq!(
        target.base,
        StorageBase::Projection(insertion.sequence, insertion.component)
    );
    assert_eq!(
        plan.place(insertion.source).unwrap().base,
        StorageBase::Input(1)
    );
    let table = p.addresses().unwrap().body(&plan.key).unwrap();
    let mut cursor = CursorModel::with_page_size(1024, 64).unwrap();
    let source = cursor.reserve(Layout { size: 1, align: 1 }).unwrap();
    let backing = cursor.reserve_guarded(4, 1, 1).unwrap();
    let original = cursor.bounded_address(source).unwrap();
    let bytes = cursor.bounded_address(backing).unwrap();
    let mut bounds = SequenceBounds::new(bytes, insertion.cell).unwrap();
    let offset = bounds.next_offset(&cursor).unwrap();
    let cell = cursor.derive_address(bytes, offset, 1, 1).unwrap();
    let mut bindings = AddressBindings::default();
    bindings.bind(StorageBase::Input(1), original);
    bindings.bind(target.base.clone(), cell);
    assert_eq!(cursor.committed_bytes(), 0);
    let actual = bindings
        .resolve(table, table.value(insertion.item).unwrap().id, &cursor)
        .unwrap();
    assert_ne!(actual.instance(), original.instance());
    assert_eq!(
        bindings
            .resolve(table, table.value(insertion.source).unwrap().id, &cursor)
            .unwrap(),
        original
    );
    cursor.access_address(actual, 0, 1, 1).unwrap();
    bounds.commit_initialization(&cursor, offset).unwrap();
    assert_eq!(bounds.initialized(), 1);
    assert_eq!(
        cursor.access_address(actual, 1, 1, 1),
        Err(AddressError::OutOfBounds)
    );
    assert!(std::sync::Arc::ptr_eq(
        &ownership,
        &p.ownership_resource().unwrap()
    ));
}

#[test]
fn sequence_scalar_initialization_reuses_copy_for_all_builtin_scalar_kinds() {
    let kinds = [
        "i8", "i16", "i32", "i64", "isize", "u8", "u16", "u32", "u64", "usize", "f32", "f64",
        "bool", "char",
    ];
    let source = kinds
        .iter()
        .enumerate()
        .map(|(i, ty)| {
            format!("fn append{i}(values:[{ty}],item:retain {ty}){{values.push(item);}}")
        })
        .collect::<String>();
    let p = super::tests::planned(&format!(
        "#(datastack:region_size=1K)struct Bytes{{items:[u8];new(){{}}}}{source}fn branch(flag:bool){{let bytes=Bytes::new();if flag{{bytes.items.push(1);}}bytes.items.push(2);}}"
    ));
    for (i, ty) in kinds.iter().enumerate() {
        let plan = named(&p, &format!("append{i}"));
        let insertion = &plan.sequence_insertions[0];
        assert!(insertion.copy, "{ty}");
        assert_ne!(insertion.item, insertion.source);
        assert_eq!(insertion.field.is_none(), *ty == "u8");
        assert!(matches!(
            plan.place(insertion.item).unwrap().base,
            StorageBase::Projection(..)
        ));
        let copied = plan
            .reservations
            .iter()
            .find(|r| r.witness == insertion.item)
            .unwrap();
        assert!(
            plan.entry
                .iter()
                .chain(plan.steps.iter().flat_map(|s| &s.events))
                .all(|event| *event != MemoryEvent::Reserve(copied.id))
        );
    }
    let branch = named(&p, "branch");
    let mut alternatives: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
    for insertion in &branch.sequence_insertions {
        alternatives
            .entry((insertion.location.block, insertion.location.instruction))
            .or_default()
            .insert(insertion.component);
    }
    assert!(
        alternatives
            .values()
            .any(|items| items.contains(&Component::Index(0))
                && items.contains(&Component::Index(1)))
    );
    for site in &branch.sites {
        if site
            .placements
            .iter()
            .any(|p| matches!(p, SitePlacement::Component { .. }))
        {
            assert_eq!(
                site.placements.len(),
                1,
                "one dynamic initialization template per source point"
            );
        }
    }
}

#[test]
fn inserted_growing_values_keep_their_creation_capacity_and_guarded_backing() {
    let p = super::tests::planned(
        "#(datastack:region_size=1K)struct Item{data:[u8];new(){}}struct Store{items:[Item];new(){}}fn pack()Store{let store=Store::new();#(stack_region:max_size=2K){let item=Item::new();store.items.push(item);}return store;}fn run(){let store=pack();}",
    );
    for name in ["pack", "run"] {
        let plan = named(&p, name);
        let regions: Vec<_> = plan
            .regions
            .iter()
            .map(|region| {
                let record = &plan.reservations[region.reservation.0];
                (
                    region.element_cell,
                    record.size.fixed(),
                    record.forbidden_tail,
                )
            })
            .collect();
        assert!(
            regions.contains(&(Layout { size: 1, align: 1 }, Some(2048), 1)),
            "{name}: {regions:?}"
        );
        assert!(
            regions.iter().any(|(cell, size, tail)| cell.size > 1
                && *size == (name == "run").then_some(1024)
                && *tail == cell.charge()),
            "{name}: {regions:?}"
        );
    }
}

#[test]
fn externally_held_insertions_use_the_shared_input_and_frame_lifetimes() {
    for (name, body) in [
        (
            "input",
            "fn append(values:[Item],counter:i64){values.push(Item::new(counter));}fn run(){let counter=0;{let store=Store::new();append(store.items,counter);}let restored=counter;}",
        ),
        (
            "frame",
            "async fn work(counter:i64){let store=Store::new();store.items.push(Item::new(counter));yield;}fn run(){let counter=0;let task=work(counter);}",
        ),
    ] {
        let mut p = super::tests::typed(&format!("#(datastack:region_size=1K){ITEM}{STORE}{body}"));
        let result = MemoryPlanner::new().plan(&mut p);
        assert!(result.is_ok(), "{name}: {result:?}");
        let callee = named(&p, if name == "input" { "append" } else { "work" });
        let insertion = callee
            .sequence_insertions
            .iter()
            .find(|i| i.location.calls.is_empty())
            .unwrap();
        let StorageBase::Attached(id) = callee.place(insertion.item).unwrap().base else {
            panic!("external holder must carry the item requirement")
        };
        let holder = callee.reservations[id.0].retainer.as_ref().unwrap();
        if name == "input" {
            assert_eq!(holder.base, StorageBase::Input(0));
            let caller = named(&p, "run");
            let call = caller
                .calls
                .iter()
                .find(|c| c.callee == callee.key)
                .unwrap();
            assert_eq!(call.inputs[0].len(), 1);
            let actual = *call.inputs[0].first().unwrap();
            let binding = caller
                .owned_bindings
                .iter()
                .find(|b| b.body == callee.key && b.requirement == id)
                .unwrap();
            let supplied = &caller.reservations[binding.reservation.0];
            assert_eq!(supplied.calls, [call.node]);
            let anchor = supplied.owner.unwrap();
            let events = &caller
                .steps
                .iter()
                .find(|s| s.events.contains(&MemoryEvent::Reserve(anchor)))
                .unwrap()
                .events;
            let mut cursor = CursorModel::new(8192);
            let mut bindings = AddressBindings::default();
            for event in events {
                if let MemoryEvent::Reserve(id) = event {
                    let r = &caller.reservations[id.0];
                    let instance = cursor.reserve_record(r, None).unwrap();
                    bindings.bind(
                        r.place.base.clone(),
                        cursor.bounded_address(instance).unwrap(),
                    );
                }
            }
            let caller_addresses = p.addresses().unwrap().body(&caller.key).unwrap();
            let callee_addresses = p.addresses().unwrap().body(&callee.key).unwrap();
            let mut forwarded = AddressBindings::default();
            bindings
                .forward_external(
                    caller,
                    caller_addresses,
                    actual,
                    call.node,
                    StorageBase::Input(0),
                    callee,
                    callee_addresses,
                    &cursor,
                    &mut forwarded,
                )
                .unwrap();
            let expected = bindings
                .resolve(caller_addresses, supplied.address, &cursor)
                .unwrap();
            let actual = forwarded
                .resolve(
                    callee_addresses,
                    callee_addresses.value(insertion.item).unwrap().id,
                    &cursor,
                )
                .unwrap();
            assert_eq!(actual, expected);
            assert_eq!(cursor.committed_bytes(), 0);
        } else {
            assert_eq!(holder.base, StorageBase::StateFrame);
            assert!(!callee.suspension_live.is_empty());
            assert!(
                callee
                    .suspension_live
                    .iter()
                    .flatten()
                    .all(|p| !matches!(p.base, StorageBase::Reservation(_)))
            );
            let caller = named(&p, "run");
            assert!(
                caller
                    .owned_bindings
                    .iter()
                    .any(|b| b.body == callee.key && b.requirement == id)
            );
        }
    }
}

#[test]
fn forwarding_a_projected_input_supplies_distinct_linked_slots_at_each_call() {
    let p = super::tests::planned(concat!(
        "#(datastack:region_size=4K)struct Item{n:i64;new(){self.n=5;}}",
        "struct Store{items:[Item];new(){}}",
        "fn append(items:[Item]){items.push(Item::new());}",
        "fn forward(store:Store){append(store.items);}",
        "fn main(){let store=Store::new();forward(store);forward(store);}"
    ));
    let forward = named(&p, "forward");
    let append = named(&p, "append");
    let main = named(&p, "main");
    let inner = forward
        .calls
        .iter()
        .find(|call| call.callee == append.key)
        .unwrap();
    let requirement = forward
        .owned_bindings
        .iter()
        .find(|b| b.body == append.key)
        .unwrap();
    let supplied = &forward.reservations[requirement.reservation.0];
    assert_eq!(supplied.calls, [inner.node]);
    assert_eq!(
        attachment_root(&forward.reservations, &supplied.place),
        Some(StorageBase::Input(0))
    );
    let mut slots = BTreeSet::new();
    for call in main.calls.iter().filter(|c| c.callee == forward.key) {
        let binding = main
            .owned_bindings
            .iter()
            .find(|b| {
                b.body == forward.key
                    && b.requirement == supplied.id
                    && main.reservations[b.reservation.0].calls == [call.node, inner.node]
            })
            .unwrap();
        let slot = &main.reservations[binding.reservation.0];
        assert!(slot.owner.is_some());
        assert!(slots.insert(slot.place.clone()));
    }
    assert_eq!(slots.len(), 2);
}
