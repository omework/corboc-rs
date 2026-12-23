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
    let mut events = caller.entry.clone();
    for row in &caller.steps {
        let location = &row.location;
        events.extend(row.events.clone());
        if location.body == caller.key
            && location.calls.is_empty()
            && (location.block, location.instruction) == (call.point.0, Some(call.point.1))
        {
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

fn by_name<'a>(p: &'a crate::Program, name: &str) -> &'a BodyMemoryPlan {
    let symbol = p.symbols().lookup(p.root_scope(), name).unwrap();
    let declaration = p.symbols().symbol(symbol).unwrap().declaration;
    p.memory()
        .unwrap()
        .bodies()
        .find(|b| b.key.declaration == declaration)
        .unwrap()
}

#[test]
fn conditional_returns_preserve_both_exit_witnesses_and_reclaim_only_the_dead_suffix() {
    let p = super::tests::planned(concat!(
        "struct Item{n:i64;new(n:i64){self.n=n;}}",
        "fn choose(x:i64,y:i64)Item{let a=Item::new(x);let b=Item::new(y);if a.n>b.n{return a;}return b;}",
        "fn main(){let result=choose(20,22);}"
    ));
    let callee = by_name(&p, "choose");
    let caller = by_name(&p, "main");
    assert_eq!(callee.candidates.len(), 2);
    let exits: Vec<_> = callee.blocks.iter().flat_map(|b| &b.exits).collect();
    assert_eq!(exits.len(), 2);
    for candidate in &callee.candidates {
        assert_eq!(candidate.exits.len(), 1);
        assert!(exits.iter().any(|e| candidate.exits.contains(&e.witness)
            && e.selected.as_ref() == Some(&candidate.storage)));
    }
    let call = caller
        .calls
        .iter()
        .find(|c| c.callee == callee.key)
        .unwrap();
    let point = &caller.blocks[call.point.0.0].instructions[call.point.1];
    let ids = &point.result_slots;
    assert_eq!(ids.len(), 2);
    for keep in 0..2 {
        let mut stack = CursorModel::new(4096);
        let mut slots = vec![];
        for id in ids {
            let resource = &caller.reservations[id.0];
            slots.push(stack.reserve_record(resource, None).unwrap());
        }
        let selected = stack.bounded_address(slots[keep]).unwrap();
        let top = stack.cursor;
        assert_eq!(stack.committed_bytes(), 0);
        let child = stack.enter();
        stack.reset(child).unwrap();
        stack.release(slots[1 - keep]).unwrap();
        assert_eq!(
            stack.cursor,
            if keep == 0 {
                selected.bounds().end
            } else {
                top
            }
        );
        assert_eq!(stack.bounded_address(slots[keep]).unwrap(), selected);
        assert!(stack.bounded_address(slots[1 - keep]).is_err());
        stack.release(slots[keep]).unwrap();
        assert_eq!(stack.cursor, 0);
    }
}

#[test]
fn an_input_return_preserves_its_origin_and_never_uses_candidate_release() {
    let p = super::tests::planned(
        "struct Data{n:i64;new(){self.n=1;}}fn identity(value:Data)Data #(return:value){return value;}fn main(){let x=Data::new();{let y=identity(x);}x.n+=1;}",
    );
    let body = by_name(&p, "identity");
    assert_eq!(body.candidates.len(), 1);
    assert_eq!(body.candidates[0].storage.base, StorageBase::Input(0));
    let caller = by_name(&p, "main");
    assert!(
        caller
            .blocks
            .iter()
            .flat_map(|b| &b.instructions)
            .all(|p| p.result_slots.is_empty())
    );
}

#[test]
fn multiple_exits_of_one_value_keep_one_slot_and_each_witness() {
    let p = super::tests::planned(
        "struct Data{n:i64;new(){self.n=1;}}fn make(flag:bool)Data{let x=Data::new();if flag{return x;}return x;}",
    );
    let body = by_name(&p, "make");
    assert_eq!(body.candidates.len(), 1);
    assert_eq!(body.candidates[0].exits.len(), 2);
    assert_eq!(
        body.blocks.iter().filter(|b| !b.exits.is_empty()).count(),
        2
    );
}

#[test]
fn scope_entry_copy_and_temporary_handoff_use_the_indexed_ast_and_saved_rhs() {
    let p = super::tests::planned("fn main(){let n=1;let copy=n;{let temp:=n;}let empty=();}");
    let body = by_name(&p, "main");
    let proof = p.ownership().unwrap().body(&body.key).unwrap();
    let mut enters = 0;
    let mut updates = vec![];
    for (block, plan) in proof.effects.graph.blocks.iter().zip(&body.blocks) {
        assert_eq!(block.instructions.len(), plan.instructions.len());
        for (flow, point) in block.instructions.iter().zip(&plan.instructions) {
            match &flow.instruction {
                crate::ownership::FlowInstruction::EnterScope(_) => {
                    let block = p
                        .node(flow.node)
                        .unwrap()
                        .as_any()
                        .downcast_ref::<crate::ast::Block>()
                        .unwrap();
                    assert_eq!(point.mutation, block.memory_scope_mutation());
                    enters += 1;
                }
                crate::ownership::FlowInstruction::Assign { .. } => {
                    let mutation = point.mutation.as_ref().unwrap();
                    mutation.ensure_resolved().unwrap();
                    updates.push(mutation);
                }
                _ => {}
            }
        }
    }
    assert_eq!(enters, 2);
    assert!(matches!(
        updates.as_slice(),
        [
            MemoryScopeMutation::Batch(_),
            MemoryScopeMutation::SetInitialized { .. },
            MemoryScopeMutation::SetBinding { .. },
            MemoryScopeMutation::SetBinding { .. }
        ]
    ));
}

#[test]
fn branch_local_constructions_can_share_the_reserved_destination() {
    let p = super::tests::planned(concat!(
        "struct Item{n:i64;new(n:i64){self.n=n;}}",
        "fn make(flag:bool)Item{if flag{return Item::new(1);}return Item::new(2);}",
        "fn main(){let item=make(false);}"
    ));
    let callee = by_name(&p, "make");
    assert_eq!(callee.candidates.len(), 2);
    assert!(
        callee
            .candidates
            .iter()
            .all(|candidate| candidate.storage.base == StorageBase::Result)
    );
    let caller = by_name(&p, "main");
    let call = caller
        .calls
        .iter()
        .find(|call| call.callee == callee.key)
        .unwrap();
    let (block, index) = call.point;
    let point = &caller.blocks[block.0].instructions[index];
    assert!(point.result_slots.is_empty());
    assert_eq!(point.calls.len(), 1);
    assert_eq!(&caller.calls[point.calls[0]], call);
}

#[test]
fn conditional_input_returns_never_retire_either_callers_reservation() {
    let p = super::tests::planned(concat!(
        "struct Item{n:i64;new(n:i64){self.n=n;}}",
        "fn choose(flag:read bool,a:Item,b:Item)Item #(return:a|b){if flag{return a;}return b;}",
        "fn main(){let a=Item::new(1);let b=Item::new(2);{let item=choose(true,a,b);}a.n+=1;b.n+=1;}"
    ));
    let choose = by_name(&p, "choose");
    let inputs = choose
        .candidates
        .iter()
        .map(|candidate| candidate.storage.base.clone())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        inputs,
        std::collections::BTreeSet::from([StorageBase::Input(1), StorageBase::Input(2)])
    );
    let caller = by_name(&p, "main");
    let mut seen = 0;
    for call in &caller.calls {
        if call.callee == choose.key {
            let (block, index) = call.point;
            let point = &caller.blocks[block.0].instructions[index];
            assert!(point.result_slots.is_empty());
            seen += 1;
        }
    }
    assert!(seen > 0);
}

#[test]
fn forwarding_preserves_the_outer_slots_through_inner_scope_exit() {
    let p = super::tests::planned(concat!(
        "struct Item{n:i64;new(n:i64){self.n=n;}}",
        "fn choose(flag:bool)Item{let a=Item::new(1);let b=Item::new(2);if flag{return a;}return b;}",
        "fn forward(flag:bool)Item{{return choose(flag);}}",
        "fn main(){let item=forward(false);}"
    ));
    let forward = by_name(&p, "forward");
    let choose = by_name(&p, "choose");
    let call = forward
        .calls
        .iter()
        .find(|call| call.callee == choose.key)
        .unwrap();
    let (block, index) = call.point;
    assert_eq!(call.destination.as_ref().unwrap().base, StorageBase::Result);
    assert!(
        forward.blocks[block.0].instructions[index]
            .result_slots
            .is_empty()
    );
    assert!(
        forward
            .reservations
            .iter()
            .any(|r| matches!(r.place.base, StorageBase::Attached(_)))
    );
}

#[test]
fn same_signature_different_storage_is_decided_by_the_body() {
    let p = super::tests::planned(concat!(
        "struct Item{n:i64;new(n:i64){self.n=n;}}",
        "fn existing(flag:read bool,a:Item,b:Item)Item #(return:a|b){if flag{return a;}return b;}",
        "fn fresh(flag:read bool,a:Item,b:Item)Item #(return:a|b){",
        "let left=Item::new(1);let right=Item::new(2);if flag{return left;}return right;}",
        "fn main(){let a=Item::new(1);let b=Item::new(2);",
        "{let x=existing(true,a,b);}{let y=fresh(false,a,b);}}"
    ));
    let caller = by_name(&p, "main");
    for (name, count) in [("existing", 0), ("fresh", 2)] {
        let callee = by_name(&p, name);
        assert_eq!(callee.candidates.len(), 2);
        let call = caller
            .calls
            .iter()
            .find(|call| call.callee == callee.key)
            .unwrap();
        let instruction = &caller.blocks[call.point.0.0].instructions[call.point.1];
        assert_eq!(instruction.result_slots.len(), count, "{name}");
    }
}

#[test]
fn scalar_copy_keeps_semantic_actions_without_physical_events_on_assignment() {
    use crate::ownership::{ActionKind, FlowInstruction};
    let p = super::tests::planned("fn main()i64{let n=42;return n;}");
    let plan = by_name(&p, "main");
    let body = p.ownership().unwrap().body(&plan.key).unwrap();
    let assign = body
        .proof
        .steps
        .iter()
        .find(|row| {
            let src = &row.source;
            src.instruction.is_some_and(|i| {
                matches!(
                    body.effects.graph.blocks[src.block.0].instructions[i].instruction,
                    FlowInstruction::Assign { .. }
                )
            })
        })
        .unwrap();
    assert_eq!(
        body.proof
            .actions(assign)
            .map(|a| a.kind)
            .collect::<Vec<_>>(),
        [ActionKind::Read, ActionKind::Copy, ActionKind::Move]
    );
    let src = &assign.source;
    let point = &plan.blocks[src.block.0].instructions[src.instruction.unwrap()];
    assert!(matches!(
        point.mutation,
        Some(MemoryScopeMutation::Batch(_))
    ));
    assert_eq!(point.steps.len(), 1);
    let step = &plan.steps[point.steps[0]];
    assert_eq!(step.location.instruction, src.instruction);
    assert!(step.events.is_empty());
    assert!(point.reserve.is_empty() && point.release.is_empty());
}
