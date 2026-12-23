//! Source-driven integration of the replacement primitive interpreter and its
//! resource consumers. Normal driver cutover remains separately tracked.
use super::*;

fn proof(
    source: &str,
    entry: &str,
) -> Result<(GuardedBodyProof, OwnershipIdentities), ValidationError> {
    let program = typed(source);
    let mut types = program.types().clone();
    let mut shapes = ShapeTable::default();
    let mut effects = EffectTable::default();
    let mut keys = program
        .signatures()
        .functions()
        .map(|signature| crate::body_typer::BodyKey {
            declaration: signature.declaration,
            arguments: vec![],
        })
        .collect::<Vec<_>>();
    let entry = keys
        .iter()
        .find(|key| {
            program
                .signature_of(key.declaration)
                .is_some_and(|signature| {
                    program.symbols().symbol(signature.symbol).unwrap().name == entry
                })
        })
        .unwrap()
        .clone();
    let mut queued = keys
        .iter()
        .cloned()
        .collect::<std::collections::HashSet<_>>();
    let mut index = 0;
    while index < keys.len() {
        let key = keys[index].clone();
        let code = lowering::Lowerer::compile(&program, &mut types, &mut shapes, key.clone())?;
        for instruction in code
            .graph
            .blocks
            .iter()
            .flat_map(|block| &block.instructions)
        {
            if let FlowInstruction::Invoke { callee, .. } = &instruction.instruction {
                if queued.insert(callee.clone()) {
                    keys.push(callee.clone());
                }
            }
        }
        effects.entries.insert(key, std::sync::Arc::new(code));
        index += 1;
    }
    let mut builder = ShapeBuilder::with_table(&program, &mut types, shapes);
    for code in effects.iter() {
        for parameter in &code.parameters {
            builder.shape(parameter.ty)?;
        }
    }
    let shapes = builder.into_table();
    let mut ids = OwnershipIdentities::new();
    let mut engine = Engine::new(&mut ids, program.symbols(), &types);
    let code = effects.get(&entry).unwrap();
    let entry = engine.body_entry_evolving(code, &shapes)?;
    let semantic = GuardedBodyProof::run(&mut engine, &effects, code, entry)
        .map_err(|error| error.error)?;
    // These fixtures exercise saved-proof consumers after semantic validation.
    let proof = crate::backend::operands::prepare_proof(
        &semantic, code, engine.ids, engine.types, &effects);
    Ok((proof, ids))
}

#[test]
fn source_calls_publish_both_selected_return_origins_without_argument_copies() {
    let (body, _) = proof(
        "fn choose(flag:bool,a:i64,b:i64)i64 #(return: a | b) {if flag{return a;}return b;}fn run(flag:bool)i64{let a=1;let b=2;return choose(flag,a,b);}",
        "run",
    ).unwrap();
    assert!(body.resources.guards.is_true(body.continuing).unwrap());
    assert!(
        body.events
            .iter()
            .any(|event| matches!(event.witness, GuardedWitness::CallEnter { .. }))
    );
    let root_returns = body
        .events
        .iter()
        .filter(|event| {
            body.resources.points[event.point.ordinal()]
                .source
                .calls
                .is_empty()
                && matches!(event.witness, GuardedWitness::Return { .. })
        })
        .collect::<Vec<_>>();
    assert_eq!(root_returns.len(), 1);
    let GuardedWitness::Return { positions, .. } = &root_returns[0].witness else {
        unreachable!()
    };
    assert_eq!(positions.len(), 2);
    assert!(
        !body
            .resources
            .guards
            .compatible(positions[0].0, positions[1].0)
            .unwrap()
    );
}

#[test]
fn source_invalid_guard_rejects_instead_of_publishing_only_successful_branches() {
    let error = proof("fn run(flag:bool,a:i64){let loan:=a;if flag{a=2;}}", "run").unwrap_err();
    assert!(
        matches!(
            error,
            ValidationError::Inactive(_) | ValidationError::Unavailable(_)
        ),
        "{error:?}"
    );
}

#[test]
fn twelve_independent_source_calls_keep_conditional_resources_instead_of_4096_worlds() {
    let mut source =
        String::from("fn choose(flag:bool,a:i64,b:i64)i64 #(return: a | b) {if flag{return a;}return b;}fn run(");
    for index in 0..12 {
        if index != 0 {
            source.push(',');
        }
        source.push_str(&format!("flag{index}:bool"));
    }
    source.push_str("){");
    for index in 0..12 {
        source.push_str(&format!(
            "let a{index}=1;let b{index}=2;let result{index}=choose(flag{index},a{index},b{index});"
        ));
    }
    source.push('}');
    let (body, _) = proof(&source, "run").unwrap();
    assert!(body.resources.guards.is_true(body.continuing).unwrap());
    let guards = &body.resources.guards;
    let input_flags = body
        .predicates
        .iter()
        .filter(|predicate| predicate.activation == ActivationId::from_index(0))
        .map(|predicate| predicate.condition)
        .collect::<Vec<_>>();
    assert_eq!(input_flags.len(), 12);
    // Lowered condition evaluation makes a scalar copy. Its initial unknown
    // birth is overwritten by the copied value; it must not become an extra
    // independent branch decision. Prove correlation against original inputs.
    let call_returns = body
        .events
        .iter()
        .filter_map(|event| {
            (!body.resources.points[event.point.ordinal()]
                .source
                .calls
                .is_empty())
            .then_some(&event.witness)
            .and_then(|witness| match witness {
                GuardedWitness::Return { when, .. } => Some(*when),
                _ => None,
            })
        })
        .collect::<Vec<_>>();
    assert_eq!(call_returns.len(), 24);
    assert_eq!(body.calls.len(), 12);
    for call in &body.calls {
        assert_eq!(call.returns.len(), 2);
        assert!(guards.is_true(call.end.unwrap().0).unwrap());
        assert!(
            matches!(&body.events[call.entry].witness, GuardedWitness::CallEnter { activation, key, .. }
            if *activation == call.activation && *key == call.key)
        );
        for &index in &call.returns {
            assert!(matches!(
                body.events[index].witness,
                GuardedWitness::Return { .. }
            ));
        }
    }
    for flag in input_flags {
        assert_eq!(
            call_returns
                .iter()
                .filter(|&&when| guards.implies(when, flag).unwrap())
                .count(),
            1
        );
        assert_eq!(
            call_returns
                .iter()
                .filter(|&&when| !guards.compatible(when, flag).unwrap())
                .count(),
            1
        );
    }
    assert_eq!(guards.predicate_count(), 24);
    assert!(body.visited < 512, "{} root instructions", body.visited);
    assert!(
        body.steps.len() < 512,
        "{} total instruction/boundary witnesses",
        body.steps.len()
    );
    assert!(body.resources.slots.resource_count() < 512);
    assert_eq!(
        body.events
            .iter()
            .filter(|event| matches!(event.witness, GuardedWitness::CallEnter { .. }))
            .count(),
        12
    );
    let root_returns = body
        .events
        .iter()
        .filter(|event| {
            body.resources.points[event.point.ordinal()]
                .source
                .calls
                .is_empty()
                && matches!(event.witness, GuardedWitness::Return { .. })
        })
        .count();
    assert_eq!(root_returns, 1);
}

#[test]
fn an_await_keeps_its_opened_descriptor_until_the_saved_call_finishes() {
    let (body, _) = proof(
        "async fn value(a:i64)i64 #(return: a) {yield;return a;}async fn run()i64{let base=41;let future=value(base);return future.await;}",
        "run",
    )
    .unwrap();
    assert_eq!(body.descriptors.len(), 1);
    let descriptor = &body.descriptors[0];
    assert_eq!(descriptor.storage.len(), 1);
    assert_eq!(descriptor.releases.len(), 1);
    assert!(
        body.resources
            .guards
            .is_true(descriptor.releases[0].0)
            .unwrap()
    );
    assert!(descriptor.opened.ordinal() < descriptor.releases[0].1.ordinal());
    let opened = body
        .events
        .iter()
        .find(|event| {
            let point = &body.resources.points[event.point.ordinal()].source;
            point.body == descriptor.source.body
                && point.block == descriptor.source.block
                && point.instruction == descriptor.source.instruction
                && matches!(
                    event.witness,
                    GuardedWitness::Flow(EvolvingFlowEvent::InstructionEnd { .. })
                )
        })
        .unwrap()
        .point;
    let address = descriptor.storage[0].1;
    let all = body.resources.guards.truth();
    let live = crate::ownership::guarded_lifetimes::GuardedLifetimes::new(&body);
    assert!(live.may_live(address, opened, all).unwrap());
    let last_cancellation = body
        .resources
        .points
        .iter()
        .filter(|point| matches!(point.source.mode, EvolvingFlowMode::Cancellation(_)))
        .map(|point| point.id.ordinal())
        .max()
        .unwrap();
    let resumed = body
        .resources
        .points
        .iter()
        .find(|point| {
            point.id.ordinal() > last_cancellation
                && point.id.ordinal() < descriptor.releases[0].1.ordinal()
                && point.source.mode == EvolvingFlowMode::Running
        })
        .unwrap()
        .id;
    assert!(live.may_live(address, resumed, all).unwrap());
    assert!(
        !live
            .may_live(address, descriptor.releases[0].1, all)
            .unwrap()
    );
    for position in &body.resources.storage_positions[&address] {
        assert!(
            body.resources
                .storage
                .at(&body.resources.guards, position, opened, all)
                .unwrap()
                .is_empty(),
            "ordinary storage membership must end when captures are unpacked"
        );
    }
    assert!(body.events.iter().any(|event| matches!(
        &event.witness,
        GuardedWitness::CallEnter { .. }
    ) && event.point.ordinal()
        > descriptor.opened.ordinal()
        && event.point.ordinal() < descriptor.releases[0].1.ordinal()));
}

#[test]
fn native_operand_flags_use_the_original_saved_namespace_and_transitive_read_facts() {
    for (source, readonly) in [
        (
            "fn inspect(value:read i64){let n=value;unchecked{@c++{(void)${value};}}}",
            true,
        ),
        (
            "fn inspect(value:i64){unchecked{@c++{(void)${value};}}}",
            false,
        ),
        (
            "struct Config:read{a:i64;}fn inspect(value:Config){unchecked{@c++{(void)${value};}}}",
            true,
        ),
    ] {
        let (body, _) = proof(source, "inspect").unwrap();
        let accesses = body
            .steps
            .iter()
            .flat_map(|step| &step.native_access)
            .collect::<Vec<_>>();
        assert!(!accesses.is_empty());
        assert!(
            accesses.iter().all(|(_, access)| *access == Ok(readonly)),
            "{source}: {accesses:?}"
        );
    }
}
