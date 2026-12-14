use super::*;
use crate::types::{PendingOperator, inference::InputKind};
use crate::{
    ast::{self, BuiltinTypeKind as B, Identified},
    cst,
    expression_typer::ExpressionTyper,
    feature_checker::FeatureChecker,
    generic_resolver::GenericResolver,
    grammar,
    partial_resolver::PartialFieldResolver,
    resolver::Resolver,
    type_resolver::TypeResolver,
    types::Type,
};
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
    GenericResolver::new().resolve(&mut p).unwrap();
    PartialFieldResolver::new().resolve(&mut p).unwrap();
    FeatureChecker::new().check(&mut p).unwrap();
    ExpressionTyper::new().resolve(&mut p).unwrap();
    p
}
fn resolve(text: &str) -> Program {
    let mut p = prepared(Program::new(file(text)));
    OperatorTyper::new().resolve(&mut p).unwrap();
    p
}
fn id<T: Identified + ?Sized>(v: &T) -> NodeId {
    v.node_id().unwrap()
}
fn variable<'a>(p: &'a Program, name: &str) -> &'a ast::VariableDeclaration {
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
fn initializer(p: &Program, name: &str) -> NodeId {
    id(&variable(p, name).initializer)
}
fn builtin(p: &Program, node: NodeId, expected: B) {
    assert_eq!(
        p.resolved_type(node),
        Some(&Type::Builtin(expected)),
        "{node:?}"
    );
}
fn symbol(p: &Program, name: &str) -> crate::symbol::SymbolId {
    p.symbols()
        .symbols()
        .iter()
        .find(|s| s.name == name)
        .unwrap()
        .id
}
fn fixture(body: &str, root: &str, expression: &str) -> Program {
    let mut ast = file(body);
    let ast::Item::Function(main) = ast.items.last_mut().unwrap() else {
        panic!()
    };
    let ast::Statement::Variable(local) = &mut main.body.statements[0] else {
        panic!()
    };
    local.initializer = ast::Builder::new()
        .expression(&cst(root, expression))
        .unwrap();
    prepared(Program::new(ast))
}
fn errors(text: &str) -> Vec<OperatorTypeError> {
    let mut p = prepared(Program::new(file(text)));
    let before = p.clone();
    let errors = OperatorTyper::new().resolve(&mut p).unwrap_err();
    assert_eq!(p.types(), before.types());
    assert_eq!(p.node_types(), before.node_types());
    assert_eq!(p.symbol_types(), before.symbol_types());
    assert_eq!(p.expression_types(), before.expression_types());
    assert_eq!(p.operator_types(), before.operator_types());
    for e in &errors {
        assert_eq!(e.span, p.node(e.node_id).unwrap().span());
    }
    errors
}
#[test]
fn types_numeric_unary_arithmetic_bitwise_and_shift_operators() {
    let p = resolve(
        "fn main(){let negative=-1;let complement=~2;let arithmetic=(3+4)*5-6/7;let remainder=8%3;let bits=(1&2)|3^4;let shift=(1<<2)>>3;let float=-1.5+2.5/3.5;}",
    );
    for name in [
        "negative",
        "complement",
        "arithmetic",
        "remainder",
        "bits",
        "shift",
    ] {
        builtin(&p, initializer(&p, name), B::I64);
    }
    builtin(&p, initializer(&p, "float"), B::F64);
    assert!(!p.has_deferred_operators());
    assert!(!p.has_deferred_expressions());
    assert!(p.operator_types().resolved().len() > 10);
    for result in p.operator_types().resolved() {
        assert_eq!(p.type_of(result.node_id), Some(result.ty));
        assert!(p.node(result.input.operator).is_some());
        assert_eq!(result.operands.len(), result.input.operands.len());
    }
}
#[test]
fn context_refines_defaults_through_aliases_and_tuple_projections() {
    let mut p = prepared(Program::new(file(
        "fn main()u8{let original=1;let pair=(original,2.0);let (value,other)=pair;let total=value+3;return total;}",
    )));
    let before = p.clone();
    let original = initializer(&p, "original");
    builtin(&p, original, B::I64);
    assert!(p.expression_types().numeric(original).unwrap().defaulted);
    OperatorTyper::new().resolve(&mut p).unwrap();
    builtin(&p, original, B::U8);
    builtin(&p, initializer(&p, "total"), B::U8);
    assert!(!p.expression_types().numeric(original).unwrap().defaulted);
    assert_eq!(
        p.types()
            .get(p.type_of_symbol(symbol(&p, "value")).unwrap()),
        Some(&Type::Builtin(B::U8))
    );
    let Type::Tuple(elements) = p.resolved_type(initializer(&p, "pair")).unwrap() else {
        panic!()
    };
    assert_eq!(p.types().get(elements[0]), Some(&Type::Builtin(B::U8)));
    assert_eq!(p.types().get(elements[1]), Some(&Type::Builtin(B::F64)));
    assert_ne!(
        p.type_of(initializer(&p, "pair")),
        before.type_of(initializer(&before, "pair"))
    );
    assert_eq!(p.ast(), before.ast());
    assert_eq!(p.symbols(), before.symbols());
    assert_eq!(p.resolutions(), before.resolutions());
    assert_eq!(p.signatures(), before.signatures());
    assert_eq!(p.generics(), before.generics());
    assert_eq!(p.field_resolutions(), before.field_resolutions());
    assert_eq!(p.features(), before.features());
    for (ty, description) in before.types().iter() {
        assert_eq!(p.types().get(ty), Some(description));
    }
}
#[test]
fn comparisons_and_logical_operators_produce_bool_and_propagate_boolean_operands() {
    let p = resolve(
        "fn main(value:u8)bool{let less=value<2;let equal=value==3;let result=less&&equal||!(value!=4);return result;}",
    );
    for name in ["less", "equal", "result"] {
        builtin(&p, initializer(&p, name), B::Bool);
    }
    assert!(!p.has_deferred_operators());
    for node in p
        .node_ids()
        .filter(|&n| p.node(n).unwrap().as_any().is::<ast::IntegerLiteral>())
    {
        builtin(&p, node, B::U8);
        assert!(!p.expression_types().numeric(node).unwrap().defaulted);
    }
}
#[test]
fn mixed_width_shift_counts_preserve_the_left_type() {
    let p = resolve(
        "fn main(count:u16)u8{let value:u8=1;let shifted=value<<count;let literal=value>>2;return shifted;}",
    );
    builtin(&p, initializer(&p, "shifted"), B::U8);
    builtin(&p, initializer(&p, "literal"), B::U8);
    let record = p.operator_types().get(initializer(&p, "shifted")).unwrap();
    assert_eq!(
        p.types().get(record.operands[1]),
        Some(&Type::Builtin(B::U16))
    );
    let record = p.operator_types().get(initializer(&p, "literal")).unwrap();
    assert_eq!(
        p.types().get(record.operands[1]),
        Some(&Type::Builtin(B::I64))
    );
}
#[test]
fn primitive_equality_and_character_ordering_use_matching_types() {
    for (kind, left, right, operator) in [
        ("str", "\"a\"", "\"b\"", "=="),
        ("char", "'a'", "'b'", "<"),
        ("bool", "true", "false", "!="),
    ] {
        let mut p = if kind == "bool" {
            let mut ast = file("fn main(){let result=1!=2;}");
            let ast::Item::Function(main) = &mut ast.items[0] else {
                panic!()
            };
            let ast::Statement::Variable(local) = &mut main.body.statements[0] else {
                panic!()
            };
            let ast::Expression::Binary(binary) = &mut local.initializer else {
                panic!()
            };
            binary.left = Box::new(ast::Builder::new().expression(&cst("TRUE", left)).unwrap());
            binary.right = Box::new(
                ast::Builder::new()
                    .expression(&cst("FALSE", right))
                    .unwrap(),
            );
            prepared(Program::new(ast))
        } else {
            fixture(
                "fn main(){let result=0;}",
                "expression",
                &format!("{left}{operator}{right}"),
            )
        };
        OperatorTyper::new().resolve(&mut p).unwrap();
        builtin(&p, initializer(&p, "result"), B::Bool);
        assert!(!p.has_deferred_operators(), "{kind}");
    }
}
#[test]
fn rejects_unsupported_builtin_families_mismatched_operands_and_unsigned_negation() {
    for text in [
        "fn main(){let bad=1.5%2.0;}",
        "fn main(){let bad=~1.5;}",
        "fn main(value:u8){let bad=-value;}",
        "fn main(){let bad=!1;}",
        "fn main(){let bad=1&&2;}",
        "fn main(value:u8){let other:u16=1;let bad=value+other;}",
        "fn main(){let bad=1+2.5;}",
        "fn main(){let bad=1.5<<2;}",
        "fn main(){let bad=1<<2.5;}",
        "fn main()u8{return 1<2;}",
    ] {
        assert!(!errors(text).is_empty(), "{text}");
    }
}
#[test]
fn pending_producers_do_not_turn_into_completed_operators_from_expectations_alone() {
    let p = resolve("fn make()u8{return 1;}fn main()u8{let value=make()+1;return value;}");
    let node = initializer(&p, "value");
    assert_eq!(p.type_of(node), None);
    let pending = p.operator_types().pending(node).unwrap();
    assert!(matches!(pending.reason, PendingOperator::Operands(_)));
    assert_eq!(
        p.types().get(pending.expected.unwrap()),
        Some(&Type::Builtin(B::U8))
    );
    assert_eq!(p.type_of_symbol(symbol(&p, "value")), None);
}
#[test]
fn generic_nominal_and_tuple_operator_capabilities_remain_explicit() {
    let p = resolve(
        "#(type:T)fn generic(value:T)T{let result=value+1;return result;}struct Foo{}fn nominal(value:Foo)bool{return value==value;}fn tuple(){let pair=(1,2);let equal=pair==pair;}",
    );
    assert!(p.has_deferred_operators());
    assert!(
        p.operator_types()
            .deferred()
            .any(|d| matches!(d.reason, PendingOperator::Capability(_)))
    );
    assert_eq!(p.type_of(initializer(&p, "result")), None);
    assert_eq!(p.type_of(initializer(&p, "equal")), None);
    for pending in p.operator_types().deferred() {
        assert!(p.expression_types().pending(pending.node_id).is_some());
    }
}
#[test]
fn missing_prerequisites_and_saved_inference_never_trigger_an_earlier_pass() {
    let mut p = Program::new(file("fn main(){let value=1+2;}"));
    let errors = OperatorTyper::new().resolve(&mut p).unwrap_err();
    assert_eq!(
        errors[0].kind,
        OperatorTypeErrorKind::ExpressionTypesRequired
    );
    assert!(!p.is_resolved());
    let mut p = prepared(Program::new(file("fn main(){let value=1+2;}")));
    let mut expressions = p.expression_types().clone();
    expressions.inference = None;
    p.install_expression_types(p.types().clone(), expressions);
    let before = p.clone();
    let errors = OperatorTyper::new().resolve(&mut p).unwrap_err();
    assert_eq!(errors[0].kind, OperatorTypeErrorKind::InferenceRequired);
    assert_eq!(p.expression_types(), before.expression_types());
}
#[test]
fn reruns_clones_and_upstream_publication_preserve_or_invalidate_the_right_resources() {
    let mut p = resolve("fn main()u8{let value=1;return value+2;}");
    let before = p.clone();
    OperatorTyper::new().resolve(&mut p).unwrap();
    assert_eq!(p.operator_types(), before.operator_types());
    assert_eq!(p.expression_types(), before.expression_types());
    assert_eq!(p.types(), before.types());
    let value = initializer(&p, "value");
    builtin(&p, value, B::U8);
    ExpressionTyper::new().resolve(&mut p).unwrap();
    assert!(!p.has_operator_types());
    assert!(p.operator_types().is_empty());
    builtin(&p, value, B::I64);
    assert!(before.has_operator_types());
    let mut p = before.clone();
    FeatureChecker::new().check(&mut p).unwrap();
    assert!(!p.has_operator_types());
    assert!(!p.has_expression_types());
    let mut p = before.clone();
    let ty = p.type_of(value).unwrap();
    assert!(p.assign_type(NodeId::new(usize::MAX), ty).is_err());
    assert!(p.has_operator_types());
    p.intern_type(Type::Builtin(B::U8)).unwrap();
    assert!(p.has_operator_types());
    p.intern_type(Type::Builtin(B::Char)).unwrap();
    assert!(!p.has_operator_types());
}

#[test]
fn builtin_widths_follow_the_same_numeric_rules_without_implicit_widening() {
    for ty in [
        "u8", "u16", "u32", "u64", "usize", "i8", "i16", "i32", "i64", "isize", "f32", "f64",
    ] {
        let literal = if ty.starts_with('f') { "1.5" } else { "1" };
        let p = resolve(&format!(
            "fn main(value:{ty}){ty}{{let other:{ty}={literal};let result=value+other;return result;}}"
        ));
        let result = initializer(&p, "result");
        let record = p.operator_types().get(result).unwrap();
        assert_eq!(record.operands, [record.ty, record.ty]);
    }
    for comparison in ["<", "<=", ">", ">=", "==", "!="] {
        let p = resolve(&format!(
            "fn main(value:f32)bool{{let result=value{comparison}1.5;return result;}}"
        ));
        builtin(&p, initializer(&p, "result"), B::Bool);
    }
    for text in [
        "fn main(value:bool){let bad=value&value;}",
        "fn main(value:str){let bad=value+value;}",
        "fn main(value:str){let bad=value<value;}",
        "fn main(value:char){let bad=value-value;}",
    ] {
        assert!(
            errors(text)
                .iter()
                .any(|e| matches!(e.kind, OperatorTypeErrorKind::InvalidOperands { .. })),
            "{text}"
        );
    }
}
#[test]
fn generic_feature_methods_are_not_silently_treated_as_builtin_operator_proofs() {
    let p = resolve(
        "#(type:T with {fn add(self)u8;})fn main(value:T)T{let result=value+value;return result;}",
    );
    let node = initializer(&p, "result");
    assert_eq!(p.type_of(node), None);
    assert!(matches!(
        p.operator_types().pending(node).unwrap().reason,
        PendingOperator::Capability(_)
    ));
}
#[test]
fn malformed_saved_operator_metadata_fails_without_recollection() {
    let mut p = prepared(Program::new(file("fn main(){let value=1+2;}")));
    let mut expressions = p.expression_types().clone();
    let plan = expressions.inference.as_mut().unwrap();
    let operator = plan
        .inputs
        .values_mut()
        .find_map(|input| match &mut input.kind {
            InputKind::Operator(op) => Some(op),
            _ => None,
        })
        .unwrap();
    operator.operands.pop();
    p.install_expression_types(p.types().clone(), expressions);
    let before = p.clone();
    let errors = OperatorTyper::new().resolve(&mut p).unwrap_err();
    assert_eq!(errors[0].kind, OperatorTypeErrorKind::InvalidInference);
    assert_eq!(p.expression_types(), before.expression_types());
}
#[test]
fn operator_locations_and_inactive_branches_reuse_existing_ast_identity() {
    let mut ast = file("fn main(){let value=1+2;}");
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
            items: file("fn excluded(){let bad=1.5%2.0;}").items,
            syntax,
            node_id: None,
            scope_id: None,
            span,
        }));
    let mut p = Program::new(ast);
    p.set_target(crate::program::Target {
        os: crate::program::OperatingSystem::Linux,
        arch: crate::program::Architecture::Aarch64,
    });
    let mut p = prepared(p);
    OperatorTyper::new().resolve(&mut p).unwrap();
    assert_eq!(p.operator_types().resolved().len(), 1);
    for node in p.node_ids().filter(|&n| p.is_active(n) == Some(false)) {
        assert_eq!(p.type_of(node), None);
        assert!(p.operator_types().get(node).is_none());
        assert!(p.operator_types().pending(node).is_none());
    }
    let errors = errors("fn main(value:u8){let bad=-value;}");
    let p = prepared(Program::new(file("fn main(value:u8){let bad=-value;}")));
    let ast::Expression::Unary(unary) = &variable(&p, "bad").initializer else {
        panic!()
    };
    assert_eq!(errors[0].node_id, id(&unary.operator));
    assert_eq!(errors[0].span, unary.operator.span);
}
#[test]
fn upstream_changes_clear_operator_resources_and_only_pass_owned_type_links() {
    let before = resolve("fn main(value:u8)u8{let inferred=1+2;return value;}");
    for stage in 0..4 {
        let mut p = before.clone();
        match stage {
            0 => PartialFieldResolver::new().resolve(&mut p).unwrap(),
            1 => GenericResolver::new().resolve(&mut p).unwrap(),
            2 => TypeResolver::new().resolve(&mut p).unwrap(),
            3 => Resolver::new().resolve(&mut p).unwrap(),
            _ => unreachable!(),
        }
        assert!(!p.has_operator_types());
        assert!(p.operator_types().is_empty());
        assert_eq!(p.type_of(initializer(&before, "inferred")), None);
    }
    let mut p = before.clone();
    p.add_module("extra", file("struct Extra{}")).unwrap();
    assert!(!p.has_operator_types());
    let mut p = before;
    p.set_target(crate::program::Target {
        os: crate::program::OperatingSystem::Linux,
        arch: crate::program::Architecture::X86_64,
    });
    assert!(!p.has_operator_types());
}

#[test]
fn saved_constraint_outputs_keep_both_rerun_baseline_and_enriched_operator_facts() {
    let p = resolve("fn main()u8{let value=1;return value+2;}");
    let node = initializer(&p, "value");
    let baseline = p.expression_types().inference.as_ref().unwrap();
    let enriched = p.operator_types().inference.as_ref().unwrap();
    let mut types = p.types().clone();
    assert_eq!(
        baseline
            .graph
            .resolve(baseline.inputs[&node].slot, &mut types),
        None
    );
    let actual = enriched
        .graph
        .resolve(enriched.inputs[&node].slot, &mut types)
        .unwrap();
    assert_eq!(types.get(actual), Some(&Type::Builtin(B::U8)));
}
