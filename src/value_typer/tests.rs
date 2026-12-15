use super::*;
use crate::call_typer::CallTyper;
use crate::callable_resolver::CallableResolver;
use crate::member_resolver::MemberResolver;
use crate::{ast, types::Type};
use crate::{
    cst, expression_typer::ExpressionTyper, feature_checker::FeatureChecker,
    generic_resolver::GenericResolver, grammar, operator_typer::OperatorTyper,
    partial_resolver::PartialFieldResolver, resolver::Resolver, type_resolver::TypeResolver,
};
fn cst(root: &str, text: &str) -> cst::Node {
    let mut g = grammar::Parser::new(include_str!("../corbo.ebnf"));
    g.parse().unwrap();
    let mut src = cst::consumer::Source::new(text);
    cst::consumer::Parser::new(g.grammar, &mut src)
        .parse_production(root)
        .unwrap_or_else(|e| panic!("{text}: {e}"))
}
fn file(text: &str) -> ast::SourceFile {
    ast::Builder::new()
        .source_file(&cst("source_file", text))
        .unwrap()
}
fn prepared(mut p: Program) -> Program {
    Resolver::new().resolve(&mut p).unwrap();
    TypeResolver::new().resolve(&mut p).unwrap();
    GenericResolver::new().resolve(&mut p).unwrap();
    PartialFieldResolver::new().resolve(&mut p).unwrap();
    FeatureChecker::new().check(&mut p).unwrap();
    ExpressionTyper::new().resolve(&mut p).unwrap();
    OperatorTyper::new().resolve(&mut p).unwrap();
    MemberResolver::new().resolve(&mut p).unwrap();
    CallableResolver::new().resolve(&mut p).unwrap();
    CallTyper::new().resolve(&mut p).unwrap();
    p
}

fn resolve(text: &str) -> Program {
    let mut p = prepared(Program::new(file(text)));
    ValueTyper::new().resolve(&mut p).unwrap();
    p
}
fn errors(text: &str) -> Vec<CallError> {
    let mut p = prepared(Program::new(file(text)));
    let old = p.clone();
    let err = ValueTyper::new().resolve(&mut p).unwrap_err();
    assert_eq!(p.typing(), old.typing());
    assert_eq!(p.ast(), old.ast());
    err
}
#[test]
fn indexing_uses_nominal_and_generic_contracts_and_refines_positions() {
    for text in [
        "struct Items{fn index(self: read,position:usize)u8{}}fn main(items:Items)u8{return items[1];}",
        "#(type:T with {fn index(self: read,position:usize)u8;})fn main(items:T)u8{return items[1];}",
    ] {
        let p = resolve(text);
        let index = p.value_types().indices().next().unwrap();
        assert!(index.method.is_some());
        assert_eq!(
            p.types().get(index.index),
            Some(&Type::Builtin(ast::BuiltinTypeKind::Usize))
        );
        assert_eq!(p.type_of(index.node_id), Some(index.result));
        assert!(!p.has_deferred_expressions());
    }
    assert!(errors("struct Items{fn index(self: read,position:u8)u8{}}fn main(items:Items)u8{return items[1];}").iter().any(|e|matches!(e.kind,CallErrorKind::Value(_))));
    // Isolate type semantics from the expensive general indexed-name parse.
    let mut source = file(
        "struct Items{fn index(self: read,position:usize)u8{}}fn main(items:Items)u8{return items[1];}",
    );
    let ast::Item::Function(main) = &mut source.items[1] else {
        unreachable!()
    };
    let param = ast::Builder::new()
        .parameter(&cst("METHOD_IDENTIFIER_PARAM", "pos:str"))
        .unwrap();
    main.header.parameters.push(param);
    let ast::Statement::Return(ret) = &mut main.body.statements[0] else {
        unreachable!()
    };
    let ast::Expression::Index(index) = ret.value.as_mut().unwrap() else {
        unreachable!()
    };
    index.index = Box::new(ast::Builder::new().expression(&cst("NAME", "pos")).unwrap());
    let mut p = prepared(Program::new(source));
    assert!(
        ValueTyper::new()
            .resolve(&mut p)
            .unwrap_err()
            .iter()
            .any(|e| matches!(e.kind, CallErrorKind::Constraint(_)))
    );
}
#[test]
fn loop_binding_uses_iter_next_contract_and_specialized_payload() {
    let p = resolve(
        "enum Maybe<T>{Some(T),#(?)None}struct Iterator{fn next(self)Maybe<u8>{}}struct Items{fn iter(self: read)Iterator{}}fn take(n:u8){}fn main(items:Items){for item in items{take(item);}}",
    );
    assert!(!p.has_deferred_expressions());
    let for_id = p
        .node_ids()
        .find(|&n| p.node(n).unwrap().as_any().is::<ast::ForInstruction>())
        .unwrap();
    let it = p.value_types().iteration(for_id).unwrap();
    assert!(it.iter.is_some() && it.next.is_some());
    assert_eq!(
        p.types().get(it.element),
        Some(&Type::Builtin(ast::BuiltinTypeKind::U8))
    );
    let p = resolve(
        "enum Maybe<T>{Some(T),#(?)None}#(type:I with {fn next(self)Maybe<u8>;})#(type:T with {fn iter(self: read)I;})fn main(items:T){for item in items{let copy=item;}}",
    );
    assert!(!p.has_deferred_expressions());
}
#[test]
fn let_conditions_extract_success_payload() {
    let p = resolve(
        "enum Maybe<T>{Some(T),#(?)None}fn get()Maybe<u8>{}fn take(n:u8){}fn main(){if let item=get(){take(item);}while let other=get(){take(other);}}",
    );
    assert!(!p.has_deferred_expressions());
}
#[test]
fn variant_patterns_bind_payloads_and_reject_wrong_shapes() {
    let p = resolve(
        "enum Choice<T>{Some(T),None}fn take(n:u8){}fn main(value:Choice<u8>){match value{Choice::Some(item)=>{take(item);},Choice::None=>{}}}",
    );
    assert!(!p.has_deferred_expressions());
    assert!(errors("enum Choice{Some(u8),None}fn main(value:Choice){match value{Choice::Some(a,b)=>{},Choice::None=>{}}}").iter().any(|e|matches!(e.kind,CallErrorKind::Value(_))));
}
#[test]
fn omitted_return_means_unit_and_conditions_require_bool() {
    resolve("fn main(){return;}");
    assert!(
        errors("fn main(){return 1;}")
            .iter()
            .any(|e| matches!(e.kind, CallErrorKind::Constraint(_)))
    );
    assert!(
        errors("fn main()u8{return;}")
            .iter()
            .any(|e| matches!(e.kind, CallErrorKind::Value(_)))
    );
    assert!(
        errors("fn main(){if 1{}}")
            .iter()
            .any(|e| matches!(e.kind, CallErrorKind::Constraint(_)))
    );
}
#[test]
fn reruns_and_upstream_publication_preserve_staging() {
    let mut p = resolve(
        "struct Items{fn index(self: read,position:usize)u8{}}fn main(items:Items)u8{return items[1];}",
    );
    let old = p.clone();
    ValueTyper::new().resolve(&mut p).unwrap();
    assert_eq!(p.typing(), old.typing());
    assert_eq!(p.ast(), old.ast());
    CallTyper::new().resolve(&mut p).unwrap();
    assert!(!p.has_value_types());
    assert!(old.has_value_types());
}
#[test]
fn question_actions_extract_and_check_return_compatibility() {
    let mut source =
        file("enum Maybe<T>{Some(T),#(?)None}fn main(value:Maybe<u8>)u8{let n=0;return n;}");
    let ast::Item::Function(main) = &mut source.items[1] else {
        unreachable!()
    };
    let ast::Statement::Variable(local) = &mut main.body.statements[0] else {
        unreachable!()
    };
    local.initializer = ast::Builder::new()
        .expression(&cst("question_expression", "value?.return(1)"))
        .unwrap();
    let mut p = prepared(Program::new(source));
    ValueTyper::new().resolve(&mut p).unwrap();
    let q = p
        .node_ids()
        .find(|&n| p.node(n).unwrap().as_any().is::<ast::QuestionExpression>())
        .unwrap();
    assert_eq!(
        p.type_of(q),
        Some(p.value_types().question(q).unwrap().value)
    );
    assert!(!p.has_deferred_expressions());
    let mut source =
        file("enum Maybe<T>{Some(T),#(?)None}fn main(value:Maybe<u8>)Maybe<str>{let n=0;}");
    let ast::Item::Function(main) = &mut source.items[1] else {
        unreachable!()
    };
    let ast::Statement::Variable(local) = &mut main.body.statements[0] else {
        unreachable!()
    };
    local.initializer = ast::Builder::new()
        .expression(&cst("question_expression", "value?"))
        .unwrap();
    let mut p = prepared(Program::new(source));
    ValueTyper::new().resolve(&mut p).unwrap();
    assert!(!p.has_deferred_expressions());
}
#[test]
fn ranges_and_assignments_refine_before_defaults_and_check_compound_operations() {
    let p = resolve("fn take(n:u8){}fn main(){for item in 0..10{take(item);}}");
    assert!(!p.has_deferred_expressions());
    let for_id = p
        .node_ids()
        .find(|&n| p.node(n).unwrap().as_any().is::<ast::ForInstruction>())
        .unwrap();
    assert_eq!(
        p.types()
            .get(p.value_types().iteration(for_id).unwrap().element),
        Some(&Type::Builtin(ast::BuiltinTypeKind::U8))
    );
    let p = resolve("struct Item{n:u8;}fn main(value:Item){let n=1;value.n=n;value.n+=2;}");
    assert!(!p.has_deferred_expressions());
    assert!(
        errors("fn main(){let n=1;n%=1.0;}")
            .iter()
            .any(|e| matches!(e.kind, CallErrorKind::Constraint(_)))
    );
    assert!(
        errors("fn main(){let n:str=\"a\";n+=\"b\";}")
            .iter()
            .any(|e| matches!(e.kind, CallErrorKind::Value(_)))
    );
}
#[test]
fn question_return_values_participate_in_closure_result_inference() {
    let mut source = file("enum Maybe<T>{Some(T),#(?)None}fn main(value:Maybe<u8>){let action=0;}");
    let ast::Item::Function(main) = &mut source.items[1] else {
        unreachable!()
    };
    let ast::Statement::Variable(local) = &mut main.body.statements[0] else {
        unreachable!()
    };
    local.initializer = ast::Builder::new()
        .expression(&cst("closure_expression", "|unused:u8|{let n=0;}"))
        .unwrap();
    let ast::Expression::Closure(closure) = &mut local.initializer else {
        unreachable!()
    };
    let ast::Statement::Variable(n) = &mut closure.body.statements[0] else {
        unreachable!()
    };
    n.initializer = ast::Builder::new()
        .expression(&cst("question_expression", "value?.return(1)"))
        .unwrap();
    let mut p = prepared(Program::new(source));
    ValueTyper::new().resolve(&mut p).unwrap();
    let c = p
        .callable_types()
        .resolved()
        .find(|c| c.symbol.is_none())
        .unwrap();
    let Type::Callable(c) = p.types().get(c.ty).unwrap() else {
        unreachable!()
    };
    assert_eq!(
        p.types().get(c.return_type),
        Some(&Type::Builtin(ast::BuiltinTypeKind::I64))
    );
}

#[test]
fn assignment_forms_are_saved_independently_of_destination_liveness() {
    use crate::ast::Identified;
    let p = resolve("fn main(){let a:i64=1;let b:i64:=a;b:=a;}");
    let mut initializations = vec![];
    let mut assignment = None;
    for n in p.node_ids() {
        if let Some(v) = p
            .node(n)
            .unwrap()
            .as_any()
            .downcast_ref::<ast::VariableDeclaration>()
        {
            let saved = p.value_types().initialization(n).unwrap();
            assert_eq!(saved.operator, v.operator.kind);
            assert_eq!(saved.value, v.initializer.node_id().unwrap());
            initializations.push(saved.operator);
        }
        if p.node(n).unwrap().as_any().is::<ast::Assignment>() {
            assignment = p.value_types().assignment(n);
        }
    }
    assert_eq!(
        initializations,
        vec![
            ast::AssignmentOperatorKind::Assign,
            ast::AssignmentOperatorKind::Temporary
        ]
    );
    assert_eq!(
        assignment.unwrap().operator,
        ast::AssignmentOperatorKind::Temporary
    );
}
