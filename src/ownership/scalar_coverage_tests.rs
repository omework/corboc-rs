use super::*;

const NIBBLE: &str = "fn nibble(byte:u8)u8{if byte>=48 && byte<=57{return byte-48;}if byte>=97 && byte<=102{return byte-97+10;}if byte>=65 && byte<=70{return byte-65+10;}return 16;}";
fn body<'a>(p: &'a Program, name: &str) -> &'a BodyOwnership {
    let declaration = p.symbols().symbol(symbol(p, name)).unwrap().declaration;
    p.ownership()
        .unwrap()
        .bodies()
        .find(|b| b.effects.key.declaration == declaration)
        .unwrap()
}

#[test]
fn scalar_prefix_coverage_retains_all_complete_return_and_construction_witnesses() {
    let mut p = typed(NIBBLE);
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let info = p.ownership().unwrap();
    let b = body(&p, "nibble");
    let contract = info.effects().contract(&b.effects.key).unwrap();
    let coverage = contract.scalar_prefix_coverage.as_ref().unwrap();
    assert_eq!(coverage.return_type, b.effects.return_type);
    assert!(coverage.reachable_blocks.contains(&b.effects.graph.entry));
    assert_eq!(contract.return_sites().len(), 4);
    assert!(std::sync::Arc::ptr_eq(
        contract.guarded_model.as_ref().unwrap(),
        &b.proof
    ));
    let mut optimized = EffectContract::default();
    optimized
        .absorb(
            &b.proof,
            info.identities(),
            &b.effects,
            p.types(),
            info.effects(),
        )
        .unwrap();
    let mut ordinary = EffectContract::default();
    let mut ineligible = (*b.effects).clone();
    ineligible.is_async = true;
    ordinary
        .absorb(
            &b.proof,
            info.identities(),
            &ineligible,
            p.types(),
            info.effects(),
        )
        .unwrap();
    assert!(ordinary.scalar_prefix_coverage.is_none());
    assert_eq!(optimized.reads, ordinary.reads);
    assert_eq!(optimized.writes, ordinary.writes);
    assert_eq!(
        optimized.return_sites().count(),
        ordinary.return_sites().count()
    );
    for event in optimized.return_sites() {
        let GuardedWitness::Return {
            when, positions, ..
        } = &event.witness
        else {
            panic!()
        };
        assert!(!positions.is_empty());
        for (under, position) in positions {
            for (stored, address) in b
                .proof
                .resources
                .storage
                .at(&b.proof.resources.guards, position, event.point, *when)
                .unwrap()
            {
                if !b
                    .proof
                    .resources
                    .guards
                    .all_compatible(&[*when, *under, stored])
                    .unwrap()
                {
                    continue;
                }
                assert!(
                    b.proof
                        .all_regional_actions()
                        .any(|(_, a)| a.region == *address && a.kind == ActionKind::Create)
                );
            }
        }
    }
}

#[test]
fn scalar_prefix_coverage_declines_writes_borrowed_inputs_calls_loops_and_aggregates() {
    let mut p = typed(concat!(
        "fn pure(x:read i64)i64{return x+1;}",
        "fn write(x:i64)i64{x+=1;return x+1;}",
        "fn borrowed(x:i64)i64 #(return: x) {return x;}",
        "fn retained(x:retain i64)i64 #(return: x) {return x;}",
        "fn call(x:i64)i64{return pure(x);}",
        "fn cycle(x:read i64)i64{while x<0{}return x+1;}",
        "fn pair(x:i64)(i64,i64){return(x,1);}",
        "const MAGIC:i64=3;fn constant()i64{return MAGIC;}",
        "async fn later(x:i64)i64{return x+1;}"
    ));
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let info = p.ownership().unwrap();
    assert!(
        info.effects()
            .contract(&body(&p, "pure").effects.key)
            .unwrap()
            .scalar_prefix_coverage
            .is_some()
    );
    for name in [
        "write", "borrowed", "retained", "call", "cycle", "pair", "constant", "later",
    ] {
        assert!(
            info.effects()
                .contract(&body(&p, name).effects.key)
                .unwrap()
                .scalar_prefix_coverage
                .is_none(),
            "{name}"
        );
    }
}

#[test]
fn scalar_prefix_coverage_requires_complete_pure_graph_and_saved_success_evidence() {
    let mut p = typed(NIBBLE);
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let info = p.ownership().unwrap();
    let b = body(&p, "nibble");
    let prove = |code: &CallableEffects, proof: &GuardedBodyProof| {
        super::super::scalar_coverage::prove(
            code,
            proof,
            info.identities(),
            p.types(),
            info.effects(),
        )
    };
    assert!(prove(&b.effects, &b.proof).is_some());
    let mut code = (*b.effects).clone();
    code.graph.blocks[code.graph.entry.0]
        .instructions
        .push(LocatedInstruction {
            node: code.key.declaration,
            instruction: FlowInstruction::OpaqueEffect { operands: vec![] },
        });
    assert!(prove(&code, &b.proof).is_none());
    let mut code = (*b.effects).clone();
    code.graph.blocks[code.graph.entry.0].terminator = Terminator::Halt;
    assert!(prove(&code, &b.proof).is_none());
    code.graph.blocks[code.graph.entry.0].terminator =
        Terminator::Jump(Edge::direct(BlockId(usize::MAX)));
    assert!(prove(&code, &b.proof).is_none());
    code.graph.blocks[code.graph.entry.0].terminator =
        Terminator::Jump(Edge::direct(code.graph.entry));
    assert!(prove(&code, &b.proof).is_none());
    let mut nested = (*b.proof).clone();
    nested.steps[0].source.calls.push(b.effects.key.declaration);
    assert!(prove(&b.effects, &nested).is_none());
    let mut proof = (*b.proof).clone();
    proof.root_returns.clear();
    assert!(prove(&b.effects, &proof).is_none());
    let mut proof = (*b.proof).clone();
    let row = &proof.steps[0];
    let namespace = proof.resources.points[row.before.ordinal()].namespace;
    let input = proof
        .resources
        .place_at(
            namespace,
            &Place::whole(b.effects.parameters[0].slot),
            row.before,
            row.when,
        )
        .unwrap();
    let SavedSlotValue::Owned(position) = &input[0].value else {
        panic!()
    };
    let mut action = proof
        .steps
        .iter()
        .find_map(|step| proof.actions(step).next())
        .unwrap()
        .clone();
    action.kind = ActionKind::Mutate;
    action.position = vec![(row.when, position.clone())];
    action.region = vec![(row.when, proof.entry.roots[0])];
    let point = row.before;
    proof.steps[0].actions.push(proof.events.len());
    std::sync::Arc::make_mut(&mut proof.events).push(GuardedProofEvent {
        point,
        witness: GuardedWitness::Action(action),
    });
    assert!(prove(&b.effects, &proof).is_none());
    let mut code = (*b.effects).clone();
    code.parameters[0].descriptor = true;
    assert!(prove(&code, &b.proof).is_none());
    let mut code = (*b.effects).clone();
    code.captures.push(symbol(&p, "nibble"));
    assert!(prove(&code, &b.proof).is_none());
    let mut types = p.types().clone();
    let native = types.intern(Type::Address(code.parameters[0].ty)).unwrap();
    code.captures.clear();
    code.parameters[0].ty = native;
    assert!(
        super::super::scalar_coverage::prove(
            &code,
            &b.proof,
            info.identities(),
            &types,
            info.effects()
        )
        .is_none()
    );
}

#[test]
fn scalar_prefix_coverage_keeps_argument_exclusivity_read_and_body_failures() {
    for source in [
        "fn add(a:read i64,b:read i64)i64{return a+b;}fn main(){let x=1;let y=add(x,x);}",
        "fn bad(x:read i64)i64{x=2;return x+1;}",
        "fn bad(x:i64)i64{let hold:=x;return x+1;}",
    ] {
        let mut p = typed(source);
        assert!(
            OwnershipAnalyzer::new().resolve(&mut p).is_err(),
            "{source}"
        );
        assert!(p.ownership().is_none());
    }
    let mut p = typed(
        "fn add(a:i64,b:i64)i64{return a+b;}fn outer(a:read i64,b:read i64)i64{return add(a,b);}",
    );
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    assert!(
        p.ownership()
            .unwrap()
            .effects()
            .contract(&body(&p, "add").effects.key)
            .unwrap()
            .scalar_prefix_coverage
            .is_some()
    );
}

#[test]
fn scalar_prefix_coverage_preserves_complete_witnesses_in_an_ordinary_caller() {
    let mut p = typed(&format!(
        "{NIBBLE}fn wrapper(x:u8)u8{{let y=nibble(x);if y==16{{return y+1;}}return y+2;}}"
    ));
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let info = p.ownership().unwrap();
    let child = body(&p, "nibble");
    let caller = body(&p, "wrapper");
    assert!(
        info.effects()
            .contract(&child.effects.key)
            .unwrap()
            .scalar_prefix_coverage
            .is_some()
    );
    let contract = info.effects().contract(&caller.effects.key).unwrap();
    assert!(contract.scalar_prefix_coverage.is_none());
    let mut ordinary = EffectContract::default();
    ordinary
        .absorb(
            &caller.proof,
            info.identities(),
            &caller.effects,
            p.types(),
            info.effects(),
        )
        .unwrap();
    assert!(std::sync::Arc::ptr_eq(
        ordinary.guarded_model.as_ref().unwrap(),
        contract.guarded_model.as_ref().unwrap()
    ));
    assert_eq!(contract.return_sites().len(), 2);
    let call = caller
        .proof
        .calls
        .iter()
        .find(|call| call.key == child.effects.key)
        .unwrap();
    assert_eq!(call.returns.len(), 1, "one signature result, not an expanded callee");
    let binding = info.call_bindings().find(|binding| {
        binding.call.caller == caller.effects.key && binding.call.callee == child.effects.key
            && binding.call.source == call.source
    }).unwrap();
    assert_eq!(binding.callee_results.len(), 4);
    assert!(binding.callee_results.iter().all(|saved| child.proof.root_returns.contains(&saved.event)
        && child.proof.events[saved.event].point == saved.point));
    for &index in &call.returns {
        assert!(matches!(
            caller.proof.events[index].witness,
            GuardedWitness::Return { .. }
        ));
    }
}

#[test]
fn scalar_prefix_coverage_is_saved_per_concrete_generic_body() {
    let mut p = typed(concat!(
        "struct Data{value:i64;new(){self.value=1;}}",
        "#(type:T)fn own(value:retain T)T #(return:value){let result=value;return result;}",
        "fn run(){let n=1;let a=own<i64>(n);let d=Data::new();let b=own<Data>(d);}"
    ));
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let info = p.ownership().unwrap();
    let declaration = p.symbols().symbol(symbol(&p, "own")).unwrap().declaration;
    let instances: Vec<_> = info
        .effects()
        .iter()
        .filter(|code| code.key.declaration == declaration)
        .collect();
    assert_eq!(instances.len(), 2);
    for code in instances {
        let contract = info.effects().contract(&code.key).unwrap();
        let scalar = matches!(
            p.types().get(code.parameters[0].ty),
            Some(Type::Builtin(ast::BuiltinTypeKind::I64))
        );
        assert_eq!(
            contract.scalar_prefix_coverage.is_some(),
            scalar,
            "{:?}",
            code.graph
        );
        if scalar {
            assert!(contract.guarded_model.is_some());
        }
    }
}

#[test]
fn scalar_prefix_coverage_preserves_constant_rejection_in_a_joined_temporary_branch() {
    let helper =
        "fn helper(flag:i64,value:read i64)i64{if flag>0{let alias:=value;}return value+1;}";
    let mut owned = typed(helper);
    OwnershipAnalyzer::new().resolve(&mut owned).unwrap();
    assert!(
        owned
            .ownership()
            .unwrap()
            .effects()
            .contract(&body(&owned, "helper").effects.key)
            .unwrap()
            .scalar_prefix_coverage
            .is_none()
    );
    let mut actual = typed(&format!(
        "const VALUE:i64=3;{helper}fn caller(flag:i64){{let result=helper(flag,VALUE);}}"
    ));
    let errors = OwnershipAnalyzer::new().resolve(&mut actual).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| matches!(e.error, ValidationError::ConstantAssignment(_))),
        "{errors:?}"
    );
    assert!(actual.ownership().is_none());
}
