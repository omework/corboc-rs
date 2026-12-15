use super::*;
use crate::types::Type;
use crate::{
    cst, feature_checker::FeatureChecker, generic_resolver::GenericResolver, grammar,
    partial_resolver::PartialFieldResolver, resolver::Resolver, type_resolver::TypeResolver,
};
use std::collections::HashSet;

fn cst(root: &str, text: &str) -> cst::Node {
    let mut grammar = grammar::Parser::new(include_str!("../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut source = cst::consumer::Source::new(text);
    cst::consumer::Parser::new(grammar.grammar, &mut source)
        .parse_production(root)
        .unwrap_or_else(|e| panic!("{root}: {text}: {e}"))
}
fn file(text: &str) -> ast::SourceFile {
    ast::Builder::new()
        .source_file(&cst("source_file", text))
        .unwrap()
}
fn prepared(mut p: Program) -> Program {
    Resolver::new().resolve(&mut p).unwrap();
    TypeResolver::new().resolve(&mut p).unwrap();
    generic_and_features(&mut p);
    p
}
fn generic_and_features(p: &mut Program) {
    GenericResolver::new().resolve(p).unwrap();
    PartialFieldResolver::new().resolve(p).unwrap();
    FeatureChecker::new().check(p).unwrap();
}
fn typed(mut p: Program) -> Program {
    ExpressionTyper::new().resolve(&mut p).unwrap();
    p
}
fn resolve(text: &str) -> Program {
    typed(prepared(Program::new(file(text))))
}
fn expression(root: &str, text: &str) -> ast::Expression {
    ast::Builder::new().expression(&cst(root, text)).unwrap()
}
fn variable<'a>(p: &'a Program, name: &str) -> &'a ast::VariableDeclaration {
    p.node_ids()
        .find_map(|n| {
            let v = p
                .node(n)?
                .as_any()
                .downcast_ref::<ast::VariableDeclaration>()?;
            matches!(&v.binding, ast::Binding::Name(n) if n.text == name).then_some(v)
        })
        .unwrap()
}
fn symbol(p: &Program, name: &str) -> SymbolId {
    p.symbols()
        .symbols()
        .iter()
        .find(|s| s.name == name)
        .unwrap()
        .id
}
fn initializer(p: &Program, name: &str) -> NodeId {
    id(&variable(p, name).initializer)
}
fn builtin(p: &Program, node: NodeId, expected: B) {
    assert_eq!(
        p.resolved_type(node),
        Some(&Type::Builtin(expected)),
        "{node:?}"
    );
    assert_eq!(p.expression_types().type_of(node), p.type_of(node));
}
fn numeric(p: &Program, name: &str, kind: B, defaulted: bool) {
    let node = initializer(p, name);
    builtin(p, node, kind);
    let numeric = p.expression_types().numeric(node).unwrap();
    assert_eq!(numeric.defaulted, defaulted);
    assert_eq!(numeric.ty, p.type_of(node).unwrap());
}
fn errors(text: &str) -> Vec<ExpressionTypeError> {
    let mut p = prepared(Program::new(file(text)));
    let before = p.clone();
    let errors = ExpressionTyper::new().resolve(&mut p).unwrap_err();
    assert_eq!(p.types(), before.types());
    assert_eq!(p.node_types(), before.node_types());
    assert_eq!(p.symbol_types(), before.symbol_types());
    assert_eq!(p.expression_types(), before.expression_types());
    assert_eq!(p.features(), before.features());
    for e in &errors {
        assert_eq!(e.span, p.node(e.node_id).unwrap().span());
    }
    errors
}
#[test]
fn defaults_to_i64_and_f64_after_explicit_context_has_propagated() {
    let p = resolve("fn main(){let integer=42;let float=1.5;let small:u8=3;let precise:f32=.5;}");
    numeric(&p, "integer", B::I64, true);
    numeric(&p, "float", B::F64, true);
    numeric(&p, "small", B::U8, false);
    numeric(&p, "precise", B::F32, false);
    assert!(p.has_expression_types());
    assert!(!p.has_deferred_expressions());
}
#[test]
fn types_boolean_unicode_character_and_decoded_string_values_without_rebuilding_them() {
    let mut ast = file("fn main(){let boolean=0;let character=0;let string=0;}");
    let ast::Item::Function(function) = &mut ast.items[0] else {
        panic!()
    };
    for (statement, (root, text)) in function.body.statements.iter_mut().zip([
        ("TRUE", "true"),
        ("LITERAL_CHAR", "'é'"),
        ("LITERAL_STR", "\"hello\\n世界\""),
    ]) {
        let ast::Statement::Variable(v) = statement else {
            panic!()
        };
        v.initializer = ast::Builder::new().expression(&cst(root, text)).unwrap();
    }
    let before = prepared(Program::new(ast));
    let p = typed(before.clone());
    for (name, kind) in [
        ("boolean", B::Bool),
        ("character", B::Char),
        ("string", B::Str),
    ] {
        builtin(&p, initializer(&p, name), kind);
        assert_eq!(p.ast(), before.ast());
    }
    let ast::Expression::Literal(ast::Literal::String(string)) =
        &variable(&p, "string").initializer
    else {
        panic!()
    };
    assert_eq!(string.value, "hello\n世界");
    assert_eq!(p.node(id(string)).unwrap().syntax(), &string.syntax);
}
#[test]
fn propagates_context_back_through_aliases_and_tuple_elements_before_defaulting() {
    let p = resolve(
        "fn main()u8{let first=1;let alias=first;let pair=(alias,2.0);let copied:(u8,f32)=pair;return alias;}",
    );
    numeric(&p, "first", B::U8, false);
    builtin(&p, initializer(&p, "alias"), B::U8);
    let ast::Expression::Tuple(pair) = &variable(&p, "pair").initializer else {
        panic!()
    };
    builtin(&p, id(&pair.elements[1]), B::F32);
    assert!(
        !p.expression_types()
            .numeric(id(&pair.elements[1]))
            .unwrap()
            .defaulted
    );
    for name in ["first", "alias"] {
        assert_eq!(
            p.type_of_symbol(symbol(&p, name)),
            p.type_of(initializer(&p, "first"))
        );
    }
}
#[test]
fn infers_nested_tuples_and_tuple_bindings_with_canonical_identity() {
    let p = resolve(
        "fn main(){let pair=(1,(2.0,3));let (first,nested)=pair;let again=(first,nested);}",
    );
    let pair = p.type_of(initializer(&p, "pair")).unwrap();
    assert_eq!(p.type_of(initializer(&p, "again")), Some(pair));
    let Type::Tuple(elements) = p.types().get(pair).unwrap() else {
        panic!()
    };
    assert_eq!(p.types().get(elements[0]), Some(&Type::Builtin(B::I64)));
    assert!(matches!(p.types().get(elements[1]), Some(Type::Tuple(_))));
    assert_eq!(p.type_of_symbol(symbol(&p, "first")), Some(elements[0]));
    assert_eq!(p.type_of_symbol(symbol(&p, "nested")), Some(elements[1]));
    assert_eq!(p.type_of(id(variable(&p, "pair"))), Some(pair));
}
#[test]
fn names_reuse_saved_bindings_including_shadowing_generic_parameters_and_receivers() {
    let mut ast = file(
        "#(type:T)fn identity(value:T)T{let copy=value;return copy;}struct Foo{data:u8;fn whole(self)Foo{let own=0;return own;}fn part(self: read{data})u8{let piece=0;return 1;}}fn shadow(value:u8)u8{let copied=value;{let value:f32=.5;let inner=value;}return copied;}",
    );
    // SELF and NAME overlap in full expression parsing; isolate recognition.
    let ast::Item::Struct(owner) = &mut ast.items[1] else {
        panic!()
    };
    for member in &mut owner.members[1..] {
        let ast::StructMember::Method(method) = member else {
            panic!()
        };
        let ast::Statement::Variable(local) = &mut method.body.statements[0] else {
            panic!()
        };
        local.initializer = expression("SELF", "self");
    }
    let p = typed(prepared(Program::new(ast)));
    assert_eq!(
        p.type_of(initializer(&p, "copy")),
        p.type_of_symbol(symbol(&p, "value"))
    );
    assert!(matches!(
        p.resolved_type(initializer(&p, "own")),
        Some(Type::Struct { .. })
    ));
    assert!(matches!(
        p.resolved_type(initializer(&p, "piece")),
        Some(Type::Partial { .. })
    ));
    builtin(&p, initializer(&p, "inner"), B::F32);
}
#[test]
fn constants_and_qualified_module_names_use_existing_declarations() {
    let mut ast = file("const COPY:u16=0;fn main()u16{let local=0;return 0;}");
    let path = cst::Node::from_tree(
        "PACKAGE_PATH",
        vec![
            cst("NAME", "library"),
            cst("DOUBLE_COLON", "::"),
            cst("CONST_NAME", "VALUE"),
        ],
        Span::default(),
    );
    let import = cst::Node::from_tree(
        "import",
        vec![cst("USE", "use"), path, cst("SEMICOLON", ";")],
        Span::default(),
    );
    ast.items
        .insert(0, ast::Builder::new().item(&import).unwrap());
    let ast::Item::Constant(copy) = &mut ast.items[1] else {
        panic!()
    };
    copy.value = expression("CONST_NAME", "VALUE");
    let ast::Item::Function(main) = &mut ast.items[2] else {
        panic!()
    };
    let ast::Statement::Variable(local) = &mut main.body.statements[0] else {
        panic!()
    };
    local.initializer = expression("CONST_NAME", "VALUE");
    let ast::Statement::Return(ret) = &mut main.body.statements[1] else {
        panic!()
    };
    ret.value = Some(expression("REMOTE_CONST", "library::VALUE"));
    let mut p = Program::new(ast);
    p.add_module("library", file("pub const VALUE:u16=42;"))
        .unwrap();
    let before = prepared(p);
    let p = typed(before.clone());
    builtin(&p, initializer(&p, "local"), B::U16);
    let source = p.symbols().symbol(symbol(&p, "VALUE")).unwrap();
    assert_eq!(source.module, p.module_of(source.declaration).unwrap());
    assert_eq!(p.resolutions(), before.resolutions());
    assert_eq!(p.symbols(), before.symbols());
    for node in p
        .node_ids()
        .filter(|&n| p.node(n).unwrap().as_any().is::<ast::NameExpression>())
    {
        assert_eq!(
            p.type_of(node),
            p.type_of_symbol(p.symbol_of(node).unwrap())
        );
    }
}
#[test]
fn specializes_empty_enum_values_and_reads_cached_associated_constants() {
    let mut ast = file(
        "enum Choice<T>{None,Some(T)}#(type:T)struct Foo{const VALUE:u8=1;}fn main()Choice<u8>{let value=0;let constant=0;return value;}",
    );
    let ast::Item::Function(main) = &mut ast.items[2] else {
        panic!()
    };
    let ast::Statement::Variable(value) = &mut main.body.statements[0] else {
        panic!()
    };
    value.initializer = expression("variant_value", "Choice::None");
    let ast::Expression::Name(name) = &mut value.initializer else {
        panic!()
    };
    name.path.segments[0]
        .type_arguments
        .push(ast::Builder::new().ty(&cst("TYPE", "u8")).unwrap());
    let ast::Statement::Variable(constant) = &mut main.body.statements[1] else {
        panic!()
    };
    constant.initializer = expression("REMOTE_CONST", "Foo<u16>::VALUE");
    let p = typed(prepared(Program::new(ast)));
    let ty = p.type_of(initializer(&p, "value")).unwrap();
    let Type::Enum { arguments, .. } = p.types().get(ty).unwrap() else {
        panic!()
    };
    assert_eq!(p.types().get(arguments[0]), Some(&Type::Builtin(B::U8)));
    builtin(&p, initializer(&p, "constant"), B::U8);
    assert_eq!(p.type_of_symbol(symbol(&p, "value")), Some(ty));
}
#[test]
fn contextual_return_and_function_tail_types_apply_only_to_their_own_callable() {
    let p = resolve("fn outer()u8{let closure=|value|{return 1;};return 2;}fn tail()f32{.5}");
    let mut integers: Vec<_> = p
        .node_ids()
        .filter(|&n| p.node(n).unwrap().as_any().is::<ast::IntegerLiteral>())
        .collect();
    integers.sort();
    builtin(&p, integers[0], B::I64);
    builtin(&p, integers[1], B::U8);
    let float = p
        .node_ids()
        .find(|&n| p.node(n).unwrap().as_any().is::<ast::FloatLiteral>())
        .unwrap();
    builtin(&p, float, B::F32);
    assert!(p.has_deferred_expressions());
}
#[test]
fn omitted_return_annotations_are_preserved_while_body_literals_receive_defaults() {
    let p = resolve("fn main(){return 1;}");
    assert!(
        p.signature(symbol(&p, "main"))
            .unwrap()
            .return_type
            .is_none()
    );
    let literal = p
        .node_ids()
        .find(|&n| p.node(n).unwrap().as_any().is::<ast::IntegerLiteral>())
        .unwrap();
    builtin(&p, literal, B::I64);
    assert!(p.expression_types().numeric(literal).unwrap().defaulted);
}
#[test]
fn context_mismatches_and_tuple_shape_errors_fail_transactionally() {
    for (text, expected) in [
        ("fn main(){let value:u8=\"text\";}", "type"),
        ("fn main(){let value:u8=.5;}", "numeric"),
        ("fn main(){let value:f32=1;}", "numeric"),
        ("fn main(){let (a,b)=(1,2,3);}", "arity"),
        (
            "fn main(){let value:(u8,(f32,u8))=(1,(2.0,\"bad\"));}",
            "type",
        ),
        ("fn main()u8{return \"bad\";}", "type"),
    ] {
        let errors = errors(text);
        assert!(
            errors.iter().any(|e| match (&e.kind, expected) {
                (ExpressionTypeErrorKind::TypeMismatch { .. }, "type")
                | (ExpressionTypeErrorKind::NumericType { .. }, "numeric")
                | (ExpressionTypeErrorKind::TupleArity { .. }, "arity")
                | (ExpressionTypeErrorKind::ExpectedTuple { .. }, "tuple") => true,
                _ => false,
            }),
            "{text}: {errors:?}"
        );
    }
}
#[test]
fn pending_calls_and_their_expected_types_do_not_turn_into_completed_expressions() {
    let p = resolve(
        "fn make(value:u8)u8{return value;}fn main()u8{let value:u8=make(1);return value;}",
    );
    let call = initializer(&p, "value");
    assert_eq!(p.type_of(call), None);
    let pending = p.expression_types().pending(call).unwrap();
    assert_eq!(
        pending.reason,
        PendingExpression::Unsupported(ExpressionForm::Call)
    );
    assert_eq!(
        p.types().get(pending.expected.unwrap()),
        Some(&Type::Builtin(B::U8))
    );
    let ast::Expression::Call(call) = &variable(&p, "value").initializer else {
        panic!()
    };
    assert!(matches!(
        p.expression_types()
            .pending(id(&*call.callee))
            .unwrap()
            .reason,
        PendingExpression::CallableType(_)
    ));
    builtin(&p, id(&call.arguments[0].value), B::I64);
}
#[test]
fn partial_tuple_bindings_keep_known_elements_when_other_elements_are_pending() {
    let p = resolve(
        "fn make()u8{return 1;}fn main(){let pair=(2,make());let (known,unknown)=pair;let copy=known;}",
    );
    assert_eq!(p.type_of(initializer(&p, "pair")), None);
    assert_eq!(p.type_of_symbol(symbol(&p, "unknown")), None);
    builtin(&p, initializer(&p, "copy"), B::I64);
    assert_eq!(
        p.type_of_symbol(symbol(&p, "known")),
        p.type_of(initializer(&p, "copy"))
    );
}
#[test]
fn generic_partial_parameters_and_inferred_closure_parameters_remain_pending() {
    let p = resolve(
        "#(type:T)fn partial(value: read T{data})u8{let copy=value;return 1;}fn main(){let closure=|parameter|{let local=parameter;};}",
    );
    assert!(matches!(
        p.expression_types()
            .pending(initializer(&p, "copy"))
            .unwrap()
            .reason,
        PendingExpression::PartialParameter(_)
    ));
    assert!(matches!(
        p.expression_types()
            .pending(initializer(&p, "local"))
            .unwrap()
            .reason,
        PendingExpression::SymbolType(_)
    ));
    assert_eq!(p.type_of_symbol(symbol(&p, "copy")), None);
    assert_eq!(p.type_of_symbol(symbol(&p, "local")), None);
}
#[test]
fn parenthesized_values_reuse_the_existing_expression_node() {
    let mut ast = file("fn main()u8{let value=1;return value;}");
    let ast::Item::Function(main) = &mut ast.items[0] else {
        panic!()
    };
    let ast::Statement::Variable(value) = &mut main.body.statements[0] else {
        panic!()
    };
    value.initializer = expression("expression", "(((1)))");
    let p = typed(prepared(Program::new(ast)));
    numeric(&p, "value", B::U8, false);
    assert_eq!(p.expression_types().resolved().len(), 2);
}
#[test]
fn every_published_result_preserves_prior_resources_and_navigates_existing_ast_data() {
    let before = prepared(Program::new(file(
        "fn main(){let first=1;let tuple=(first,2.0);}",
    )));
    let p = typed(before.clone());
    assert_eq!(p.ast(), before.ast());
    assert_eq!(p.symbols(), before.symbols());
    assert_eq!(p.resolutions(), before.resolutions());
    assert_eq!(p.signatures(), before.signatures());
    assert_eq!(p.generics(), before.generics());
    assert_eq!(p.features(), before.features());
    assert_eq!(p.field_resolutions(), before.field_resolutions());
    for (&node, &ty) in before.node_types() {
        assert_eq!(p.type_of(node), Some(ty));
    }
    for (&symbol, &ty) in before.symbol_types() {
        assert_eq!(p.type_of_symbol(symbol), Some(ty));
    }
    for (node, ty) in p.expression_types().resolved() {
        assert!(p.node(node).is_some());
        assert!(p.types().get(ty).is_some());
        assert_eq!(p.type_of(node), Some(ty));
    }
    assert!(
        p.has_feature_checks()
            && p.has_partial_types()
            && p.has_generic_types()
            && p.has_declaration_types()
    );
}
#[test]
fn requires_previous_results_without_running_earlier_passes() {
    let mut p = Program::new(file("fn main(){let value=1;}"));
    let before = p.clone();
    let errors = ExpressionTyper::new().resolve(&mut p).unwrap_err();
    assert_eq!(
        errors[0].kind,
        ExpressionTypeErrorKind::FeatureChecksRequired
    );
    assert_eq!(p.ast(), before.ast());
    assert_eq!(p.types(), before.types());
    assert!(!p.is_resolved());
}
#[test]
fn reruns_and_clones_keep_types_and_default_origins_stable() {
    let mut p = resolve("fn main(){let value=1;let (first,second)=(value,2.0);}");
    let before = p.clone();
    ExpressionTyper::new().resolve(&mut p).unwrap();
    assert_eq!(p.expression_types(), before.expression_types());
    assert_eq!(p.types(), before.types());
    assert_eq!(p.node_types(), before.node_types());
    assert_eq!(p.symbol_types(), before.symbol_types());
    let value = initializer(&p, "value");
    numeric(&p, "value", B::I64, true);
    p.assign_type(value, p.type_of(value).unwrap()).unwrap();
    assert!(!p.has_expression_types());
    assert!(before.has_expression_types());
    assert!(p.type_of(value).is_some());
}

#[test]
fn untyped_tuple_binding_rejects_non_tuple_and_malformed_tuple_nodes() {
    let mut ast = file("fn main(){let (a,b)=(1,2);}");
    let ast::Item::Function(main) = &mut ast.items[0] else {
        panic!()
    };
    let ast::Statement::Variable(local) = &mut main.body.statements[0] else {
        panic!()
    };
    local.initializer = expression("LITERAL_INT", "1");
    let mut p = prepared(Program::new(ast));
    let errors = ExpressionTyper::new().resolve(&mut p).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| matches!(e.kind, ExpressionTypeErrorKind::ExpectedTuple { .. }))
    );

    let mut ast = file("fn main(){let value=(1,2);}");
    let ast::Item::Function(main) = &mut ast.items[0] else {
        panic!()
    };
    let ast::Statement::Variable(local) = &mut main.body.statements[0] else {
        panic!()
    };
    let ast::Expression::Tuple(tuple) = &mut local.initializer else {
        panic!()
    };
    tuple.elements.pop();
    let mut p = prepared(Program::new(ast));
    let errors = ExpressionTyper::new().resolve(&mut p).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.kind == ExpressionTypeErrorKind::InvalidTupleArity(1))
    );
}
#[test]
fn missing_saved_names_and_parameter_types_are_reported_without_rebuilding_them() {
    let mut p = prepared(Program::new(file("fn main(value:u8)u8{return value;}")));
    p.install_resolution(
        p.symbols().clone(),
        p.node_scopes().clone(),
        crate::symbol::ResolutionTable::default(),
        HashSet::new(),
    );
    TypeResolver::new().resolve(&mut p).unwrap();
    generic_and_features(&mut p);
    let errors = ExpressionTyper::new().resolve(&mut p).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.kind == ExpressionTypeErrorKind::MissingNameBinding)
    );
    assert!(p.resolutions().is_empty());

    let mut p = prepared(Program::new(file("fn main(value:u8)u8{return value;}")));
    let target = symbol(&p, "value");
    let mut symbols = p.symbol_types().clone();
    symbols.remove(&target);
    p.install_declaration_types(
        p.types().clone(),
        p.node_types().clone(),
        symbols,
        p.signatures().clone(),
    );
    generic_and_features(&mut p);
    let errors = ExpressionTyper::new().resolve(&mut p).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.kind == ExpressionTypeErrorKind::MissingSymbolType(target))
    );
    assert_eq!(p.type_of_symbol(target), None);
}
#[test]
fn invalidation_removes_only_expression_owned_bindings_and_preserves_prior_types() {
    let p = resolve("fn main(value:u8)u8{let inferred=1;let fixed:u8=2;return value;}");
    let inferred = symbol(&p, "inferred");
    let fixed = symbol(&p, "fixed");
    let inferred_node = initializer(&p, "inferred");
    let fixed_type = p.type_of_symbol(fixed).unwrap();
    for stage in 0..5 {
        let mut next = p.clone();
        match stage {
            0 => FeatureChecker::new().check(&mut next).unwrap(),
            1 => PartialFieldResolver::new().resolve(&mut next).unwrap(),
            2 => GenericResolver::new().resolve(&mut next).unwrap(),
            3 => TypeResolver::new().resolve(&mut next).unwrap(),
            4 => Resolver::new().resolve(&mut next).unwrap(),
            _ => unreachable!(),
        }
        assert!(!next.has_expression_types());
        assert!(next.expression_types().is_empty());
        assert_eq!(next.type_of(inferred_node), None);
        assert_eq!(next.type_of_symbol(inferred), None);
        if stage < 3 {
            assert_eq!(next.type_of_symbol(fixed), Some(fixed_type));
        }
    }
    let mut next = p.clone();
    assert!(
        next.assign_type(NodeId::new(usize::MAX), fixed_type)
            .is_err()
    );
    assert!(
        next.intern_type(Type::Tuple(vec![TypeId::new(usize::MAX); 2]))
            .is_err()
    );
    assert!(next.has_expression_types());
    next.intern_type(Type::Builtin(B::U8)).unwrap();
    assert!(next.has_expression_types());
    next.intern_type(Type::Builtin(B::Char)).unwrap();
    assert!(!next.has_expression_types());
    assert_eq!(next.type_of(inferred_node), None);
    assert_eq!(next.type_of_symbol(fixed), Some(fixed_type));
    let mut next = p.clone();
    next.add_module("extra", file("struct Extra{}")).unwrap();
    assert!(!next.has_expression_types());
    let mut next = p;
    next.set_target(crate::program::Target {
        os: crate::program::OperatingSystem::Linux,
        arch: crate::program::Architecture::Aarch64,
    });
    assert!(!next.has_expression_types());
}
#[test]
fn inactive_source_nodes_and_literal_annotations_are_not_expression_inputs() {
    let mut ast = file("fn main()#(stack_region:max_size=1K,count=2){let value=1;}");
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
            items: file("fn excluded(){let bad:u8=\"wrong\";}").items,
            syntax,
            node_id: None,
            scope_id: None,
            span,
        }));
    let mut p = Program::new(ast);
    p.set_target(crate::program::Target {
        os: crate::program::OperatingSystem::Linux,
        arch: crate::program::Architecture::X86_64,
    });
    let p = typed(prepared(p));
    for node in p.node_ids().filter(|&n| p.is_active(n) == Some(false)) {
        assert_eq!(p.type_of(node), None);
        assert!(p.expression_types().pending(node).is_none());
        assert!(p.node(node).is_some());
    }
    for node in p
        .node_ids()
        .filter(|&n| p.node(n).unwrap().as_any().is::<ast::SizeLiteral>())
    {
        assert_eq!(p.type_of(node), None);
    }
    assert_eq!(p.expression_types().resolved().len(), 1);
}

#[test]
fn match_pattern_literals_wait_for_pattern_typing() {
    let p = resolve("fn main(value:u8){match value{1=>{let literal=2;}}}");
    let pattern = p
        .node_ids()
        .find(|&n| p.node(n).unwrap().as_any().is::<ast::LiteralPattern>())
        .unwrap();
    let pattern = p
        .node(pattern)
        .unwrap()
        .as_any()
        .downcast_ref::<ast::LiteralPattern>()
        .unwrap();
    assert_eq!(p.type_of(id(&pattern.literal)), None);
    builtin(&p, initializer(&p, "literal"), B::I64);
}
#[test]
fn missing_cached_associated_member_types_are_not_rebuilt() {
    let mut ast = file("#(type:T)struct Foo{const VALUE:u8=1;}fn main(){let local=0;}");
    let ast::Item::Function(main) = &mut ast.items[1] else {
        panic!()
    };
    let ast::Statement::Variable(local) = &mut main.body.statements[0] else {
        panic!()
    };
    local.initializer = expression("REMOTE_CONST", "Foo<u16>::VALUE");
    let mut p = prepared(Program::new(ast));
    let ast::Expression::Name(name) = &variable(&p, "local").initializer else {
        panic!()
    };
    let owner = p
        .generics()
        .application(id(&name.path.segments[0]))
        .unwrap()
        .ty;
    let mut generics = p.generics().clone();
    generics.specializations.remove(&owner);
    p.install_generic_types(p.types().clone(), generics);
    PartialFieldResolver::new().resolve(&mut p).unwrap();
    FeatureChecker::new().check(&mut p).unwrap();
    let before = p.clone();
    let errors = ExpressionTyper::new().resolve(&mut p).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.kind == ExpressionTypeErrorKind::MissingSpecialization(symbol(&p, "VALUE")))
    );
    assert_eq!(p.generics(), before.generics());
    assert_eq!(p.types(), before.types());
}

#[test]
fn compound_expressions_preserve_pending_status_and_still_type_their_leaves() {
    let p = resolve(
        "struct Foo{data:u8;}fn main(value:Foo)u8{let field=value.data;let index=field[1];let unary=-2;let sum:u8=3+4;return 0;}",
    );
    for (name, form) in [
        ("field", ExpressionForm::FieldAccess),
        ("index", ExpressionForm::Index),
        ("unary", ExpressionForm::Unary),
        ("sum", ExpressionForm::Binary),
    ] {
        let node = initializer(&p, name);
        assert_eq!(p.type_of(node), None);
        assert_eq!(
            p.expression_types().pending(node).unwrap().reason,
            PendingExpression::Unsupported(form)
        );
    }
    let ast::Expression::FieldAccess(field) = &variable(&p, "field").initializer else {
        panic!()
    };
    assert!(matches!(
        p.resolved_type(id(&*field.receiver)),
        Some(Type::Struct { .. })
    ));
    let ast::Expression::Index(index) = &variable(&p, "index").initializer else {
        panic!()
    };
    builtin(&p, id(&*index.index), B::I64);
    let ast::Expression::Unary(unary) = &variable(&p, "unary").initializer else {
        panic!()
    };
    builtin(&p, id(&*unary.operand), B::I64);
    assert!(
        p.expression_types()
            .numeric(id(&*unary.operand))
            .unwrap()
            .defaulted
    );
}
#[test]
fn question_return_values_reuse_the_enclosing_explicit_return_context() {
    let mut ast = file("fn make()u8{return 1;}fn main()u8{let value=0;return 3;}");
    let ast::Item::Function(main) = &mut ast.items[1] else {
        panic!()
    };
    let ast::Statement::Variable(local) = &mut main.body.statements[0] else {
        panic!()
    };
    local.initializer = expression("question_expression", "make()?.return(2)");
    let p = typed(prepared(Program::new(ast)));
    let ast::Expression::Question(question) = &variable(&p, "value").initializer else {
        panic!()
    };
    let ast::QuestionAction::Return { value: Some(value) } = &question.suffix.action else {
        panic!()
    };
    builtin(&p, id(&**value), B::U8);
    assert!(
        !p.expression_types()
            .numeric(id(&**value))
            .unwrap()
            .defaulted
    );
    assert_eq!(p.type_of(id(question)), None);
}
#[test]
fn empty_generic_variants_use_context_without_reusing_a_declaration_binder() {
    let mut source =
        file("enum Choice<T>{Some(T),None}fn main(){let a:Choice<u8>=0;let b:Choice<u16>=0;}");
    let ast::Item::Function(main) = &mut source.items[1] else {
        unreachable!()
    };
    for statement in &mut main.body.statements {
        let ast::Statement::Variable(local) = statement else {
            unreachable!()
        };
        local.initializer = expression("variant_value", "Choice::None");
    }
    let mut p = prepared(Program::new(source));
    ExpressionTyper::new().resolve(&mut p).unwrap();
    let a = p.type_of(id(&variable(&p, "a").initializer)).unwrap();
    let b = p.type_of(id(&variable(&p, "b").initializer)).unwrap();
    assert_ne!(a, b);
    assert_eq!(p.expression_types().deferred().len(), 0);
}
