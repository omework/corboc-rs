use super::*;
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
    p
}

fn resolve(text: &str) -> Program {
    let mut p = prepared(Program::new(file(text)));
    CallableResolver::new().resolve(&mut p).unwrap();
    p
}
fn interface_of(p: &Program, node: NodeId) -> &CallableType {
    let Type::Callable(c) = p.resolved_type(node).unwrap() else {
        panic!("not callable")
    };
    c
}
#[test]
fn function_aliases_preserve_source_identity_and_omitted_result_is_unit() {
    let p = resolve("fn noop(){}fn main(){let action=noop;let copied=action;}");
    assert_eq!(p.callable_types().resolved().len(), 1);
    let mut types = vec![];
    for node in p.node_ids() {
        if let Some(v) = p
            .node(node)
            .unwrap()
            .as_any()
            .downcast_ref::<ast::VariableDeclaration>()
        {
            let c = interface_of(&p, id(&v.initializer));
            assert_eq!(p.types().get(c.return_type), Some(&Type::Unit));
            assert!(c.parameters.is_empty());
            types.push(p.type_of(id(&v.initializer)).unwrap());
        }
    }
    assert_eq!(types[0], types[1]);
    assert!(!p.has_deferred_callables());
}
#[test]
fn generic_items_keep_binders_and_explicit_arguments_close_them() {
    let mut source = file(
        "struct Box{#(type:T)fn identity(self: read,value: read T)T{return value;}}fn main(value:Box){let open=value.identity;let closed=value.identity;}",
    );
    let ast::Item::Function(main) = &mut source.items[1] else {
        unreachable!()
    };
    let ast::Statement::Variable(local) = &mut main.body.statements[1] else {
        unreachable!()
    };
    let ast::Expression::FieldAccess(field) = &mut local.initializer else {
        unreachable!()
    };
    field
        .type_arguments
        .push(ast::Builder::new().ty(&cst("TYPE", "u8")).unwrap());
    let mut p = prepared(Program::new(source));
    CallableResolver::new().resolve(&mut p).unwrap();
    let cs: Vec<_> = p
        .callable_types()
        .resolved()
        .map(|v| match p.types().get(v.ty).unwrap() {
            Type::Callable(c) => c,
            _ => unreachable!(),
        })
        .collect();
    assert!(cs.iter().any(|c| c.generic_parameters.len() == 1));
    let closed = cs.iter().find(|c| c.generic_parameters.is_empty()).unwrap();
    assert_eq!(
        closed.contracts,
        vec![ParameterContract {
            send: false,
            read: true,
            retain: false
        }]
    );
    assert_eq!(closed.parameters, vec![closed.return_type]);
    assert_eq!(
        p.types().get(closed.return_type),
        Some(&Type::Builtin(ast::BuiltinTypeKind::U8))
    );
}
#[test]
fn bound_methods_remove_self_and_keep_owner_specialization() {
    let p = resolve(
        "#(type:T)struct Box{value:T;fn get(self: read)T{}}fn main(value:Box<u8>){let method=value.get;}",
    );
    let value = p.callable_types().resolved().next().unwrap();
    assert!(value.receiver.is_some());
    let c = interface_of(&p, value.node_id);
    assert!(c.parameters.is_empty());
    assert_eq!(
        p.types().get(c.return_type),
        Some(&Type::Builtin(ast::BuiltinTypeKind::U8))
    );
    assert_eq!(p.type_of(value.node_id), Some(value.ty));
}
#[test]
fn enum_payload_constructor_reuses_variant_signature() {
    let mut source = file("enum Choice{Some(u8),None}fn main(){let make=0;}");
    let ast::Item::Function(main) = &mut source.items[1] else {
        unreachable!()
    };
    let ast::Statement::Variable(local) = &mut main.body.statements[0] else {
        unreachable!()
    };
    local.initializer = ast::Builder::new()
        .expression(&cst("variant_value", "Choice::Some"))
        .unwrap();
    let mut p = prepared(Program::new(source));
    CallableResolver::new().resolve(&mut p).unwrap();
    let value = p.callable_types().resolved().next().unwrap();
    let c = interface_of(&p, value.node_id);
    assert_eq!(c.parameters.len(), 1);
    assert_eq!(
        p.types().get(c.parameters[0]),
        Some(&Type::Builtin(ast::BuiltinTypeKind::U8))
    );
    assert!(matches!(
        p.types().get(c.return_type),
        Some(Type::Enum { .. })
    ));
    assert_eq!(
        p.signatures()
            .variant(value.symbol.unwrap())
            .unwrap()
            .declaration,
        c.declaration
    );
}
#[test]
fn reruns_and_upstream_invalidation_are_transactional_and_self_contained() {
    let mut p = Program::new(file("fn main(){}"));
    assert_eq!(
        CallableResolver::new().resolve(&mut p).unwrap_err()[0].kind,
        CallableErrorKind::MemberTypesRequired
    );
    assert!(!p.is_resolved());
    let mut p = resolve("fn run(value:u8)u8{return value;}fn main(){let f=run;}");
    let old = p.clone();
    CallableResolver::new().resolve(&mut p).unwrap();
    assert_eq!(p.typing(), old.typing());
    assert_eq!(p.ast(), old.ast());
    MemberResolver::new().resolve(&mut p).unwrap();
    assert!(!p.has_callable_types());
    assert!(p.callable_types().is_empty());
    assert!(old.has_callable_types());
}

#[test]
fn provisional_return_contract_survives_generic_and_bound_callable_values() {
    let p = resolve(
        "#(type:T)fn keep(value:T)T #(return:value){return value;}struct Data{fn stay(self)Self #(return:self){return self;}}fn main(value:Data){let action=keep;let bound=value.stay;}",
    );
    let values: Vec<_> = p.callable_types().resolved().collect();
    assert_eq!(values.len(), 2);
    for value in values {
        let Type::Callable(callable) = p.types().get(value.ty).unwrap() else {
            panic!()
        };
        assert_eq!(
            callable.return_contract.as_ref().unwrap().alternatives,
            vec![vec![crate::types::ReturnSource::input(0)]]
        );
        if value.receiver.is_some() {
            assert!(callable.parameters.is_empty());
        } else {
            assert_eq!(callable.parameters.len(), 1);
        }
    }
}
