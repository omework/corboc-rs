use crate::{
    ast::{self, Identified},
    types::Type,
};
fn id<T: Identified + ?Sized>(v: &T) -> NodeId {
    v.node_id().unwrap()
}
use super::*;
use crate::callable_resolver::CallableResolver;
use crate::member_resolver::MemberResolver;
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
    p
}

fn resolve(text: &str) -> Program {
    let mut p = prepared(Program::new(file(text)));
    CallTyper::new().resolve(&mut p).unwrap();
    p
}
fn local<'a>(p: &'a Program, name: &str) -> &'a ast::VariableDeclaration {
    p.node_ids()
        .find_map(|n| {
            let v = p
                .node(n)?
                .as_any()
                .downcast_ref::<ast::VariableDeclaration>()?;
            matches!(&v.binding,ast::Binding::Name(n) if n.text==name).then_some(v)
        })
        .unwrap()
}
fn builtin(p: &Program, n: NodeId, k: ast::BuiltinTypeKind) {
    assert_eq!(p.resolved_type(n), Some(&Type::Builtin(k)));
}
fn errors(text: &str) -> Vec<CallError> {
    let mut p = prepared(Program::new(file(text)));
    let old = p.clone();
    let e = CallTyper::new().resolve(&mut p).unwrap_err();
    assert_eq!(p.typing(), old.typing());
    assert_eq!(p.ast(), old.ast());
    e
}
#[test]
fn function_calls_contextualize_arguments_and_aliases() {
    let p = resolve(
        "fn take(n: read u8)u16{return 1;}fn main()u16{let n=1;let action=take;let result=action(n);return result;}",
    );
    builtin(
        &p,
        id(&local(&p, "n").initializer),
        ast::BuiltinTypeKind::U8,
    );
    builtin(
        &p,
        id(&local(&p, "result").initializer),
        ast::BuiltinTypeKind::U16,
    );
    let call = p.call_types().resolved().next().unwrap();
    assert_eq!(call.parameters.len(), 1);
    assert_eq!(
        p.types().get(call.parameters[0]),
        Some(&Type::Builtin(ast::BuiltinTypeKind::U8))
    );
    assert!(!p.has_deferred_calls());
    assert!(!p.has_deferred_expressions());
}
#[test]
fn generic_inference_is_call_local_and_uses_results_and_nested_types() {
    let p = resolve(
        "#(type:T)fn identity(value:T)T{return value;}fn main(){let a:u8=identity(1);let b=identity(2);let c:f32=identity(1.0);}",
    );
    builtin(
        &p,
        id(&local(&p, "a").initializer),
        ast::BuiltinTypeKind::U8,
    );
    builtin(
        &p,
        id(&local(&p, "b").initializer),
        ast::BuiltinTypeKind::I64,
    );
    builtin(
        &p,
        id(&local(&p, "c").initializer),
        ast::BuiltinTypeKind::F32,
    );
    assert!(
        p.call_types()
            .resolved()
            .all(|c| c.substitution.iter().count() == 1)
    );
    let p = resolve(
        "#(type:T)struct Box{value:T;}#(type:T)fn extract(value:Box<T>)T{}fn main(value:Box<u8>){let a=extract(value);}",
    );
    builtin(
        &p,
        id(&local(&p, "a").initializer),
        ast::BuiltinTypeKind::U8,
    );
}
#[test]
fn methods_and_members_after_calls_use_saved_owner_types() {
    let p = resolve(
        "struct Item{value:u8;fn get(self: read)u8{return 1;}}fn make()Item{}fn main()u8{let item=make();let result=item.get();return result;}",
    );
    builtin(
        &p,
        id(&local(&p, "result").initializer),
        ast::BuiltinTypeKind::U8,
    );
    assert_eq!(p.call_types().resolved().len(), 2);
    assert!(!p.has_deferred_members());
}
#[test]
fn closures_infer_parameters_and_results_from_calls_and_body() {
    let p = resolve("fn main(){let action=|n|{n+1};let result:u8=action(2);}");
    builtin(
        &p,
        id(&local(&p, "result").initializer),
        ast::BuiltinTypeKind::U8,
    );
    let Type::Callable(c) = p
        .resolved_type(id(&local(&p, "action").initializer))
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(
        p.types().get(c.return_type),
        Some(&Type::Builtin(ast::BuiltinTypeKind::U8))
    );
    assert_eq!(c.parameters, vec![c.return_type]);
    assert!(!p.has_deferred_expressions());
    assert!(!p.has_deferred_callables());
    let p = resolve("fn main(){let action=|n:u8|{return n;};let result=action(2);}");
    builtin(
        &p,
        id(&local(&p, "result").initializer),
        ast::BuiltinTypeKind::U8,
    );
}
#[test]
fn rejects_arity_noncallable_conflicts_and_uninferable_generics_transactionally() {
    assert!(matches!(
        errors("fn one(a:u8){}fn main(){one();}")[0].kind,
        CallErrorKind::Arity { .. }
    ));
    assert!(matches!(
        errors("fn main(){let n=1;n();}")[0].kind,
        CallErrorKind::NotCallable(_)
    ));
    assert!(matches!(
        errors("fn one(a:u8){}fn main(value:str){one(value);}")[0].kind,
        CallErrorKind::Constraint(_)
    ));
    assert!(matches!(
        errors("#(type:T)fn make()T{}fn main(){let x=make();}")[0].kind,
        CallErrorKind::CannotInfer(_)
    ));
}
#[test]
fn reruns_preserve_outputs_and_upstream_publication_invalidates_calls() {
    let mut p = resolve("fn one(n:u8)u8{return n;}fn main(){let x=one(1);}");
    let old = p.clone();
    CallTyper::new().resolve(&mut p).unwrap();
    assert_eq!(p.typing(), old.typing());
    assert_eq!(p.ast(), old.ast());
    CallableResolver::new().resolve(&mut p).unwrap();
    assert!(!p.has_call_types());
    assert!(p.call_types().is_empty());
    assert!(old.has_call_types());
    let mut p = Program::new(file("fn main(){}"));
    assert!(matches!(
        CallTyper::new().resolve(&mut p).unwrap_err()[0].kind,
        CallErrorKind::CallableTypesRequired
    ));
    assert!(!p.is_resolved());
}
#[test]
fn generic_receiver_calls_require_a_signature_present_in_each_alternative() {
    let p = resolve("#(type:T with {fn get(self: read)u8;})fn run(value:T)u8{return value.get();}");
    assert!(!p.has_deferred_calls());
    assert!(!p.has_deferred_members());
    let mut p = prepared(Program::new(file(
        "#(type:T with {fn get(self: read)u8;}|{fn get(self: read)u8;})fn run(value:T)u8{return value.get();}",
    )));
    CallTyper::new().resolve(&mut p).unwrap();
    assert_eq!(
        p.member_types()
            .resolved()
            .next()
            .unwrap()
            .alternatives
            .len(),
        2
    );
}
#[test]
fn inferred_generics_check_feature_contracts_and_constructor_heads() {
    let p = resolve(
        "struct Good{fn get(self)u8{return 1;}}#(type:T with {fn get(self)u8;})fn useit(value:T)u8{return value.get();}fn main(value:Good)u8{return useit(value);}",
    );
    assert!(
        p.call_types()
            .features()
            .checks()
            .any(|c| matches!(c.status, crate::types::FeatureStatus::Satisfied { .. }))
    );
    assert!(errors("struct Bad{}#(type:T with {fn get(self)u8;})fn useit(value:T)u8{return value.get();}fn main(value:Bad)u8{return useit(value);}").iter().any(|e|matches!(e.kind,CallErrorKind::Constraint(_))));
    let p = resolve(
        "#(type:E)struct Box{value:E;}#(type:T)#(type:C<T>)fn unwrap(value:C<T>)T{}fn main(value:Box<u8>){let result=unwrap(value);}",
    );
    builtin(
        &p,
        id(&local(&p, "result").initializer),
        ast::BuiltinTypeKind::U8,
    );
    let call = p.call_types().resolved().next().unwrap();
    assert_eq!(call.substitution.iter().count(), 2);
}
#[test]
fn partial_calls_accept_whole_or_sufficient_projection_and_infer_the_base() {
    let p = resolve(
        "struct Item{x:u8;y:u8;}#(type:T)fn take(value: read T{x})u8{}fn main(value:Item)u8{return take(value);}",
    );
    let call = p.call_types().resolved().next().unwrap();
    assert!(matches!(
        p.types().get(call.parameters[0]),
        Some(Type::Partial { .. })
    ));
    let p = resolve(
        "struct Item{x:u8;y:u8;}fn take(value: read Item{x})u8{}fn main(value: read Item{x,y})u8{return take(value);}",
    );
    assert!(!p.has_deferred_calls());
    assert!(errors("struct Item{x:u8;y:u8;}#(type:T)fn take(value: read T{x})u8{}fn main(value: read Item{y})u8{return take(value);}").iter().any(|e|matches!(e.kind,CallErrorKind::Constraint(_))));
}
#[test]
fn call_member_chains_propagate_result_context_before_literal_defaults() {
    let p = resolve(
        "#(type:T)struct Box{value:T;fn get(self: read)T{}}#(type:T)fn make(value:T)Box<T>{}fn main(){let result:u8=make(1).get();}",
    );
    builtin(
        &p,
        id(&local(&p, "result").initializer),
        ast::BuiltinTypeKind::U8,
    );
    assert!(
        p.expression_types()
            .resolved()
            .all(|(n, _)| p.expression_types().numeric(n).is_none_or(|v| !v.defaulted))
    );
    assert!(!p.has_deferred_calls());
    assert!(!p.has_deferred_members());
    assert!(!p.has_deferred_expressions());
    let member = p.member_types().resolved().next().unwrap();
    let owner = p.types().get(member.owner).unwrap();
    assert!(
        matches!(owner,Type::Struct{arguments,..} if p.types().get(arguments[0])==Some(&Type::Builtin(ast::BuiltinTypeKind::U8)))
    );
}
#[test]
fn newly_selected_chain_members_are_reconstructed_from_saved_facts_on_rerun() {
    let mut p = resolve(
        "#(type:T)struct Box{value:T;fn get(self: read)T{}}#(type:T)fn make(value:T)Box<T>{}fn main(){let result:u8=make(1).get();}",
    );
    let old = p.clone();
    CallTyper::new().resolve(&mut p).unwrap();
    assert_eq!(p.typing(), old.typing());
    assert_eq!(p.ast(), old.ast());
}
#[test]
fn newly_inferred_nested_type_applications_enforce_declaration_constraints() {
    assert!(errors("struct Bad{}#(type:T with {fn get(self)u8;})struct Required{value:T;}#(type:T)struct Wrapper{field:Required<T>;}#(type:T)fn make(value:T)Wrapper<T>{}fn main(value:Bad){let result=make(value);}").iter().any(|e|matches!(e.kind,CallErrorKind::Constraint(_))));
}
#[test]
fn static_method_paths_specialize_explicit_owners_and_infer_unapplied_owners() {
    let p = resolve(
        "#(type:T)struct Item{value:T;fn make(value:T)Item<T>{}}fn main(){let a=Item<u8>::make(1);let b=Item::make(2);}",
    );
    for (name, kind) in [
        ("a", ast::BuiltinTypeKind::U8),
        ("b", ast::BuiltinTypeKind::I64),
    ] {
        let Type::Struct { arguments, .. } =
            p.resolved_type(id(&local(&p, name).initializer)).unwrap()
        else {
            panic!()
        };
        assert_eq!(p.types().get(arguments[0]), Some(&Type::Builtin(kind)));
    }
    assert!(
        p.call_types()
            .resolved()
            .all(|c| c.substitution.iter().count() == 1)
    );
    assert!(!p.has_deferred_expressions());
}
#[test]
fn generic_enum_payload_constructors_infer_the_containing_enum_arguments() {
    let p = resolve(
        "enum Choice<T>{Some(T),None}fn main(){let a=Choice::Some(1);let b:Choice<u8>=Choice::Some(2);}",
    );
    for (name, kind) in [
        ("a", ast::BuiltinTypeKind::I64),
        ("b", ast::BuiltinTypeKind::U8),
    ] {
        let Type::Enum { arguments, .. } =
            p.resolved_type(id(&local(&p, name).initializer)).unwrap()
        else {
            panic!()
        };
        assert_eq!(p.types().get(arguments[0]), Some(&Type::Builtin(kind)));
    }
}
#[test]
fn generic_retain_parameters_cannot_acquire_a_partial_type() {
    assert!(errors("struct Item{x:u8;y:u8;}#(type:T)fn take(value: retain T){}fn main(value: read Item{x}){take(value);}").iter().any(|e|matches!(&e.kind,CallErrorKind::Constraint(message) if message.contains("retain is forbidden"))));
}
