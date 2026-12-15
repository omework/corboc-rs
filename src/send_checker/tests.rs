use super::*;

fn file(source: &str) -> ast::SourceFile {
    let mut grammar = crate::grammar::Parser::new(include_str!("../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut source = crate::cst::consumer::Source::new(source);
    let cst = crate::cst::consumer::Parser::new(grammar.grammar, &mut source)
        .parse_production("source_file")
        .unwrap();
    ast::Builder::new().source_file(&cst).unwrap()
}
fn resolved(source: &str) -> Program {
    let mut p = Program::new(file(source));
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    p
}
fn typed(source: &str) -> Program {
    let mut p = resolved(source);
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    p
}
fn rejected(source: &str) -> Vec<crate::type_analysis::TypeAnalysisError> {
    let mut p = resolved(source);
    let original = p.clone();
    let errors = crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap_err();
    assert!(
        errors.iter().any(|e| e.stage == "send contracts"),
        "{errors:?}"
    );
    assert_eq!(p.typing(), original.typing());
    assert!(!p.has_type_resolution());
    errors
}
const LOCAL: &str = "struct Local:!send{}";

#[test]
fn default_send_and_explicit_opt_out_are_saved_with_contracts() {
    let p =
        typed("struct Value{}fn take(value:read send Value){}fn run(value:Value){take(value);}");
    let symbol = p.symbols().lookup(p.root_scope(), "take").unwrap();
    let param = &p.signature(symbol).unwrap().parameters[0];
    assert!(param.contract.read && param.contract.send && !param.contract.retain);
    assert_eq!(
        p.send_types().status(param.ty.type_id().unwrap()),
        Some(&SendStatus::Send)
    );
    assert!(p.send_types().is_complete());
    assert!(p.call_types().resolved().all(|c| c.contracts[0].send));
    let p = typed(&format!("{LOCAL}fn take(value:Local){{}}"));
    let local = p
        .type_of_symbol(p.symbols().lookup(p.root_scope(), "Local").unwrap())
        .unwrap();
    assert!(matches!(
        p.send_types().status(local),
        Some(SendStatus::NotSend { .. })
    ));
    rejected(&format!("{LOCAL}fn take(value:send Local){{}}"));
    rejected(&format!(
        "{LOCAL}#(type:T)fn take(value:send T){{}}fn run(value:Local){{take(value);}}"
    ));
}

#[test]
fn stored_fields_payloads_and_recursive_cycles_propagate_opt_outs() {
    for suffix in [
        "struct Wrap{value:Local;}fn take(value:send Wrap){}",
        "enum Choice{Empty,Value(Local)}fn take(value:send Choice){}",
        "struct First{next:Second;}struct Second{next:First;value:Local;}fn take(value:send First){}",
    ] {
        rejected(&format!("{LOCAL}{suffix}"));
    }
    let p = typed("struct Node{next:Node;}fn take(value:send Node){}");
    assert!(
        p.send_types()
            .checks()
            .all(|c| c.status == SendStatus::Send)
    );
}

#[test]
fn unused_generic_arguments_and_unselected_fields_do_not_block_send() {
    let mut partial_receiver = typed(&format!(
        "{LOCAL}struct Record{{good:i64;bad:Local;fn inspect(self:read send{{good}})i64{{return 1;}}}}fn run(value:Record){{let n=value.inspect();}}"
    ));
    crate::ownership::OwnershipAnalyzer::new()
        .resolve(&mut partial_receiver)
        .unwrap();

    typed(&format!(
        "{LOCAL}#(type:T)struct Phantom{{}}fn take(value:send Phantom<Local>){{}}"
    ));
    rejected(&format!(
        "{LOCAL}#(type:T)struct Stored{{value:T;}}fn take(value:send Stored<Local>){{}}"
    ));
    typed(&format!(
        "{LOCAL}struct Pair{{good:i64;bad:Local;}}fn take(value:send Pair{{good}}){{}}"
    ));
    rejected(&format!(
        "{LOCAL}struct Pair{{good:i64;bad:Local;}}fn take(value:send Pair{{bad}}){{}}"
    ));
}

#[test]
fn closures_are_checked_from_captures_and_not_their_parameter_types() {
    let p = typed(
        "#(type:F)fn dispatch(action:send F){}fn run(value:i64){let action=|n:i64|{value};dispatch(action);}",
    );
    assert!(p.types().iter().filter(|(_, t)| matches!(t, Type::Callable(c) if p.node(c.declaration).unwrap().as_any().is::<ast::ClosureExpression>())).all(|(ty, _)| p.send_types().captures(ty).is_some_and(|c| c.len() == 1)));
    rejected(&format!(
        "{LOCAL}#(type:F)fn dispatch(action:send F){{}}fn run(value:Local){{let action=|n:i64|{{value}};dispatch(action);}}"
    ));
    typed(&format!(
        "{LOCAL}#(type:F)fn dispatch(action:send F){{}}fn run(){{let action=|value:Local|{{}};dispatch(action);}}"
    ));
}

#[test]
fn concrete_generic_capture_and_receiver_requirements_are_enforced() {
    rejected(&format!(
        "{LOCAL}#(type:F)fn dispatch(action:send F){{}}#(type:T)fn build(value:T){{let action=|n:i64|{{value}};dispatch(action);}}fn run(value:Local){{build(value);}}"
    ));
    rejected(&format!(
        "{LOCAL}#(type:T)struct Box{{value:T;fn check(self:send){{}}}}fn run(value:Box<Local>){{value.check();}}"
    ));
    rejected(&format!(
        "{LOCAL}struct Box{{value:Local;fn check(self){{}}}}#(type:F)fn dispatch(action:send F){{}}fn run(value:Box){{let action=value.check;dispatch(action);}}"
    ));
}

#[test]
fn typed_and_inferred_closure_contracts_and_type_invalidation_preserve_send() {
    let mut p = typed(
        "fn run(){let action=|value:read send i64|{value};let x=action(1);let inferred=|value:send|{value};let y=inferred(1);}",
    );
    let contracts: Vec<_> = p
        .types()
        .iter()
        .filter_map(|(_, t)| {
            if let Type::Callable(c) = t {
                p.node(c.declaration)
                    .unwrap()
                    .as_any()
                    .is::<ast::ClosureExpression>()
                    .then_some(c.contracts[0])
            } else {
                None
            }
        })
        .collect();
    assert!(contracts.len() >= 2);
    assert!(contracts.iter().all(|c| c.send));
    let original = p.clone();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    assert_eq!(p.send_types(), original.send_types());
    let ty = p.types().iter().next().unwrap().0;
    p.assign_type(p.root_node(), ty).unwrap();
    assert!(!p.send_types().is_complete());
    assert!(original.send_types().is_complete());
}

#[test]
fn send_participates_in_exact_feature_contract_matching() {
    let source = "#(type:T with {fn inspect(self,value:send i64);})struct Box{value:T;}struct S{fn inspect(self,value:i64){}}fn run(value:Box<S>){}";
    let mut p = resolved(source);
    let errors = crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.stage == "features" && e.message.contains("Contract")),
        "{errors:?}"
    );
    typed(&source.replace(
        "fn inspect(self,value:i64)",
        "fn inspect(self,value:send i64)",
    ));
}

#[test]
fn send_is_independent_of_restitution_and_read_restrictions() {
    let mut p =
        typed("fn inspect(value:send str){}fn run(value:str){inspect(value);let again:=value;}");
    crate::ownership::OwnershipAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    let mut p = typed("fn inspect(value:read send i64){value=2;}");
    assert!(
        crate::ownership::OwnershipAnalyzer::new()
            .resolve(&mut p)
            .is_err()
    );
    let mut p = typed(
        "fn consume(value:retain send str){}fn run(){let value=\"text\";consume(value);let invalid:=value;}",
    );
    assert!(
        crate::ownership::OwnershipAnalyzer::new()
            .resolve(&mut p)
            .is_err()
    );
}

#[test]
fn enums_can_explicitly_opt_out_and_tuple_storage_propagates_the_marker() {
    rejected("enum Local:!send{Value}fn take(value:send Local){}");
    rejected(&format!("{LOCAL}fn take(value:send (i64,Local)){{}}"));
    typed("fn take(value:send (i64,bool)){}");
}

#[test]
fn uninstantiated_generic_capture_types_remain_dependent_without_rebuilding() {
    let p = typed(
        "#(type:T)fn deferred(value:T){let captured=value.make();let action=|n:i64|{let copy=captured;};}",
    );
    assert!(p.has_type_resolution());
    assert!(p.body_types().contexts().next().is_none());
}

#[test]
fn unmarked_outer_types_and_captures_automatically_keep_the_inner_qualifier_origin() {
    let source = "struct Local:!send{}struct Inner{value:Local;}struct Outer{value:Inner;}enum Result{Empty,Value(Outer)}fn run(value:Outer){let captured=|n:i64|{value};}";
    let p = typed(source);
    let local = p.symbols().lookup(p.root_scope(), "Local").unwrap();
    let definition = p
        .node(p.symbols().symbol(local).unwrap().declaration)
        .unwrap()
        .as_any()
        .downcast_ref::<ast::StructDefinition>()
        .unwrap();
    let qualifier = definition.not_send.as_ref().unwrap();
    let origin = qualifier.node_id().unwrap();
    assert_eq!(p.node(origin).unwrap().syntax(), &qualifier.syntax);
    assert_eq!(p.scope_of(origin), qualifier.scope_id);
    assert!(p.scope_of(origin).is_some());
    for name in ["Local", "Inner", "Outer", "Result"] {
        let symbol = p.symbols().lookup(p.root_scope(), name).unwrap();
        let ty = p.type_of_symbol(symbol).unwrap();
        assert_eq!(
            p.send_types().status(ty),
            Some(&SendStatus::NotSend {
                declaration: origin
            })
        );
        if name != "Local" {
            let node = p
                .node(p.symbols().symbol(symbol).unwrap().declaration)
                .unwrap()
                .as_any();
            if let Some(node) = node.downcast_ref::<ast::StructDefinition>() {
                assert!(node.not_send.is_none());
            }
            if let Some(node) = node.downcast_ref::<ast::EnumDefinition>() {
                assert!(node.not_send.is_none());
            }
        }
    }
    let closures: Vec<_> = p.types().iter().filter(|(_, ty)| matches!(ty, Type::Callable(c) if p.node(c.declaration).unwrap().as_any().is::<ast::ClosureExpression>())).collect();
    assert!(!closures.is_empty());
    for (ty, _) in closures {
        assert_eq!(
            p.send_types().status(ty),
            Some(&SendStatus::NotSend {
                declaration: origin
            })
        );
    }
    for outer in ["Outer", "Result"] {
        let errors = rejected(&format!(
            "struct Local:!send{{}}struct Inner{{value:Local;}}struct Outer{{value:Inner;}}enum Result{{Empty,Value(Outer)}}fn consume(value:send {outer}){{}}"
        ));
        assert!(errors.iter().any(|e| e.message.contains("non-send")));
    }
}
