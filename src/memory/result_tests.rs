use super::*;

#[test]
fn caller_supplies_disjoint_slots_before_call_and_forwarding_preserves_their_addresses() {
    let p = super::tests::planned(
        "struct Data{value:i64;new(){self.value=7;}}fn choose(flag:bool)Data{let first=Data::new();let second=Data::new();if flag{return first;}return second;}fn run(){let selected=choose(true);}",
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
    let caller = named("run");
    let callee = named("choose");
    let call = caller
        .calls
        .iter()
        .find(|c| c.callee == callee.key)
        .unwrap();
    let caller_table = p.addresses().unwrap().body(&caller.key).unwrap();
    let callee_table = p.addresses().unwrap().body(&callee.key).unwrap();
    let mut cursor = CursorModel::new(4096);
    let mut supplied = AddressBindings::default();
    let mut instances = std::collections::BTreeMap::new();
    let ownership = p.ownership().unwrap().body(&caller.key).unwrap();
    let mut events = caller.entry.clone();
    for row in &caller.steps {
        let proof = &ownership.proof.steps[row.proof_step];
        events.extend(row.events.clone());
        if proof.block == call.point.0 && proof.instruction == Some(call.point.1) {
            break;
        }
    }
    for event in events {
        if let MemoryEvent::Reserve(id) = event {
            if instances.contains_key(&id) {
                continue;
            }
            let record = &caller.reservations[id.0];
            let instance = cursor.reserve_record(record, None).unwrap();
            supplied.bind(
                record.place.base.clone(),
                cursor.bounded_address(instance).unwrap(),
            );
            instances.insert(id, instance);
        }
    }
    let mut target = AddressBindings::default();
    supplied
        .forward_result(
            caller,
            caller_table,
            call.output.unwrap(),
            callee,
            callee_table,
            &cursor,
            &mut target,
        )
        .unwrap();
    let mut views = vec![];
    for (&address, place) in &callee.returned {
        let bound = target
            .resolve(
                callee_table,
                callee_table.value(address).unwrap().id,
                &cursor,
            )
            .unwrap();
        if !views.contains(&bound) {
            views.push(bound);
        }
        if let StorageBase::Attached(id) = place.base {
            let required = &callee.reservations[id.0];
            let provided = caller
                .reservations
                .iter()
                .find(|r| same_requirement(caller, r, callee, required, &[call.node]))
                .unwrap();
            assert_eq!(
                bound,
                supplied
                    .resolve(caller_table, provided.address, &cursor)
                    .unwrap()
            );
        }
    }
    assert_eq!(
        views.len(),
        2,
        "coexisting constructions need two physical slots"
    );
    assert!(
        views[0].bounds().end <= views[1].bounds().start
            || views[1].bounds().end <= views[0].bounds().start
    );
    assert_eq!(
        cursor.committed_bytes(),
        0,
        "supplying storage commits no payload"
    );
}
