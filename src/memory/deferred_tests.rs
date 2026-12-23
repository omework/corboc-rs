use super::*;
use crate::ownership::ActionKind;
use std::collections::BTreeMap;

#[test]
fn unstarted_deferred_output_is_an_independent_uninitialized_virtual_reservation() {
    let p =
        super::tests::planned("async fn value()i64{yield;return 7;}fn run(){let future=value();}");
    let info = p.memory().unwrap();
    let declaration = p
        .symbols()
        .symbol(p.symbols().lookup(p.root_scope(), "run").unwrap())
        .unwrap()
        .declaration;
    let plan = info
        .bodies()
        .find(|b| b.key.declaration == declaration)
        .unwrap();
    assert_eq!(plan.deferred_results.len(), 1);
    let deferred = &plan.deferred_results[0];
    assert!(deferred.outputs.is_empty());
    assert_eq!(deferred.supplied_returns.len(), 1);
    assert_eq!(
        deferred.supplied_returns.values().next(),
        Some(&deferred.result)
    );
    let id = deferred.reservation.unwrap();
    let record = &plan.reservations[id.0];
    assert_eq!(record.size.fixed(), Some(8));
    assert_eq!(record.alignment, 8);
    assert_ne!(record.place, deferred.holder);
    assert!(matches!(
        record.kind,
        ReservationKind::DeferredResult { .. }
    ));
    let body = p.ownership().unwrap().body(&plan.key).unwrap();
    assert!(
        !body
            .proof
            .steps
            .iter()
            .flat_map(|s| body.proof.regional_actions(s))
            .any(|(_, a)| a.kind == ActionKind::Create && a.ty == deferred.output)
    );
    let mut model = CursorModel::new(1024);
    let mut instances = BTreeMap::new();
    let mut outputs = 0;
    let mut releases = 0;
    for event in plan
        .entry
        .iter()
        .chain(plan.steps.iter().flat_map(|s| &s.events))
    {
        match event {
            MemoryEvent::Reserve(r) => {
                let instance = model.reserve_record(&plan.reservations[r.0], None).unwrap();
                instances.insert(*r, instance);
                if *r == id {
                    outputs += 1;
                    let bound = model.bounded_address(instance).unwrap();
                    assert_eq!(bound.size(), 8);
                }
            }
            MemoryEvent::Release(r) => {
                model.release(instances.remove(r).unwrap()).unwrap();
                if *r == id {
                    releases += 1;
                }
            }
            _ => {}
        }
        assert_eq!(model.committed_bytes(), 0);
    }
    assert_eq!((outputs, releases), (1, 1));
    assert!(instances.is_empty());
}

#[test]
fn unit_completion_does_not_invent_a_stored_output_value() {
    let p = super::tests::planned("async fn value(){yield;}fn run(){let future=value();}");
    let info = p.memory().unwrap();
    let result = info
        .bodies()
        .flat_map(|b| &b.deferred_results)
        .next()
        .unwrap();
    assert!(result.reservation.is_none());
    assert_eq!(result.result.base, StorageBase::Vacant);
}

#[test]
fn saved_deferred_invocations_distinguish_new_results_from_existing_acquisitions() {
    let p = super::tests::planned(
        "struct Data{value:i64;new(){self.value=7;}}struct Holder{flag:bool;old:Data;async fn choose(self)Data #(return:self.old){yield;if self.flag{return Data::new();}return self.old;}}async fn run(value:Holder){let selected=value.choose().await;}",
    );
    let declaration = p
        .symbols()
        .symbol(p.symbols().lookup(p.root_scope(), "run").unwrap())
        .unwrap()
        .declaration;
    let plan = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| b.key.declaration == declaration)
        .unwrap();
    assert!(
        plan.deferred_invocations
            .iter()
            .any(|i| i.context == plan.key && i.calls.is_empty() && i.fresh)
    );
    assert!(
        plan.deferred_invocations
            .iter()
            .any(|i| i.context == plan.key && i.calls.is_empty() && !i.fresh)
    );
    for invocation in &plan.deferred_invocations {
        assert_ne!(invocation.output, invocation.descriptor);
    }
}

#[test]
fn returned_future_forwards_its_original_output_reservation_without_commitment() {
    let p = super::tests::planned(
        "async fn value()i64{yield;return 7;}fn factory()value{return value();}fn run(){let future=factory();}",
    );
    let info = p.memory().unwrap();
    let named = |name: &str| {
        let declaration = p
            .symbols()
            .symbol(p.symbols().lookup(p.root_scope(), name).unwrap())
            .unwrap()
            .declaration;
        info.bodies()
            .find(|b| b.key.declaration == declaration)
            .unwrap()
    };
    let caller = named("run");
    let callee = named("factory");
    assert!(
        caller.deferred_results.iter().all(|r| !r.created),
        "forwarding is not a second creation"
    );
    assert_eq!(callee.deferred_results.len(), 1);
    let root = caller
        .reservations
        .iter()
        .find(|r| {
            r.kind == ReservationKind::Value
                && caller.sites[r.site.0].key.kind == AllocationKind::CallResult
        })
        .unwrap();
    let mut cursor = CursorModel::new(4096);
    let mut bindings = AddressBindings::default();
    let mut ids = vec![];
    for event in caller
        .entry
        .iter()
        .chain(caller.steps.iter().flat_map(|s| &s.events))
    {
        if let MemoryEvent::Reserve(id) = event {
            let record = &caller.reservations[id.0];
            let instance = cursor.reserve_record(record, None).unwrap();
            bindings.bind(
                record.place.base.clone(),
                cursor.bounded_address(instance).unwrap(),
            );
            ids.push(instance);
        }
    }
    let mut target = AddressBindings::default();
    let ca = p.addresses().unwrap().body(&caller.key).unwrap();
    let cb = p.addresses().unwrap().body(&callee.key).unwrap();
    bindings
        .forward_result(caller, ca, root.witness, callee, cb, &cursor, &mut target)
        .unwrap();
    let output = callee.deferred_results[0].reservation.unwrap();
    let result = target
        .resolve(cb, callee.reservations[output.0].address, &cursor)
        .unwrap();
    assert_eq!(result.size(), 8);
    assert_eq!(cursor.committed_bytes(), 0);
    assert_ne!(
        result.instance(),
        target
            .resolve(
                cb,
                cb.value(callee.deferred_results[0].descriptors[0])
                    .unwrap()
                    .id,
                &cursor
            )
            .unwrap()
            .instance()
    );
    for id in ids.into_iter().rev() {
        cursor.release(id).unwrap();
    }
}

#[test]
fn fresh_awaited_result_uses_the_future_reservation_and_survives_its_descriptor() {
    let p = super::tests::planned(
        "struct Data{value:i64;new(){self.value=7;}}async fn make()Data{yield;return Data::new();}async fn parent()Data{let value=make().await;return value;}fn run(){let future=parent();}",
    );
    let declaration = p
        .symbols()
        .symbol(p.symbols().lookup(p.root_scope(), "parent").unwrap())
        .unwrap()
        .declaration;
    let parent = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| b.key.declaration == declaration)
        .unwrap();
    let output = parent
        .deferred_results
        .iter()
        .find(|r| !r.outputs.is_empty())
        .unwrap();
    let reservation = &parent.reservations[output.reservation.unwrap().0];
    assert!(matches!(reservation.place.base, StorageBase::Attached(_)));
    assert_eq!(
        reservation.retainer.as_ref().unwrap().base,
        StorageBase::Result
    );
    assert!(
        reservation.owner.is_none(),
        "consuming the descriptor cannot free its result"
    );
    for value in &output.outputs {
        assert_eq!(parent.addresses[value], output.result);
        if let Some(returned) = parent.returned.get(value) {
            assert_eq!(returned, &output.result);
        }
    }
    let run = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| {
            b.deferred_results
                .iter()
                .any(|r| r.body.declaration == declaration)
        })
        .unwrap();
    let future = run
        .deferred_results
        .iter()
        .find(|r| r.body.declaration == declaration)
        .unwrap();
    let root = future.reservation.unwrap();
    assert!(run.owned_bindings.iter().any(|b| b.body == parent.key
        && b.requirement == reservation.id
        && run.reservation_dependencies.get(&b.reservation) == Some(&root)));
}

#[test]
fn awaiting_a_factory_future_reuses_the_output_requirement() {
    let p = super::tests::planned(
        "struct Data{value:i64;new(){self.value=7;}}async fn value()Data{yield;return Data::new();}fn factory()value{return value();}async fn parent()Data{let result=factory().await;return result;}fn run(){let future=parent();}",
    );
    let declaration = p
        .symbols()
        .symbol(p.symbols().lookup(p.root_scope(), "parent").unwrap())
        .unwrap()
        .declaration;
    let parent = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| b.key.declaration == declaration)
        .unwrap();
    let output = parent
        .deferred_results
        .iter()
        .find(|r| !r.outputs.is_empty())
        .unwrap();
    assert!(!output.created);
    assert!(matches!(
        parent.reservations[output.reservation.unwrap().0]
            .retainer
            .as_ref()
            .unwrap()
            .base,
        StorageBase::Result
    ));
    for value in &output.outputs {
        assert_eq!(parent.addresses[value], output.result);
    }
    let count=parent.reservations.iter().filter(|r|matches!(&r.kind,ReservationKind::Linked{source} if source.kind==AllocationKind::DeferredResult)).count();
    assert_eq!(
        count, 1,
        "transferring and awaiting must not reserve another result"
    );
}

#[test]
fn activation_binds_frame_and_result_roots_together_and_frame_release_preserves_output() {
    let p = super::tests::planned(
        "struct Data{value:i64;new(){self.value=7;}}async fn make()Data{yield;return Data::new();}async fn parent()Data{let value=make().await;return value;}fn run(){let future=parent();}",
    );
    let declaration = p
        .symbols()
        .symbol(p.symbols().lookup(p.root_scope(), "run").unwrap())
        .unwrap()
        .declaration;
    let caller = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| b.key.declaration == declaration)
        .unwrap();
    let stored = caller.deferred_results.iter().find(|r| r.created).unwrap();
    let callee = p.memory().unwrap().body(&stored.body).unwrap();
    let ca = p.addresses().unwrap().body(&caller.key).unwrap();
    let cb = p.addresses().unwrap().body(&callee.key).unwrap();
    let frame = caller
        .reservations
        .iter()
        .find(|r| r.kind == ReservationKind::Value && r.place == stored.holder)
        .unwrap();
    let mut cursor = CursorModel::new(8192);
    let mut source = AddressBindings::default();
    let mut live = BTreeMap::new();
    let mut activated = false;
    let mut surviving = None;
    for event in caller
        .entry
        .iter()
        .chain(caller.steps.iter().flat_map(|s| &s.events))
    {
        match event {
            MemoryEvent::Reserve(id) => {
                let r = &caller.reservations[id.0];
                let instance = cursor.reserve_record(r, None).unwrap();
                source.bind(
                    r.place.base.clone(),
                    cursor.bounded_address(instance).unwrap(),
                );
                live.insert(*id, instance);
            }
            MemoryEvent::Release(id) => {
                if *id == frame.id {
                    let mut target = AddressBindings::default();
                    source
                        .forward_deferred(caller, ca, stored, callee, cb, &cursor, &mut target)
                        .unwrap();
                    assert_eq!(cursor.committed_bytes(), 0);
                    let child = callee
                        .deferred_results
                        .iter()
                        .find(|r| !r.outputs.is_empty())
                        .unwrap();
                    let output = target
                        .resolve(
                            cb,
                            callee.reservations[child.reservation.unwrap().0].address,
                            &cursor,
                        )
                        .unwrap();
                    surviving = Some(output);
                    activated = true;
                }
                cursor
                    .release(live.remove(id).expect("release only reserved resources"))
                    .unwrap();
                if *id == frame.id {
                    cursor.access_address(surviving.unwrap(), 0, 1, 1).unwrap();
                }
            }
            _ => {}
        }
    }
    assert!(activated);
    assert!(live.is_empty());
}

// A known predicate narrows returning identities, not the generic body's ABI
// requirements. Both co-live values still need separate caller-supplied bytes.
#[test]
fn awaited_colive_choices_keep_distinct_supplied_result_requirements() {
    for (parent, run) in [
        (
            "async fn parent()i64{return choose(false).await;}",
            "parent()",
        ),
        (
            "async fn parent(flag:bool)i64{return choose(flag).await;}",
            "parent(false)",
        ),
    ] {
        let p = super::tests::planned(&format!(
            "async fn choose(flag:bool)i64{{let first=11;let second=29;yield;if flag{{return first;}}return second;}}{parent}fn run(){{let future={run};}}"
        ));
        let parent = named_plan(&p, "parent");
        let deferred = parent.deferred_results.iter().find(|r| r.created).unwrap();
        let callee = p.memory().unwrap().body(&deferred.body).unwrap();
        let slots = supplied_choice_slots(parent, deferred, callee);
        assert_eq!(deferred.outputs.len(), 1, "one logical await result");
        assert_eq!(
            deferred.supplied_returns.keys().collect::<BTreeSet<_>>(),
            callee.returned.keys().collect::<BTreeSet<_>>()
        );
        assert_eq!(
            deferred
                .supplied_returns
                .values()
                .cloned()
                .collect::<BTreeSet<_>>(),
            slots
        );
    }
}

fn named_plan<'a>(p: &'a crate::Program, name: &str) -> &'a BodyMemoryPlan {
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

fn supplied_choice_slots(
    parent: &BodyMemoryPlan,
    deferred: &DeferredResult,
    callee: &BodyMemoryPlan,
) -> BTreeSet<StoragePlace> {
    let prefix = deferred.producer_path(parent).unwrap();
    assert_eq!(prefix.len(), if deferred.created { 1 } else { 2 });
    let returned = callee.returned.values().cloned().collect::<BTreeSet<_>>();
    assert_eq!(
        returned.len(),
        2,
        "callee must construct two co-live result candidates"
    );
    let mut supplied = BTreeSet::new();
    for place in returned {
        let target = match place.base {
            StorageBase::Result => StoragePlace {
                base: deferred.result.base.clone(),
                offset: deferred.result.offset.checked_add(place.offset).unwrap(),
            },
            StorageBase::Attached(id) => {
                let required = &callee.reservations[id.0];
                let record = parent
                    .reservations
                    .iter()
                    .find(|r| same_requirement(parent, r, callee, required, &prefix))
                    .unwrap();
                StoragePlace {
                    base: record.place.base.clone(),
                    offset: record.place.offset.checked_add(place.offset).unwrap(),
                }
            }
            other => panic!("unexpected fresh output place {other:?}"),
        };
        assert!(
            parent
                .reservations
                .iter()
                .any(|r| r.place.base == target.base),
            "missing caller reservation"
        );
        supplied.insert(target);
    }
    assert_eq!(
        supplied.len(),
        2,
        "known predicates must not merge co-live bytes"
    );
    supplied
}

#[test]
fn factory_await_forwards_every_existing_choice_slot_without_allocating_again() {
    for (factory, parent, run) in [
        (
            "fn factory()choose{return choose(false);}",
            "async fn parent()i64{return factory().await;}",
            "parent()",
        ),
        (
            "fn factory(flag:bool)choose #(return:flag){return choose(flag);}",
            "async fn parent(flag:bool)i64{return factory(flag).await;}",
            "parent(false)",
        ),
    ] {
        let p = super::tests::planned(&format!(
            "async fn choose(flag:bool)i64{{let first=11;let second=29;yield;if flag{{return first;}}return second;}}{factory}{parent}fn run(){{let future={run};}}"
        ));
        let parent = named_plan(&p, "parent");
        let callee = named_plan(&p, "choose");
        let deferred = parent
            .deferred_results
            .iter()
            .find(|r| r.body == callee.key)
            .unwrap();
        assert!(
            !deferred.created,
            "forwarding must not allocate a second result"
        );
        let slots = supplied_choice_slots(parent, deferred, callee);
        assert_eq!(deferred.outputs.len(), 1, "one logical await result");
        assert_eq!(
            deferred.supplied_returns.keys().collect::<BTreeSet<_>>(),
            callee.returned.keys().collect::<BTreeSet<_>>()
        );
        assert_eq!(
            deferred
                .supplied_returns
                .values()
                .cloned()
                .collect::<BTreeSet<_>>(),
            slots
        );
    }
}

#[test]
fn deferred_activation_forwards_input_rooted_requirements_without_committing_or_relocating() {
    let p = super::tests::planned(
        "struct Leaf{n:i64;new(){self.n=1;}}struct Data{leaf:Leaf;new(){self.leaf=Leaf::new();}async fn replace(self){self.leaf=Leaf::new();yield;}}fn run(){let data=Data::new();{let future=data.replace();}let n=data.leaf.n;}",
    );
    let info = p.memory().unwrap();
    let caller = info
        .bodies()
        .find(|b| {
            b.deferred_results
                .iter()
                .any(|d| d.created && !d.inputs.is_empty())
        })
        .unwrap();
    let stored = caller
        .deferred_results
        .iter()
        .find(|d| d.created && !d.inputs.is_empty())
        .unwrap();
    let callee = info.body(&stored.body).unwrap();
    let ca = p.addresses().unwrap().body(&caller.key).unwrap();
    let cb = p.addresses().unwrap().body(&callee.key).unwrap();
    let frame = caller
        .reservations
        .iter()
        .find(|r| r.kind == ReservationKind::Value && r.place == stored.holder)
        .unwrap();
    let input = *stored.inputs[&0].iter().next().unwrap();
    let input_record = caller
        .reservations
        .iter()
        .find(|r| r.place == caller.addresses[&input])
        .unwrap();
    let required = callee
        .reservations
        .iter()
        .filter(|r| {
            matches!(r.place.base,StorageBase::Attached(id) if id==r.id)
                && attachment_root(&callee.reservations, &r.place) == Some(StorageBase::Input(0))
        })
        .collect::<Vec<_>>();
    assert!(!required.is_empty());
    for r in &required {
        let binding = caller
            .owned_bindings
            .iter()
            .find(|b| b.owner == frame.witness && b.body == callee.key && b.requirement == r.id)
            .unwrap();
        let reserved = &caller.reservations[binding.reservation.0];
        assert_eq!(reserved.owner, Some(input_record.id));
        assert_ne!(reserved.owner, Some(frame.id));
        assert_eq!(reserved.scope, input_record.scope);
    }
    let mut cursor = CursorModel::new(1024 * 1024);
    let mut source = AddressBindings::default();
    let mut live = BTreeMap::new();
    // All source reservations are supplied before activation; proof rows are not
    // interpreted as an executable instruction stream.
    for r in &caller.reservations {
        if r.place.base != StorageBase::Reservation(r.id) {
            continue;
        }
        let instance = cursor.reserve_record(r, None).unwrap();
        source.bind(
            r.place.base.clone(),
            cursor.bounded_address(instance).unwrap(),
        );
        live.insert(r.id, instance);
    }
    let mut target = AddressBindings::default();
    source
        .forward_deferred(caller, ca, stored, callee, cb, &cursor, &mut target)
        .unwrap();
    let values = required
        .iter()
        .map(|r| target.resolve(cb, r.address, &cursor).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(cursor.committed_bytes(), 0);
    cursor.release(live.remove(&frame.id).unwrap()).unwrap();
    for value in values {
        cursor.access_address(value, 0, 1, 1).unwrap();
    }
    for (_, instance) in live.into_iter().rev() {
        cursor.release(instance).unwrap();
    }
}

#[test]
fn deferred_forwarding_preserves_the_saved_capture_representation() {
    let p = super::tests::planned(
        "struct Data{n:i64;new(){self.n=1;}}async fn work(data:retain Data){yield;}fn run(){let data=Data::new();let future=work(data);}",
    );
    let info = p.memory().unwrap();
    let caller = info
        .bodies()
        .find(|b| {
            b.deferred_results
                .iter()
                .any(|d| d.created && !d.inputs.is_empty())
        })
        .unwrap();
    let stored = caller
        .deferred_results
        .iter()
        .find(|d| d.created && !d.inputs.is_empty())
        .unwrap();
    let callee = info.body(&stored.body).unwrap();
    let ca = p.addresses().unwrap().body(&caller.key).unwrap();
    let cb = p.addresses().unwrap().body(&callee.key).unwrap();
    let mut cursor = CursorModel::new(1024 * 1024);
    let mut source = AddressBindings::default();
    let mut live = vec![];
    for r in &caller.reservations {
        if r.place.base == StorageBase::Reservation(r.id) {
            let instance = cursor.reserve_record(r, None).unwrap();
            source.bind(
                r.place.base.clone(),
                cursor.bounded_address(instance).unwrap(),
            );
            live.push(instance);
        }
    }
    let mut target = AddressBindings::default();
    source
        .forward_deferred(caller, ca, stored, callee, cb, &cursor, &mut target)
        .unwrap();
    let input = *stored.inputs[&0].iter().next().unwrap();
    let original = source
        .resolve(ca, ca.value(input).unwrap().id, &cursor)
        .unwrap();
    let expected = callee
        .addresses
        .iter()
        .find(|(_, p)| p.base == StorageBase::Input(0) && p.offset == 0)
        .map(|(&id, _)| id)
        .unwrap();
    assert_eq!(
        target
            .resolve(cb, cb.value(expected).unwrap().id, &cursor)
            .unwrap(),
        original
    );
    assert_eq!(cursor.committed_bytes(), 0);
    for instance in live.into_iter().rev() {
        cursor.release(instance).unwrap();
    }
}

#[test]
fn physical_component_projection_remaps_its_parent_without_foreign_owner_ids() {
    let mut types = crate::types::TypeTable::new();
    let ty = types.intern(crate::types::Type::Unit).unwrap();
    let component = Component::Index(0);
    let projected = StoragePlace {
        base: StorageBase::Component(
            Box::new(StoragePlace {
                base: StorageBase::StateFrame,
                offset: 24,
            }),
            ty,
            component,
        ),
        offset: 8,
    };
    assert_eq!(
        attachment_root(&[], &projected),
        Some(StorageBase::StateFrame)
    );
    let mapped = remap_storage(
        &projected,
        &BTreeMap::from([(
            StorageBase::StateFrame,
            StoragePlace {
                base: StorageBase::Reservation(ReservationId(2)),
                offset: 64,
            },
        )]),
    )
    .unwrap();
    assert_eq!(
        mapped,
        StoragePlace {
            base: StorageBase::Component(
                Box::new(StoragePlace {
                    base: StorageBase::Reservation(ReservationId(2)),
                    offset: 88
                }),
                ty,
                component
            ),
            offset: 8
        }
    );
    assert_eq!(
        attachment_root(&[], &mapped),
        Some(StorageBase::Reservation(ReservationId(2)))
    );
    assert_eq!(
        remap_storage(&projected, &BTreeMap::new()),
        Err(AddressError::Unbound)
    );
}

#[test]
fn selected_capture_forwarding_requires_and_preserves_a_recorded_alternative() {
    let p = super::tests::planned(
        "struct Leaf{n:i64;new(){self.n=1;}}struct Part{leaf:Leaf;new(){self.leaf=Leaf::new();}async fn replace(self){self.leaf=Leaf::new();yield;}}struct Data{a:Part;b:Part;new(){self.a=Part::new();self.b=Part::new();}fn index(self,i:usize)Part #(return:self.a|self.b){if i==0{return self.a;}return self.b;}}async fn parent()i64{let data=Data::new();{let selected=data[0];selected.replace().await;}return 0;}fn run(){let future=parent();}",
    );
    let info = p.memory().unwrap();
    let caller = info
        .bodies()
        .find(|b| {
            b.deferred_results
                .iter()
                .any(|d| d.created && d.inputs.values().any(|v| v.len() > 1))
        })
        .unwrap();
    let stored = caller
        .deferred_results
        .iter()
        .find(|d| d.created && d.inputs.values().any(|v| v.len() > 1))
        .unwrap();
    let callee = info.body(&stored.body).unwrap();
    let ca = p.addresses().unwrap().body(&caller.key).unwrap();
    let cb = p.addresses().unwrap().body(&callee.key).unwrap();
    let mut cursor = CursorModel::new(1024 * 1024);
    let mut source = AddressBindings::default();
    let mut live = vec![];
    if let Some(frame) = &caller.frame {
        let instance = cursor.reserve(frame.layout).unwrap();
        source.bind(
            StorageBase::StateFrame,
            cursor.bounded_address(instance).unwrap(),
        );
        live.push(instance);
    }

    for r in &caller.reservations {
        if (r.place.base == StorageBase::Reservation(r.id)
            || r.place.base == StorageBase::Attached(r.id))
            && r.place.offset == 0
        {
            let instance = cursor.reserve_record(r, None).unwrap();
            source.bind(
                r.place.base.clone(),
                cursor.bounded_address(instance).unwrap(),
            );
            live.push(instance);
        }
    }
    // Runtime links for the two fields are installed by the Data constructor.
    // Reproduce those exact placements, never assume a projection is inline.
    for &candidate in &stored.inputs[&0] {
        let StorageBase::Projection(parent, component) = caller.place(candidate).unwrap().base
        else {
            continue;
        };
        let call = caller
            .calls
            .iter()
            .find(|call| call.output == Some(parent))
            .unwrap();
        let constructor = info.body(&call.callee).unwrap();
        let placement = constructor.placements.iter().find(|p| matches!(
            p.reason, PlacementReason::InlineComponent {component: field, ..} if field == component
        )).unwrap();
        assert_eq!(placement.after.base, StorageBase::Result);
        let object = source
            .resolve(ca, ca.value(parent).unwrap().id, &cursor)
            .unwrap();
        let field = ca.value(candidate).unwrap();
        let address = cursor
            .derive_address(
                object,
                placement.after.offset,
                field.size.fixed().unwrap(),
                field.alignment,
            )
            .unwrap();
        source.bind(StorageBase::Projection(parent, component), address);
    }
    let input = callee
        .addresses
        .iter()
        .find(|(_, p)| p.base == StorageBase::Input(0) && p.offset == 0)
        .map(|(&id, _)| id)
        .unwrap();
    let mut target = AddressBindings::default();
    let before = target.clone();
    assert_eq!(
        source.forward_deferred(caller, ca, stored, callee, cb, &cursor, &mut target),
        Err(AddressError::Unbound)
    );
    assert_eq!(target, before);
    let selection = StorageBase::Component(
        Box::new(stored.holder.clone()),
        caller.sites[stored.site.0].key.ty,
        Component::Index(0),
    );
    let unrelated = cursor.reserve(Layout { size: 32, align: 8 }).unwrap();
    source.bind(
        selection.clone(),
        cursor.bounded_address(unrelated).unwrap(),
    );
    assert_eq!(
        source.forward_deferred(caller, ca, stored, callee, cb, &cursor, &mut target),
        Err(AddressError::ConflictingBinding)
    );
    assert_eq!(target, before);
    cursor.release(unrelated).unwrap();
    for candidate in &stored.inputs[&0] {
        let original = source
            .resolve(ca, ca.value(*candidate).unwrap().id, &cursor)
            .unwrap();
        source.bind(selection.clone(), original);
        source
            .forward_deferred(caller, ca, stored, callee, cb, &cursor, &mut target)
            .unwrap();
        assert_eq!(
            target
                .resolve(cb, cb.value(input).unwrap().id, &cursor)
                .unwrap(),
            original
        );
    }
    assert_eq!(cursor.committed_bytes(), 0);
    for instance in live.into_iter().rev() {
        cursor.release(instance).unwrap();
    }
}
