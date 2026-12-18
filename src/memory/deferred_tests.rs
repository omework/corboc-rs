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
            .flat_map(|s| &s.actions)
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
        "struct Data{value:i64;new(){self.value=7;}}struct Holder{flag:bool;old:Data;async fn choose(self)Data{yield;if self.flag{return Data::new();}return self.old;}}async fn run(value:Holder){let selected=value.choose().await;}",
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

#[test]
fn awaited_colive_choices_keep_distinct_supplied_result_requirements() {
    let p = super::tests::planned(
        "async fn choose(flag:bool)i64{let first=11;let second=29;yield;if flag{return first;}return second;}async fn parent()i64{return choose(false).await;}fn run(){let future=parent();}",
    );
    let declaration = p
        .symbols()
        .symbol(p.symbols().lookup(p.root_scope(), "parent").unwrap())
        .unwrap()
        .declaration;
    let memory = p.memory().unwrap();
    let parent = memory
        .bodies()
        .find(|b| b.key.declaration == declaration)
        .unwrap();
    let outputs = parent
        .deferred_invocations
        .iter()
        .filter(|i| i.context == parent.key && i.calls.is_empty() && i.fresh)
        .map(|i| parent.place(i.output).unwrap())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        outputs.len(),
        2,
        "await must preserve the callee's two disjoint supplied slots"
    );
}

#[test]
fn factory_await_forwards_every_existing_choice_slot_without_allocating_again() {
    let p = super::tests::planned(
        "async fn choose(flag:bool)i64{let first=11;let second=29;yield;if flag{return first;}return second;}fn factory()choose{return choose(false);}async fn parent()i64{return factory().await;}fn run(){let future=parent();}",
    );
    let memory = p.memory().unwrap();
    let named = |name: &str| {
        let declaration = p
            .symbols()
            .symbol(p.symbols().lookup(p.root_scope(), name).unwrap())
            .unwrap()
            .declaration;
        memory
            .bodies()
            .find(|b| b.key.declaration == declaration)
            .unwrap()
    };
    let parent = named("parent");
    let callee = named("choose");
    let deferred = parent
        .deferred_results
        .iter()
        .find(|r| r.body == callee.key)
        .unwrap();
    assert!(!deferred.created);
    let creator = &parent.origins[&deferred.descriptors[0]];
    let prefix = creator
        .calls
        .iter()
        .copied()
        .chain(std::iter::once(creator.site.node))
        .collect::<Vec<_>>();
    let required = callee
        .reservations
        .iter()
        .find(|r| {
            r.place.base == StorageBase::Attached(r.id)
                && callee.returned.values().any(|p| p == &r.place)
        })
        .unwrap();
    let supplied = parent
        .reservations
        .iter()
        .find(|r| same_requirement(parent, r, callee, required, &prefix))
        .unwrap();
    assert!(
        deferred
            .outputs
            .iter()
            .any(|a| parent.place(*a) == Some(&supplied.place))
    );
    assert_eq!(
        deferred
            .outputs
            .iter()
            .filter_map(|a| parent.place(*a))
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        2
    );
}
