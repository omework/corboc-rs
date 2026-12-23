//! Source-driven tests of the deferred level draft. These use normal completed
//! typing and the common primitive runner, but are not a production-cutover or
//! source-to-binary claim while required general contracts remain unavailable.
use super::*;

fn prepared(source: &str) -> (Program, TypeTable, ShapeTable, EffectTable, Vec<BodyKey>) {
    let program = super::super::integration_tests::typed(source);
    let mut types = program.types().clone();
    let mut shapes = ShapeTable::default();
    let mut effects = EffectTable::default();
    let mut keys = program
        .signatures()
        .functions()
        .map(|signature| BodyKey {
            declaration: signature.declaration,
            arguments: vec![],
        })
        .collect::<Vec<_>>();
    keys.extend(program.signatures().variants().map(|signature| BodyKey {
        declaration: signature.declaration,
        arguments: vec![],
    }));
    sort(&mut keys);
    for key in &keys {
        let code = super::super::lowering::Lowerer::compile(
            &program,
            &mut types,
            &mut shapes,
            key.clone(),
        )
        .unwrap();
        effects.entries.insert(key.clone(), Arc::new(code));
    }
    let recursive = super::super::recursive::recursive_keys(&effects);
    for key in &keys {
        effects.contracts.insert(
            key.clone(),
            EffectContract {
                recursive: recursive.contains(key),
                candidate: SimpleStateFunction::candidate(&effects.entries[key]),
                ..EffectContract::default()
            },
        );
    }
    effects.generate_finalizers(&shapes);
    (program, types, shapes, effects, keys)
}
fn key(program: &Program, keys: &[BodyKey], name: &str) -> BodyKey {
    let symbol = program
        .symbols()
        .lookup(program.root_scope(), name)
        .unwrap();
    let declaration = program.symbols().symbol(symbol).unwrap().declaration;
    keys.iter()
        .find(|key| key.declaration == declaration)
        .unwrap()
        .clone()
}

#[test]
fn main_finishes_with_eight_unchecked_contract_dependencies_before_the_next_level() {
    let mut source = String::new();
    for n in 0..8 {
        source.push_str(&format!("fn f{n}(value:read i64){{}}"));
    }
    source.push_str("fn main()i64{let value=1;");
    for n in 0..8 {
        source.push_str(&format!("f{n}(value);"));
    }
    source.push_str("return 42;}");
    let (program, mut types, mut shapes, mut effects, keys) = prepared(&source);
    let main = key(&program, &keys, "main");
    let mut ids = OwnershipIdentities::new();
    let proof = super::super::analysis::evaluate_frontier(
        &program,
        &mut types,
        &mut shapes,
        &mut ids,
        &effects,
        &effects.entries[&main],
    )
    .unwrap();
    assert!(proof.contract_frontier);
    assert_eq!(proof.collected.len(), 8);
    assert_eq!(proof.calls.len(), 8);
    assert!(
        proof
            .calls
            .iter()
            .all(|call| call.state_function.is_none() && call.state_function_assumption.is_some())
    );
    assert!(
        effects
            .contracts
            .values()
            .all(|contract| contract.guarded_model.is_none() && contract.body_validations == 0)
    );

    let draft = LevelDraft::check(
        &program,
        &mut types,
        &mut shapes,
        &mut ids,
        &mut effects,
        &keys,
    )
    .unwrap();
    assert_eq!(draft.schedule.body_level(&main), Some(0));
    for n in 0..8 {
        assert_eq!(
            draft
                .schedule
                .body_level(&key(&program, &keys, &format!("f{n}"))),
            Some(1)
        );
    }
    assert_eq!(draft.bodies.len(), 9);
    assert!(
        effects
            .contracts
            .values()
            .all(|contract| contract.body_validations == 1)
    );
    draft.discharge_calls(&effects).unwrap();
    assert!(
        program.ownership().is_none(),
        "a draft must never publish itself as successful ownership"
    );
    let mut missing = effects.clone();
    missing
        .contracts
        .get_mut(&key(&program, &keys, "f3"))
        .unwrap()
        .state_function = None;
    assert!(draft.discharge_calls(&missing).is_err());
}

#[test]
fn hex_four_boundary_is_missing_before_any_callee_body_is_entered() {
    let (program, mut types, mut shapes, mut effects, keys) = prepared(concat!(
        "struct Bytes{data:[u8];new(){}}",
        "fn four(a:retain u8,b:retain u8,c:retain u8,d:retain u8)Bytes{",
        "let value=Bytes::new();value.data.push(a);value.data.push(b);",
        "value.data.push(c);value.data.push(d);return value;}",
        "fn main(){let value=four(90,90,90,90);}"
    ));
    let four = key(&program, &keys, "four");
    let main = key(&program, &keys, "main");
    assert!(effects.contracts[&four].candidate.is_none());
    let error = LevelDraft::check(
        &program,
        &mut types,
        &mut shapes,
        &mut OwnershipIdentities::new(),
        &mut effects,
        &keys,
    )
    .unwrap_err();
    assert_eq!(error.level, 0);
    assert_eq!(error.body, main);
    assert!(
        matches!(error.error, ValidationError::ImplementationGap(ref why)
        if why.contains("missing ownership boundary contract")
            && why.contains("callee body was not entered"))
    );
    assert!(
        effects
            .contracts
            .values()
            .all(|contract| contract.body_validations == 0 && contract.guarded_model.is_none())
    );
    assert!(program.ownership().is_none());
}

#[test]
fn a_declared_return_choice_still_needs_general_boundary_application() {
    let (program, mut types, mut shapes, mut effects, keys) = prepared(concat!(
        "struct Item{value:i64;new(){self.value=1;}}",
        "fn choose(flag:read bool,a:Item,b:Item)Item ",
        "#(return:a|b){if flag{return a;}return b;}",
        "fn main(){let a=Item::new();let b=Item::new();let result=choose(true,a,b);}"
    ));
    let choose = key(&program, &keys, "choose");
    let main = key(&program, &keys, "main");
    assert_eq!(
        effects.entries[&choose]
            .return_contract
            .as_ref()
            .unwrap()
            .alternatives
            .len(),
        2
    );
    assert!(effects.contracts[&choose].candidate.is_none());
    let error = LevelDraft::check(
        &program,
        &mut types,
        &mut shapes,
        &mut OwnershipIdentities::new(),
        &mut effects,
        &keys,
    )
    .unwrap_err();
    assert_eq!(error.level, 0);
    assert_eq!(error.body, main);
    assert!(
        matches!(error.error, ValidationError::ImplementationGap(ref why)
        if why.contains("missing ownership boundary contract"))
    );
    assert!(
        effects
            .contracts
            .values()
            .all(|contract| contract.body_validations == 0 && contract.guarded_model.is_none())
    );
    assert!(program.ownership().is_none());
}

fn pretend_empty(effects: &mut EffectTable, body: &BodyKey) {
    let code = effects.entries[body].as_ref();
    let mut assumed = code.clone();
    let enter = assumed.graph.blocks[0].instructions[0].clone();
    assumed.graph.blocks[0].instructions = vec![
        enter.clone(),
        LocatedInstruction {
            node: enter.node,
            instruction: FlowInstruction::LeaveScope { carry: None },
        },
    ];
    assumed.graph.blocks[0].terminator = Terminator::Exit {
        unwind: 1,
        value: None,
    };
    effects.contracts.get_mut(body).unwrap().candidate =
        Some(SimpleStateFunction::candidate(&assumed).unwrap());
}

#[test]
fn invalid_callee_body_is_deferred_to_its_level_and_cannot_publish_the_caller() {
    let (program, mut types, mut shapes, mut effects, keys) =
        prepared("fn bad(value:read i64){value=2;}fn main(){let value=1;bad(value);}");
    let bad = key(&program, &keys, "bad");
    let main = key(&program, &keys, "main");
    // An intentionally false inference hypothesis proves that main does not
    // secretly inspect bad's body. Later validation must reject the hypothesis.
    pretend_empty(&mut effects, &bad);
    let error = LevelDraft::check(
        &program,
        &mut types,
        &mut shapes,
        &mut OwnershipIdentities::new(),
        &mut effects,
        &keys,
    )
    .unwrap_err();
    assert_eq!(error.level, 1);
    assert_eq!(error.body, bad);
    assert!(matches!(error.error, ValidationError::ReadOnly(_)));
    assert_eq!(effects.contracts[&main].body_validations, 1);
    assert_eq!(effects.contracts[&bad].body_validations, 0);
    assert!(program.ownership().is_none());
}

#[test]
fn locally_valid_body_still_must_prove_the_state_function_it_was_assumed_to_have() {
    let (program, mut types, mut shapes, mut effects, keys) =
        prepared("fn writer(value:i64){value=2;}fn main(){let value=1;writer(value);}");
    let writer = key(&program, &keys, "writer");
    pretend_empty(&mut effects, &writer);
    let draft = LevelDraft::check(
        &program,
        &mut types,
        &mut shapes,
        &mut OwnershipIdentities::new(),
        &mut effects,
        &keys,
    )
    .unwrap();
    assert!(draft.schedule.all_bodies_checked());
    assert!(effects.contracts[&writer].guarded_model.is_some());
    assert!(effects.contracts[&writer].state_function.is_none());
    assert!(draft.discharge_calls(&effects).is_err());
    assert!(program.ownership().is_none());
}

#[test]
fn constructor_contract_creates_entries_before_its_body_is_checked() {
    let (program, mut types, mut shapes, mut effects, keys) = prepared(
        "struct Data{value:i64;new(){self.value=1;}}fn main(){let a=Data::new();let b=Data::new();}",
    );
    let main = key(&program, &keys, "main");
    let constructor = keys.iter().find(|key| **key != main).unwrap().clone();
    let candidate = effects.contracts[&constructor].candidate.as_ref().unwrap();
    assert!(candidate.created_result.is_some());
    assert!(
        candidate
            .entries
            .iter()
            .any(|entry| matches!(entry.value, StateEntryValue::Vacant(_)))
    );
    let proof = super::super::analysis::evaluate_frontier(
        &program,
        &mut types,
        &mut shapes,
        &mut OwnershipIdentities::new(),
        &effects,
        &effects.entries[&main],
    )
    .unwrap();
    assert_eq!(proof.calls.len(), 2);
    assert_eq!(proof.collected.len(), 2);
    assert!(
        effects
            .contracts
            .values()
            .all(|contract| contract.body_validations == 0)
    );
    // One static construction recipe, distinct invocation-owned storage.
    let births: Vec<_> = proof
        .steps
        .iter()
        .filter(|step| step.source.body == constructor)
        .flat_map(|step| proof.regional_actions(step))
        .filter(|(_, action)| action.kind == ActionKind::Reserve)
        .map(|(_, action)| action.region)
        .collect();
    assert_eq!(births.len(), 2);
    let distinct: std::collections::BTreeSet<_> = births.iter().copied().collect();
    assert_eq!(distinct.len(), births.len());
    let draft = LevelDraft::check(
        &program,
        &mut types,
        &mut shapes,
        &mut OwnershipIdentities::new(),
        &mut effects,
        &keys,
    )
    .unwrap();
    assert_eq!(draft.schedule.body_level(&constructor), Some(1));
    assert!(effects.contracts[&constructor].state_function.is_some());
    draft.discharge_calls(&effects).unwrap();
    assert_eq!(draft.schedule.dependencies().len(), 2);
    assert!(program.ownership().is_none());
}

#[test]
fn fresh_scalar_tuple_and_empty_sequence_results_keep_construction_evidence() {
    for source in [
        "fn make()i64{return 42;}fn main(){let a=make();let b=make();}",
        "fn make()(i64,i64){return (1,2);}fn main(){let a=make();}",
        "struct Bytes{data:[u8];new(){}}fn main(){let a=Bytes::new();let b=Bytes::new();}",
    ] {
        let (program, mut types, mut shapes, mut effects, keys) = prepared(source);
        for (key, contract) in &effects.contracts {
            if contract.candidate.is_none() && *key != self::key(&program, &keys, "main") {
                panic!(
                    "missing candidate for {source}: {:?}",
                    effects.entries[key].graph
                );
            }
        }
        let draft = LevelDraft::check(
            &program,
            &mut types,
            &mut shapes,
            &mut OwnershipIdentities::new(),
            &mut effects,
            &keys,
        )
        .unwrap();
        draft.discharge_calls(&effects).unwrap();
        assert!(
            effects
                .contracts
                .values()
                .all(|contract| contract.body_validations == 1)
        );
        assert!(
            draft
                .bodies
                .values()
                .any(|body| !body.proof.calls.is_empty())
        );
    }
}

#[test]
fn constructor_mapping_preserves_retained_field_origin() {
    let (program, mut types, mut shapes, mut effects, keys) = prepared(
        "struct Holder{value:str;new(value:retain str) #(return: value) {self.value=value;}}fn main(value:retain str){let holder=Holder::new(value);let again:=holder.value;}",
    );
    let draft = LevelDraft::check(
        &program,
        &mut types,
        &mut shapes,
        &mut OwnershipIdentities::new(),
        &mut effects,
        &keys,
    )
    .unwrap();
    draft.discharge_calls(&effects).unwrap();
    let main = key(&program, &keys, "main");
    assert_eq!(draft.bodies[&main].proof.calls.len(), 1);
    assert!(effects.contracts.values().any(|contract| {
        contract.candidate.as_ref().is_some_and(|candidate| {
            candidate.created_result.is_some()
                && candidate.parameters == vec![ParameterExit::CarriedByResult]
        })
    }));
}

#[test]
fn variant_contracts_create_new_roots_and_preserve_borrowed_payloads() {
    let (program, mut types, mut shapes, mut effects, keys) = prepared(
        "enum Wrapped{Value(str),Empty}fn main(value:str){{let wrapped=Wrapped::Value(value);}let again:=value;let empty=Wrapped::Empty;}",
    );
    let draft = LevelDraft::check(
        &program,
        &mut types,
        &mut shapes,
        &mut OwnershipIdentities::new(),
        &mut effects,
        &keys,
    )
    .unwrap();
    draft.discharge_calls(&effects).unwrap();
    let main = key(&program, &keys, "main");
    assert!(draft.bodies[&main].proof.calls.iter().all(|call| {
        call.state_function_assumption
            .as_ref()
            .is_some_and(|candidate| candidate.created_result.is_some())
    }));
    assert!(
        effects
            .contracts
            .values()
            .all(|contract| contract.body_validations == 1)
    );
}

#[test]
fn incomplete_new_entries_cannot_produce_a_successful_level_proof() {
    let (program, mut types, mut shapes, mut effects, keys) =
        prepared("struct Data{value:i64;new(){}}fn main(){let value=Data::new();}");
    let error = LevelDraft::check(
        &program,
        &mut types,
        &mut shapes,
        &mut OwnershipIdentities::new(),
        &mut effects,
        &keys,
    )
    .unwrap_err();
    assert!(
        !matches!(error.error, ValidationError::ImplementationGap(_)),
        "{:?}",
        error.error
    );
    assert!(program.ownership().is_none());
}

#[test]
fn a_forged_creation_declaration_cannot_discharge_a_valid_local_body() {
    let (program, mut types, mut shapes, mut effects, keys) =
        prepared("struct Data{value:i64;new(){self.value=1;}}fn main(){let value=Data::new();}");
    let main = key(&program, &keys, "main");
    let constructor = keys.iter().find(|key| **key != main).unwrap().clone();
    // Keep the actual primitive recipe valid but falsify its claimed entry
    // origin. Valid output flags and a valid body do not discharge that claim.
    let candidate = effects
        .contracts
        .get_mut(&constructor)
        .unwrap()
        .candidate
        .as_mut()
        .unwrap();
    Arc::make_mut(candidate).entries[0].origin = LabelOrigin::Temporary(main.declaration);
    let draft = LevelDraft::check(
        &program,
        &mut types,
        &mut shapes,
        &mut OwnershipIdentities::new(),
        &mut effects,
        &keys,
    )
    .unwrap();
    assert!(draft.schedule.all_bodies_checked());
    assert!(effects.contracts[&constructor].guarded_model.is_some());
    assert!(effects.contracts[&constructor].state_function.is_none());
    assert!(draft.discharge_calls(&effects).is_err());
    assert!(program.ownership().is_none());
}

#[test]
fn finalized_retained_input_is_not_evidence_that_a_new_result_carries_it() {
    let (program, mut types, mut shapes, mut effects, keys) = prepared(
        "struct Empty{new(value:retain str){}}fn main(value:retain str){let empty=Empty::new(value);}",
    );
    let main = key(&program, &keys, "main");
    let constructor = keys.iter().find(|key| **key != main).unwrap().clone();
    let candidate = effects
        .contracts
        .get_mut(&constructor)
        .unwrap()
        .candidate
        .as_mut()
        .unwrap();
    assert_eq!(candidate.parameters, vec![ParameterExit::Retained]);
    Arc::make_mut(candidate).parameters[0] = ParameterExit::CarriedByResult;
    let draft = LevelDraft::check(
        &program,
        &mut types,
        &mut shapes,
        &mut OwnershipIdentities::new(),
        &mut effects,
        &keys,
    )
    .unwrap();
    assert!(draft.schedule.all_bodies_checked());
    assert!(effects.contracts[&constructor].state_function.is_none());
    assert!(draft.discharge_calls(&effects).is_err());
    assert!(program.ownership().is_none());
}

#[test]
fn unsupported_contract_never_enters_a_callee_body() {
    let (program, mut types, mut shapes, mut effects, keys) = prepared(
        "fn choose(flag:bool)i64{if flag{return 1;}return 2;}fn main(flag:bool){let value=choose(flag);}",
    );
    let main = key(&program, &keys, "main");
    let error = LevelDraft::check(
        &program,
        &mut types,
        &mut shapes,
        &mut OwnershipIdentities::new(),
        &mut effects,
        &keys,
    )
    .unwrap_err();
    assert_eq!(error.level, 0);
    assert_eq!(error.body, main);
    assert!(
        matches!(error.error, ValidationError::ImplementationGap(ref message)
        if message.contains("callee body was not entered"))
    );
    assert!(
        effects
            .contracts
            .values()
            .all(|contract| contract.body_validations == 0)
    );
}

#[test]
fn main_does_not_hide_invalid_unreached_concrete_declarations() {
    let (program, mut types, mut shapes, mut effects, keys) =
        prepared("fn unused(value:read i64){value=2;}fn main(){}");
    let unused = key(&program, &keys, "unused");
    let error = LevelDraft::check(
        &program,
        &mut types,
        &mut shapes,
        &mut OwnershipIdentities::new(),
        &mut effects,
        &keys,
    )
    .unwrap_err();
    assert_eq!(error.level, 1);
    assert_eq!(error.body, unused);
    assert!(matches!(error.error, ValidationError::ReadOnly(_)));
}

#[test]
fn a_level_rejects_proofs_from_another_body_or_the_expanding_interpreter() {
    let (mut program, _, _, _, keys) = prepared("fn other(){}fn main(){}");
    let main = key(&program, &keys, "main");
    let other = key(&program, &keys, "other");
    OwnershipAnalyzer::new().resolve_equations(&mut program).unwrap();
    let info = program.ownership().unwrap();
    let mut queue = CallableLevels::new(keys, [main.clone()]).unwrap();
    assert!(matches!(
        queue.complete_body(&main, &info.body(&other).unwrap().proof),
        Err(LevelError::ForeignBodyProof { .. })
    ));
    assert_eq!(
        queue.complete_body(&main, &info.body(&main).unwrap().proof),
        Err(LevelError::ExpandedBodyProof(main.clone()))
    );
    assert!(matches!(
        queue.advance(),
        Err(LevelError::IncompleteFrontier(_))
    ));
}

#[test]
fn a_recursive_contract_hypothesis_is_collected_once_but_does_not_prove_a_return() {
    let (program, mut types, mut shapes, mut effects, keys) = prepared(
        "fn recur(value:i64)i64 #(return:value){return recur(value);}fn main()i64{let value=1;return recur(value);}",
    );
    let recur = key(&program, &keys, "recur");
    let mut hypothesis = effects.entries[&recur].as_ref().clone();
    let enter = hypothesis.graph.blocks[0].instructions[0].clone();
    let parameter = &hypothesis.parameters[0];
    let slot = SlotId(parameter.slot.0 + 1);
    let acquire = LocatedInstruction {
        node: enter.node,
        instruction: FlowInstruction::Bind {
            slot,
            origin: LabelOrigin::Temporary(hypothesis.key.declaration),
            value: ValueInit::Acquire {
                source: Place::whole(parameter.slot),
                contract: crate::types::ParameterContract {
                    retain: false,
                    read: false,
                    send: false,
                },
            },
        },
    };
    hypothesis.graph.blocks[0].instructions = vec![enter, acquire];
    hypothesis.graph.blocks[0].terminator = Terminator::Exit {
        unwind: 2,
        value: Some(slot),
    };
    effects.contracts.get_mut(&recur).unwrap().candidate =
        Some(SimpleStateFunction::candidate(&hypothesis).unwrap());
    let draft = LevelDraft::check(
        &program,
        &mut types,
        &mut shapes,
        &mut OwnershipIdentities::new(),
        &mut effects,
        &keys,
    )
    .unwrap();
    assert_eq!(draft.schedule.body_level(&recur), Some(1));
    assert_eq!(effects.contracts[&recur].body_validations, 1);
    assert_eq!(draft.schedule.dependencies().len(), 2);
    assert!(draft.discharge_calls(&effects).is_err());
    assert!(program.ownership().is_none());
}

#[test]
fn one_and_many_workers_preserve_level_calls_and_isolated_parameter_metadata() {
    let mut source = String::new();
    for i in 0..8 {
        source.push_str(&format!("fn f{i}(value:read i64){{}}"));
    }
    source.push_str("fn main(){let value=1;");
    for i in 0..8 {
        source.push_str(&format!("f{i}(value);"));
    }
    source.push('}');
    let mut summaries = vec![];
    for workers in [1, 4] {
        let (program, mut types, mut shapes, mut effects, keys) = prepared(&source);
        let mut identities = OwnershipIdentities::new();
        let draft = LevelDraft::check_with_workers(
            &program,
            &mut types,
            &mut shapes,
            &mut identities,
            &mut effects,
            &keys,
            workers,
        )
        .unwrap();
        draft.discharge_calls(&effects).unwrap();
        let mut summary = vec![];
        let mut namespaces = std::collections::BTreeSet::new();
        for k in &keys {
            let body = &draft.bodies[k];
            assert!(body.proof.contract_frontier);
            assert_eq!(effects.contracts[k].body_validations, 1);
            for (index, (&address, parameter)) in body
                .proof
                .entry
                .roots
                .iter()
                .zip(&body.effects.parameters)
                .enumerate()
            {
                assert_eq!(identities.address(address).unwrap().ty, parameter.ty);
                assert_eq!(
                    body.proof.entry.input_origin(&identities, address),
                    Some(InputRegion {
                        parameter: index,
                        path: vec![]
                    })
                );
                assert!(namespaces.insert(address.namespace()));
            }
            summary.push((
                k.clone(),
                draft.schedule.body_level(k),
                body.proof.visited,
                body.proof
                    .calls
                    .iter()
                    .map(|call| {
                        (
                            call.key.clone(),
                            call.source.node,
                            call.source.calls.clone(),
                        )
                    })
                    .collect::<Vec<_>>(),
                body.proof
                    .steps
                    .iter()
                    .map(|row| {
                        (
                            row.source.body.clone(),
                            row.node,
                            row.block,
                            row.instruction,
                            body.proof
                                .actions(row)
                                .map(|action| action.kind)
                                .collect::<Vec<_>>(),
                        )
                    })
                    .collect::<Vec<_>>(),
            ));
        }
        assert_eq!(namespaces.len(), 8);
        summaries.push(summary);
    }
    assert_eq!(summaries[0], summaries[1]);
}

#[test]
fn parallel_level_failure_is_stable_and_does_not_import_partial_identity_tables() {
    for workers in [1, 4] {
        let (program, mut types, mut shapes, mut effects, keys) =
            prepared("fn first(value:read i64){value=1;}fn second(value:read i64){value=2;}");
        let first = key(&program, &keys, "first");
        let mut identities = OwnershipIdentities::new();
        let before = format!("{identities:?}");
        let error = LevelDraft::check_with_workers(
            &program,
            &mut types,
            &mut shapes,
            &mut identities,
            &mut effects,
            &keys,
            workers,
        )
        .unwrap_err();
        assert_eq!(error.level, 0);
        assert_eq!(error.body, first);
        assert!(matches!(error.error, ValidationError::ReadOnly(_)));
        assert_eq!(format!("{identities:?}"), before);
        assert!(
            effects
                .contracts
                .values()
                .all(|contract| contract.body_validations == 0 && contract.guarded_model.is_none())
        );
        assert!(program.ownership().is_none());
    }
}

#[test]
fn per_call_proof_bindings_keep_constants_owned_inputs_and_distinct_invocations() {
    let (program, mut types, mut shapes, mut effects, keys) = prepared(concat!(
        "const N:i64=7;fn identity(value:read i64)i64 #(return:value){return value;}",
        "fn main(){let value=1;let a=identity(N);let b=identity(value);let c=identity(value);}"
    ));
    let mut identities = OwnershipIdentities::new();
    let mut draft = LevelDraft::check_with_workers(
        &program,
        &mut types,
        &mut shapes,
        &mut identities,
        &mut effects,
        &keys,
        4,
    )
    .unwrap();
    let resolved = draft
        .discharge_call_bindings(&effects, &identities)
        .unwrap();
    assert_eq!(resolved.len(), 3);
    assert!(
        resolved
            .iter()
            .any(|binding| binding.call.inputs.iter().any(|input| input
                .values
                .iter()
                .any(|value| matches!(value.value, SavedSlotValue::Constant(_)))))
    );
    assert!(
        resolved
            .iter()
            .any(|binding| binding.call.inputs.iter().any(|input| input
                .values
                .iter()
                .any(|value| matches!(value.value, SavedSlotValue::Owned(_)))))
    );
    let entries = resolved
        .iter()
        .map(|binding| binding.call.entry.point)
        .collect::<HashSet<_>>();
    assert_eq!(entries.len(), 3);
    for binding in &resolved {
        assert_eq!(binding.callee_namespace, resolved[0].callee_namespace);
        assert_eq!(binding.formal_roots, resolved[0].formal_roots);
        assert_ne!(binding.call.caller_namespace, binding.callee_namespace);
        assert_eq!(binding.callee_results.len(), 1);
        assert!(!binding.call.results.is_empty());
    }
    let original = draft.call_bindings.clone();
    draft.call_bindings[0].entry.point = draft.call_bindings[1].entry.point;
    assert!(
        draft
            .discharge_call_bindings(&effects, &identities)
            .is_err()
    );
    draft.call_bindings = original.clone();
    draft.call_bindings[0].inputs[0].values.clear();
    assert!(
        draft
            .discharge_call_bindings(&effects, &identities)
            .is_err()
    );
    draft.call_bindings = original.clone();
    draft.call_bindings[0] = draft.call_bindings[1].clone();
    assert!(
        draft
            .discharge_call_bindings(&effects, &identities)
            .is_err()
    );
    draft.call_bindings = original;
    draft.call_bindings.pop();
    assert!(
        draft
            .discharge_call_bindings(&effects, &identities)
            .is_err()
    );
    assert!(program.ownership().is_none());
}

#[test]
fn call_input_regions_keep_nested_fields_and_conditional_actual_storage() {
    let (program, mut types, mut shapes, mut effects, keys) = prepared(concat!(
        "struct Pair{left:i64;right:i64;new(){self.left=1;self.right=2;}}",
        "fn inspect(value:read Pair){}",
        "fn main(flag:bool){let pair=Pair::new();",
        "if flag{pair=Pair::new();}inspect(pair);}"
    ));
    let inspect = key(&program, &keys, "inspect");
    let mut ids = OwnershipIdentities::new();
    let draft = LevelDraft::check_with_workers(
        &program, &mut types, &mut shapes, &mut ids, &mut effects, &keys, 1,
    ).unwrap();
    let resolved = draft.discharge_call_bindings(&effects, &ids).unwrap();
    let binding = resolved.iter().find(|call| call.call.callee == inspect).unwrap();
    assert_eq!(binding.input_regions.len(), 3);
    let guards = &draft.bodies[&binding.call.caller].proof.resources.guards;
    for region in &binding.input_regions {
        assert_eq!(region.actuals.len(), 2, "{region:?}");
        let [a, b] = region.actuals.as_slice() else { unreachable!() };
        let (BoundValue::Owned { storage: a_storage, .. },
            BoundValue::Owned { storage: b_storage, .. }) = (&a.value, &b.value)
        else { panic!("a stored field is not a constant") };
        assert_ne!(a_storage, b_storage);
        let terms = a.condition.terms().iter().chain(b.condition.terms()).copied()
            .collect::<Vec<_>>();
        assert!(!guards.all_compatible(&terms).unwrap());
        assert_ne!(region.formal_storage.namespace(), a_storage.namespace());
    }
    // Same-typed fields must not be swappable by a forged origin map.
    let caller = &draft.bodies[&binding.call.caller].proof;
    let original = &draft.bodies[&inspect];
    let mut forged = original.proof.as_ref().clone();
    let mut fields = forged.entry.origins.iter().filter(|(_, input)| !input.path.is_empty())
        .map(|(&storage, input)| (storage, input.clone())).collect::<Vec<_>>();
    fields.sort_by_key(|(storage, _)| *storage);
    forged.entry.origins.insert(fields[0].0, fields[1].1.clone());
    forged.entry.origins.insert(fields[1].0, fields[0].1.clone());
    assert!(binding.call.resolve(caller, &forged, &original.effects, &ids).is_err());
    assert!(program.ownership().is_none());
}

#[test]
fn call_input_regions_preserve_absent_enum_payloads_without_fabricating_storage() {
    let (program, mut types, mut shapes, mut effects, keys) = prepared(concat!(
        "enum Choice{A(i64),B(bool)}fn inspect(value:read Choice){}",
        "fn main(){inspect(Choice::A(7));}"
    ));
    let inspect = key(&program, &keys, "inspect");
    let mut ids = OwnershipIdentities::new();
    let draft = LevelDraft::check_with_workers(
        &program, &mut types, &mut shapes, &mut ids, &mut effects, &keys, 1,
    ).unwrap();
    let resolved = draft.discharge_call_bindings(&effects, &ids).unwrap();
    let binding = resolved.iter().find(|call| call.call.callee == inspect).unwrap();
    assert_eq!(binding.input_regions.len(), 3);
    assert_eq!(binding.input_regions.iter().filter(|input| input.actuals.is_empty()).count(), 1);
    assert!(binding.input_regions.iter().filter(|input| !input.actuals.is_empty())
        .all(|input| input.actuals.iter().all(|actual| matches!(actual.value, BoundValue::Owned { .. }))));
    assert!(program.ownership().is_none());
}

#[test]
fn call_input_predicates_preserve_boolean_copies_writes_and_constant_origins() {
    let (program, mut types, mut shapes, mut effects, keys) = prepared(concat!(
        "const FLAG:bool=true;fn inspect(value:read bool){}",
        "fn main(flag:bool){let copied=flag;inspect(copied);inspect(flag);",
        "flag=false;inspect(flag);inspect(copied);inspect(FLAG);}"
    ));
    let inspect = key(&program, &keys, "inspect");
    let mut ids = OwnershipIdentities::new();
    let draft = LevelDraft::check_with_workers(
        &program, &mut types, &mut shapes, &mut ids, &mut effects, &keys, 1,
    ).unwrap();
    let resolved = draft.discharge_call_bindings(&effects, &ids).unwrap();
    let calls = resolved.iter().filter(|call| call.call.callee == inspect).collect::<Vec<_>>();
    assert_eq!(calls.len(), 5);
    let equation = |call: &ResolvedCallProofBinding| {
        let predicate = call.input_predicates.iter()
            .find(|predicate| predicate.kind == InputPredicateKind::Boolean).unwrap();
        assert_eq!(predicate.actuals.len(), 1);
        predicate.actuals[0].value.clone()
    };
    assert_eq!(equation(calls[0]), equation(calls[1]));
    assert_eq!(equation(calls[0]), equation(calls[3]));
    assert_ne!(equation(calls[0]), equation(calls[2]));
    assert!(matches!(equation(calls[4]), ActualInputPredicate::Constant(_)));
    for call in &calls {
        let formal = call.input_predicates[0].formal;
        assert!(draft.bodies[&inspect].proof.resources.guards.is_false(formal).is_ok());
        assert_eq!(draft.bodies[&call.call.caller].proof.resources.guards.is_false(formal),
            Err(GuardError::ForeignDomain));
    }
}

#[test]
fn call_input_predicates_keep_exact_contained_predecessors() {
    let (program, mut types, mut shapes, mut effects, keys) = prepared(concat!(
        "enum Holder{Value(str),Empty}",
        "fn inspect(value:read Holder){}",
        "fn main(value:str){{let holder=Holder::Value(value);inspect(holder);}let restored:=value;}"
    ));
    let inspect = key(&program, &keys, "inspect");
    let mut ids = OwnershipIdentities::new();
    let draft = LevelDraft::check_with_workers(
        &program, &mut types, &mut shapes, &mut ids, &mut effects, &keys, 1,
    ).unwrap();
    let resolved = draft.discharge_call_bindings(&effects, &ids).unwrap();
    let binding = resolved.iter().find(|call| call.call.callee == inspect).unwrap();
    let mode = binding.input_predicates.iter().find(|p| p.kind == InputPredicateKind::Definitive).unwrap();
    assert_eq!(mode.input.path.len(), 1);
    assert!(mode.actuals.iter().all(|value| matches!(value.value,
        ActualInputPredicate::Predecessor(SavedPredecessor::Owner(_)))));
    let original = &draft.bodies[&inspect];
    let mut forged = original.proof.as_ref().clone();
    forged.entry.input_modes.insert(mode.input.clone(), binding.call.source.when);
    assert!(binding.call.resolve(&draft.bodies[&binding.call.caller].proof, &forged,
        &original.effects, &ids).is_err());
}

#[test]
fn call_outputs_keep_sibling_construction_paths_and_fresh_invocation_identities() {
    let (program, mut types, mut shapes, mut effects, keys) = prepared(concat!(
        "struct Pair{left:i64;right:i64;new(){self.left=1;self.right=2;}}",
        "fn main(){let a=Pair::new();let b=Pair::new();}"
    ));
    let mut ids = OwnershipIdentities::new();
    let draft = LevelDraft::check_with_workers(
        &program, &mut types, &mut shapes, &mut ids, &mut effects, &keys, 1,
    ).unwrap();
    let resolved = draft.discharge_call_bindings(&effects, &ids).unwrap();
    assert_eq!(resolved.len(), 2);
    let mut actuals = HashSet::new();
    let mut formal = vec![];
    for call in &resolved {
        assert_eq!(call.output_regions.len(), 3);
        let mut local = vec![];
        for region in &call.output_regions {
            assert!(matches!(region.origin, OutputOrigin::Constructed { .. }));
            let BoundValue::Owned { storage, .. } = region.formal.value else { unreachable!() };
            local.push(storage);
            assert_eq!(region.actuals.len(), 1);
            let BoundValue::Owned { storage, .. } = region.actuals[0].1.value else { unreachable!() };
            assert!(actuals.insert(storage));
            assert_ne!(storage.namespace(), call.callee_namespace);
        }
        formal.push(local);
    }
    assert_eq!(formal[0], formal[1]);
    assert_eq!(actuals.len(), 6);
    let binding = &resolved[0].call;
    let mut forged = draft.bodies[&binding.caller].proof.as_ref().clone();
    let other = resolved[1].call.results[0].event;
    forged.calls[binding.invocation].returns = vec![other];
    let callee = &draft.bodies[&binding.callee];
    assert!(CallProofBinding::record(&forged, binding.invocation, &callee.effects).is_err());
    assert!(program.ownership().is_none());
}

#[test]
fn saved_call_requirements_cannot_write_through_read_or_constant_inputs() {
    let (program, mut types, mut shapes, mut effects, keys) = prepared(concat!(
        "const N:i64=7;fn inspect(value:i64){}",
        "fn main(value:read i64){inspect(value);inspect(N);}"
    ));
    let inspect = key(&program, &keys, "inspect");
    let mut ids = OwnershipIdentities::new();
    let draft = LevelDraft::check_with_workers(
        &program, &mut types, &mut shapes, &mut ids, &mut effects, &keys, 1,
    ).unwrap();
    let resolved = draft.discharge_call_bindings(&effects, &ids).unwrap();
    assert_eq!(resolved.len(), 2);
    let mut forbidden = effects.contract(&inspect).unwrap().clone();
    forbidden.writes.insert(InputRegion { parameter: 0, path: vec![] });
    let errors = resolved.iter().map(|call| call.check_requirements(
        &draft.bodies[&call.call.caller].proof, &forbidden, &ids,
    ).unwrap_err()).collect::<Vec<_>>();
    assert!(errors.iter().any(|error| matches!(error, ValidationError::ReadOnly(_))));
    assert!(errors.iter().any(|error| matches!(error, ValidationError::ConstantReadOnly(_))));
    forbidden.state_function = None;
    assert!(matches!(resolved[0].check_requirements(
        &draft.bodies[&resolved[0].call.caller].proof, &forbidden, &ids,
    ), Err(ValidationError::ImplementationGap(_))));
    assert!(program.ownership().is_none());
}

#[test]
fn returned_enum_fields_keep_unselected_local_witnesses_without_actual_storage() {
    let (program, mut types, mut shapes, mut effects, keys) = prepared(concat!(
        "enum Choice{A(i64),B(bool)}",
        "fn identity(value:Choice)Choice #(return:value){return value;}",
        "fn main(){let value=identity(Choice::A(7));}"
    ));
    let identity = key(&program, &keys, "identity");
    let mut ids = OwnershipIdentities::new();
    let draft = LevelDraft::check_with_workers(
        &program, &mut types, &mut shapes, &mut ids, &mut effects, &keys, 1,
    ).unwrap();
    let resolved = draft.discharge_call_bindings(&effects, &ids).unwrap();
    let binding = resolved.iter().find(|call| call.call.callee == identity).unwrap();
    assert_eq!(binding.output_regions.len(), 3);
    assert_eq!(binding.output_regions.iter().filter(|region| region.actuals.is_empty()).count(), 1);
    assert!(binding.output_regions.iter().all(|region| matches!(region.origin, OutputOrigin::Input(_))));
    assert!(program.ownership().is_none());
}
