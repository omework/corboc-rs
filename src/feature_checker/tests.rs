use super::*;
use crate::{
    ast,
    types::{FeatureCheck, FeatureStatus, PendingFeature, Type},
};
use crate::{
    cst, generic_resolver::GenericResolver, grammar, partial_resolver::PartialFieldResolver,
    resolver::Resolver, type_resolver::TypeResolver,
};

fn cst(root: &str, text: &str) -> cst::Node {
    let mut grammar = grammar::Parser::new(include_str!("../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut source = cst::consumer::Source::new(text);
    cst::consumer::Parser::new(grammar.grammar, &mut source)
        .parse_production(root)
        .unwrap_or_else(|e| panic!("{text}: {e}"))
}
fn file(text: &str) -> ast::SourceFile {
    ast::Builder::new()
        .source_file(&cst("source_file", text))
        .unwrap()
}
fn prepared(mut program: Program) -> Program {
    Resolver::new().resolve(&mut program).unwrap();
    TypeResolver::new().resolve(&mut program).unwrap();
    GenericResolver::new().resolve(&mut program).unwrap();
    PartialFieldResolver::new().resolve(&mut program).unwrap();
    program
}
fn program(text: &str) -> Program {
    prepared(Program::new(file(text)))
}
fn check(text: &str) -> Program {
    let mut program = program(text);
    FeatureChecker::new().check(&mut program).unwrap();
    program
}
fn root(program: &Program, name: &str) -> SymbolId {
    program
        .symbols()
        .lookup(program.root_scope(), name)
        .unwrap()
}
fn concrete_checks(program: &Program) -> Vec<&FeatureCheck> {
    program
        .features()
        .checks()
        .filter(|check| {
            matches!(
                program.types().get(check.actual),
                Some(Type::Struct { .. } | Type::Enum { .. })
            )
        })
        .collect()
}
fn base(requirements: &str, implementation: &str) -> String {
    format!(
        "#(type:T with {{{requirements}}})struct Box {{value:T;}}struct Foo {{{implementation}}}fn usebox(value:Box<Foo>) u8 {{return 1;}}"
    )
}
fn failures(text: &str) -> Vec<FeatureMemberFailure> {
    let mut program = program(text);
    let before = program.clone();
    let errors = FeatureChecker::new().check(&mut program).unwrap_err();
    assert_eq!(program.types(), before.types());
    assert_eq!(program.features(), before.features());
    assert!(!program.has_feature_checks());
    errors
        .into_iter()
        .flat_map(|error| match error.kind {
            FeatureErrorKind::Unsatisfied { alternatives, .. } => alternatives
                .into_iter()
                .flat_map(|a| a.members)
                .collect::<Vec<_>>(),
            _ => panic!("unexpected prerequisite error"),
        })
        .collect()
}
#[test]
fn matches_concrete_members_and_preserves_every_previous_resource() {
    let mut program = program(&base("fn get(self) u8;", "fn get(self) u8 {return 1;}"));
    let before = program.clone();
    FeatureChecker::new().check(&mut program).unwrap();
    assert!(program.has_feature_checks());
    assert_eq!(program.symbols(), before.symbols());
    assert_eq!(program.resolutions(), before.resolutions());
    assert_eq!(program.node_types(), before.node_types());
    assert_eq!(program.signatures(), before.signatures());
    assert_eq!(program.generics(), before.generics());
    assert_eq!(program.field_resolutions(), before.field_resolutions());
    let results = concrete_checks(&program);
    assert!(!results.is_empty());
    for result in results {
        assert_eq!(program.features().get(result.key), Some(result));
        let FeatureStatus::Satisfied { evidence } = &result.status else {
            panic!("{result:?}")
        };
        let witness = &evidence[0].members[0];
        assert_eq!(
            program
                .symbols()
                .symbol(witness.implementation)
                .unwrap()
                .name,
            "get"
        );
        assert!(program.declaration(witness.implementation).is_some());
        assert_eq!(
            program.node(result.key.node_id).unwrap().span(),
            program.node(result.key.node_id).unwrap().syntax().span()
        );
    }
}
#[test]
fn no_lexical_fallback_or_non_callable_members() {
    assert!(
        failures(&base("fn get(self) u8;", "value:u8;"))
            .iter()
            .any(|f| f.reason == MemberMismatch::MissingMember)
    );
    assert!(
        failures(&base("fn get(self) u8;", "get:u8;"))
            .iter()
            .any(|f| f.reason == MemberMismatch::NotCallable)
    );
    assert!(
        failures(&(base("fn get(self) u8;", "") + "fn get() u8 {return 1;}"))
            .iter()
            .all(|f| f.reason == MemberMismatch::MissingMember)
    );
}
#[test]
fn requires_async_return_parameter_and_receiver_compatibility() {
    for (requirement, implementation, reason) in [
        (
            "async fn get(self) u8;",
            "fn get(self) u8 {return 1;}",
            MemberMismatch::Async,
        ),
        (
            "fn get(self) u8;",
            "fn get(self) bool {return 1==1;}",
            MemberMismatch::ReturnType,
        ),
        (
            "fn get(self) u8;",
            "fn get() u8 {return 1;}",
            MemberMismatch::Receiver,
        ),
        (
            "fn get(self,value:u8) u8;",
            "fn get(self) u8 {return 1;}",
            MemberMismatch::ParameterCount,
        ),
        (
            "fn get(self,value:u8) u8;",
            "fn get(self,value:bool) u8 {return 1;}",
            MemberMismatch::ParameterType,
        ),
    ] {
        assert!(
            failures(&base(requirement, implementation))
                .iter()
                .any(|f| f.reason == reason),
            "{reason:?}"
        );
    }
}
#[test]
fn read_and_retain_contracts_must_match_exactly() {
    for (required, provided) in [
        ("self: read", "self"),
        ("self", "self: read"),
        ("self: retain", "self"),
        ("self", "self: retain"),
    ] {
        assert!(
            failures(&base(
                &format!("fn get({required}) u8;"),
                &format!("fn get({provided}) u8 {{return 1;}}")
            ))
            .iter()
            .any(|f| f.reason == MemberMismatch::Contract)
        );
    }
    let program = check(&base(
        "fn get(self: retain read) u8;",
        "fn get(self: retain read) u8 {return 1;}",
    ));
    assert!(
        concrete_checks(&program)
            .iter()
            .all(|c| matches!(c.status, FeatureStatus::Satisfied { .. }))
    );
}
#[test]
fn alternatives_select_a_whole_block_and_do_not_mix_methods() {
    let text = "#(type:T with {fn a(self) u8;fn b(self) u8;}|{fn c(self) u8;fn d(self) u8;})struct Box {value:T;}struct Foo {fn a(self) u8{return 1;}fn d(self) u8{return 1;}}fn usebox(value:Box<Foo>)u8{return 1;}";
    assert!(
        failures(text)
            .iter()
            .any(|f| f.reason == MemberMismatch::MissingMember)
    );
    let text = text.replace("fn a(self) u8{return 1;}", "fn c(self) u8{return 1;}");
    let program = check(&text);
    for result in concrete_checks(&program) {
        let FeatureStatus::Satisfied { evidence } = &result.status else {
            panic!()
        };
        assert_eq!(evidence[0].members.len(), 2);
        assert_eq!(
            program
                .symbols()
                .symbol(evidence[0].members[0].requirement)
                .unwrap()
                .name,
            "c"
        );
    }
}
#[test]
fn omitted_return_annotations_mean_unit_and_must_match_value_requirements() {
    let p = check(&base("fn get(self);", "fn get(self) {}"));
    assert!(!p.has_deferred_features());
    assert!(
        concrete_checks(&p)
            .iter()
            .all(|c| matches!(c.status, FeatureStatus::Satisfied { .. }))
    );
    for (required, provided) in [
        ("fn get(self)u8;", "fn get(self){}"),
        ("fn get(self);", "fn get(self)u8{return 1;}"),
    ] {
        assert!(
            failures(&base(required, provided))
                .iter()
                .any(|f| f.reason == MemberMismatch::ReturnType)
        );
    }
}

#[test]
fn unknown_generic_arguments_and_intrinsics_are_explicit_obligations() {
    let program = check(
        "#(type:T with {fn get(self) u8;})struct Box {value:T;}#(type:U)fn usebox(value:Box<U>)u8{return 1;}fn primitive(value:Box<u8>)u8{return 1;}",
    );
    assert!(program.features().deferred().any(|c| matches!(&c.status, FeatureStatus::Deferred { reasons } if reasons.iter().any(|r| matches!(r, PendingFeature::UnprovenParameter(_))))));
    assert!(program.features().deferred().any(|c| matches!(&c.status, FeatureStatus::Deferred { reasons } if reasons.iter().any(|r| matches!(r, PendingFeature::IntrinsicMembers(_))))));
}
#[test]
fn generic_parameter_guarantees_use_every_provided_alternative() {
    let program = check(
        "#(type:T with {fn get(self) u8;})struct Box {value:T;}#(type:U with {fn get(self) u8;fn extra(self) u8;}|{fn get(self) u8;})fn usebox(value:Box<U>)u8{return 1;}",
    );
    let proven = program
        .features()
        .checks()
        .find(|c| {
            program
                .types()
                .get(c.actual)
                .and_then(Type::symbol)
                .is_some_and(|s| program.symbols().symbol(s).unwrap().name == "U")
        })
        .unwrap();
    let FeatureStatus::Satisfied { evidence } = &proven.status else {
        panic!("{proven:?}")
    };
    assert_eq!(evidence.len(), 2);
    assert!(evidence.iter().all(|e| e.provided_block.is_some()));
    let program = check(
        "#(type:T with {fn get(self) u8;})struct Box {value:T;}#(type:U with {fn get(self) u8;}|{fn other(self) u8;})fn usebox(value:Box<U>)u8{return 1;}",
    );
    assert!(program.features().deferred().any(|c| {
        program
            .types()
            .get(c.actual)
            .and_then(Type::symbol)
            .is_some_and(|s| program.symbols().symbol(s).unwrap().name == "U")
    }));
}
#[test]
fn requires_completed_previous_pass_without_running_it() {
    let mut program = Program::new(file("struct Foo {}"));
    let errors = FeatureChecker::new().check(&mut program).unwrap_err();
    assert_eq!(errors[0].kind, FeatureErrorKind::PartialTypesRequired);
    assert!(!program.is_resolved());
    assert!(program.types().is_empty());
}

fn feature(ast: &mut ast::SourceFile) -> &mut ast::FeatureTypeAnnotation {
    let ast::Item::Struct(owner) = &mut ast.items[0] else {
        panic!()
    };
    let ast::Annotation::FeatureType(feature) = &mut owner.annotations[0] else {
        panic!()
    };
    feature
}
fn self_type() -> ast::Type {
    ast::Builder::new().ty(&cst("TYPE_SELF", "Self")).unwrap()
}
fn method(member: &mut ast::FeatureTypeMember) -> &mut ast::MethodHeaderDefinition {
    let ast::FeatureTypeMember::Method(header) = member else {
        panic!()
    };
    header
}
#[test]
fn self_and_generic_owner_types_are_substituted_without_changing_original_signatures() {
    let mut ast = file(
        "#(type:T with {fn copy(self: read) u8;})struct Box {value:T;}#(type:E)struct Foo {data:E;fn copy(self: read) u8 {return 1;}}fn usebox(value:Box<Foo<u8>>) u8 {return 1;}",
    );
    method(&mut feature(&mut ast).blocks[0].members[0]).return_type = Some(self_type());
    let ast::Item::Struct(owner) = &mut ast.items[1] else {
        panic!()
    };
    let ast::StructMember::Method(copy) = &mut owner.members[1] else {
        panic!()
    };
    copy.header.return_type = Some(self_type());
    let mut program = prepared(Program::new(ast));
    let originals = program.signatures().clone();
    FeatureChecker::new().check(&mut program).unwrap();
    assert_eq!(program.signatures(), &originals);
    assert!(
        concrete_checks(&program)
            .iter()
            .all(|c| matches!(c.status, FeatureStatus::Satisfied { .. }))
    );
}
#[test]
fn correlates_all_application_arguments_and_handles_generic_implementation_members() {
    let text = "#(type:A)#(type:B with {fn get(self) A;})struct Pair {left:A;right:B;}#(type:E)struct Foo {value:E;fn get(self) E {return;}}fn usepair(value:Pair<u8,Foo<u8>>)u8{return 1;}";
    let program = check(text);
    assert!(
        concrete_checks(&program)
            .iter()
            .all(|c| matches!(c.status, FeatureStatus::Satisfied { .. }))
    );
    let text = text.to_owned() + "fn bad(value:Pair<bool,Foo<u8>>)u8{return 1;}";
    assert!(
        failures(&text)
            .iter()
            .any(|f| f.reason == MemberMismatch::ReturnType)
    );
}
#[test]
fn static_requirements_match_static_associated_methods() {
    // Receiver-free feature headers currently overlap in the parser. Build the
    // existing function-header component directly rather than changing grammar.
    let mut ast = file(&base("fn get(self) u8;", "fn get() u8{return 1;}"));
    let ast::Item::Function(function) = file("fn get() u8{return 1;}").items.remove(0) else {
        panic!()
    };
    feature(&mut ast).blocks[0].members[0] = ast::FeatureTypeMember::Function(function.header);
    let mut program = prepared(Program::new(ast));
    FeatureChecker::new().check(&mut program).unwrap();
    assert!(
        concrete_checks(&program)
            .iter()
            .all(|c| matches!(c.status, FeatureStatus::Satisfied { .. }))
    );
}
#[test]
fn partial_receiver_requirements_resolve_new_contexts_from_saved_type_data() {
    let mut program = program(&base(
        "fn get(self: read{data}) u8;",
        "data:u8;fn get(self: read{data}) u8 {return 1;}",
    ));
    let requirement = program
        .signatures()
        .partial_types()
        .find(|p| matches!(program.types().get(p.base), Some(Type::Parameter { .. })))
        .unwrap()
        .clone();
    let foo = program.type_of_symbol(root(&program, "Foo")).unwrap();
    assert!(
        program
            .field_resolutions()
            .partial_type(requirement.node_id, foo)
            .is_none()
    );
    let before = program.field_resolutions().clone();
    FeatureChecker::new().check(&mut program).unwrap();
    assert_eq!(program.field_resolutions(), &before);
    let context = program
        .features()
        .selections()
        .partial_type(requirement.node_id, foo)
        .unwrap();
    assert_eq!(context.paths.len(), 1);
    assert_eq!(
        context.paths[0].fields[0].symbol,
        program
            .symbols()
            .lookup_local(
                program
                    .symbols()
                    .symbol(root(&program, "Foo"))
                    .unwrap()
                    .member_scope
                    .unwrap(),
                "data"
            )
            .unwrap()
    );
    assert!(
        concrete_checks(&program)
            .iter()
            .all(|c| matches!(c.status, FeatureStatus::Satisfied { .. }))
    );
    assert!(
        failures(&base(
            "fn get(self: read{missing}) u8;",
            "data:u8;fn get(self: read{data}) u8 {return 1;}"
        ))
        .iter()
        .any(|f| matches!(f.reason, MemberMismatch::PartialSelection { .. }))
    );
    assert!(
        failures(&base(
            "fn get(self: read{data}) u8;",
            "data:u8;extra:u8;fn get(self: read{extra}) u8 {return 1;}"
        ))
        .iter()
        .any(|f| f.reason == MemberMismatch::ParameterType)
    );
}
#[test]
fn generic_methods_compare_binders_by_position_and_reject_stronger_bounds() {
    let text = base(
        "#(type:U)fn get(self,value:U) U;",
        "#(type:V)fn get(self,value:V) V{return value;}",
    );
    let program = check(&text);
    assert!(
        concrete_checks(&program)
            .iter()
            .all(|c| matches!(c.status, FeatureStatus::Satisfied { .. }))
    );
    assert!(
        failures(&base(
            "#(type:U)fn get(self,value:U) U;",
            "#(type:V)fn get(self,value:V) u8{return 1;}"
        ))
        .iter()
        .any(|f| f.reason == MemberMismatch::ReturnType)
    );
    assert!(
        failures(&base(
            "#(type:U)fn get(self,value:U) U;",
            "#(type:V with {fn more(self) u8;})fn get(self,value:V) V{return value;}"
        ))
        .iter()
        .any(|f| f.reason == MemberMismatch::GenericBounds)
    );
    let program = check(&base(
        "#(type:U with {fn more(self) u8;})fn get(self,value:U) U;",
        "#(type:V with {fn more(self) u8;})fn get(self,value:V) V{return value;}",
    ));
    assert!(
        concrete_checks(&program)
            .iter()
            .all(|c| matches!(c.status, FeatureStatus::Satisfied { .. }))
    );
}
#[test]
fn visibility_uses_the_requirement_module_and_allows_its_private_members() {
    let text = "#(type:T with {fn get(self) u8;})struct Box {value:T;}fn usebox(value:Box<Foo>)u8{return 1;}use library::Foo;";
    for (visibility, valid) in [("", false), ("pub ", true)] {
        let mut p = Program::new(file(text));
        p.add_module(
            "library",
            file(&format!(
                "pub struct Foo {{{visibility}fn get(self)u8{{return 1;}}}}"
            )),
        )
        .unwrap();
        let mut p = prepared(p);
        let result = FeatureChecker::new().check(&mut p);
        assert_eq!(result.is_ok(), valid, "{result:?}");
        if !valid {
            let errors = result.unwrap_err();
            assert!(errors.iter().any(|e| matches!(&e.kind, FeatureErrorKind::Unsatisfied { alternatives, .. }
                if alternatives.iter().any(|a| a.members.iter().any(|m| m.reason == MemberMismatch::PrivateMember)))));
        }
    }
}
#[test]
fn enum_members_are_checked_in_their_existing_namespace() {
    // Enum ASTs currently contain variants only; a variant cannot be a method.
    assert!(failures("#(type:T with {fn get(self) u8;})struct Box {value:T;}enum Foo {Value}fn usebox(value:Box<Foo>)u8{return 1;}")
        .iter().any(|f| f.reason == MemberMismatch::MissingMember));
}
#[test]
fn clones_reruns_and_upstream_mutations_preserve_or_invalidate_feature_results() {
    let mut p = check(&base("fn get(self) u8;", "fn get(self)u8{return 1;}"));
    let original = p.clone();
    FeatureChecker::new().check(&mut p).unwrap();
    assert_eq!(p.features(), original.features());
    assert_eq!(p.types(), original.types());
    let foo = p.type_of_symbol(root(&p, "Foo")).unwrap();
    assert_eq!(
        p.intern_type(p.types().get(foo).unwrap().clone()).unwrap(),
        foo
    );
    assert!(p.has_feature_checks());
    assert!(p.assign_type(NodeId::new(usize::MAX), foo).is_err());
    assert!(p.has_feature_checks());
    p.assign_type(p.root_node(), foo).unwrap();
    assert!(!p.has_feature_checks());
    assert!(p.features().is_empty());
    assert!(original.has_feature_checks());
    let mut p = original.clone();
    PartialFieldResolver::new().resolve(&mut p).unwrap();
    assert!(!p.has_feature_checks());
    let mut p = original.clone();
    p.intern_type(Type::Tuple(vec![foo, foo])).unwrap();
    assert!(!p.has_feature_checks());
    let mut p = original.clone();
    GenericResolver::new().resolve(&mut p).unwrap();
    assert!(!p.has_feature_checks());
    let mut p = original.clone();
    TypeResolver::new().resolve(&mut p).unwrap();
    assert!(!p.has_feature_checks());
    let mut p = original.clone();
    Resolver::new().resolve(&mut p).unwrap();
    assert!(!p.has_feature_checks());
    let mut p = original;
    p.add_module("newmodule", file("struct Extra {}")).unwrap();
    assert!(!p.has_feature_checks());
}

#[test]
fn a_pending_alternative_does_not_hide_a_complete_proof_or_prove_an_incomplete_one() {
    let template = "#(type:R)#(type:T with {fn pending(self)R;}|{fn get(self) u8;})struct Box {value:T;}struct Foo {fn pending(self)u8{return 1;}fn get(self)u8{return 1;}}#(type:U)fn usebox(value:Box<U,Foo>)u8{return 1;}";
    let p = check(template);
    assert!(
        concrete_checks(&p)
            .iter()
            .all(|c| matches!(c.status, FeatureStatus::Satisfied { .. }))
    );
    let p = check(&template.replace("fn get(self)u8{return 1;}", ""));
    assert!(
        concrete_checks(&p)
            .iter()
            .all(|c| matches!(c.status, FeatureStatus::Deferred { .. }))
    );
}
#[test]
fn failed_alternatives_do_not_publish_invalid_selection_prefixes() {
    let text = "#(type:T with {fn bad(self: read{data.missing})u8;}|{fn get(self)u8;})struct Box {value:T;}struct Inner {value:u8;}struct Foo {data:Inner;fn bad(self: read{data})u8{return 1;}fn get(self)u8{return 1;}}fn usebox(value:Box<Foo>)u8{return 1;}";
    let p = check(text);
    let foo = p.type_of_symbol(root(&p, "Foo")).unwrap();
    let selection = p
        .signatures()
        .partial_types()
        .find(|partial| matches!(p.types().get(partial.base), Some(Type::Parameter { .. })))
        .unwrap();
    // The failed data.missing traversal visited data, but its prefix is not a
    // valid feature result in the concrete Foo context.
    let path = p
        .node(selection.fields)
        .unwrap()
        .as_any()
        .downcast_ref::<ast::PartialFields>()
        .unwrap();
    use crate::ast::Identified;
    assert!(
        p.features()
            .selections()
            .field(path.paths[0].segments[0].node_id().unwrap(), foo)
            .is_none()
    );
}
#[test]
fn validates_materialized_nested_members_without_expanding_recursive_namespaces() {
    let text = "#(type:T with {fn get(self)u8;})struct Required {value:T;}#(type:U)struct Wrapper {nested:Required<U>;}struct Bad {}fn usewrapper(value:Wrapper<Bad>)u8{return 1;}";
    assert!(
        failures(text)
            .iter()
            .any(|f| f.reason == MemberMismatch::MissingMember)
    );
    let p = check("#(type:T)struct Node {next:Node<Node<T>>;}fn node(value:Node<u8>)u8{return 1;}");
    assert!(p.has_feature_checks());
    assert!(p.types().len() < 30);
}
#[test]
fn constructor_constraints_are_checked_against_promised_input_bounds() {
    let p = check(
        "#(type:E with {fn get(self)u8;})struct Vec {value:E;}#(type:T)#(type:C<T>)struct Box {value:C<T>;}fn usebox(value:Box<u8,Vec>)u8{return 1;}",
    );
    assert!(
        p.features()
            .deferred()
            .any(|c| matches!(&c.status, FeatureStatus::Deferred { reasons }
        if reasons.iter().any(|r| matches!(r, PendingFeature::IntrinsicMembers(_)))))
    );
}
#[test]
fn excluded_conditional_types_supply_no_feature_obligations() {
    let mut ast = file(&base("fn get(self) u8;", "fn get(self) u8{return 1;}"));
    // Supply the already-built condition as in the conditional-pass tests.
    let span = Span::default();
    let syntax = cst::Node::from_tree("conditional_package_section", vec![], span);
    ast.items
        .push(ast::Item::Conditional(ast::ConditionalPackageSection {
            condition: ast::ConditionalAnnotation {
                condition: ast::SystemCondition::Comparison(ast::SystemComparison {
                    property: ast::SystemProperty::Os,
                    operator: ast::SystemEquality::Equal,
                    value: ast::SystemValue::Windows,
                    syntax: syntax.clone(),
                    node_id: None,
                    scope_id: None,
                    span,
                }),
                syntax: syntax.clone(),
                node_id: None,
                scope_id: None,
                span,
            },
            items: file("fn excluded(value:Box<Bad>)u8{return 1;}").items,
            syntax,
            node_id: None,
            scope_id: None,
            span,
        }));
    ast.items.extend(file("struct Bad {}").items);
    let mut p = Program::new(ast);
    p.set_target(crate::program::Target {
        os: crate::program::OperatingSystem::Linux,
        arch: crate::program::Architecture::X86_64,
    });
    let mut p = prepared(p);
    FeatureChecker::new().check(&mut p).unwrap();
    for node in p.node_ids().filter(|&n| p.is_active(n) == Some(false)) {
        assert!(p.features().checks().all(|c| c.key.node_id != node));
        assert!(p.node(node).is_some());
    }
}

#[test]
fn universal_method_binders_remain_rigid_inside_nested_feature_members() {
    let text = base(
        "#(type:U with {fn more(self) U;})fn get(self,value:U) U;",
        "#(type:V with {fn more(self) u8;})fn get(self,value:V) V{return value;}",
    );
    assert!(
        failures(&text)
            .iter()
            .any(|f| f.reason == MemberMismatch::GenericBounds)
    );
    let text = base(
        "#(type:U with {fn more(self) u8;})fn get(self,value:U) U;",
        "#(type:V with {fn more(self) V;})fn get(self,value:V) V{return value;}",
    );
    assert!(
        failures(&text)
            .iter()
            .any(|f| f.reason == MemberMismatch::GenericBounds)
    );
}

#[test]
fn allowed_type_lists_accept_exact_members_and_reject_other_types_transactionally() {
    for actual in [
        "i8", "i16", "i32", "i64", "isize", "u8", "u16", "u32", "u64", "usize",
    ] {
        let text = format!(
            "#(type:I is i8|i16|i32|i64|isize|u8|u16|u32|u64|usize)enum Bound{{Unbounded,Included(I),Excluded(I)}}fn usebound(value:Bound<{actual}>){{}}"
        );
        let p = check(&text);
        let owner = p.symbols().symbol(root(&p, "Bound")).unwrap();
        let parameter = owner.generic_parameters[0];
        let restriction = p.signatures().restriction(parameter).unwrap();
        assert_eq!(restriction.alternatives.len(), 10);
        let origin = p.node(restriction.declaration).unwrap();
        assert!(origin.as_any().is::<ast::TypeRestriction>());
        assert!(p.scope_of(restriction.declaration).is_some());
        assert!(
            p.features().checks().any(|c| c.key.parameter == parameter
                && matches!(c.status, FeatureStatus::Satisfied { .. }))
        );
    }
    for actual in ["bool", "f64", "str", "(u8,u8)"] {
        let mut p = program(&format!(
            "#(type:I is u8|u16)enum Bound{{Included(I)}}fn usebound(value:Bound<{actual}>){{}}"
        ));
        let before = p.clone();
        let errors = FeatureChecker::new().check(&mut p).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| matches!(e.kind, FeatureErrorKind::TypeRestriction { .. })),
            "{errors:?}"
        );
        assert_eq!(p.typing(), before.typing());
    }
}

#[test]
fn allowed_types_and_method_blocks_are_both_required() {
    let prefix = "struct A{fn len(self: read)u8{return 1;}}struct B{}struct C{fn len(self: read)u8{return 1;}}#(type:T is A|B with {fn len(self: read)u8;})struct Box{value:T;}";
    check(&format!("{prefix}fn f(value:Box<A>){{}}"));
    let mut p = program(&format!("{prefix}fn f(value:Box<B>){{}}"));
    assert!(
        FeatureChecker::new()
            .check(&mut p)
            .unwrap_err()
            .iter()
            .any(|e| matches!(e.kind, FeatureErrorKind::Unsatisfied { .. }))
    );
    let mut p = program(&format!("{prefix}fn f(value:Box<C>){{}}"));
    assert!(
        FeatureChecker::new()
            .check(&mut p)
            .unwrap_err()
            .iter()
            .any(|e| matches!(e.kind, FeatureErrorKind::TypeRestriction { .. }))
    );
}

#[test]
fn dependent_allowed_lists_are_substituted_and_forwarded() {
    check("#(type:A)#(type:B is A)struct Same{value:B;}fn f(value:Same<u8,u8>){}");
    let mut p = program("#(type:A)#(type:B is A)struct Same{value:B;}fn f(value:Same<u8,u16>){}");
    assert!(FeatureChecker::new().check(&mut p).is_err());
    let p = check("#(type:I is u8|u16)struct Small{value:I;}#(type:T is u8)fn f(value:Small<T>){}");
    assert!(
        p.features()
            .checks()
            .any(|c| matches!(c.status, FeatureStatus::Satisfied { .. }))
    );
    let p = check("#(type:I is u8|u16)struct Small{value:I;}#(type:T)fn f(value:Small<T>){}");
    assert!(
        p.features()
            .deferred()
            .any(|c| matches!(c.status, FeatureStatus::Deferred { .. }))
    );
}

#[test]
fn is_bounds_on_generic_methods_allow_broader_but_not_stronger_implementations() {
    for provided in ["", " is u8|u16", " is u8|u16|u32"] {
        check(&base(
            "#(type:U is u8|u16)fn get(self,value:U)U;",
            &format!("#(type:V{provided})fn get(self,value:V)V{{return value;}}"),
        ));
    }
    for (required, provided) in [
        ("", " is u8"),
        (" is u8|u16", " is u8"),
        (" is u8", " is bool"),
    ] {
        assert!(
            failures(&base(
                &format!("#(type:U{required})fn get(self,value:U)U;"),
                &format!("#(type:V{provided})fn get(self,value:V)V{{return value;}}")
            ))
            .iter()
            .any(|f| f.reason == MemberMismatch::GenericBounds)
        );
    }
}

#[test]
fn higher_kind_constraints_preserve_promised_input_domains_and_allowed_constructors() {
    check(
        "#(type:E is u8|u16)struct Vec{value:E;}#(type:T is u8)#(type:C<T>)struct Box{value:C<T>;}fn f(value:Box<u8,Vec>){}",
    );
    let mut p = program(
        "#(type:E is u8)struct Vec{value:E;}#(type:T is u8|u16)#(type:C<T>)struct Box{value:C<T>;}fn f(value:Box<u16,Vec>){}",
    );
    assert!(FeatureChecker::new().check(&mut p).is_err());
    let prefix = "#(type:E)struct Vec{value:E;}#(type:E)struct Other{value:E;}#(type:T)#(type:C<T> is Vec<T>)struct Box{value:C<T>; }";
    check(&format!("{prefix}fn f(value:Box<u8,Vec>){{}}"));
    let mut p = program(&format!("{prefix}fn f(value:Box<u8,Other>){{}}"));
    assert!(FeatureChecker::new().check(&mut p).is_err());
}

#[test]
fn a_finite_allowed_domain_can_prove_method_bounds_for_every_alternative() {
    check(
        "struct A{fn len(self: read)u8{return 1;}}struct B{fn len(self: read)u8{return 1;}}#(type:T with {fn len(self: read)u8;})struct Box{value:T;}#(type:U is A|B)fn f(value:Box<U>){}",
    );
    let prefix = "struct A{fn len(self: read)u8{return 1;}}struct B{}#(type:T with {#(type:U is A|B)fn get(self,v:U)U;})struct Box{value:T;}struct Foo{#(type:V with {fn len(self: read)u8;})fn get(self,v:V)V{return v;}}";
    assert!(
        failures(&format!("{prefix}fn f(value:Box<Foo>){{}}"))
            .iter()
            .any(|f| f.reason == MemberMismatch::GenericBounds)
    );
}

#[test]
fn related_generic_method_binders_remain_universal_in_allowed_types() {
    check(&base(
        "#(type:A)#(type:B is A)fn get(self,a:A,b:B)B;",
        "#(type:C)#(type:D is C)fn get(self,a:C,b:D)D{return b;}",
    ));
    assert!(
        failures(&base(
            "#(type:A)#(type:B is A)fn get(self,a:A,b:B)B;",
            "#(type:C)#(type:D is u8)fn get(self,a:C,b:D)D{return b;}"
        ))
        .iter()
        .any(|f| f.reason == MemberMismatch::GenericBounds)
    );
}

#[test]
fn higher_kind_generic_method_bounds_compare_applied_allowed_types() {
    let source = base(
        "#(type:E)#(type:C<E> is Vec<E>)fn get(self,value:C<E>)C<E>;",
        "#(type:F)#(type:D<F> is Vec<F>)fn get(self,value:D<F>)D<F>{return value;}",
    );
    check(&format!(
        "#(type:Element)struct Vec{{value:Element;}}{source}"
    ));
}
