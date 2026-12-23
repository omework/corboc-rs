//! Normal-pipeline regressions for evolving ownership resources. These do not
//! select a private runner or rebuild ownership resources in a later stage.
use corboc_rs::{ownership::*, *};
fn prepared(source: &str) -> Program {
    let mut grammar = grammar::Parser::new(include_str!("../src/corbo.ebnf"));
    grammar.parse().unwrap();
    let mut source = cst::consumer::Source::new(source);
    let cst = cst::consumer::Parser::new(grammar.grammar, &mut source)
        .parse()
        .unwrap();
    let mut program = Program::new(ast::Builder::new().source_file(&cst).unwrap());
    program.set_target(program::Target {
        os: program::OperatingSystem::Linux,
        arch: program::Architecture::X86_64,
    });
    resolver::Resolver::new().resolve(&mut program).unwrap();
    type_analysis::TypeAnalyzer::new()
        .resolve(&mut program)
        .unwrap();
    program
}
fn checked(source: &str) -> Program {
    let mut program = prepared(source);
    OwnershipAnalyzer::new().resolve(&mut program).unwrap();
    program
}
fn body<'a>(program: &'a Program, name: &str) -> &'a GuardedBodyProof {
    &program
        .ownership()
        .unwrap()
        .bodies()
        .find(|body| {
            program
                .node(body.effects.key.declaration)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::FunctionDefinition>()
                .is_some_and(|f| f.header.name.text == name)
        })
        .unwrap()
        .proof
}
#[test]
fn acyclic_bodies_are_checked_once_and_keep_all_four_call_bindings() {
    let program = checked(
        "fn root(flag:bool,value:i64)i64 #(return:value){if flag{return left(value);}return right(value);}\n\
         fn right(value:i64)i64 #(return:value){return leaf(value);}\n\
         fn left(value:i64)i64 #(return:value){return leaf(value);}\n\
         fn leaf(value:i64)i64 #(return: value) {return value;}",
    );
    let ownership = program.ownership().unwrap();
    for saved in ownership.bodies() {
        let contract = ownership.effects().contract(&saved.effects.key).unwrap();
        assert!(contract.proved);
        assert_eq!(contract.body_validations, 1);
        assert!(std::sync::Arc::ptr_eq(
            &saved.proof,
            contract.guarded_model.as_ref().unwrap()
        ));
    }
    assert_eq!(body(&program, "root").root_returns.len(), 2);
    assert_eq!(body(&program, "leaf").root_returns.len(), 1);
    // Each body records only its own invocations. Both calls to leaf
    // must bind independently to its single validated proof.
    assert_eq!(body(&program, "root").calls.len(), 2);
    assert_eq!(ownership.call_bindings().count(), 4);
    for caller in ["left", "right"] {
        let local = body(&program, caller);
        assert_eq!(local.calls.len(), 1);
        assert!(
            ownership
                .call_bindings()
                .any(|binding| binding.call.caller == local.key
                    && binding.call.callee == body(&program, "leaf").key)
        );
    }
}

#[test]
fn recursive_contract_rounds_do_not_recheck_independent_or_downstream_bodies() {
    let program = checked(
        "fn outside(flag:bool,value:i64)i64 #(return:value){return first(flag,value);}\n\
         fn first(flag:bool,value:i64)i64 #(return: value) {if flag{return value;}return second(flag,value);}\n\
         fn second(flag:bool,value:i64)i64 #(return:value){return first(flag,value);}\n\
         fn independent(){}",
    );
    let ownership = program.ownership().unwrap();
    for name in ["outside", "independent"] {
        let proof = body(&program, name);
        let contract = ownership.effects().contract(&proof.key).unwrap();
        assert_eq!(contract.body_validations, 1);
        assert!(!contract.recursive);
    }
    for name in ["first", "second"] {
        let proof = body(&program, name);
        let contract = ownership.effects().contract(&proof.key).unwrap();
        assert!(contract.recursive);
        assert!(contract.body_validations > 1);
        assert!(contract.fixed_point.as_ref().unwrap().is_closed());
    }
}

#[test]
fn simple_state_functions_share_body_proofs_and_preserve_conditional_input_origins() {
    let program = checked(
        "struct Data{value:i64;new(){self.value=1;}}\n\
         fn observe(value:read Data){}\n\
         fn carry(value:Data)Data #(return: value) {return value;}\n\
         fn choose(flag:bool,a:Data,b:Data)Data #(return: a | b) {if flag{return a;}return b;}\n\
         fn run(flag:bool){let a=Data::new();let b=Data::new();\
           {let selected=choose(flag,a,b);{let forwarded=carry(selected);observe(forwarded);}}\
           observe(a);observe(b);}",
    );
    let ownership = program.ownership().unwrap();
    let carry = body(&program, "carry");
    let summary = ownership
        .effects()
        .contract(&carry.key)
        .unwrap()
        .state_function
        .as_ref()
        .unwrap();
    assert_eq!(
        summary.function().parameters,
        vec![ParameterExit::CarriedByResult]
    );
    assert_eq!(summary.function().result_parameter, Some(0));
    assert_eq!(summary.proof().key, carry.key);
    let run = body(&program, "run");
    let call = run.calls.iter().find(|call| call.key == carry.key).unwrap();
    assert!(call.declared_signature);
    let binding = ownership
        .call_bindings()
        .find(|binding| binding.call.caller == run.key && binding.call.callee == carry.key)
        .unwrap();
    assert_eq!(binding.callee_namespace, carry.identity_namespace);
    assert_eq!(binding.callee_results.len(), 1);
    assert_eq!(binding.call.results.len(), 2);
    let saved_body = ownership.body(&carry.key).unwrap();
    assert!(std::sync::Arc::ptr_eq(summary.proof(), &saved_body.proof));
    let GuardedWitness::CallEnter { inputs, .. } = &run.events[call.entry].witness else {
        panic!("missing call entry")
    };
    // choose permits a, b and an independent result. The contract of
    // carry then permits forwarding the selected value or a fresh result.
    assert_eq!(inputs[0].len(), 3);
    assert_eq!(call.returns.len(), 2);
    let forwarded = &binding
        .output_regions
        .iter()
        .find(|region| region.path.is_empty() && matches!(region.origin, OutputOrigin::Input(_)))
        .unwrap()
        .actuals;
    assert_eq!(forwarded.len(), 3);
    for (index, (when, _)) in inputs[0].iter().enumerate() {
        for (other, _) in &inputs[0][..index] {
            assert!(!run.resources.guards.compatible(*when, *other).unwrap());
        }
    }
    assert!(
        ownership
            .effects()
            .contract(&body(&program, "choose").key)
            .unwrap()
            .state_function
            .is_none()
    );
}

#[test]
fn simple_state_functions_preserve_constant_operands_and_reject_read_and_consumption_misuse() {
    let program = checked(
        "const VALUE:i64=42;fn carry(value:i64)i64 #(return: value) {return value;}fn run()i64{return carry(VALUE);}",
    );
    let proof = body(&program, "run");
    let call = &proof.calls[0];
    assert!(call.declared_signature);
    let binding = program
        .ownership()
        .unwrap()
        .call_bindings()
        .find(|b| b.call.caller == proof.key && b.call.callee == call.key)
        .unwrap();
    let BoundValue::Constant(original) = binding.input_regions[0].actuals[0].value else {
        panic!("lost constant input")
    };
    assert!(
        proof
            .materialized_constants
            .values()
            .any(|&c| c == original)
    );
    assert!(
        call.returns
            .iter()
            .any(|&event| matches!(&proof.events[event].witness,
        GuardedWitness::Return { output, positions, .. } if !positions.is_empty()
            && matches!(output.as_slice(), [(_, Operand::Owned(_))])))
    );
    for source in [
        "struct Data{value:i64;new(){self.value=1;}}fn observe(value:read Data){}fn carry(value:Data)Data #(return: value) {return value;}fn run(){let a=Data::new();let held=carry(a);observe(a);}",
        "struct Data{value:i64;new(){self.value=1;}}fn carry(value:read Data)Data #(return: value) {return value;}fn run(){let a=Data::new();let held=carry(a);held.value=2;}",
        "struct Data{value:i64;new(){self.value=1;}}fn consume(value:retain Data){}fn observe(value:read Data){}fn run(){let a=Data::new();consume(a);observe(a);}",
        "const TEXT:str=\"hello\";fn carry(value:str)str #(return: value) {return value;}fn run(){let a=carry(TEXT);}",
        "struct Data{value:i64;new(){self.value=1;}fn clean(self){self.value+=1;}}fn consume(value:retain read Data){}fn run(){let a=Data::new();consume(a);}",
    ] {
        let mut program = prepared(source);
        assert!(
            OwnershipAnalyzer::new().resolve(&mut program).is_err(),
            "accepted invalid source: {source}"
        );
        assert!(program.ownership().is_none());
    }
}

#[test]
fn simple_retained_state_function_finalizes_contained_loans_before_destroying_the_wrapper() {
    let program = checked(
        "enum Held{Value(i64),Empty}\n\
         fn consume(value:retain Held){}\n\
         fn run(){let source=7;{let held=Held::Value(source);consume(held);}source=8;}",
    );
    let proof = body(&program, "run");
    let consume = body(&program, "consume");
    let call = proof
        .calls
        .iter()
        .find(|call| call.key == consume.key)
        .unwrap();
    assert!(call.declared_signature);
    let summary = program
        .ownership()
        .unwrap()
        .effects()
        .contract(&consume.key)
        .unwrap()
        .state_function
        .as_ref()
        .unwrap();
    assert_eq!(summary.function().parameters, vec![ParameterExit::Retained]);
    assert!(proof.events.iter().any(|event| matches!(&event.witness, GuardedWitness::Action(action) if action.kind == ActionKind::Restore && !action.related.is_empty())));
}

#[test]
fn simple_state_functions_transport_existing_narrowed_bounds_without_overwriting_them() {
    let program = checked(
        "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}\n\
         fn carry(data:[u8])[u8] #(return: data) {return data;}fn observe(data:read [u8]){}\n\
         fn run(){let bytes=Bytes::new();bytes.data.push(1);bytes.data.push(2);\
           {let view=bytes.data[1..2];{let output=carry(view);observe(output);}}\
           bytes.data[0]=3;}",
    );
    let proof = body(&program, "run");
    let carry = body(&program, "carry");
    let call = proof
        .calls
        .iter()
        .find(|call| call.key == carry.key)
        .unwrap();
    assert!(call.declared_signature);
    assert_eq!(call.returns.len(), 2);
    let returned = &proof.events[call.returns[0]];
    let GuardedWitness::Return {
        when, positions, ..
    } = &returned.witness
    else {
        panic!("missing return")
    };
    assert!(!positions.is_empty());
    for (guard, position) in positions {
        for (under, bounds) in proof
            .resources
            .bounds
            .at(&proof.resources.guards, position, returned.point, *when)
            .unwrap()
        {
            if proof
                .resources
                .guards
                .all_compatible(&[*guard, under, *when])
                .unwrap()
            {
                assert!(bounds.derived);
                assert_eq!(
                    bounds.bounds,
                    AddressExtent {
                        start: 1,
                        end: Some(2)
                    }
                );
            }
        }
    }
}
#[test]
fn expanded_numeric_guards_cannot_narrow_declared_sources_before_restitution() {
    let source =
        include_str!("../docs/reproducers/ownership-canbe/expanded-guards-return-contracts.crb");
    let mut invalid = prepared(source);
    let errors = OwnershipAnalyzer::new().resolve(&mut invalid).unwrap_err();
    assert!(errors.iter().any(|e| {
        matches!(e.error, ValidationError::Inactive(_))
            && e.span
                .is_some_and(|span| matches!(&source[span.start..span.end], "a.value" | "b.value"))
    }));
    assert!(invalid.ownership().is_none());

    // Keep the mutations and the four numeric checks after restitution.
    let permitted = source
        .lines()
        .filter(|line| !line.contains("let available="))
        .collect::<Vec<_>>()
        .join("\n");
    let program = checked(&permitted);
    assert!(program.ownership().unwrap().is_complete());
    let proof = body(&program, "scenario");
    assert!(proof.resources.guards.is_true(proof.continuing).unwrap());
    assert!(!proof.root_returns.is_empty());
}
#[test]
fn normal_flow_keeps_twelve_independent_call_relationships_without_worlds() {
    let mut source = String::from(
        "fn choose(flag:bool,a:i64,b:i64)i64 #(return: a | b) {if flag{return a;}return b;}fn run(",
    );
    for i in 0..12 {
        if i != 0 {
            source.push(',');
        }
        source.push_str(&format!("flag{i}:bool"));
    }
    source.push_str("){");
    for i in 0..12 {
        source.push_str(&format!(
            "let a{i}=1;let b{i}=2;let result{i}=choose(flag{i},a{i},b{i});"
        ));
    }
    source.push('}');
    let p = checked(&source);
    let proof = body(&p, "run");
    let guards = &proof.resources.guards;
    assert!(guards.is_true(proof.continuing).unwrap());
    assert_eq!(proof.calls.len(), 12);
    assert_eq!(proof.root_returns.len(), 1);
    assert!(proof.visited < 512);
    assert!(proof.steps.len() < 512);
    for call in &proof.calls {
        assert_eq!(call.returns.len(), 3); // a, b, independent
        let binding = p
            .ownership()
            .unwrap()
            .call_bindings()
            .find(|b| b.call.caller == proof.key && b.call.activation == call.activation)
            .unwrap();
        assert_eq!(binding.callee_results.len(), 2);
        assert!(guards.is_true(call.end.unwrap().0).unwrap());
        let outcomes = call
            .returns
            .iter()
            .map(|&i| match &proof.events[i].witness {
                GuardedWitness::Return { when, .. } => *when,
                _ => panic!("missing call return"),
            })
            .collect::<Vec<_>>();
        for (index, &when) in outcomes.iter().enumerate() {
            for &other in &outcomes[..index] {
                assert!(!guards.compatible(when, other).unwrap());
            }
        }
        assert!(guards.all_imply_any(&[guards.truth()], &outcomes).unwrap());
    }
}

#[test]
fn one_declared_result_keeps_both_independent_construction_witnesses() {
    let program = checked(
        "fn choose(flag:bool)i64{if flag{return 11;}return 22;}fn run(flag:bool)i64{return choose(flag);}",
    );
    let caller = body(&program, "run");
    let callee = body(&program, "choose");
    let link = program
        .ownership()
        .unwrap()
        .call_bindings()
        .find(|b| b.call.caller == caller.key && b.call.callee == callee.key)
        .unwrap();
    assert_eq!(link.call.results.len(), 1);
    assert_eq!(link.callee_results.len(), 2);
    assert_eq!(callee.root_returns.len(), 2);
    let mut origins = vec![];
    for exit in &link.callee_results {
        let binding = link
            .output_regions
            .iter()
            .find(|r| r.callee_event == *exit && r.path.is_empty())
            .unwrap();
        assert!(matches!(binding.origin, OutputOrigin::Constructed { .. }));
        assert!(
            binding
                .actuals
                .iter()
                .any(|(event, _)| event == &link.call.results[0])
        );
        origins.push(&binding.origin);
    }
    assert_ne!(origins[0], origins[1]);
}

#[test]
fn physical_interference_preserves_exclusive_return_constructions() {
    let mut p = checked(
        "fn choose(flag:bool)i64{if flag{return 11;}return 22;}fn run(flag:bool)i64{return choose(flag);}",
    );
    memory::MemoryPlanner::new().plan(&mut p).unwrap();
    let proof = body(&p, "run");
    let callee = body(&p, "choose");
    let caller = p.memory().unwrap().body(&proof.key).unwrap();
    let [call] = caller.calls.as_slice() else {
        panic!("expected one call")
    };
    assert_eq!(call.callee, callee.key);
    let row = proof
        .steps
        .iter()
        .find(|s| {
            s.calls.is_empty() && (s.block, s.instruction) == (call.point.0, Some(call.point.1))
        })
        .unwrap();
    assert!(
        proof
            .storage
            .is_initialized(call.output.unwrap(), row.endings[0].1)
    );

    let plan = p.memory().unwrap().body(&callee.key).unwrap();
    let [a, b] = plan.candidates.as_slice() else {
        panic!("expected both physical construction witnesses");
    };
    assert_ne!(a.value, b.value);
    assert_eq!(a.storage, b.storage);
    assert_eq!(a.storage.base, memory::StorageBase::Result);
    for candidate in [a, b] {
        assert_eq!(candidate.exits.len(), 1);
        let (_, point, value) = plan.returns[candidate.exits[0]];
        assert_eq!(value, Some(candidate.value));
        assert!(plan.storage.is_live(point, candidate.value));
    }
    for observation in &callee.resources.points {
        assert!(
            !callee
                .storage
                .coexist(a.value, b.value, observation.id, true)
        );
    }
    assert_eq!(body(&p, "choose").root_returns.len(), 2);
}

#[test]
fn a_cycle_requires_a_complete_resource_equation_and_keeps_its_incoming_edges() {
    let p = checked("fn run(){loop{let a=1;continue;}}");
    let proof = body(&p, "run");
    assert!(proof.root_returns.is_empty());
    assert!(!proof.loop_closures.is_empty());
    for closure in &proof.loop_closures {
        assert!(closure.equation.checked_fields > 0);
        assert!(!closure.incoming.is_empty());
        assert_ne!(closure.equation.entry, closure.equation.reentry);
        assert!(
            proof
                .resources
                .points
                .iter()
                .any(|point| point.id == closure.equation.entry)
        );
        assert!(
            proof
                .resources
                .points
                .iter()
                .any(|point| point.id == closure.equation.reentry)
        );
    }
}

#[test]
fn a_loop_cannot_hide_a_consumed_input_on_its_second_iteration() {
    let mut p = prepared(
        "struct Data{value:i64;new(){self.value=1;}}fn run(){let a=Data::new();loop{let b=a;}}",
    );
    let errors = OwnershipAnalyzer::new().resolve(&mut p).unwrap_err();
    assert!(
        errors.iter().any(|e| matches!(
            e.error,
            ValidationError::Inactive(_) | ValidationError::Unavailable(_)
        )),
        "{errors:?}"
    );
    assert!(p.ownership().is_none());
}
#[test]
fn a_nonreturning_callee_settles_proof_contexts_without_a_fake_return() {
    let p = checked("fn spin(){loop{}}fn run(){spin();}");
    let proof = body(&p, "run");
    assert!(proof.root_returns.is_empty());
    assert!(proof.resources.guards.is_false(proof.continuing).unwrap());
    assert!(proof.calls.iter().any(|call| call.returns.is_empty()));
    let spin = body(&p, "spin");
    assert!(!spin.loop_closures.is_empty());
    assert!(
        p.ownership()
            .unwrap()
            .call_bindings()
            .any(|binding| binding.call.caller == proof.key
                && binding.call.callee == spin.key
                && binding.callee_namespace == spin.identity_namespace)
    );
}

#[test]
fn loop_scoped_scalar_selections_leave_no_live_restitution_or_metadata() {
    let p = checked(
        "fn inspect(data:[u8],i:usize){while i<3 {let copy=data[i];i+=1;}let whole:=data;}",
    );
    let proof = body(&p, "inspect");
    assert!(!proof.loop_closures.is_empty());
    assert!(!proof.root_returns.is_empty());
}

const ROTATING_FIELDS: &str = "struct Data{value:i64;new(){self.value=1;}}struct Box{child:Data;}fn identity(value:Data)Data #(return: value) {return value;}";
#[test]
fn loop_replacement_cannot_install_a_temporary_return_in_a_field() {
    let source = format!(
        "{ROTATING_FIELDS}fn rotate(flag:bool,n:i64,slot:Box,a:Data,b:Data){{while n>0{{if flag{{slot.child=identity(a);flag=false;}}else{{slot.child=identity(b);flag=true;}}n-=1;}}if flag{{let free=a.value;}}else{{let free=b.value;}}}}"
    );
    let mut p = prepared(&source);
    let errors = OwnershipAnalyzer::new().resolve(&mut p).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| matches!(e.error, ValidationError::FieldRestitution(_)))
    );
    assert!(p.ownership().is_none());
}
#[test]
fn a_saved_flag_cannot_justify_access_after_the_loop_changes_the_acquisition() {
    let source = format!(
        "{ROTATING_FIELDS}fn rotate(flag:bool,n:i64,a:Data,b:Data){{let slot=Data::new();let saved=flag;while n>0{{if flag{{slot=identity(a);flag=false;}}else{{slot=identity(b);flag=true;}}n-=1;}}if saved{{let invalid=a.value;}}}}"
    );
    let allowed = source.replace(
        "if saved{let invalid=a.value;}",
        "if flag{let free=a.value;}else{let free=b.value;}",
    );
    let checked = checked(&allowed);
    assert!(!body(&checked, "rotate").loop_closures.is_empty());

    let mut p = prepared(&source);
    let errors = OwnershipAnalyzer::new().resolve(&mut p).unwrap_err();
    assert!(
        errors.iter().any(|e| matches!(
            e.error,
            ValidationError::Inactive(_) | ValidationError::Unavailable(_)
        )),
        "{errors:?}"
    );
    assert!(p.ownership().is_none());
}

#[test]
fn a_loop_can_replace_a_root_binding_without_equating_two_live_payloads() {
    let p = checked(
        "struct Data{value:i64;new(){self.value=1;}}fn run(n:i64){let current=Data::new();while n>0{current=Data::new();n-=1;}}",
    );
    let proof = body(&p, "run");
    assert!(proof.loop_closures.iter().any(|c| {
        c.equation
            .relation
            .as_ref()
            .is_some_and(|r| !r.owners.is_empty())
    }));
}

#[test]
fn a_saved_index_target_survives_rhs_calls_and_their_argument_settlement() {
    checked(
        "fn digit(value:u8)u8{if value<10{return value+48;}return value-10+97;}fn encode(input:read [u8],output:[u8],index:usize){output[2*index]=digit(input[index] >> 4);output[2*index+1]=digit(input[index] & 15);}",
    );
}

#[test]
fn native_call_requirements_preserve_inherited_read_at_the_executed_boundary() {
    let mut invalid = prepared(
        "fn native(value:i64){unchecked{@c++{(void)${value};}}}fn run(value:read i64){native(value);}",
    );
    assert!(OwnershipAnalyzer::new().resolve(&mut invalid).is_err());
    assert!(invalid.ownership().is_none());
    checked(
        "fn native(value:read i64){unchecked{@c++{(void)${value};}}}fn run(value:read i64){native(value);}",
    );
    checked(
        "fn native(flag:bool,value:i64){if flag{unchecked{@c++{(void)${value};}}}}fn run(value:read i64){native(false,value);}",
    );
}

#[test]
fn nested_partial_descriptors_keep_disjoint_live_storage() {
    let mut p = checked(
        "struct Pair{a:i64;b:i64;new(){self.a=1;self.b=2;}}struct Data{left:Pair;right:Pair;new(){self.left=Pair::new();self.right=Pair::new();}}fn update(data:Data{left.a,right.a}){data.left.a=4;data.right.a=5;}fn main()i64{let data=Data::new();update(data);with(read data{left.b}){let n=data.left.b;}let result=data.left.a+data.right.a;return result;}",
    );
    let key = p
        .ownership()
        .unwrap()
        .bodies()
        .find(|b| b.effects.key == body(&p, "main").key)
        .unwrap()
        .effects
        .key
        .clone();
    memory::MemoryPlanner::new().plan(&mut p).unwrap();
    let proof = body(&p, "main");
    let plan = p.memory().unwrap().body(&key).unwrap();
    let (row, descriptors) = proof
        .steps
        .iter()
        .filter(|row| row.calls.is_empty())
        .find_map(|row| {
            let Some(ProofOperation::Instruction(LocatedInstruction {
                instruction:
                    FlowInstruction::Bind {
                        slot,
                        value: ValueInit::View { .. },
                        ..
                    }
                    | FlowInstruction::Rebind {
                        slot,
                        value: ValueInit::View { .. },
                        ..
                    },
                ..
            })) = &row.operation
            else {
                return None;
            };
            let (when, point) = row.endings[0];
            let namespace = proof
                .resources
                .points
                .iter()
                .find(|p| p.id == row.before)
                .unwrap()
                .namespace;
            let descriptors = proof
                .resources
                .descendants_at(namespace, &Place::whole(*slot), point, when)
                .unwrap()
                .into_iter()
                .filter(|v| {
                    v.value.0.len() == 1
                        && matches!(
                            p.types().get(plan.value_types[&v.value.2]),
                            Some(types::Type::Partial { .. })
                        )
                })
                .map(|v| v.value.2)
                .collect::<Vec<_>>();
            (descriptors.len() == 2).then_some((row, descriptors))
        })
        .unwrap();
    assert_ne!(descriptors[0], descriptors[1]);
    assert!(
        proof
            .storage
            .coexist(descriptors[0], descriptors[1], row.endings[0].1, true)
    );
    let plan = p.memory().unwrap().body(&key).unwrap();
    assert_ne!(plan.place(descriptors[0]), plan.place(descriptors[1]));
}

#[test]
fn recursive_contracts_publish_correlated_origins_and_a_discharged_equation() {
    let p = checked(
        "fn choose(flag:bool,a:str,b:str)str #(return: a | b) {if flag{return a;}return choose(true,b,a);}fn run(flag:bool){let a=\"a\";let b=\"b\";{let result=choose(flag,a,b);}let restored:=a;}",
    );
    let info = p.ownership().unwrap();
    let contract = info.effects().contract(&body(&p, "choose").key).unwrap();
    let closed = contract.fixed_point.as_ref().unwrap();
    assert!(closed.is_closed());
    assert!(contract.return_sites().len() >= 2);
    assert!(
        closed
            .fields
            .iter()
            .any(|field| field.contains("predecessor"))
    );
    let proof = body(&p, "run");
    let cycle = body(&p, "choose");
    assert!(
        info.call_bindings()
            .any(|binding| binding.call.caller == proof.key
                && binding.call.callee == cycle.key
                && binding.callee_namespace == cycle.identity_namespace)
    );
    assert!(!cycle.models.is_empty());
    assert!(cycle.events.iter().any(|e| matches!(
        e.witness,
        GuardedWitness::Flow(EvolvingFlowEvent::ContractApplied { .. })
    )));
    assert!(
        proof
            .all_regional_actions()
            .any(|(_, a)| a.kind == ActionKind::Restore)
    );
}

#[test]
fn recursive_payload_modes_survive_returns_without_becoming_definitive() {
    let p = checked(
        "struct Item{value:i64;new(){self.value=1;}}enum Box{Value(Item),Empty}fn recur(again:bool,box:Box)Box #(return: box) {if again{return recur(false,box);}return box;}fn run(){let item=Item::new();{let box=Box::Value(item);{let result=recur(true,box);}}let restored:=item;}",
    );
    let proof = body(&p, "recur");
    assert!(!proof.entry.input_modes.is_empty());
    let contract = p
        .ownership()
        .unwrap()
        .effects()
        .contract(&proof.key)
        .unwrap();
    let closed = contract.fixed_point.as_ref().unwrap();
    assert!(closed.is_closed());
    assert!(
        closed
            .fields
            .iter()
            .any(|f| f.contains("predecessor:Input"))
    );
    assert!(!closed.requirements.is_empty());
    assert!(
        body(&p, "run")
            .all_regional_actions()
            .any(|(_, a)| a.kind == ActionKind::Restore)
    );
}

#[test]
fn nonreturning_mutual_contracts_keep_prefix_restrictions_and_no_fake_cleanup() {
    let p = checked("fn first(value:i64){second(value);}fn second(value:i64){first(value);}");
    for name in ["first", "second"] {
        let proof = body(&p, name);
        assert!(proof.root_returns.is_empty());
        let contract = p
            .ownership()
            .unwrap()
            .effects()
            .contract(&proof.key)
            .unwrap();
        assert!(contract.fixed_point.as_ref().unwrap().is_closed());
        let bottom = proof
            .events
            .iter()
            .position(|event| {
                matches!(
                    event.witness,
                    GuardedWitness::Flow(EvolvingFlowEvent::ContractBottom { .. })
                )
            })
            .unwrap();
        assert!(
            !proof.events[bottom + 1..]
                .iter()
                .any(|event| match &event.witness {
                    GuardedWitness::Action(action) =>
                        matches!(action.kind, ActionKind::Destroy | ActionKind::Release)
                            && !proof.resources.guards.is_false(action.when).unwrap(),
                    _ => false,
                })
        );
    }
    let mut invalid = prepared(
        "fn first(value:i64){second(value);}fn second(value:i64){value=2;first(value);}fn run(value:read i64){first(value);}",
    );
    assert!(OwnershipAnalyzer::new().resolve(&mut invalid).is_err());
    assert!(invalid.ownership().is_none());
}

#[test]
fn a_recursive_retain_contract_requires_a_definitive_root_and_preserves_payload_debts() {
    let source = "enum Item{Value(i64),Empty}fn recur(again:bool,item:retain Item)Item #(return: item) {if again{return recur(false,item);}return item;}fn run(){let counter=0;{let item=Item::Value(counter);let result=recur(true,item);let held:=result;}let restored:=counter;}";
    let p = checked(source);
    let proof = body(&p, "recur");
    assert!(
        proof
            .entry
            .input_modes
            .keys()
            .all(|input| !input.path.is_empty())
    );
    assert!(!proof.entry.input_modes.is_empty());
    assert!(
        p.ownership()
            .unwrap()
            .effects()
            .contract(&proof.key)
            .unwrap()
            .fixed_point
            .as_ref()
            .unwrap()
            .is_closed()
    );
    let invalid = source.replace(
        "let result=recur(true,item);",
        "let loan:=item;let result=recur(true,loan);",
    );
    let mut invalid = prepared(&invalid);
    let errors = OwnershipAnalyzer::new().resolve(&mut invalid).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| matches!(e.error, ValidationError::ExistingObligation(_))),
        "{errors:?}"
    );
    assert!(invalid.ownership().is_none());
}

#[test]
fn recursive_enum_components_preserve_variant_guards_and_payload_restitution() {
    let p = checked(
        "enum Choice{Some(i64),None}fn recur(again:bool,value:Choice)Choice #(return: value) {if again{return recur(false,value);}return value;}fn run(){let counter=0;{let choice=Choice::Some(counter);let result=recur(true,choice);}let restored:=counter;}",
    );
    let proof = body(&p, "recur");
    let contract = p
        .ownership()
        .unwrap()
        .effects()
        .contract(&proof.key)
        .unwrap();
    let equation = contract.fixed_point.as_ref().unwrap();
    assert!(equation.is_closed());
    assert!(equation.fields.iter().any(|f| f.contains("alternative:")));
    assert!(
        equation
            .fields
            .iter()
            .any(|f| f.contains("predecessor:Input"))
    );
    assert!(
        body(&p, "run")
            .all_regional_actions()
            .any(|(_, a)| a.kind == ActionKind::Restore)
    );
}

#[test]
fn nonreturn_proof_settlement_keeps_live_frontiers_without_fabricating_scope_exits() {
    let mut p =
        checked("fn run(flag:bool,data:read [u8]){{let part:=data[0..0];while flag{continue;}}}");
    let proof = body(&p, "run");
    let key = proof.key.clone();
    let bookkeeping = proof
        .events
        .iter()
        .filter(|event| {
            matches!(
                event.witness,
                GuardedWitness::Flow(EvolvingFlowEvent::Terminated { .. })
            )
        })
        .collect::<Vec<_>>();
    assert!(!bookkeeping.is_empty());
    assert!(
        bookkeeping
            .iter()
            .all(|event| !proof.storage.is_runtime_observation(event.point))
    );
    assert!(proof.loop_closures.iter().all(|closed| {
        proof
            .storage
            .is_runtime_observation(closed.equation.reentry)
    }));
    assert!(
        proof
            .all_regional_actions()
            .all(|(_, action)| proof.storage.is_runtime_observation(action.point))
    );
    memory::MemoryPlanner::new().plan(&mut p).unwrap();
    let plan = p.memory().unwrap().body(&key).unwrap();
    let proof = body(&p, "run");
    assert!(!plan.steps.is_empty());
    for step in &plan.steps {
        let loc = &step.location;
        let row = proof
            .steps
            .iter()
            .filter(|row| {
                let src = &row.source;
                src.body == loc.body
                    && src.block == loc.block
                    && src.instruction == loc.instruction
                    && src.calls == loc.calls
                    && matches!(src.mode, EvolvingFlowMode::Running)
            })
            .nth(loc.visit)
            .unwrap();
        assert!(proof.storage.is_runtime_observation(row.before));
    }
}

#[test]
fn grouped_action_readers_preserve_each_original_guard_and_scope_coordinate() {
    let p = checked("fn run(flag:bool){if flag{let first=1;}else{let second=2;}}");
    let proof = body(&p, "run");
    let actions = proof
        .events
        .iter()
        .enumerate()
        .filter_map(|(i, event)| match &event.witness {
            GuardedWitness::Action(action) if action.kind == ActionKind::Create => {
                Some((i, action))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let (a, b) = actions
        .iter()
        .flat_map(|a| actions.iter().map(move |b| (*a, *b)))
        .find(|((_, a), (_, b))| !proof.resources.guards.compatible(a.when, b.when).unwrap())
        .unwrap();
    // A folded operation's first observation must not mask a later action from
    // another guarded visit. These are real source-produced action witnesses.
    let mut grouped = proof
        .steps
        .iter()
        .find(|step| step.actions.contains(&a.0))
        .unwrap()
        .clone();
    grouped.before = proof.events[a.0].point;
    grouped.actions = vec![a.0, b.0];
    let saved = proof.regional_actions(&grouped);
    assert!(
        saved
            .iter()
            .any(|(_, action)| action.point == proof.events[a.0].point)
    );
    assert!(
        saved
            .iter()
            .any(|(_, action)| action.point == proof.events[b.0].point)
    );
    assert!(
        saved
            .iter()
            .all(|(_, action)| proof.storage.is_runtime_observation(action.point))
    );
}
