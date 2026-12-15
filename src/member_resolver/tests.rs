use super::*;
use crate::types::MemberKind;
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
    p
}
fn resolve(text: &str) -> Program {
    let mut p = prepared(Program::new(file(text)));
    MemberResolver::new().resolve(&mut p).unwrap();
    p
}
fn builtin(p: &Program, node: NodeId, kind: ast::BuiltinTypeKind) {
    assert_eq!(p.resolved_type(node), Some(&Type::Builtin(kind)));
}
fn initializer(p: &Program, name: &str) -> NodeId {
    p.node_ids()
        .find_map(|n| {
            let v = p
                .node(n)?
                .as_any()
                .downcast_ref::<ast::VariableDeclaration>()?;
            matches!(&v.binding,ast::Binding::Name(n) if n.text==name).then_some(id(&v.initializer))
        })
        .unwrap()
}
fn errors(text: &str) -> Vec<MemberError> {
    let mut p = prepared(Program::new(file(text)));
    let old = p.clone();
    let err = MemberResolver::new().resolve(&mut p).unwrap_err();
    assert_eq!(p.typing(), old.typing());
    assert_eq!(p.ast(), old.ast());
    err
}
#[test]
fn chains_fields_and_aliases_and_refines_operator_defaults() {
    let mut p = prepared(Program::new(file(
        "struct Inner{value:u8;}struct Outer{inner:Inner;}fn main(value:Outer)u8{let original=1;let inner=value.inner;let result=original+inner.value;return result;}",
    )));
    let old = p.clone();
    MemberResolver::new().resolve(&mut p).unwrap();
    builtin(&p, initializer(&p, "result"), ast::BuiltinTypeKind::U8);
    builtin(&p, initializer(&p, "original"), ast::BuiltinTypeKind::U8);
    assert!(
        !p.expression_types()
            .numeric(initializer(&p, "original"))
            .unwrap()
            .defaulted
    );
    assert_eq!(p.member_types().resolved().len(), 2);
    assert!(!p.has_deferred_members());
    assert!(!p.has_deferred_operators());
    assert_eq!(p.signatures(), old.signatures());
    assert_eq!(p.generics(), old.generics());
    assert_eq!(p.resolutions(), old.resolutions());
    assert_eq!(p.ast(), old.ast());
    for member in p.member_types().resolved() {
        assert_eq!(p.member_symbol(member.node_id), Some(member.symbol));
        assert!(p.declaration(member.symbol).is_some());
        assert_eq!(p.type_of(member.name), member.ty);
    }
}
#[test]
fn generic_recursive_paths_instantiate_only_visited_fields() {
    let p = resolve(
        "#(type:T)struct Node{value:T;next:Node<Node<T>>;}fn main(value:Node<u8>)u8{return value.next.value.value;}",
    );
    assert_eq!(p.member_types().resolved().len(), 3);
    assert!(p.types().len() < 30);
    assert!(p.member_types().resolved().any(|m|p.types().get(m.ty.unwrap())==Some(&Type::Builtin(ast::BuiltinTypeKind::U8))));
}
#[test]
fn partial_projections_preserve_restricted_paths() {
    let p = resolve(
        "struct Inner{x:u8;y:u8;}struct Outer{inner:Inner;extra:u8;}fn main(value: read Outer{inner.x})u8{return value.inner.x;}",
    );
    assert!(
        p.member_types()
            .resolved()
            .any(|m| matches!(p.types().get(m.ty.unwrap()), Some(Type::Partial { .. })))
    );
    let err = errors(
        "struct Inner{x:u8;y:u8;}struct Outer{inner:Inner;}fn main(value: read Outer{inner.x})u8{return value.inner.y;}",
    );
    assert!(
        err.iter()
            .any(|e| matches!(e.kind, MemberErrorKind::UnselectedField(_)))
    );
}
#[test]
fn method_selection_reuses_specialized_signature_and_keeps_callable_type_pending() {
    let p = resolve(
        "#(type:T)struct Box{value:T;fn get(self: read)T{}}fn main(value:Box<u8>)u8{let method=value.get;return 1;}",
    );
    let node = initializer(&p, "method");
    let member = p.member_types().get(node).unwrap();
    assert_eq!(member.kind, MemberKind::Method);
    let signature = member.signature.as_ref().unwrap();
    assert_eq!(
        p.types().get(signature.return_type.unwrap()),
        Some(&Type::Builtin(ast::BuiltinTypeKind::U8))
    );
    assert!(p.signature(member.symbol).unwrap().return_type != signature.return_type);
    assert!(p.expression_types().pending(node).is_some());
}
#[test]
fn visibility_is_module_wide_and_never_uses_lexical_fallback() {
    for public in [false, true] {
        let mut p = Program::new(file(
            "use library::Foo;fn main(value:Foo)u8{return value.field;}",
        ));
        p.add_module(
            "library",
            file(&format!(
                "pub struct Foo{{{}field:u8;}}",
                if public { "pub " } else { "" }
            )),
        )
        .unwrap();
        let mut p = prepared(p);
        let result = MemberResolver::new().resolve(&mut p);
        assert_eq!(result.is_ok(), public);
        if !public {
            assert!(matches!(
                result.unwrap_err()[0].kind,
                MemberErrorKind::PrivateMember(_)
            ));
        }
    }
    assert!(
        errors("struct Foo{}fn main(value:Foo)u8{let missing:u8=1;return value.missing;}")
            .iter()
            .any(|e| matches!(e.kind, MemberErrorKind::UnknownMember { .. }))
    );
    assert!(errors("struct Foo{fn make()u8{return 1;}}fn main(value:Foo)u8{let method=value.make;return 1;}").iter().any(|e|matches!(e.kind,MemberErrorKind::NotInstanceMember(_))));
    assert!(
        errors("fn main(value:u8)u8{return value.field;}")
            .iter()
            .any(|e| matches!(e.kind, MemberErrorKind::NotNamespace(_)))
    );
}
#[test]
fn generic_receivers_remain_explicit_and_never_rebuild_missing_prerequisites() {
    let p = resolve("#(type:T)fn main(value:T)u8{return value.field;}");
    assert!(p.has_deferred_members());
    assert!(matches!(
        p.member_types().deferred().next().unwrap().reason,
        PendingMember::GenericReceiver(_)
    ));
    let mut p = Program::new(file("struct Foo{}"));
    let err = MemberResolver::new().resolve(&mut p).unwrap_err();
    assert_eq!(err[0].kind, MemberErrorKind::OperatorTypesRequired);
    assert!(!p.is_resolved());
    let mut p = prepared(Program::new(file(
        "struct Foo{field:u8;}fn main(value:Foo)u8{return value.field;}",
    )));
    let mut operators = p.operator_types().clone();
    operators.inference = None;
    p.install_operator_types(p.types().clone(), p.expression_types().clone(), operators);
    assert_eq!(
        MemberResolver::new().resolve(&mut p).unwrap_err()[0].kind,
        MemberErrorKind::InferenceRequired
    );
}
#[test]
fn reruns_clones_and_upstream_publication_preserve_staging() {
    let mut p = resolve("struct Foo{field:u8;}fn main(value:Foo)u8{return value.field+1;}");
    let old = p.clone();
    MemberResolver::new().resolve(&mut p).unwrap();
    assert_eq!(p.typing(), old.typing());
    OperatorTyper::new().resolve(&mut p).unwrap();
    assert!(!p.has_member_types());
    assert!(p.member_types().is_empty());
    assert!(old.has_member_types());
    let mut p = old.clone();
    ExpressionTyper::new().resolve(&mut p).unwrap();
    assert!(!p.has_member_types());
    let mut p = old;
    p.intern_type(Type::Builtin(ast::BuiltinTypeKind::Char))
        .unwrap();
    assert!(!p.has_member_types());
}
