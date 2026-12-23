use super::*;

fn body<'a>(p: &'a Program, name: &str) -> &'a BodyOwnership {
    let node = p.symbols().symbol(symbol(p, name)).unwrap().declaration;
    p.ownership()
        .unwrap()
        .body(&crate::body_typer::BodyKey {
            declaration: node,
            arguments: vec![],
        })
        .unwrap()
}

// Unit coverage of the memory stage's saved-proof preparation. Source-driven
// native tests separately exercise the complete pipeline.
fn consumer_body(p: &Program, name: &str) -> BodyOwnership {
    let source = body(p, name);
    BodyOwnership {
        effects: source.effects.clone(),
        proof: std::sync::Arc::new(crate::memory::ownership_consumers::prepare_proof(
            &source.proof, &source.effects, p.ownership().unwrap().identities(),
            p.types(), p.ownership().unwrap().effects())),
    }
}

#[test]
fn prefixes_save_effects_and_nested_requirements_without_current_state() {
    let mut p = typed("fn write(x:i64){x+=1;}fn inspect(x:i64){write(x);}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let proof = &body(&p, "inspect").proof;
    let contract = p.ownership().unwrap().effects().contract(&body(&p, "inspect").effects.key).unwrap();
    assert!(contract.writes.contains(&InputRegion { parameter: 0, path: vec![] }));
    assert!(proof.events.iter().any(|event| matches!(event.witness, GuardedWitness::CallEnter { .. })));
    assert!(proof.steps.iter().any(|step| !step.calls.is_empty()));
    assert!(std::sync::Arc::ptr_eq(contract.guarded_model.as_ref().unwrap(), proof));
}

#[test]
fn entry_schema_preserves_original_component_identity_after_replacement() {
    let mut p = typed(
        "struct Data{value:i64;new(){self.value=1;}}struct Outer{child:Data;new(){self.child=Data::new();}}fn replace(value:Outer){value.child=Data::new();}",
    );
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let proof = &consumer_body(&p, "replace").proof;
    let child = Component::Field(member(&p, "Outer", "child"));
    let entry = proof
        .entry
        .origins
        .iter()
        .find(|(_, source)| source.parameter == 0 && source.path == vec![child])
        .unwrap()
        .0;
    assert_ne!(*entry, proof.entry.roots[0]);
    assert!(
        proof
            .steps
            .iter()
            .flat_map(|row| proof.regional_actions(row))
            .any(|(_, a)| a.kind == ActionKind::Rebind
                && a.position.path == vec![child]
                && a.region == *entry)
    );
    // The returned value already carries its real metadata. The caller must
    // transport it rather than overwrite an unknown produced field mode.
    let info = p.ownership().unwrap();
    let binding = info.call_bindings().find(|binding| binding.call.caller == proof.key
        && p.node(binding.call.callee.declaration).unwrap().as_any().is::<ast::ConstructorDefinition>()).unwrap();
    let callee = &info.body(&binding.call.callee).unwrap().proof;
    assert!(binding.output_regions.iter().filter(|region| region.path.is_empty() && !region.resource_membership)
        .any(|region| {
            let BoundValue::Owned { position, .. } = &region.formal.value else { return false; };
            let values = callee.resources.predecessor.at(&callee.resources.guards, position,
                region.callee_event.point, callee.resources.guards.truth()).unwrap();
            !values.is_empty() && values.iter().all(|(_, mode)| matches!(mode, SavedPredecessor::Definitive))
        }));
    assert!(!proof.metadata.values().flatten().any(|resource|
        resource.target.path.last() == Some(&Projection::Static(child))
            && resource.selection == MetadataSelection::Known(MetadataMode::Definitive(false))));
    let root = proof
        .entry
        .metadata
        .iter()
        .find(|v| v.place.path.is_empty())
        .unwrap();
    assert!(root.temporary);
}

#[test]
fn acquired_assignment_publishes_the_resolved_predecessor_operand() {
    let mut p = indexed_assignment_program(ast::AssignmentOperatorKind::Assign, false);
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let data = Component::Field(member(&p, "Items", "data"));
    let proof = &consumer_body(&p, "run").proof;
    let assignments: Vec<_> = proof
        .steps
        .iter()
        .filter_map(|row| row.assignment.as_ref())
        .collect();
    assert!(!assignments.is_empty());
    for saved in assignments {
        let predecessors = saved.predecessors.as_ref().unwrap();
        assert!(!predecessors.is_empty());
        for predecessor in predecessors {
            assert_ne!(saved.receipt.slot, predecessor.value.1.slot);
            assert_eq!(predecessor.value.1.path.last(), Some(&Projection::Static(data)));
        }
    }
}

#[test]
fn readonly_native_access_and_sparse_metadata_changes_are_prepared_by_memory() {
    let mut p = typed("fn inspect(value:read i64){let n=value;unchecked{@c++{(void)${value};}}}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let body = consumer_body(&p, "inspect");
    let accesses: Vec<_> = body
        .proof
        .steps
        .iter()
        .flat_map(|row| &row.native_access)
        .collect();
    assert!(!accesses.is_empty());
    assert!(accesses.iter().all(|(_, read)| *read == Ok(true)));
    assert!(!body.proof.entry.metadata.is_empty());
    for row in &body.proof.steps {
        if matches!(
            row.operation,
            Some(ProofOperation::Instruction(LocatedInstruction {
                instruction: FlowInstruction::Access { .. },
                ..
            }))
        ) && row.instruction.is_some()
        {
            assert!(
                !body
                    .proof
                    .metadata
                    .contains_key(&(row.block, row.instruction))
            );
        }
    }
}

#[test]
fn cleanup_sources_and_order_are_published_as_resolved_resources() {
    let mut p = typed(
        "struct Data{value:i64;new(){self.value=1;}fn clean(self){self.value+=1;}}fn run(){let first=Data::new();let second=Data::new();}",
    );
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let proof = &consumer_body(&p, "run").proof;
    let resources: Vec<_> = proof
        .callbacks
        .values()
        .flat_map(|plan| plan.as_ref().unwrap())
        .collect();
    assert_eq!(
        resources
            .iter()
            .filter(|r| matches!(r.kind, CallbackKind::Finalize(_)))
            .count(),
        2
    );
    assert!(resources.iter().all(|r| r.source.path.is_empty()));
}

#[test]
fn storage_lifetimes_keep_resource_memberships_instead_of_instruction_fact_maps() {
    let mut p = typed("fn run(value:i64){let first=value;let second=first;let third=second;}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let proof = &consumer_body(&p, "run").proof;
    let storage = &proof.storage;
    let input = proof.entry.roots[0];
    assert!(proof.resources.storage.change_count() < proof.resources.points.len());
    assert!(proof.resources.points.len() >= proof.steps.len() * 2);
    for row in &proof.steps {
        assert!(storage.is_live(input, row.before));
        assert!(!storage.frames(row.before).is_empty());
        for &(_, end) in &row.endings {
            assert!(storage.is_live(input, end));
            for (_, action) in proof.regional_actions(row) {
                if action.kind == ActionKind::Copy {
                    assert!(storage.is_live(action.region, end));
                    assert!(storage.is_initialized(action.region, end));
                }
            }
        }
    }
}

#[test]
fn boundary_resource_points_keep_returned_restitution_proofs_self_contained() {
    let mut p = typed("fn keep(value:i64)i64 #(return: value) {return value;}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let proof = &consumer_body(&p, "keep").proof;
    assert!(!proof.storage.exits.is_empty());
    assert!(proof.storage.exits.iter().any(|exit| {
        proof
            .owner_restitutions_at(exit.point)
            .iter()
            .any(|witness| proof.entry.roots.contains(&witness.target.position.address))
    }));
}

#[test]
#[should_panic(expected = "foreign storage proof point")]
fn resource_queries_reject_a_proof_point_from_another_body() {
    let mut p = typed("fn first(value:i64){}fn second(value:i64){}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let first = &consumer_body(&p, "first").proof;
    let second = &consumer_body(&p, "second").proof;
    let point = second.steps[0].endings[0].1;
    first.owner_restitutions_at(point);
}

#[test]
fn ended_cleanup_positions_keep_saved_callable_sources_after_the_transition() {
    let mut p = typed(
        "struct Data{value:i64;new(){self.value=1;}fn clean(self){self.value+=1;}}fn run(){let first=Data::new();let second=Data::new();}",
    );
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let proof = &consumer_body(&p, "run").proof;
    let row = proof.steps.iter().find(|row| row.calls.is_empty() && proof.actions(row).filter(|a| a.kind == ActionKind::Clean).count() >= 2).unwrap();
    let callbacks = proof.callbacks[&(row.block,row.instruction)].as_ref().unwrap();
    assert_eq!(callbacks.len(),2);
    for (_, action) in proof.regional_actions(row).into_iter().filter(|(_,a)| a.kind == ActionKind::Clean && p.ownership().unwrap().effects().cleanup(a.ty).is_some()) {
        let sources = proof.resources.sources_at(action.position,row.before,row.when).unwrap();
        assert!(sources.iter().any(|source| callbacks.iter().any(|callback| callback.source == source.value.1)));
        assert!(proof.storage.is_live(action.region,row.before));
        for &(_, end) in &row.endings { assert!(!proof.storage.is_live(action.region,end)); }
    }
}

#[test]
fn shared_input_point_keeps_each_variant_outcomes_own_cleanup_witness() {
    let mut p = typed(
        "struct A{value:i64;fn clean(self){self.value+=1;}}struct B{value:i64;fn clean(self){self.value+=2;}}enum Choice{One(A),Two(B)}fn consume(value:retain Choice){}",
    );
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let proof = &consumer_body(&p, "consume").proof;
    let callbacks = proof.callbacks.values().flat_map(|plan| plan.as_ref().unwrap()).collect::<Vec<_>>();
    assert_eq!(callbacks.len(),2);
    let tags: std::collections::BTreeSet<_> = callbacks.iter().map(|callback| {
        assert_eq!(callback.guards.len(),1);
        assert_eq!(callback.source.path[0], Projection::Static(Component::Alternative(callback.guards[0].1,0)));
        callback.guards[0].1
    }).collect();
    assert_eq!(tags,[member(&p,"Choice","One"),member(&p,"Choice","Two")].into());
    let actions = proof.all_regional_actions().filter(|(_,a)| a.kind == ActionKind::Clean && p.ownership().unwrap().effects().cleanup(a.ty).is_some()).map(|(_,a)| a.when).collect::<Vec<_>>();
    assert_eq!(actions.len(),2);
    let terms = actions[0].terms().iter().chain(actions[1].terms()).copied().collect::<Vec<_>>();
    assert!(!proof.resources.guards.all_compatible(&terms).unwrap());
}

#[test]
fn terminal_metadata_uses_final_output_positions_after_callee_slots_end() {
    for (source,name,definitive) in [
        ("fn value()i64{let n=1;return n;}","value",true),
        ("fn identity(value:i64)i64 #(return: value) {return value;}","identity",false),
    ] {
        let mut p=typed(source);
        OwnershipAnalyzer::new().resolve(&mut p).unwrap();
        let declaration=p.symbols().symbol(symbol(&p,name)).unwrap().declaration;
        let prepared = consumer_body(&p, name);
        let b = &prepared;
        assert_eq!(b.effects.key.declaration, declaration);
        let (block,slot)=b.effects.graph.blocks.iter().enumerate().find_map(|(i,b)|match b.terminator{Terminator::Exit{value:Some(slot),..}=>Some((BlockId(i),slot)),_=>None}).unwrap();
        let metadata = b.proof.metadata.get(&(block, None)).map(Vec::as_slice).unwrap_or(&[]);
        if definitive {
            assert!(metadata.iter().any(|resource| resource.target == Place::whole(slot)
                && resource.selection == MetadataSelection::Known(MetadataMode::Definitive(true))));
        } else {
            // Borrowed input metadata is already present at entry; no redundant
            // false update is required. The actual final debt must still exist.
            assert!(!metadata.iter().any(|resource| resource.target == Place::whole(slot)
                && resource.selection == MetadataSelection::Known(MetadataMode::Definitive(true))));
            assert!(!b.proof.root_returns.is_empty());
            for &index in &b.proof.root_returns {
                let event = &b.proof.events[index];
                assert!(b.proof.owner_restitutions_at(event.point).iter().any(|debt|
                    b.proof.entry.roots.contains(&debt.target.position.address)));
            }
        }
    }
}
