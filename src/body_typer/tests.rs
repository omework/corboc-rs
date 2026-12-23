use super::*;
use crate::ast;
use crate::call_typer::CallTyper;
use crate::callable_resolver::CallableResolver;
use crate::member_resolver::MemberResolver;
use crate::numeric_validator::NumericValidator;
use crate::value_typer::ValueTyper;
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
    ValueTyper::new().resolve(&mut p).unwrap();
    NumericValidator::new().validate(&mut p).unwrap();
    p
}

fn resolve(text: &str) -> Program {
    let mut p = prepared(Program::new(file(text)));
    BodyTyper::new().resolve(&mut p).unwrap();
    p
}
fn errors(text: &str) -> Vec<BodyError> {
    let mut p = prepared(Program::new(file(text)));
    let old = p.clone();
    let err = BodyTyper::new().resolve(&mut p).unwrap_err();
    assert_eq!(p.typing(), old.typing());
    assert_eq!(p.ast(), old.ast());
    err
}
#[test]
fn templates_are_checked_per_concrete_invocation_without_rewriting_source() {
    let p = resolve(
        "#(type:T)fn add(value:T)T{return value+value;}fn main(){let a=add(1);let b:u8=add(2);}",
    );
    assert_eq!(p.body_types().contexts().len(), 2);
    for body in p.body_types().contexts() {
        assert!(!body.operators.is_empty());
        assert_eq!(body.operators.deferred().len(), 0);
        assert_eq!(body.expressions.deferred().len(), 0);
        let ty = body.key.arguments[0].1;
        let op = body.operators.resolved().next().unwrap();
        assert_eq!(op.ty, ty);
        assert_eq!(body.type_of(op.node_id), Some(ty));
        assert!(crate::type_analysis::template(&p, op.node_id));
        assert!(!crate::type_analysis::template(&p, p.root_node()));
        let index = p
            .body_types()
            .for_node(op.node_id)
            .map(|b| &b.key)
            .collect::<HashSet<_>>();
        assert_eq!(index.len(), 2);
        assert!(index.contains(&body.key));
        assert_ne!(p.type_of(op.node_id), Some(ty));
    }
    assert!(errors("struct Item{}#(type:T)fn add(value:T)T{return value+value;}fn main(value:Item){let a=add(value);}").iter().any(|e|matches!(e.kind,BodyErrorKind::NominalOperator)));
}
#[test]
fn instantiation_rechecks_generic_literals_conditions_and_member_lookup() {
    let p = resolve("#(type:T)fn one()T{return 1;}fn main(){let a:u8=one();}");
    assert_eq!(p.body_types().contexts().len(), 1);
    assert_eq!(
        p.body_types()
            .contexts()
            .next()
            .unwrap()
            .numeric
            .values()
            .len(),
        1
    );
    assert!(
        errors("#(type:T)fn one()T{return 256;}fn main(){let a:u8=one();}")
            .iter()
            .any(|e| matches!(e.kind, BodyErrorKind::Instantiation(_)))
    );
    let p = resolve(
        "struct Item{value:u8;}#(type:T)fn get(value:T)u8{return value.value;}fn main(value:Item){let a=get(value);}",
    );
    let body = p.body_types().contexts().next().unwrap();
    assert_eq!(body.members.resolved().count(), 1);
    assert_eq!(body.expressions.deferred().len(), 0);
    assert!(
        errors("#(type:T)fn get(value:T)u8{return value.value;}fn main(){let a=get(1);}")
            .iter()
            .any(|e| matches!(e.kind, BodyErrorKind::Instantiation(_)))
    );
}
#[test]
fn partial_parameter_selections_are_resolved_in_the_body_context() {
    let p = resolve(
        "struct Item{x:u8;y:u16;}#(type:T)fn get(value: read T{x})u8{return value.x;}fn main(value:Item)u8{return get(value);}",
    );
    let body = p.body_types().contexts().next().unwrap();
    assert_eq!(body.expressions.deferred().len(), 0);
    assert!(
        body.symbol_types
            .values()
            .any(|&t| matches!(p.types().get(t), Some(types::Type::Partial { .. })))
    );
}
#[test]
fn nested_and_recursive_generic_calls_reuse_a_finite_context() {
    let p = resolve(
        "#(type:T)fn inner(value:T)T{return value+value;}#(type:T)fn outer(value:T)T{return inner(value);}fn main(){let a=outer(1);}",
    );
    assert_eq!(p.body_types().contexts().len(), 2);
    let p = resolve("#(type:T)fn again(value:T)T{return again(value);}fn main(){let a=again(1);}");
    assert_eq!(p.body_types().contexts().len(), 1);
}
#[test]
fn concrete_method_selection_does_not_reuse_the_requirement_item_identity() {
    let p = resolve(
        "struct Item{fn get(self: read)u8{return 1;}}#(type:T with {fn get(self: read)u8;})fn run(value:T)u8{return value.get();}fn main(value:Item){let a=run(value);}",
    );
    let body = p
        .body_types()
        .contexts()
        .find(|body| body.members.resolved().next().is_some())
        .unwrap();
    let member = body.members.resolved().next().unwrap();
    assert_eq!(
        p.declaration(member.symbol)
            .unwrap()
            .as_any()
            .is::<ast::MethodDefinition>(),
        true
    );
}
#[test]
fn reruns_preserve_ids_and_numeric_publication_invalidates_contexts() {
    let mut p =
        resolve("#(type:T)fn identity(value:T)T{return value;}fn main(){let a=identity(1);}");
    let old = p.clone();
    BodyTyper::new().resolve(&mut p).unwrap();
    assert_eq!(p.typing(), old.typing());
    assert_eq!(p.ast(), old.ast());
    NumericValidator::new().validate(&mut p).unwrap();
    assert!(!p.has_body_types());
    assert!(old.has_body_types());
    let mut p = Program::new(file("fn main(){}"));
    assert!(matches!(
        BodyTyper::new().resolve(&mut p).unwrap_err()[0].kind,
        BodyErrorKind::NumericValuesRequired
    ));
}
#[test]
fn generic_conditions_and_type_level_constants_are_checked_when_instantiated() {
    let mut source = file("#(type:T)fn branch(value:T){if value{}}fn main(){let x=branch(1);}");
    let mut p = prepared(Program::new(source.clone()));
    assert!(BodyTyper::new().resolve(&mut p).is_err());
    let ast::Item::Function(main) = &mut source.items[1] else {
        unreachable!()
    };
    let ast::Statement::Variable(local) = &mut main.body.statements[0] else {
        unreachable!()
    };
    let ast::Expression::Call(call) = &mut local.initializer else {
        unreachable!()
    };
    call.arguments[0].value = ast::Builder::new()
        .expression(&cst("TRUE", "true"))
        .unwrap();
    let mut p = prepared(Program::new(source));
    BodyTyper::new().resolve(&mut p).unwrap();
    let mut source = file("#(type:T)struct Item{const VALUE:u8=256;}fn main(value:Item<u8>){}");
    let ast::Item::Struct(item) = &mut source.items[0] else {
        unreachable!()
    };
    let ast::StructMember::Constant(value) = &mut item.members[0] else {
        unreachable!()
    };
    value.header.ty = ast::Builder::new().ty(&cst("TYPE", "T")).unwrap();
    let mut p = prepared(Program::new(source));
    assert!(
        BodyTyper::new()
            .resolve(&mut p)
            .unwrap_err()
            .iter()
            .any(|e| matches!(e.kind, BodyErrorKind::Instantiation(_)))
    );
}
#[test]
fn generic_range_tuple_and_pattern_bindings_are_typed_in_the_instantiated_body() {
    let p = resolve(
        "#(type:T)fn first(a:T)T{for item in a..a{return item;}return a;}fn main(){let n=first(0); }",
    );
    assert!(
        p.body_types()
            .contexts()
            .all(|b| b.expressions.deferred().len() == 0)
    );
    let p = resolve(
        "#(type:T)fn first(value:T)u8{let(a,b)=value;return a;}fn main(){let pair:(u8,u16)=(1,2);let n=first(pair); }",
    );
    assert!(
        p.body_types()
            .contexts()
            .all(|b| b.expressions.deferred().len() == 0)
    );
    let p = resolve(
        "enum Choice{Some(u8),None}#(type:T)fn first(value:T)u8{match value{Choice::Some(item)=>{return item;},Choice::None=>{return 0;}}}fn main(value:Choice){let n=first(value);}",
    );
    assert!(
        p.body_types()
            .contexts()
            .all(|b| b.expressions.deferred().len() == 0)
    );
}
#[test]
fn generic_methods_on_partial_receivers_keep_the_owner_instantiation() {
    let p = resolve(
        "#(type:T)struct Item{value:T;fn get(self: read{value})T{return 1;}}fn main(value: read Item<u8>{value})u8{return value.get();}",
    );
    assert_eq!(p.body_types().contexts().len(), 1);
    assert!(errors("#(type:T)struct Item{value:T;fn get(self: read{value})T{return 256;}}fn main(value: read Item<u8>{value})u8{return value.get();}").iter().any(|e|matches!(e.kind,BodyErrorKind::Instantiation(_))));
}
#[test]
fn dependent_static_paths_select_real_methods_variants_and_constants() {
    let p = resolve(
        "struct Item{fn make()u8{return 1;}}#(type:T)fn run(value:T)u8{return T::make();}fn main(value:Item){let n=run(value);}",
    );
    let body = p.body_types().contexts().next().unwrap();
    assert!(
        body.callables
            .static_paths()
            .any(|r| p.symbols().symbol(r.symbol).unwrap().name == "make")
    );
    assert!(errors("struct Item{}#(type:T)fn run(value:T)u8{return T::make();}fn main(value:Item){let n=run(value);}").iter().any(|e|matches!(e.kind,BodyErrorKind::Instantiation(_))));
    let p = resolve(
        "enum Choice{Some(u8),None}#(type:T)fn make(value:T)T{return T::Some(1);}fn main(value:Choice){let n=make(value);}",
    );
    assert!(p.body_types().contexts().any(|b| {
        b.callables.static_paths().any(|r| {
            p.symbols().symbol(r.symbol).unwrap().kind == crate::symbol::SymbolKind::Variant
        })
    }));
}
#[test]
fn higher_kinded_static_dispatch_checks_the_selected_generic_method_body() {
    assert!(errors("#(type:E)struct Item{fn make()E{return 256;}}#(type:T)#(type:C<T>)fn run(value:C<T>)T{return C::make();}fn main(value:Item<u8>)u8{return run(value);}").iter().any(|e|matches!(e.kind,BodyErrorKind::Instantiation(_))));
}
#[test]
fn closure_identity_keeps_the_lexical_generic_instantiation_even_for_unit_results() {
    let p = resolve(
        "#(type:F)fn apply(action:F){action();}#(type:T)fn outer(value:T){let action=|n:u8|{};}fn main(){outer(1);outer(1.0);}",
    );
    let mut closure_types = std::collections::HashSet::new();
    for body in p.body_types().contexts() {
        for value in body.callables.resolved() {
            if value.symbol.is_none() {
                closure_types.insert(value.ty);
            }
        }
    }
    assert_eq!(closure_types.len(), 2);
}
#[test]
fn recursive_generic_calls_rebind_their_own_type_parameters() {
    let p = resolve("#(type:T)fn again(value:T)u8{return again(1.0);}fn main(){let n=again(1);}");
    assert_eq!(p.body_types().contexts().len(), 2);
    let p = resolve(
        "struct Item{#(type:T)fn again(value:T)u8{return Item::again(1.0);}}fn main(){let n=Item::again(1);}",
    );
    assert_eq!(p.body_types().contexts().len(), 2);
}
