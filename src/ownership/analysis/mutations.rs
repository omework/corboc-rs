//! Main-first orchestration over one private evolving state per concrete body.
//! The saved proof is a subscriber to that same run, not another body walk.
//! Nothing in this draft is installed in Program until all dependencies close.
use super::*;
mod cycles;
mod requirements;
mod result_requirements;

pub(super) struct MutationDraft {
    pub prepared: PreparedOwnership,
    pub identities: OwnershipIdentities,
    pub bodies: HashMap<BodyKey, BodyOwnership>,
    pub levels: CallableLevels,
}

type Report<'a> = dyn Fn(Option<NodeId>, Option<NodeId>, ValidationError) -> OwnershipError + 'a;

fn local_proof(
    program: &Program,
    prepared: &mut PreparedOwnership,
    key: &BodyKey,
    report: &Report<'_>,
) -> Result<(Arc<CallableEffects>, OwnershipIdentities, GuardedBodyProof), Vec<OwnershipError>> {
    let code = prepared.effects.entries[key].clone();
    let mut local = OwnershipIdentities::in_namespace(IdentityNamespace::fresh());
    let mut engine = Engine::new(&mut local, program.symbols(), &prepared.types);
    let entry = engine
        .body_entry_parametric_evolving(&code, &prepared.shapes)
        .map_err(|error| vec![report(Some(key.declaration), Some(key.declaration), error)])?;
    let proof = GuardedBodyProof::run_mutations(
        &mut engine,
        &prepared.effects,
        &code,
        entry,
        &prepared.shapes,
        Some(&mut prepared.flow),
    )
    .map_err(|error| {
        vec![report(
            Some(key.declaration),
            error.node.or(Some(key.declaration)),
            error.error,
        )]
    })?;
    Ok((code, local, proof))
}

pub(super) fn check(
    program: &Program,
    mut prepared: PreparedOwnership,
    report: &dyn Fn(Option<NodeId>, Option<NodeId>, ValidationError) -> OwnershipError,
) -> Result<MutationDraft, Vec<OwnershipError>> {
    // Schema preparation belongs to the upper boundary, before any body state
    // is created. The live dispatcher never invokes ShapeBuilder/type analysis.
    for key in prepared.keys.clone() {
        let code = prepared.effects.entries[&key].clone();
        prepare_body_schemas(program, &mut prepared.types, &mut prepared.shapes, &code)
            .map_err(|error| vec![report(Some(key.declaration), Some(key.declaration), error)])?;
        // A no-value internal callable has no returned resource. Establish
        // this explicit interface once; invocation never opens its CFG. This
        // does not infer a richer interface for a named declared function.
        if code.return_contract.is_none()
            && matches!(prepared.types.get(code.return_type), Some(Type::Unit))
            && code
                .graph
                .blocks
                .iter()
                .all(|block| !matches!(block.terminator, Terminator::Exit { value: Some(_), .. }))
        {
            prepared
                .effects
                .inferred_returns
                .insert(key, crate::types::ReturnContract::default());
        }
    }
    prepared.effects.generate_finalizers(&prepared.shapes);
    let recursive = super::super::recursive::recursive_keys(&prepared.effects);
    for key in &recursive {
        prepared.effects.contracts.insert(
            key.clone(),
            EffectContract {
                recursive: true,
                ..EffectContract::default()
            },
        );
    }
    let roots = super::super::levels::LevelDraft::roots(program, &prepared.keys);
    let mut levels = CallableLevels::new(prepared.keys.iter().cloned(), roots)
        .map_err(|error| vec![report(None, None, CallableLevels::error(error))])?;
    let mut identities = OwnershipIdentities::new();
    let mut bodies = HashMap::new();
    loop {
        let _level =
            crate::timing::Span::new(&format!("ownership.mutations.level.{}", levels.level()));
        let mut completed = vec![];
        for key in levels.frontier() {
            let _body = crate::timing::Span::new(&format!(
                "ownership.mutations.body.{}",
                key.declaration.index()
            ));
            let (code, local, proof) = local_proof(program, &mut prepared, key, report)?;
            completed.push((code, Arc::new(local), Arc::new(proof)));
        }
        // A genuine level barrier: no partial level enters the public identity
        // table, and checking a call only queued its callee for a later level.
        for (code, local, proof) in completed {
            let key = code.key.clone();
            identities.import_body(local).map_err(|error| {
                vec![report(
                    Some(key.declaration),
                    Some(key.declaration),
                    lowering::gap(&format!("invalid local identity publication: {error:?}")),
                )]
            })?;
            for dependency in &proof.collected {
                levels.collect(dependency.clone()).map_err(|error| {
                    vec![report(
                        Some(key.declaration),
                        Some(key.declaration),
                        CallableLevels::error(error),
                    )]
                })?;
            }
            levels.complete_body(&key, &proof).map_err(|error| {
                vec![report(
                    Some(key.declaration),
                    Some(key.declaration),
                    CallableLevels::error(error),
                )]
            })?;
            bodies.insert(
                key,
                BodyOwnership {
                    effects: code,
                    proof,
                },
            );
        }
        if !levels
            .advance()
            .map_err(|error| vec![report(None, None, CallableLevels::error(error))])?
            && !levels
                .seed_remaining()
                .map_err(|error| vec![report(None, None, CallableLevels::error(error))])?
        {
            break;
        }
    }
    if !levels.all_bodies_checked() {
        return Err(vec![report(
            None,
            None,
            lowering::gap("mutation scheduler has unchecked callable bodies"),
        )]);
    }
    cycles::close(
        program,
        &mut prepared,
        &mut identities,
        &mut bodies,
        &recursive,
        report,
    )?;
    Ok(MutationDraft {
        prepared,
        identities,
        bodies,
        levels,
    })
}

impl OwnershipAnalyzer {
    /// Transactional declaration-first producer. The old resolver is never
    /// called to obtain proofs or rescue an unsupported interface.
    pub fn resolve(&self, program: &mut Program) -> Result<(), Vec<OwnershipError>> {
        let report = |declaration, node, error| ownership_error(program, declaration, node, error);
        let prepared = prepare(program, &report)?;
        let MutationDraft {
            mut prepared,
            identities,
            bodies,
            levels,
        } = check(program, prepared, &report)?;
        for key in &prepared.keys {
            let body = &bodies[key];
            if let Some(field) = prepared.effects.address_results.get(key) {
                result_requirements::verify_target(&body.proof, *field).map_err(|error| {
                    vec![report(Some(key.declaration), Some(key.declaration), error)]
                })?;
            }
            let certificate =
                super::super::return_contract::verify(&body.proof, &body.effects, &identities)
                    .map_err(|error| {
                        vec![report(Some(key.declaration), Some(key.declaration), error)]
                    })?;
            let mut contract = EffectContract {
                candidate: SimpleStateFunction::candidate(&body.effects),
                proved: true,
                body_validations: prepared
                    .effects
                    .contract(key)
                    .map_or(1, |c| c.body_validations),
                return_proof: certificate.map(Arc::new),
                ..prepared.effects.contract(key).cloned().unwrap_or_default()
            };
            // These certificates inspect the one successful local proof. They
            // do not execute the callable again or change its public signature.
            contract
                .absorb(
                    &body.proof,
                    &identities,
                    &body.effects,
                    &prepared.types,
                    &prepared.effects,
                )
                .map_err(|error| {
                    vec![report(Some(key.declaration), Some(key.declaration), error)]
                })?;
            prepared.effects.contracts.insert(key.clone(), contract);
        }
        let mut bindings = vec![];
        for key in &prepared.keys {
            let body = &bodies[key];
            for (invocation, call) in body.proof.calls.iter().enumerate() {
                let callee = &bodies[&call.key];
                let binding = CallProofBinding::record(&body.proof, invocation, &callee.effects)
                    .and_then(|binding| {
                        // Discharge the operation's place precondition before
                        // asking for physical output correspondences. A fresh
                        // result is not an assignment place, even if its type
                        // and the declared optional source happen to match.
                        result_requirements::check(body, callee, &binding, &identities)?;
                        binding.resolve(&body.proof, &callee.proof, &callee.effects, &identities)
                    })
                    .map_err(|error| {
                        vec![report(Some(key.declaration), Some(call.source.node), error)]
                    })?;
                bindings.push(binding);
            }
        }
        if !levels.all_bodies_checked() {
            return Err(vec![report(
                None,
                None,
                lowering::gap("unclosed declaration dependencies"),
            )]);
        }
        // A cleanup can delegate mutation to another body. Close only
        // access equations when a typed finalizer gains a write effect.
        // No scope state, argument or insertion is replayed here.
        loop {
            requirements::close(
                &mut prepared.effects,
                &prepared.types,
                &bodies,
                &bindings,
                &identities,
            )
            .map_err(|(body, node, error)| {
                vec![report(Some(body.declaration), Some(node), error)]
            })?;
            if !prepared.effects.generate_finalizers(&prepared.shapes) {
                break;
            }
            for (key, body) in &bodies {
                let access = body
                    .proof
                    .input_access_effects(&identities, &prepared.types, &prepared.effects)
                    .map_err(|error| vec![report(Some(key.declaration), None, error)])?;
                let contract = prepared.effects.contracts.get_mut(key).unwrap();
                contract.writes.extend(access.writes.iter().cloned());
                contract.reads.extend(access.reads.iter().cloned());
            }
        }
        for finalizer in prepared.effects.finalizers.values() {
            if finalizer
                .children
                .values()
                .copied()
                .chain(finalizer.element)
                .any(|ty| prepared.effects.finalizer(ty).is_none())
                || finalizer.cleanup.as_ref().is_some_and(|key| {
                    !prepared
                        .effects
                        .contract(key)
                        .is_some_and(|contract| contract.proved)
                })
            {
                return Err(vec![report(
                    None,
                    None,
                    lowering::gap("unresolved finalization contract dependency"),
                )]);
            }
        }
        // Generated finalizers use the same local mutation dispatcher. They do
        // not walk cleanup bodies: those bodies already belong to this closure.
        let unit = prepared.types.intern(Type::Unit).map_err(|_| {
            vec![report(
                None,
                None,
                lowering::gap("missing finalizer unit type"),
            )]
        })?;
        let shapes = prepared
            .shapes
            .iter()
            .map(|(_, shape)| shape.clone())
            .collect::<Vec<_>>();
        for shape in shapes {
            let code = super::state::finalizer_program(program, unit, shape.clone());
            let mut local = OwnershipIdentities::in_namespace(IdentityNamespace::fresh());
            let mut engine = Engine::new(&mut local, program.symbols(), &prepared.types);
            let entry = engine
                .body_entry_parametric_evolving(&code, &ShapeTable::default())
                .map_err(|error| vec![report(None, None, error)])?;
            let proof = GuardedBodyProof::run_mutations(
                &mut engine,
                &prepared.effects,
                &code,
                entry,
                &prepared.shapes,
                None,
            )
            .map_err(|error| vec![report(None, error.node, error.error)])?;
            if proof
                .collected
                .iter()
                .any(|dependency| !bodies.contains_key(&dependency.callee))
            {
                return Err(vec![report(
                    None,
                    None,
                    lowering::gap("finalization references an unchecked declaration"),
                )]);
            }
            prepared
                .effects
                .finalizers
                .get_mut(&shape.ty)
                .unwrap()
                .proved = true;
        }
        let identities = Arc::new(identities);
        let execution = execution::ExecutionFlow {
            type_generation: Arc::new(()),
            bodies: prepared.flow,
            identities: identities.clone(),
            code: execution::FlowCode::from_typed(&prepared.effects),
            shapes: prepared.shapes.clone(),
        };
        let info = OwnershipInfo {
            type_generation: Arc::new(()),
            identities,
            shapes: prepared.shapes,
            effects: prepared.effects,
            bodies,
            complete: true,
            declared_calls: Some(bindings),
        };
        if !info.is_complete() {
            return Err(vec![report(
                None,
                None,
                lowering::gap("incomplete mutation publication"),
            )]);
        }
        program.install_ownership(prepared.types, info, Some(execution));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_return_loan_is_not_reclassified_as_an_owned_container() {
        let mut p = super::super::super::integration_tests::typed(
            "struct Item{new(){}}fn identity(value:Item)Item #(return:value){return value;}fn keep(value:retain Item){}fn main(){let item=Item::new();keep(identity(item));}",
        );
        let errors = OwnershipAnalyzer::new().resolve(&mut p).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| matches!(e.error, ValidationError::ExistingObligation(_))),
            "{errors:?}"
        );
        assert!(p.ownership().is_none());

        let mut p = super::super::super::integration_tests::typed(
            "struct Item{new(){}}enum Holder{Value(Item),Empty}fn keep(value:retain Holder){}fn main(){let item=Item::new();keep(Holder::Value(item));let restored:=item;}",
        );
        OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    }

    #[test]
    fn a_contained_read_source_cannot_be_mutated_through_a_signature_component() {
        let declarations = concat!(
            "struct Item{value:i64;new(){self.value=1;}}",
            "struct Pair{left:Item;right:Item;new(item:retain read Item) #(return:item){self.left=item;self.right=Item::new();}}",
        );
        for field in ["left", "right"] {
            // The declaration does not locate item in the result. Both fields
            // are possible holders from the caller's interface perspective.
            let mut program = super::super::super::integration_tests::typed(&format!(
                "{declarations}fn main(){{let item=Item::new();let pair=Pair::new(item);pair.{field}.value=42;}}"
            ));
            let errors = OwnershipAnalyzer::new().resolve(&mut program).unwrap_err();
            assert!(
                errors
                    .iter()
                    .any(|e| matches!(e.error, ValidationError::ReadOnly(_))),
                "{errors:?}"
            );
            assert!(program.ownership().is_none());
        }
        let mut program = super::super::super::integration_tests::typed(&format!(
            "{declarations}fn main()i64{{let item=Item::new();let pair=Pair::new(item);let copied=pair.left.value;return copied;}}"
        ));
        OwnershipAnalyzer::new().resolve(&mut program).unwrap();
    }

    #[test]
    fn changing_a_nested_tag_exposes_the_new_payload_to_match() {
        let mut p = super::super::super::integration_tests::typed(concat!(
            "enum Choice{Value(i64),Empty}",
            "struct Cell{tag:Choice;new(){self.tag=Choice::Empty;}}",
            "fn change(cell:Cell){cell.tag=Choice::Value(42);}",
            "fn main()i64{let cell=Cell::new();change(cell);let n=0;match cell.tag{Choice::Value(x)=>{n=x;},Choice::Empty=>{n=1;}}return n;}"
        ));
        OwnershipAnalyzer::new().resolve(&mut p).unwrap();
        assert!(p.ownership().unwrap().is_complete());
    }

    #[test]
    fn recursive_exit_cannot_hide_a_swapped_undeclared_return_origin() {
        let mut p = super::super::super::integration_tests::typed(concat!(
            "struct Item{new(){}}",
            "fn select(again:bool,a:Item,b:Item)Item #(return:a){",
            "if again{return select(false,b,a);}return a;}"
        ));
        let errors = OwnershipAnalyzer::new().resolve(&mut p).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| matches!(e.error, ValidationError::ReturnRelationship { .. })),
            "{errors:?}"
        );
        assert!(p.ownership().is_none());
    }

    #[test]
    fn stored_capture_stays_masked_through_a_mutable_descriptor_call() {
        for (setup, statement) in [
            (
                "",
                "let action=|n:i64|{value.n+=n;};touch(action);action(1);",
            ),
            (
                "async fn change(item:Item){item.n+=1;}",
                "let future=change(value);touch(future);",
            ),
        ] {
            for (use_inside, valid) in [("", true), ("let invalid:=value;", false)] {
                let src = format!(
                    "struct Item{{n:i64;new(){{self.n=0;}}}}#(type:F)fn touch(f:F){{}}{setup}fn main(){{let value=Item::new();{{{statement}{use_inside}}}let restored:=value;}}"
                );
                let mut p = super::super::super::integration_tests::typed(&src);
                let result = OwnershipAnalyzer::new().resolve(&mut p);
                assert_eq!(result.is_ok(), valid, "{src} {result:?}");
                assert_eq!(p.ownership().is_some(), valid);
            }
        }
    }

    #[test]
    fn only_mutable_inputs_reopen_the_enum_for_later_requirements() {
        for (qualifier, allowed) in [("read ", true), ("", false)] {
            let code = concat!(
                "enum Choice{Write,Skip}",
                "fn use_tag(choice:read Choice,value:i64){match choice{",
                "Choice::Write=>{unchecked{@c++{(void)${value};}}},Choice::Skip=>{}}}",
                "fn main(value:read i64){let choice=Choice::Skip;touch(choice);use_tag(choice,value);}"
            );
            let mut program = super::super::super::integration_tests::typed(&format!(
                "fn touch(choice:{qualifier}Choice){{}}{code}"
            ));
            let result = OwnershipAnalyzer::new().resolve(&mut program);
            assert_eq!(result.is_ok(), allowed, "{qualifier}: {result:?}");
            if let Err(errors) = result {
                assert!(
                    errors
                        .iter()
                        .any(|e| matches!(e.error, ValidationError::ReadOnly(_))),
                    "{errors:?}"
                );
            }
            assert_eq!(program.ownership().is_some(), allowed);
        }
    }

    #[test]
    fn repeated_payload_changes_preserve_restitution_and_exhaustive_matching() {
        let mut p = super::super::super::integration_tests::typed(concat!(
            "struct Item{new(){}}enum Choice{Value(Item),Empty}",
            "fn touch(value:Choice){}fn inspect(value:read Item){}",
            "fn main(){let item=Item::new();{let choice=Choice::Value(item);",
            "touch(choice);touch(choice);",
            "match choice{Choice::Value(v)=>{inspect(v);},Choice::Empty=>{}}}",
            "let restored:=item;}"
        ));
        OwnershipAnalyzer::new().resolve(&mut p).unwrap();
        assert!(p.ownership().unwrap().is_complete());
    }

    #[test]
    fn saved_guarded_access_requirements_substitute_each_call_without_body_replay() {
        for source in [
            "fn native(flag:read bool,value:i64){if flag{unchecked{@c++{(void)${value};}}}}fn wrap(flag:read bool,value:i64){native(flag,value);}fn main(value:read i64){wrap(false,value);}",
            "fn native(a:read bool,b:read bool,value:i64){if a{if b{unchecked{@c++{(void)${value};}}}}}fn main(value:read i64){native(true,false,value);}",
            "enum Choice{Write,Skip}fn native(choice:read Choice,value:i64){match choice{Choice::Write=>{unchecked{@c++{(void)${value};}}},Choice::Skip=>{}}}fn main(value:read i64){native(Choice::Skip,value);}",
        ] {
            let mut program = super::super::super::integration_tests::typed(source);
            OwnershipAnalyzer::new().resolve(&mut program).unwrap();
            let info = program.ownership().unwrap();
            assert!(info.is_complete());
            assert!(program.memory().is_none());
            assert!(info.bodies().all(|body| {
                info.effects()
                    .contract(&body.effects.key)
                    .unwrap()
                    .body_validations
                    == 1
            }));
            assert!(info.bodies().all(|body| {
                info.effects()
                    .contract(&body.effects.key)
                    .unwrap()
                    .boundary_requirements
                    .is_some()
            }));
        }
        for source in [
            "fn native(flag:read bool,value:i64){if flag{unchecked{@c++{(void)${value};}}}}fn wrap(flag:read bool,value:i64){native(flag,value);}fn main(value:read i64){wrap(true,value);}",
            "fn native(flag:read bool,value:i64){if flag{unchecked{@c++{(void)${value};}}}}fn main(flag:read bool,value:read i64){native(flag,value);}",
            "fn native(flag:read bool,value:i64){if flag{unchecked{@c++{(void)${value};}}}}fn main(value:read i64){native(false,value);native(true,value);}",
            "enum Choice{Write,Skip}fn native(choice:read Choice,value:i64){match choice{Choice::Write=>{unchecked{@c++{(void)${value};}}},Choice::Skip=>{}}}fn main(value:read i64){native(Choice::Write,value);}",
        ] {
            let mut program = super::super::super::integration_tests::typed(source);
            let errors = OwnershipAnalyzer::new().resolve(&mut program).unwrap_err();
            assert!(
                errors
                    .iter()
                    .any(|e| matches!(e.error, ValidationError::ReadOnly(_))),
                "{errors:?}"
            );
            assert!(program.ownership().is_none());
        }
    }

    fn draft(source: &str) -> MutationDraft {
        let program = super::super::super::integration_tests::typed(source);
        let report = |declaration, node, error| OwnershipError {
            declaration,
            node,
            span: node.and_then(|id| program.node(id)).map(|node| node.span()),
            error,
            detail: None,
        };
        let prepared = prepare(&program, &report).unwrap();
        let result = check(&program, prepared, &report).unwrap();
        assert!(program.ownership().is_none());
        result
    }

    #[test]
    fn saved_mutation_run_checks_each_body_once_and_retains_each_call() {
        let result = draft(
            "fn identity(value:i64)i64 #(return:value){return value;}fn main()i64{let a=1;let b=2;let x=identity(a);let y=identity(b);return x+y;}",
        );
        assert_eq!(result.bodies.len(), 2);
        assert!(result.levels.all_bodies_checked());
        let mut calls = 0;
        for body in result.bodies.values() {
            assert!(body.proof.contract_frontier);
            assert!(!body.proof.events.is_empty());
            for call in &body.proof.calls {
                calls += 1;
                assert!(call.declared_signature);
                assert!(call.state_function.is_none());
                assert!(call.state_function_assumption.is_none());
                assert!(call.end.is_some());
            }
            assert!(
                body.proof
                    .steps
                    .iter()
                    .all(|step| step.source.body == body.effects.key || step.operation.is_none()),
                "no callee instruction is executed or recorded at a call site"
            );
        }
        assert_eq!(calls, 2);
    }

    #[test]
    fn later_callee_error_cannot_publish_earlier_success() {
        let program = super::super::super::integration_tests::typed(
            "struct Item{new(){}}fn bad(value:Item)Item{return value;}fn main(){let a=Item::new();bad(a);}",
        );
        let report = |declaration, node, error| OwnershipError {
            declaration,
            node,
            span: None,
            error,
            detail: None,
        };
        let prepared = prepare(&program, &report).unwrap();
        let errors = check(&program, prepared, &report).err().unwrap();
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.error, ValidationError::ReturnRelationship { .. }))
        );
        assert!(program.ownership().is_none());
    }

    #[test]
    fn loop_closure_keeps_its_common_field_certificate() {
        let result = draft("fn main()i64{let n=0;while n<2{n+=1;}return n;}");
        let proof = &result.bodies.values().next().unwrap().proof;
        assert!(!proof.loop_closures.is_empty());
        assert!(proof.events.iter().any(|event| matches!(
            event.witness,
            GuardedWitness::Flow(EvolvingFlowEvent::CycleClosed { .. })
        )));
    }

    #[test]
    fn independent_scalar_sequence_result_keeps_its_recorded_finalization() {
        let result = draft(
            "struct Bytes{data:[u8];new(){}}fn make()Bytes{let value=Bytes::new();return value;}fn main(){let value=make();value.data.push(1);}",
        );
        assert_eq!(result.bodies.len(), 3);
        assert!(result.bodies.values().any(|body| body.proof.events.iter().any(|event| matches!(&event.witness, GuardedWitness::Action(action) if action.kind == ActionKind::Destroy))));
    }

    #[test]
    fn declared_output_binding_keeps_all_original_construction_witnesses() {
        let result = draft(
            "fn make(flag:bool)i64{if flag{return 1;}return 2;}fn main()i64{let x=make(true);return x;}",
        );
        let caller = result
            .bodies
            .values()
            .find(|body| !body.proof.calls.is_empty())
            .unwrap();
        let call = &caller.proof.calls[0];
        let callee = &result.bodies[&call.key];
        let binding = CallProofBinding::record(&caller.proof, 0, &callee.effects).unwrap();
        let linked = binding
            .resolve(
                &caller.proof,
                &callee.proof,
                &callee.effects,
                &result.identities,
            )
            .unwrap();
        assert_eq!(linked.callee_results.len(), 2);
        assert_eq!(linked.output_regions.len(), 2);
        assert!(
            linked
                .output_regions
                .iter()
                .all(|region| !region.actuals.is_empty())
        );
        assert!(linked.output_regions.iter().all(|region| matches!(&region.origin, OutputOrigin::Constructed { source, .. } if source.body == callee.effects.key && source.node != call.source.node)));
    }

    #[test]
    fn mutation_producer_installs_only_its_completed_successful_resource() {
        let mut program = super::super::super::integration_tests::typed(
            "fn make()i64{return 42;}fn main()i64{return make();}",
        );
        OwnershipAnalyzer::new().resolve(&mut program).unwrap();
        let info = program.ownership().unwrap();
        assert!(info.is_complete());
        assert_eq!(info.declared_calls.as_ref().unwrap().len(), 1);
        assert!(info.bodies().all(|body| body.proof.contract_frontier));
        assert!(
            info.effects()
                .contracts
                .values()
                .all(|contract| contract.body_validations == 1)
        );
    }

    #[test]
    fn memory_consumes_the_saved_mutation_result_without_revalidation() {
        let mut program = Program::new(super::super::super::integration_tests::parsed(
            "fn make()i64{return 42;}fn main()i64{return make();}",
        ));
        program.set_target(crate::program::Target {
            os: crate::program::OperatingSystem::Linux,
            arch: crate::program::Architecture::X86_64,
        });
        crate::resolver::Resolver::new()
            .resolve(&mut program)
            .unwrap();
        crate::type_analysis::TypeAnalyzer::new()
            .resolve(&mut program)
            .unwrap();
        OwnershipAnalyzer::new().resolve(&mut program).unwrap();
        crate::memory::MemoryPlanner::new()
            .plan(&mut program)
            .unwrap();
        assert!(program.memory().is_some());
    }

    #[test]
    fn a_returned_field_leaves_only_its_exact_input_component_acquired() {
        draft(
            "struct Pair{a:i64;b:i64;new(){self.a=1;self.b=2;}}fn first(value:Pair)i64 #(return:value.a){return value.a;}fn main(){let value=Pair::new();let out=first(value);}",
        );
    }

    #[test]
    fn returning_a_scalar_constant_materializes_owned_storage() {
        let result = draft(
            "fn size()usize{return u64::SIZE;}fn keep(value:retain usize){}fn main(){keep(size());}",
        );
        assert!(
            result
                .bodies
                .values()
                .any(|body| !body.proof.materialized_constants.is_empty())
        );
    }

    #[test]
    fn a_read_constant_input_produces_an_owned_scalar_result() {
        let mut program = super::super::super::integration_tests::typed(
            "fn identity(value:read usize)usize #(return:value){return value;}fn keep(value:retain usize){}fn main(){keep(identity(u64::SIZE));}",
        );
        OwnershipAnalyzer::new().resolve(&mut program).unwrap();
        assert!(
            program
                .ownership()
                .unwrap()
                .bodies()
                .any(|body| !body.proof.materialized_constants.is_empty())
        );
    }

    #[test]
    fn a_uniquely_typed_contained_source_preserves_its_real_input_storage() {
        let mut program = super::super::super::integration_tests::typed(
            "struct Data{new(){}}struct Item{value:Data;new(value:retain Data)#(return:value){self.value=value;}}fn main(){let n=Data::new();let item=Item::new(n);let again:=item.value;}",
        );
        OwnershipAnalyzer::new().resolve(&mut program).unwrap();
        let info = program.ownership().unwrap();
        assert!(info.declared_calls.as_ref().unwrap().iter().any(|binding| {
            binding.output_regions.iter().any(|output| {
                !output.path.is_empty()
                    && matches!(output.origin, OutputOrigin::Input(_))
                    && !output.actuals.is_empty()
            })
        }));
    }

    #[test]
    fn temporary_source_requirements_survive_an_indirect_call() {
        let mut program = super::super::super::integration_tests::typed(
            "fn inner(value:read usize){let alias:=value;}fn outer(value:read usize){inner(value);}fn main(){outer(u64::SIZE);}",
        );
        let errors = OwnershipAnalyzer::new().resolve(&mut program).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.error, ValidationError::ConstantAssignment(_))),
            "{errors:?}"
        );
        assert!(program.ownership().is_none());
    }

    #[test]
    fn a_mutable_ancestor_cannot_validate_an_old_frozen_component_receiver() {
        let mut program = Program::new(super::super::super::integration_tests::parsed(
            "struct Child{data:[u8];new(){}}struct Parent{child:Child;new(){self.child=Child::new();}}fn replace(parent:Parent)usize{parent.child=Child::new();return 0;}fn main(){let parent=Parent::new();let invalid=parent.child.data[replace(parent)];}",
        ));
        program.set_target(crate::program::Target {
            os: crate::program::OperatingSystem::Linux,
            arch: crate::program::Architecture::X86_64,
        });
        crate::resolver::Resolver::new()
            .resolve(&mut program)
            .unwrap();
        crate::type_analysis::TypeAnalyzer::new()
            .resolve(&mut program)
            .unwrap();
        assert!(OwnershipAnalyzer::new().resolve(&mut program).is_err());
        assert!(program.ownership().is_none());
    }

    #[test]
    fn local_read_restrictions_cannot_escape_an_independent_declared_result() {
        let mut program = super::super::super::integration_tests::typed(
            "struct Item{new(){}}fn make()Item{let item=Item::new();with(read item){return item;}}fn main(){make();}",
        );
        let errors = OwnershipAnalyzer::new().resolve(&mut program).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.error, ValidationError::ReadOnly(_)))
        );
        assert!(program.ownership().is_none());
    }

    #[test]
    fn recursive_publication_requires_a_closed_induction_and_preserves_bottom() {
        let mut program = super::super::super::integration_tests::typed(
            "fn recur(){recur();}fn main(){recur();}",
        );
        OwnershipAnalyzer::new().resolve(&mut program).unwrap();
        let info = program.ownership().unwrap();
        let contract = info
            .effects()
            .iter()
            .filter_map(|code| info.effects().contract(&code.key))
            .find(|c| c.recursive)
            .unwrap();
        assert!(contract.fixed_point.as_ref().unwrap().is_closed());
        let model = contract.equation_model.as_ref().unwrap();
        assert!(
            model.hypotheses[&model.program.key]
                .proof
                .events
                .iter()
                .any(|e| matches!(
                    e.witness,
                    GuardedWitness::Flow(EvolvingFlowEvent::ContractBottom { .. })
                ))
        );
        assert!(info.bodies().all(|body| body.proof.root_returns.is_empty()));
    }

    #[test]
    fn membership_supports_same_typed_fields_without_choosing_their_locations() {
        let mut program = super::super::super::integration_tests::typed(
            "struct Item{new(){}}struct Pair{left:Item;right:Item;new(item:retain Item)#(return:item){self.left=item;self.right=Item::new();}}fn main(){let item=Item::new();let pair=Pair::new(item);let again:=pair.left;}",
        );
        OwnershipAnalyzer::new().resolve(&mut program).unwrap();
        let info = program.ownership().unwrap();
        assert!(
            info.bodies()
                .any(|body| body.proof.resources.memberships.resource_count() != 0)
        );
        assert!(info.declared_calls.as_ref().unwrap().iter().any(|binding| {
            binding.output_regions.iter().any(|region| {
                !region.path.is_empty()
                    && matches!(region.origin, OutputOrigin::Input(_))
                    && !region.actuals.is_empty()
            })
        }));
    }

    #[test]
    fn joint_memberships_do_not_assign_same_typed_inputs_to_tuple_positions() {
        let mut program = super::super::super::integration_tests::typed(
            "struct Item{new(){}}fn pair(a:Item,b:Item)(Item,Item)#(return:(a,b)){return (b,a);}fn main(){let a=Item::new();let b=Item::new();{let result=pair(a,b);}let x:=a;let y:=b;}",
        );
        OwnershipAnalyzer::new().resolve(&mut program).unwrap();
        assert!(program.ownership().unwrap().is_complete());
    }
}
