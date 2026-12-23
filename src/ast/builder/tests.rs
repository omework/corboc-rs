//! Regression coverage for CST-to-AST structure and stage self-containment.
//! Successful fixtures use the normal grammar/parser before the builder; malformed
//! CST tests deliberately challenge strict structural checks. These tests establish
//! AST values, identities-before-indexing, child structure and source provenance,
//! not type/ownership validity or source-to-native execution.

use super::*;

/// Recognize a test source under the requested grammar root before invoking the
/// builder. This isolates CST-to-AST behavior while still exercising the ordinary
/// grammar/parser path rather than inventing the successful input tree by hand.
fn cst(root: &str, input: &str) -> cst::Node {
    let mut grammar = crate::grammar::Parser::new(include_str!("../../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut source = crate::cst::consumer::Source::new(input);
    crate::cst::consumer::Parser::new(grammar.grammar, &mut source)
        .parse_production(root)
        .unwrap_or_else(|error| panic!("{root}: {input}: {error}"))
}

/// Build a source-driven expression fixture through the normal CST recognizer.
/// Tests below inspect its meaningful AST nesting and locations independently of
/// the parser's forwarding-node representation.
fn expression(input: &str) -> Expression {
    Builder::new()
        .expression(&cst("expression", input))
        .unwrap()
}

/// Extract preserved digits from a literal-only fixture and fail loudly on the
/// wrong expression category. The helper deliberately does not convert the digits,
/// so assertions test AST preservation rather than numeric evaluation.
fn integer(value: &Expression) -> &str {
    let Expression::Literal(Literal::Integer(value)) = value else {
        panic!("expected integer: {value:?}")
    };
    &value.digits
}

/// Read a fixture's named path for assertions about qualification/postfix shape.
/// This helper is test inspection only; it does not select symbols or establish that
/// a similarly spelled name denotes the same declaration.
fn name(value: &Expression) -> String {
    let Expression::Name(value) = value else {
        panic!("expected name: {value:?}")
    };
    value
        .path
        .segments
        .iter()
        .map(|segment| segment.name.text.as_str())
        .collect::<Vec<_>>()
        .join("::")
}

/// Prove grammar-only expression wrappers disappear without moving the literal's
/// source range. Later passes should see one meaningful component rather than
/// reconstructing values through a stack of lexical/precedence aliases.
#[test]
fn collapses_forwarding_layers_and_reuses_literal_location() {
    let cst = cst("expression", "123456789012345678901234567890");
    let value = Builder::new().expression(&cst).unwrap();
    assert_eq!(integer(&value), "123456789012345678901234567890");
    assert_eq!(value.span(), cst.span());
}

/// Check both the semantic operator tree and each operator occurrence's span.
/// Correct expression values alone would miss a builder that gives every nested
/// operator the enclosing expression's diagnostic location.
#[test]
fn preserves_precedence_and_exact_operator_positions() {
    let Expression::Binary(add) = expression("1 + 2 * 3") else {
        panic!()
    };
    assert_eq!(add.operator.kind, BinaryOperatorKind::Add);
    assert_eq!(
        add.operator.span,
        Span {
            start: 2,
            end: 3,
            line: 1,
            column: 3
        }
    );
    assert_eq!(
        add.span,
        Span {
            start: 0,
            end: 9,
            line: 1,
            column: 1
        }
    );
    assert_eq!(integer(&add.left), "1");
    let Expression::Binary(multiply) = *add.right else {
        panic!()
    };
    assert_eq!(multiply.operator.kind, BinaryOperatorKind::Multiply);
    assert_eq!(integer(&multiply.left), "2");
    assert_eq!(integer(&multiply.right), "3");
}

/// Check the association of repeated operators at one grammar precedence level.
/// A builder must preserve the language's left-to-right nesting instead of building
/// a right-associated tree that changes subtraction/division behavior.
#[test]
fn folds_flat_operator_sequences_left_to_right() {
    let Expression::Binary(last) = expression("8-3-1") else {
        panic!()
    };
    assert_eq!(integer(&last.right), "1");
    let Expression::Binary(first) = *last.left else {
        panic!()
    };
    assert_eq!(first.operator.kind, BinaryOperatorKind::Subtract);
    assert_eq!(integer(&first.left), "8");
    assert_eq!(integer(&first.right), "3");
}

/// Verify explicit parentheses affect the tree while the enclosing binary node
/// covers its full source range. Removing forwarding syntax must not erase grouping
/// or truncate the range of a folded parent expression.
#[test]
fn preserves_parenthesized_precedence_and_outer_binary_range() {
    let Expression::Binary(multiply) = expression("(1+2)*3") else {
        panic!()
    };
    assert_eq!((multiply.span.start, multiply.span.end), (0, 7));
    assert_eq!(multiply.operator.kind, BinaryOperatorKind::Multiply);
    assert!(matches!(
        *multiply.left,
        Expression::Binary(BinaryExpression {
            operator: BinaryOperator {
                kind: BinaryOperatorKind::Add,
                ..
            },
            ..
        })
    ));
}

/// Exercise prefix and Boolean operators as distinct located components.
/// The resulting kinds must retain the distinctions needed by later type checks
/// and short-circuit control lowering without re-reading punctuation.
#[test]
fn builds_unary_and_boolean_operator_nodes() {
    assert!(matches!(
        expression("-1"),
        Expression::Unary(UnaryExpression {
            operator: UnaryOperator {
                kind: UnaryOperatorKind::Negate,
                ..
            },
            ..
        })
    ));
    assert!(matches!(
        expression("~1"),
        Expression::Unary(UnaryExpression {
            operator: UnaryOperator {
                kind: UnaryOperatorKind::BitwiseNot,
                ..
            },
            ..
        })
    ));
    assert!(matches!(
        expression("!1"),
        Expression::Unary(UnaryExpression {
            operator: UnaryOperator {
                kind: UnaryOperatorKind::LogicalNot,
                ..
            },
            ..
        })
    ));
    let Expression::Binary(or) = expression("1<2&&3==3||0") else {
        panic!()
    };
    assert_eq!(or.operator.kind, BinaryOperatorKind::LogicalOr);
    let Expression::Binary(and) = *or.left else {
        panic!()
    };
    assert_eq!(and.operator.kind, BinaryOperatorKind::LogicalAnd);
    assert!(matches!(
        *and.left,
        Expression::Binary(BinaryExpression {
            operator: BinaryOperator {
                kind: BinaryOperatorKind::LessThan,
                ..
            },
            ..
        })
    ));
}

/// Check decoded string/character/Boolean values and preserved numeric spelling.
/// This guards against treating all literals as undifferentiated source text or
/// performing premature host numeric conversion in the builder.
#[test]
fn normalizes_literals_from_cst_values() {
    assert!(
        matches!(expression("1.50"), Expression::Literal(Literal::Float(FloatLiteral { spelling, .. })) if spelling == "1.50")
    );
    assert!(
        matches!(expression(r#""é🦀\n\"\\""#), Expression::Literal(Literal::String(StringLiteral { value, .. })) if value == "é🦀\n\"\\")
    );
    for (input, expected) in [("'é'", 'é'), (r"'\n'", '\n'), (r"'\0'", '\0')] {
        assert!(
            matches!(Builder::new().literal(&cst("LITERAL_CHAR", input)).unwrap(), Literal::Character(CharacterLiteral { value, .. }) if value == expected)
        );
    }
    for (input, expected) in [("true", true), ("false", false)] {
        assert!(
            matches!(Builder::new().literal(&cst("LITERAL_BOOL", input)).unwrap(), Literal::Boolean(BooleanLiteral { value, .. }) if value == expected)
        );
    }
}

/// Verify callable qualification and each argument survive as ordinary child
/// components. Call typing must later be able to bind argument occurrences without
/// reconstructing a target path or searching the original source.
#[test]
fn builds_qualified_calls_and_argument_values() {
    let Expression::Call(call) = expression("pkg::foo(1,2)") else {
        panic!()
    };
    assert_eq!(name(&call.callee), "pkg::foo");
    assert_eq!(call.arguments.len(), 2);
    assert_eq!(integer(&call.arguments[0].value), "1");
    assert_eq!(integer(&call.arguments[1].value), "2");
}

/// Check chained calls/members keep their intermediate receiver/callee structure.
/// Flattening the chain into a name would lose evaluation order and prevent later
/// analysis from distinguishing stored fields, methods and returned callables.
#[test]
fn builds_intermediate_calls_and_field_access() {
    let Expression::FieldAccess(field) = expression("make().field") else {
        panic!()
    };
    assert_eq!(field.field.text, "field");
    let Expression::Call(call) = *field.receiver else {
        panic!()
    };
    assert_eq!(name(&call.callee), "make");
    assert!(call.arguments.is_empty());
}

/// Verify index expressions and subsequent member selections remain ordered
/// subtrees. The saved structure is needed to evaluate/freeze a receiver and index
/// once before later effects, rather than recomputing a destination by spelling.
#[test]
fn builds_index_and_member_chains() {
    let Expression::Index(last) = expression("obj.items[1].field[2]") else {
        panic!()
    };
    assert_eq!(integer(&last.index), "2");
    let Expression::FieldAccess(field) = *last.receiver else {
        panic!()
    };
    assert_eq!(field.field.text, "field");
    let Expression::Index(first) = *field.receiver else {
        panic!()
    };
    assert_eq!(integer(&first.index), "1");
    let Expression::FieldAccess(items) = *first.receiver else {
        panic!()
    };
    assert_eq!(items.field.text, "items");
    assert_eq!(name(&items.receiver), "obj");
}

/// Check ? suffixes preserve propagation versus loop/return control and any
/// conditional payload expression. That expression must remain attached to its
/// triggering action so lowering cannot evaluate it on the ordinary success path.
#[test]
fn keeps_question_control_and_return_payloads_explicit() {
    for (input, expected) in [
        ("foo()?", 0),
        ("foo()?.continue", 1),
        ("foo()?.break", 2),
        ("foo()?.return", 3),
        ("foo()?.return(1+2)", 4),
    ] {
        let Expression::Question(question) = Builder::new()
            .expression(&cst("question_expression", input))
            .unwrap()
        else {
            panic!()
        };
        assert!(matches!(*question.operand, Expression::Call(_)));
        assert_eq!(question.suffix.span.start, 5);
        match (expected, question.suffix.action) {
            (0, QuestionAction::Propagate)
            | (1, QuestionAction::Continue)
            | (2, QuestionAction::Break)
            | (3, QuestionAction::Return { value: None }) => {}
            (4, QuestionAction::Return { value: Some(value) }) => {
                assert!(matches!(*value, Expression::Binary(_)))
            }
            _ => panic!("unexpected action for {input}"),
        }
    }
    let Expression::Question(outer) = expression("foo()??") else {
        panic!()
    };
    assert!(matches!(*outer.operand, Expression::Question(_)));
}

/// Exercise aggregate values and nested callable/block boundaries together.
/// A closure body and a block tail must remain explicit rather than collapsing
/// into argument lists or terminated expression statements.
#[test]
fn builds_tuples_closures_and_block_tail_expressions() {
    let Expression::Tuple(tuple) = expression("(1,2)") else {
        panic!()
    };
    assert_eq!(tuple.elements.len(), 2);
    let Expression::Closure(closure) = expression("|x|{x}") else {
        panic!()
    };
    assert!(
        matches!(&closure.parameters[0], ClosureParameter::Inferred(parameter) if parameter.name.text == "x")
    );
    assert_eq!(name(closure.body.tail.as_ref().unwrap()), "x");
    let block = Builder::new().block(&cst("bloc", "{1+2}")).unwrap();
    assert!(block.statements.is_empty());
    assert!(matches!(block.tail.as_deref(), Some(Expression::Binary(_))));
}

/// Exercise the file entry point across declared signatures and instruction bodies.
/// This checks that the builder preserves interface data before later resolution
/// and does not require semantic tables to construct a complete AST.
#[test]
fn builds_complete_files_with_headers_contracts_and_statements() {
    let input = "// comment\nuse foo;\npub async fn main(value: retain read u8) u16 { let x = 1; value += x; return x; }";
    let cst = cst("source_file", input);
    let file = Builder::new().source_file(&cst).unwrap();
    assert_eq!(file.span, cst.span());
    assert_eq!(file.items.len(), 2);
    assert!(
        matches!(&file.items[0], Item::Import(import) if import.path.segments[0].text == "foo")
    );
    let Item::Function(function) = &file.items[1] else {
        panic!()
    };
    assert_eq!(function.header.name.text, "main");
    assert_eq!(function.header.visibility, Visibility::Public);
    assert!(function.header.is_async);
    let Parameter::Whole(parameter) = &function.header.parameters[0] else {
        panic!()
    };
    assert!(parameter.contract.retain && parameter.contract.read);
    assert!(matches!(
        parameter.ty,
        Type::Builtin(BuiltinType {
            kind: BuiltinTypeKind::U8,
            ..
        })
    ));
    assert!(matches!(
        function.header.return_type,
        Some(Type::Builtin(BuiltinType {
            kind: BuiltinTypeKind::U16,
            ..
        }))
    ));
    assert!(
        matches!(&function.body.statements[0], Statement::Variable(variable) if integer(&variable.initializer) == "1")
    );
    assert!(
        matches!(&function.body.statements[1], Statement::Assignment(assignment) if assignment.operator.kind == AssignmentOperatorKind::Add)
    );
    assert!(matches!(
        &function.body.statements[2],
        Statement::Return(ReturnInstruction {
            value: Some(Expression::Name(_)),
            ..
        })
    ));
}

/// Check nominal/compound types and whole/partial receiver/input distinctions.
/// The resulting syntax must retain exact field selections and qualifier locations
/// without granting whole-object or retain semantics to a partial contract.
#[test]
fn builds_types_partial_parameters_and_self_contracts() {
    assert!(matches!(
        Builder::new().ty(&cst("TYPE", "u8")).unwrap(),
        Type::Builtin(BuiltinType {
            kind: BuiltinTypeKind::U8,
            ..
        })
    ));
    assert!(
        matches!(Builder::new().ty(&cst("TYPE", "(u8,u16)")).unwrap(), Type::Tuple(TupleType { elements, .. }) if elements.len() == 2)
    );
    let parameter = Builder::new()
        .parameter(&cst(
            "METHOD_IDENTIFIER_PARAM",
            "value: read Foo{data.config}",
        ))
        .unwrap();
    let Parameter::Partial(parameter) = parameter else {
        panic!()
    };
    assert!(parameter.contract.read);
    assert_eq!(
        parameter.ty.fields.paths[0]
            .segments
            .iter()
            .map(|name| name.text.as_str())
            .collect::<Vec<_>>(),
        ["data", "config"]
    );
    let receiver = Builder::new()
        .self_parameter(&cst("METHOD_SELF_PARAM", "self: read{data}"))
        .unwrap();
    assert!(matches!(
        receiver,
        SelfParameter::Partial(PartialSelfParameter {
            contract: PartialContract { read: true, .. },
            ..
        })
    ));
}

/// Verify each pattern category, nested payload position and arm body remains
/// structurally available. Later binding/exhaustiveness analysis depends on these
/// distinctions rather than searching an opaque match source string.
#[test]
fn builds_patterns_and_match_arms() {
    let builder = Builder::new();
    assert!(matches!(
        builder.pattern(&cst("match_pattern", "_")).unwrap(),
        Pattern::Wildcard(_)
    ));
    assert!(matches!(
        builder.pattern(&cst("match_pattern", "value")).unwrap(),
        Pattern::Binding(_)
    ));
    assert!(matches!(
        builder.pattern(&cst("match_pattern", "-1")).unwrap(),
        Pattern::Negative(_)
    ));
    let pattern = builder
        .pattern(&cst("match_pattern", "Some(value)"))
        .unwrap();
    assert!(
        matches!(pattern, Pattern::Variant(VariantPattern { arguments, .. }) if arguments.len() == 1)
    );
    let statement = builder
        .statement(&cst(
            "match_instruction",
            "match value {1=>{return;},_=>{break;}}",
        ))
        .unwrap();
    assert!(matches!(statement, Statement::Match(node) if node.arms.len() == 2));
}

/// Exercise instruction forms that combine conditional binding, iteration and
/// explicit acquisition scopes. Each keeps its own source structure so subsequent
/// shared flow lowering can assign the correct binding lifetime and exits.
#[test]
fn builds_let_conditions_loops_ranges_and_with_contracts() {
    let builder = Builder::new();
    let statement = builder
        .statement(&cst(
            "if_instruction",
            "if let value=foo() {return;} else {break;}",
        ))
        .unwrap();
    assert!(
        matches!(statement, Statement::If(node) if matches!(node.condition, Condition::Let(_)) && matches!(node.otherwise, Some(ElseBranch::Block(_))))
    );
    assert!(matches!(
        builder
            .statement(&cst("while_instruction", "while 1<2 {continue;}"))
            .unwrap(),
        Statement::While(_)
    ));
    assert!(matches!(
        builder
            .statement(&cst("loop_instruction", "loop {break;}"))
            .unwrap(),
        Statement::Loop(_)
    ));
    assert!(
        matches!(builder.statement(&cst("for_instruction", "for value in 1..=3 {continue;}")).unwrap(), Statement::For(node) if matches!(node.iterator, ForIterator::Range(RangeExpression { inclusive: true, .. })))
    );
    let statement = builder
        .statement(&cst(
            "with_instruction",
            "with(retain read value, read other{data}) {}",
        ))
        .unwrap();
    let Statement::With(node) = statement else {
        panic!()
    };
    assert!(
        matches!(&node.bindings[0], WithBinding::Whole(binding) if binding.contract.retain && binding.contract.read)
    );
    assert!(matches!(&node.bindings[1], WithBinding::Partial(binding) if binding.contract.read));
}

/// Check declaration members, ordered variants and their attached configuration
/// syntax. Parsing an annotation into the AST must preserve its payload without
/// claiming that its later runtime/memory policy has already been implemented.
#[test]
fn builds_structs_enums_and_annotations() {
    let builder = Builder::new();
    let item = builder
        .item(&cst(
            "struct_definition",
            "pub struct Foo {pub value:u8;fn foo(self) {return;}}",
        ))
        .unwrap();
    let Item::Struct(node) = item else { panic!() };
    assert_eq!(node.visibility, Visibility::Public);
    assert!(
        matches!(&node.members[0], StructMember::Field(field) if field.visibility == Visibility::Public)
    );
    assert!(
        matches!(&node.members[1], StructMember::Method(method) if method.header.receiver.is_some())
    );
    let item = builder
        .item(&cst("enum_definition", "enum Foo {Some(u8),#(?) None}"))
        .unwrap();
    assert!(matches!(item, Item::Enum(node) if node.variants[1].question.is_some()));
    for (root, input) in [("TYPE_ANNOTATION", "#(type:Foo<T>)")] {
        builder.annotation(&cst(root, input)).unwrap();
    }
}

/// Verify construction can use already owned CST values and locations rather
/// than an original source/parser session. This is the stage self-containment
/// contract that later AST users rely on.
#[test]
fn takes_values_and_locations_from_a_self_contained_cst() {
    let span = Span {
        start: 501,
        end: 506,
        line: 70,
        column: 9,
    };
    let identifier = cst::Node::from_word("NAME", "ready", span);
    let result = Builder::new().expression(&identifier).unwrap();
    assert_eq!(result.span(), span);
    assert_eq!(super::text(&identifier), "ready");
    assert_eq!(name(&result), "ready");
    let original = cst::Node::from_word("LITERAL_INT", "12345", span);
    let value = Builder::new().expression(&original).unwrap();
    assert_eq!(integer(&value), "12345");
    assert_eq!(value.span(), span);
}

/// Pass malformed/unsupported recognized shapes and require located BuildErrors.
/// A valid-looking prefix or production name must not suppress trailing children
/// or cause a diagnostic to lose the offending CST's original location.
#[test]
fn reports_unknown_or_malformed_cst_with_its_existing_location() {
    let span = Span {
        start: 42,
        end: 49,
        line: 7,
        column: 3,
    };
    let unknown = cst::Node::from_tree("unknown", vec![], span);
    let error = Builder::new().build(&unknown).unwrap_err();
    assert_eq!(error.production, "unknown");
    assert_eq!(error.span, span);
    let malformed = cst::Node::from_tree("return_instruction", vec![], span);
    assert!(Builder::new().statement(&malformed).is_err());
}

/// Check that trivia decisions come from recognized CST metadata.
/// Whitespace-like content that is actual token data must not be discarded by an
/// independent character-class guess inside AST construction.
#[test]
fn cst_marks_trivia_and_builder_uses_that_classification() {
    let node = cst(
        "source_file",
        " // keep the CST comment\nfn main() { return 1; } ",
    );
    assert!(node.children().iter().any(cst::Node::is_trivia));
    let file = Builder::new().source_file(&node).unwrap();
    assert_eq!(file.items.len(), 1);
    assert_eq!(file.span, node.span());
    let value = cst("LITERAL_INT", " 123 // not part of the digits\n");
    let literal = Builder::new().literal(&value).unwrap();
    assert!(matches!(literal, Literal::Integer(IntegerLiteral { digits, .. }) if digits == "123"));
}

/// Verify grouped imports keep relative path hierarchy and constants keep their
/// initializer trees. Neither import flattening nor constant evaluation belongs to
/// the builder, because those later tasks need these identities and locations.
#[test]
fn imports_keep_nested_groups_and_constants_keep_expression_structure() {
    let builder = Builder::new();
    let Item::Import(import) = builder.item(&cst("import", "use foo::{Bar,baz};")).unwrap() else {
        panic!()
    };
    assert_eq!(import.path.segments[0].text, "foo");
    assert_eq!(import.path.group.unwrap().paths.len(), 2);
    let Item::Constant(constant) = builder
        .item(&cst("const_definition", "pub const FOO:u8=1+2*3;"))
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(constant.header.name.text, "FOO");
    assert_eq!(constant.header.visibility, Visibility::Public);
    assert!(matches!(
        constant.value,
        Expression::Binary(BinaryExpression {
            operator: BinaryOperator {
                kind: BinaryOperatorKind::Add,
                ..
            },
            ..
        })
    ));
}

/// Check that generic arguments stay on the correct qualified path segment.
/// Joining names or moving all arguments to the last segment would give later
/// resolution the wrong owner/member specialization.
#[test]
fn named_types_keep_qualified_paths_and_generic_arguments() {
    let builder = Builder::new();
    let Type::Named(ty) = builder.ty(&cst("TYPE", "pkg::Foo<u8>")).unwrap() else {
        panic!()
    };
    assert_eq!(ty.path.segments[0].name.text, "pkg");
    assert_eq!(ty.path.segments[1].name.text, "Foo");
    assert!(matches!(
        ty.path.segments[1].type_arguments[0],
        Type::Builtin(BuiltinType {
            kind: BuiltinTypeKind::U8,
            ..
        })
    ));
    assert!(matches!(
        builder.ty(&cst("TYPE_SELF", "Self")).unwrap(),
        Type::SelfType(_)
    ));
}

/// Exercise closure signature syntax and tuple declaration destinations together.
/// The builder must preserve explicitly typed versus inferred input forms and each
/// new binding name for later scoping and positional type checking.
#[test]
fn builds_typed_closure_parameters_and_tuple_bindings() {
    let Expression::Closure(closure) = expression("|value: read u8|{value}") else {
        panic!()
    };
    assert!(
        matches!(&closure.parameters[0], ClosureParameter::Typed(Parameter::Whole(parameter)) if parameter.contract.read)
    );
    let statement = Builder::new()
        .statement(&cst("var_declaration", "let (x,y):(u8,u16)=foo();"))
        .unwrap();
    let Statement::Variable(variable) = statement else {
        panic!()
    };
    assert!(
        matches!(variable.binding, Binding::Tuple(TupleBinding { names, .. }) if names.len() == 2)
    );
    assert!(
        matches!(variable.ty, Some(Type::Tuple(TupleType { elements, .. })) if elements.len() == 2)
    );
    assert!(matches!(variable.initializer, Expression::Call(_)));
}

/// Verify else-if remains another conditional node and non-range for inputs
/// remain expressions. Those source distinctions are required for later guard and
/// iter/next protocol lowering, not guessed from a flattened block list.
#[test]
fn builder_handles_if_else_if_and_expression_for_iterators() {
    let builder = Builder::new();
    let Statement::If(conditional) = builder
        .statement(&cst("if_instruction", "if 1<2 {} else if 2<3 {} else {}"))
        .unwrap()
    else {
        panic!()
    };
    assert!(matches!(conditional.otherwise, Some(ElseBranch::If(_))));
    assert!(
        matches!(builder.statement(&cst("for_instruction", "for value in items {}" )).unwrap(), Statement::For(node) if matches!(node.iterator, ForIterator::Expression(Expression::Name(_))))
    );
    assert!(matches!(
        builder
            .statement(&cst("unchecked_instruction", "unchecked {}"))
            .unwrap(),
        Statement::Unchecked(_)
    ));
}

/// Check locations survive Unicode and line boundaries exactly as recorded by
/// CST children. Recomputing positions from accumulated string lengths would mix
/// byte offsets, character columns and folded expression ranges.
#[test]
fn copies_unicode_and_multiline_locations_from_cst_children() {
    let node = cst("source_file", "fn main() {\n  return \"é🦀\";\n}");
    /// Locate a recognized CST production inside the test fixture without parsing
    /// or constructing another tree. Nested helpers use this only to select existing
    /// provenance nodes for location/ownership-of-syntax assertions.
    fn find<'a>(node: &'a cst::Node, production: &str) -> Option<&'a cst::Node> {
        if node.production_name() == production {
            return Some(node);
        }
        node.children()
            .iter()
            .find_map(|node| find(node, production))
    }
    let expected_return = find(&node, "return_instruction").unwrap().span();
    let expected_string = find(&node, "LITERAL_STR").unwrap().span();
    let file = Builder::new().source_file(&node).unwrap();
    let Item::Function(function) = &file.items[0] else {
        panic!()
    };
    let Statement::Return(statement) = &function.body.statements[0] else {
        panic!()
    };
    assert_eq!(statement.span, expected_return);
    assert_eq!(statement.value.as_ref().unwrap().span(), expected_string);
    assert_eq!((statement.span.line, statement.span.column), (2, 3));
    assert!(
        matches!(&statement.value, Some(Expression::Literal(Literal::String(value))) if value.value == "é🦀")
    );
}

/// Verify typed configuration payloads are read from recognized annotation children.
/// Counts, sizes and targets must remain available for later checked policy handling,
/// with no builder-side allocation or runtime configuration execution.
#[test]
fn reads_configuration_annotations_from_cst_components() {
    let builder = Builder::new();
    let annotation = builder
        .annotation(&cst(
            "DATASTACK_ANNOTATION",
            "#(datastack:size=1K,region_size=2M)",
        ))
        .unwrap();
    assert!(
        matches!(annotation, Annotation::DataStack(node) if node.regions.len() == 2 && node.regions[1].value.suffix == SizeSuffix::M)
    );
    assert!(
        matches!(builder.annotation(&cst("STACK_REGION_ANNOTATION", "#(stack_region:max_size=3G,count=2)")).unwrap(), Annotation::StackRegion(node) if node.count.as_ref().unwrap().digits == "2")
    );
    assert!(
        matches!(builder.annotation(&cst("LOCK_ON_ANNOTATION", "#(lock:on=value,through_result=true)")).unwrap(), Annotation::LockOn(node) if node.through_result)
    );
    assert!(
        matches!(builder.annotation(&cst("ASYNC_POOL_ANNOTATION", "#(async_pool:pkg::Foo=2)")).unwrap(), Annotation::AsyncPool(node) if node.configurations[0].count.digits == "2")
    );
    for (root, input) in [
        ("LOCK_ANNOTATION", "#(lock)"),
        ("FREE_PAGES_ANNOTATION", "#(free_pages)"),
        ("CONFIGURABLE_ANNOTATION", "#(configurable)"),
        ("QUESTION_VARIANT_ANNOTATION", "#(?)"),
    ] {
        builder.annotation(&cst(root, input)).unwrap();
    }
}

/// Check bodyless feature requirements reuse ordinary signature components and
/// configuration overrides retain target/value expressions. Both forms need normal
/// later resolution rather than a second annotation-specific type system.
#[test]
fn builds_feature_type_signatures_and_overrides() {
    let builder = Builder::new();
    let annotation = builder
        .annotation(&cst(
            "feature_type_annotation",
            "#(type:Foo<T> with {fn foo(self);})",
        ))
        .unwrap();
    assert!(
        matches!(annotation, Annotation::FeatureType(node) if matches!(&node.blocks[0].members[0], FeatureTypeMember::Method(method) if method.receiver.is_some()))
    );
    let annotation = builder
        .annotation(&cst("override_annotation", "#(override:pkg::FOO=1+2)"))
        .unwrap();
    assert!(
        matches!(annotation, Annotation::Override(node) if node.overrides.len() == 1 && matches!(&node.overrides[0].value, Expression::Binary(_)))
    );
}

/// Ensure partial syntax cannot acquire retain semantics by dropping an unexpected
/// qualifier. The builder must reject the unsupported contract/type combination
/// before downstream ownership sees an apparently valid partial parameter.
#[test]
fn does_not_construct_a_retaining_partial_parameter() {
    let partial = cst("METHOD_IDENTIFIER_PARAM", "value: read Foo{data}");
    let mut children = partial.children().to_vec();
    let contract = children
        .iter()
        .position(|node| node.production_name() == "PARTIAL_PARAM_CONTRACT")
        .unwrap();
    let span = children[contract].span();
    children[contract] = cst::Node::from_tree(
        "PARAM_CONTRACT",
        vec![cst::Node::from_word("RETAIN", "retain", span)],
        span,
    );
    let malformed = cst::Node::from_tree("METHOD_IDENTIFIER_PARAM", children, partial.span());
    assert!(Builder::new().parameter(&malformed).is_err());
}

/// Challenge strict consumption and literal normalization with malformed CST input.
/// Recognized outer names alone must not justify accepting extra children, invalid
/// truth spellings or invalid decoded character/string contents.
#[test]
fn rejects_unknown_trailing_children_and_invalid_literal_values() {
    let span = Span {
        start: 1,
        end: 5,
        line: 9,
        column: 8,
    };
    let malformed = cst::Node::from_tree(
        "return_instruction",
        vec![
            cst::Node::from_word("RETURN", "return", span),
            cst::Node::from_char("SEMICOLON", ';', span),
            cst::Node::from_word("NAME", "extra", span),
        ],
        span,
    );
    let error = Builder::new().statement(&malformed).unwrap_err();
    assert_eq!(error.production, "NAME");
    assert_eq!(error.span, span);
    for (production, value) in [
        ("TRUE", "other"),
        ("LITERAL_CHAR", "'ab'"),
        ("LITERAL_STR", r#""\x""#),
    ] {
        assert!(
            Builder::new()
                .literal(&cst::Node::from_word(production, value, span))
                .is_err()
        );
    }
}

/// Check target predicates and nested guarded syntax remain explicit AST data.
/// The builder preserves configuration structure without choosing the host target
/// or deleting inactive branches before resolution records their identities.
#[test]
fn builds_conditional_sections_from_already_built_system_values() {
    let span = Span {
        start: 100,
        end: 180,
        line: 42,
        column: 7,
    };
    let token = |name, value| cst::Node::from_word(name, value, span);
    let component = |name, children| cst::Node::from_tree(name, children, span);
    let comparison = component(
        "SYSTEM_BOOL_OPERAND",
        vec![
            token("", "target"),
            token("DOT", "."),
            token("", "os"),
            token("BOOL_EQUAL_OPERATOR", "=="),
            token("", "\"linux\""),
        ],
    );
    let condition = component(
        "SYSTEM_BOOL_OPERATION",
        vec![component(
            "SYSTEM_BOOL_OR_EXPRESSION",
            vec![component("SYSTEM_BOOL_AND_EXPRESSION", vec![comparison])],
        )],
    );
    let annotation = component(
        "CONDITIONAL_ANNOTATION",
        vec![
            token("SHARP", "#"),
            token("LEFT_PARENT", "("),
            token("IF", "if"),
            token("COLON", ":"),
            condition,
            token("RIGHT_PARENT", ")"),
        ],
    );
    let closing = || {
        vec![
            token("SHARP", "#"),
            token("LEFT_PARENT", "("),
            token("ENDIF", "endif"),
            token("RIGHT_PARENT", ")"),
        ]
    };
    let mut statements = vec![
        annotation.clone(),
        component(
            "instruction",
            vec![component(
                "break_instruction",
                vec![token("BREAK", "break"), token("SEMICOLON", ";")],
            )],
        ),
    ];
    statements.extend(closing());
    let section = component("conditional_section", statements);
    let Statement::Conditional(section) = Builder::new().statement(&section).unwrap() else {
        panic!()
    };
    assert_eq!(section.span, span);
    assert_eq!(section.condition.span, span);
    assert!(matches!(
        section.condition.condition,
        SystemCondition::Comparison(SystemComparison {
            property: SystemProperty::Os,
            operator: SystemEquality::Equal,
            value: SystemValue::Linux,
            ..
        })
    ));
    assert!(matches!(section.statements[0], Statement::Break(_)));

    let mut items = vec![
        annotation,
        component(
            "package_instruction",
            vec![component(
                "import",
                vec![
                    token("USE", "use"),
                    component("PACKAGE_PATH", vec![token("NAME", "foo")]),
                    token("SEMICOLON", ";"),
                ],
            )],
        ),
    ];
    items.extend(closing());
    let package = component("conditional_package_section", items);
    assert!(
        matches!(Builder::new().item(&package).unwrap(), Item::Conditional(node) if matches!(node.items[0], Item::Import(_)))
    );
}

/// Check typed entry points reject a wrong production even when child shapes look
/// plausible. This prevents accidental category coercion from hiding malformed CSTs
/// and keeps deliberate forwarding conversions visible in builder code.
#[test]
fn typed_entrypoints_require_their_cst_component_names() {
    let node = cst::Node::from_tree(
        "other_component",
        vec![],
        Span {
            start: 2,
            end: 2,
            line: 4,
            column: 5,
        },
    );
    let builder = Builder::new();
    assert!(builder.block(&node).is_err());
    assert!(builder.place(&node).is_err());
    assert!(builder.pattern(&node).is_err());
    assert!(builder.parameter(&node).is_err());
    assert!(builder.partial_type(&node).is_err());
}

/// Flatten a retained CST into a diagnostic test string without invoking a source
/// lexer or AST builder. Assertions use it to inspect exactly the provenance owned
/// by a constructed/detached AST component.
fn raw_syntax(node: &cst::Node) -> String {
    match node.token_value() {
        Some(cst::TokenValue::Char(value)) => value.to_string(),
        Some(cst::TokenValue::Word(value)) => value.to_string(),
        None => node.children().iter().map(raw_syntax).collect(),
    }
}

/// Select an expected existing descendant from retained syntax and fail the
/// fixture if it is absent. This checks provenance identity/shape rather than
/// rebuilding a replacement CST for the assertion.
fn find_syntax<'a>(node: &'a cst::Node, production: &str) -> &'a cst::Node {
    /// Locate a recognized CST production inside the test fixture without parsing
    /// or constructing another tree. Nested helpers use this only to select existing
    /// provenance nodes for location/ownership-of-syntax assertions.
    fn find<'a>(node: &'a cst::Node, production: &str) -> Option<&'a cst::Node> {
        if node.production_name() == production {
            return Some(node);
        }
        node.children()
            .iter()
            .find_map(|child| find(child, production))
    }
    find(node, production).unwrap_or_else(|| panic!("missing CST production {production}"))
}

/// Drop input/parser/builder ownership and inspect the resulting AST plus detached
/// components. Their values, spans and original CSTs must remain self-contained;
/// borrowing a temporary input tree would fail this lifetime boundary.
#[test]
fn ast_and_detached_components_keep_syntax_after_inputs_are_dropped() {
    let input = "// top\nfn main() { // body\n return 42; }\n";
    let function = {
        let original = cst("source_file", input);
        let file = Builder::new().source_file(&original).unwrap();
        assert_eq!(file.syntax, original);
        assert!(std::ptr::eq(file.syntax.children(), original.children()));
        drop(original);
        assert_eq!(raw_syntax(file.syntax()), input);
        let Item::Function(function) = file.items.into_iter().next().unwrap() else {
            panic!()
        };
        function
    };
    assert_eq!(function.syntax.production_name(), "function_definition");
    assert_eq!(function.header.name.text, "main");
    assert!(raw_syntax(function.body.syntax()).contains("// body"));
    let copy = function.clone();
    assert!(std::ptr::eq(
        copy.syntax.children(),
        function.syntax.children()
    ));
    drop(function);
    let Statement::Return(statement) = &copy.body.statements[0] else {
        panic!()
    };
    assert_eq!(statement.syntax.production_name(), "return_instruction");
    let value = statement.value.as_ref().unwrap();
    assert_eq!(integer(value), "42");
    assert_eq!(value.syntax().production_name(), "LITERAL_INT");
    assert_eq!(raw_syntax(value.syntax()), "42");
}

/// Check nested nodes keep the relevant original CST component rather than every
/// node receiving only the file root. Precise provenance is necessary for later
/// diagnostics and tools even when source input is no longer available.
#[test]
fn nested_components_retain_their_own_existing_cst_productions() {
    let original = cst(
        "source_file",
        "fn main(value: read u8) u8 {return value + 1;}",
    );
    let Node::SourceFile(file) = Builder::new().build(&original).unwrap() else {
        panic!()
    };
    let Item::Function(function) = &file.items[0] else {
        panic!()
    };
    let Parameter::Whole(parameter) = &function.header.parameters[0] else {
        panic!()
    };
    let Statement::Return(statement) = &function.body.statements[0] else {
        panic!()
    };
    let Expression::Binary(add) = statement.value.as_ref().unwrap() else {
        panic!()
    };
    for (component, production) in [
        (&file as &dyn HasSyntax, "source_file"),
        (function, "function_definition"),
        (&function.header, "function_header_definition"),
        (&function.body, "bloc"),
        (parameter, "METHOD_IDENTIFIER_PARAM"),
        (&parameter.contract, "PARAM_CONTRACT"),
        (&parameter.ty, "TYPE_U8"),
        (statement, "return_instruction"),
        (add, "additive_expression"),
        (&add.operator, "ADDITIVE_OPERATOR"),
    ] {
        let expected = find_syntax(&original, production);
        assert_eq!(component.syntax(), expected, "{production}");
        if !expected.children().is_empty() {
            assert!(
                std::ptr::eq(component.syntax().children(), expected.children()),
                "{production}"
            );
        }
    }
    assert_eq!(raw_syntax(&function.header.name.syntax), "main");
    assert_eq!(raw_syntax(&parameter.name.syntax), "value");
}

/// Verify left-folded nodes may share an enclosing CST while retaining distinct
/// covered spans. A builder must not invent CST productions to imitate the binary
/// AST or assign every intermediate result the complete enclosing source range.
#[test]
fn folded_binary_nodes_keep_enclosing_syntax_and_their_precise_range() {
    let original = cst("expression", "8 - 3 - 1");
    let Expression::Binary(last) = Builder::new().expression(&original).unwrap() else {
        panic!()
    };
    let Expression::Binary(first) = last.left.as_ref() else {
        panic!()
    };
    let enclosing = find_syntax(&original, "additive_expression");
    assert_eq!(&first.syntax, enclosing);
    assert_eq!(&last.syntax, enclosing);
    assert!(std::ptr::eq(
        first.syntax.children(),
        last.syntax.children()
    ));
    assert_eq!((first.span.start, first.span.end), (0, 5));
    assert_eq!((last.span.start, last.span.end), (0, 9));
    assert_eq!(raw_syntax(&first.operator.syntax), "-");
    assert_eq!(raw_syntax(first.left.syntax()), "8");
    assert_eq!(raw_syntax(first.right.syntax()), "3");
}

/// Check intermediate call/member/index wrappers retain existing recognized syntax.
/// The test prevents a later stage from needing to reconstruct source nodes merely
/// to inspect the meaningfully nested postfix expression.
#[test]
fn postfix_components_keep_existing_syntax_without_reconstructing_nodes() {
    let original = cst("expression", "make().field");
    let Expression::FieldAccess(field) = Builder::new().expression(&original).unwrap() else {
        panic!()
    };
    let Expression::Call(call) = field.receiver.as_ref() else {
        panic!()
    };
    let enclosing = find_syntax(&original, "reference_expression");
    assert_eq!(&field.syntax, enclosing);
    assert_eq!(&call.syntax, enclosing);
    assert_eq!((call.span.start, call.span.end), (0, 6));
    assert_eq!(raw_syntax(&field.field.syntax), "field");

    let original = cst("expression", "obj[1].field[2]");
    let Expression::Index(index) = Builder::new().expression(&original).unwrap() else {
        panic!()
    };
    let Expression::FieldAccess(field) = index.receiver.as_ref() else {
        panic!()
    };
    assert_eq!(index.syntax.production_name(), "indexed_place_expression");
    assert_eq!(field.syntax, index.syntax);
    assert_eq!(raw_syntax(index.index.syntax()), "2");
    assert_eq!(raw_syntax(&field.field.syntax), "field");
}

/// Check components without dedicated token subtrees still own valid original
/// provenance and precise locations. Synthetic wrapper structure must not depend
/// on manufacturing grammar nodes for tuple parts or absent qualifier text.
#[test]
fn tuple_parts_and_empty_contracts_retain_existing_enclosing_syntax() {
    let original = cst("var_declaration", "let (x,y):(u8,u16)=foo();");
    let Statement::Variable(variable) = Builder::new().statement(&original).unwrap() else {
        panic!()
    };
    let Binding::Tuple(binding) = &variable.binding else {
        panic!()
    };
    let Some(Type::Tuple(ty)) = &variable.ty else {
        panic!()
    };
    assert_eq!(binding.syntax, original);
    assert_eq!(ty.syntax, original);
    assert_eq!((binding.span.start, binding.span.end), (4, 9));
    assert_eq!((ty.span.start, ty.span.end), (10, 18));

    let original = cst("METHOD_IDENTIFIER_PARAM", "value:u8");
    let Parameter::Whole(parameter) = Builder::new().parameter(&original).unwrap() else {
        panic!()
    };
    assert_eq!(
        &parameter.contract.syntax,
        find_syntax(&original, "PARAM_CONTRACT")
    );
    assert_eq!(parameter.contract.span.start, parameter.contract.span.end);
    assert!(!parameter.contract.retain && !parameter.contract.read);
}

/// Exercise nested real calls while many grammar forwarding levels are present.
/// Recursion should follow meaningful argument nesting; forwarding aliases are
/// unwrapped iteratively rather than multiplying stack depth for each expression.
#[test]
fn builds_nested_call_arguments_without_recursing_through_each_forwarding_layer() {
    let node = cst("source_file", "fn main() {return outer(inner(deep(42)));}");
    let file = Builder::new().source_file(&node).unwrap();
    let Item::Function(function) = &file.items[0] else {
        panic!()
    };
    let Statement::Return(statement) = &function.body.statements[0] else {
        panic!()
    };
    let mut value = statement.value.as_ref().unwrap();
    for expected in ["outer", "inner", "deep"] {
        let Expression::Call(call) = value else {
            panic!()
        };
        assert_eq!(name(&call.callee), expected);
        assert_eq!(call.arguments.len(), 1);
        value = &call.arguments[0].value;
    }
    assert_eq!(integer(value), "42");
    assert_eq!(value.span(), value.syntax().span());
}

/// Verify =, := and compound updates remain explicitly distinguishable even on
/// let declarations. The shared ownership stage must receive the selected operation
/// without trying to infer it from destination initialization or token text.
#[test]
fn assignment_revision_preserves_declaration_and_assignment_operator_nodes() {
    for (source, kind) in [
        ("let value=source;", AssignmentOperatorKind::Assign),
        ("let value:=source;", AssignmentOperatorKind::Temporary),
        ("let value:i64:=source;", AssignmentOperatorKind::Temporary),
        (
            "let (a,b):=(left,right);",
            AssignmentOperatorKind::Temporary,
        ),
    ] {
        let syntax = cst("var_declaration", source);
        let Statement::Variable(variable) = Builder::new().statement(&syntax).unwrap() else {
            panic!()
        };
        assert_eq!(variable.operator.kind, kind);
        assert_eq!(
            variable.operator.syntax.production_name(),
            "INITIALIZATION_OPERATOR"
        );
        let offset = source
            .find(if kind == AssignmentOperatorKind::Temporary {
                ":="
            } else {
                "="
            })
            .unwrap();
        assert_eq!(variable.operator.span.start, offset);
        assert_eq!(
            variable.operator.span.end,
            offset
                + if kind == AssignmentOperatorKind::Temporary {
                    2
                } else {
                    1
                }
        );
    }
    let Statement::Assignment(assignment) = Builder::new()
        .statement(&cst("assignment", "value:=source;"))
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(assignment.operator.kind, AssignmentOperatorKind::Temporary);
    assert_eq!(
        assignment.operator.syntax.production_name(),
        "ASSIGNMENT_OPERATOR"
    );
}

/// Check retain/read/send stay in the supported order after the colon and each
/// contract keeps its actual syntax range. Whole, self and inferred closure inputs
/// must retain that spelling consistently before semantic contract registration.
#[test]
fn builds_post_colon_qualifiers_with_exact_contract_source() {
    for (qualifiers, retain, read, send) in [
        ("", false, false, false),
        ("retain ", true, false, false),
        ("read ", false, true, false),
        ("send ", false, false, true),
        ("retain read ", true, true, false),
        ("retain send ", true, false, true),
        ("read send ", false, true, true),
        ("retain read send ", true, true, true),
    ] {
        let source = format!("value: {qualifiers}T");
        let syntax = cst("METHOD_IDENTIFIER_PARAM", &source);
        let Parameter::Whole(parameter) = Builder::new().parameter(&syntax).unwrap() else {
            panic!()
        };
        assert_eq!(
            (
                parameter.contract.retain,
                parameter.contract.read,
                parameter.contract.send
            ),
            (retain, read, send)
        );
        assert_eq!(parameter.contract.span.start, 7);
        assert_eq!(parameter.contract.span.end, 7 + qualifiers.trim_end().len());
        assert_eq!(parameter.syntax, syntax);
    }
    let Parameter::Partial(parameter) = Builder::new()
        .parameter(&cst("METHOD_IDENTIFIER_PARAM", "value: read send S{field}"))
        .unwrap()
    else {
        panic!()
    };
    assert!(parameter.contract.read && parameter.contract.send);
}

/// Reject old prefix spelling and invalid qualifier sequences through the normal
/// parser/builder path. No conversion should silently normalize duplicate or
/// misordered modifiers into a different accepted source contract.
#[test]
fn rejects_legacy_duplicate_and_misordered_parameter_qualifiers() {
    for (production, source) in [
        ("METHOD_IDENTIFIER_PARAM", "read value:T"),
        ("METHOD_IDENTIFIER_PARAM", "retain value:T"),
        ("METHOD_IDENTIFIER_PARAM", "value:send read T"),
        ("METHOD_IDENTIFIER_PARAM", "value:read retain T"),
        ("METHOD_IDENTIFIER_PARAM", "value:send send T"),
        ("METHOD_IDENTIFIER_PARAM", "value:retain send S{field}"),
        ("METHOD_SELF_PARAM", "read self"),
        ("METHOD_SELF_PARAM", "self:"),
        ("METHOD_SELF_PARAM", "self:retain {field}"),
        ("closure_expression", "|read value|{value}"),
        ("with_instruction", "with(send value){}"),
    ] {
        let mut grammar = crate::grammar::Parser::new(include_str!("../../corbo.ebnf"));
        grammar.parse().unwrap();
        let mut source_input = crate::cst::consumer::Source::new(source);
        assert!(
            crate::cst::consumer::Parser::new(grammar.grammar, &mut source_input)
                .parse_production(production)
                .is_err(),
            "{production}: {source}"
        );
    }
    let self_parameter = Builder::new()
        .self_parameter(&cst("METHOD_SELF_PARAM", "self:retain read send"))
        .unwrap();
    assert!(
        matches!(self_parameter, SelfParameter::Whole(p) if p.contract.retain && p.contract.read && p.contract.send)
    );
    let partial = Builder::new()
        .self_parameter(&cst("METHOD_SELF_PARAM", "self:read send{field}"))
        .unwrap();
    assert!(matches!(partial, SelfParameter::Partial(p) if p.contract.read && p.contract.send));
    let Expression::Closure(closure) = expression("|value:read send|{value}") else {
        panic!()
    };
    assert!(
        matches!(&closure.parameters[0], ClosureParameter::Inferred(p) if p.contract.read && p.contract.send)
    );
}

/// Check struct/enum !send markers retain dedicated source components and ranges.
/// This records only the written opt-out; semantic propagation through outer stored
/// types must not be faked by editing their AST qualifier fields.
#[test]
fn builds_inline_non_send_qualifiers_with_their_original_syntax_and_spans() {
    for (production, source) in [
        ("struct_definition", "pub struct Local: !send {}"),
        ("enum_definition", "pub enum Local<T>: !send {Value(T)}"),
    ] {
        let syntax = cst(production, source);
        let builder = Builder::new();
        let qualifier = if production == "struct_definition" {
            builder.structure(&syntax).unwrap().not_send.unwrap()
        } else {
            builder.enumeration(&syntax).unwrap().not_send.unwrap()
        };
        let start = source.chars().position(|c| c == ':').unwrap();
        assert_eq!(qualifier.span.start, start);
        assert_eq!(qualifier.span.end, start + ": !send".len());
        assert_eq!(
            qualifier.syntax,
            find_syntax(&syntax, "NON_SEND_QUALIFIER").clone()
        );
        assert!(qualifier.node_id.is_none() && qualifier.scope_id.is_none());
    }
    let source = cst("struct_definition", "#(type:T)struct Box:!send{value:T;}");
    let value = Builder::new().structure(&source).unwrap();
    assert!(value.not_send.is_some());
    assert!(matches!(value.annotations[0], Annotation::Type(_)));
    assert!(
        Builder::new()
            .structure(&cst("struct_definition", "struct Plain{}"))
            .unwrap()
            .not_send
            .is_none()
    );
    assert!(
        Builder::new()
            .enumeration(&cst("enum_definition", "enum Plain{Value}"))
            .unwrap()
            .not_send
            .is_none()
    );
}

/// Ensure the replaced thread-transfer annotation and invalid nominal qualifier
/// forms do not survive as accepted generic annotations. The grammar/AST boundary
/// must expose the current explicit !send declaration model.
#[test]
fn rejects_old_send_annotations_and_malformed_definition_qualifiers() {
    for source in [
        "#(thread:transfer=false)struct Local{}",
        "#(thread:transfer=false)enum Local{Value}",
        "struct Local:send{}",
        "struct Local:!{}",
        "struct Local:!send:!send{}",
        "enum Local:send{Value}",
        "enum Local:!{Value}",
        "enum Local:!send:!send{Value}",
        "fn invalid(value:!send Local){}",
    ] {
        let mut grammar = crate::grammar::Parser::new(include_str!("../../corbo.ebnf"));
        grammar.parse().unwrap();
        let mut input = crate::cst::consumer::Source::new(source);
        assert!(
            crate::cst::consumer::Parser::new(grammar.grammar, &mut input)
                .parse_production("source_file")
                .is_err(),
            "{source}"
        );
    }
}

/// Verify removed branch/join syntax cannot be reconstructed as active AST hints.
/// Thread contracts use ordinary qualifiers; retaining obsolete annotation nodes
/// would allow a later stage to accidentally revive the previous model.
#[test]
fn rejects_removed_branch_and_join_annotations() {
    for annotation in [
        "#(branch)",
        "#(branch:join=foo())",
        "#(branch:join=result.await)",
    ] {
        for input in [
            format!("{annotation}fn run(){{}}"),
            format!("struct S{{{annotation}fn run(self){{}}}}"),
            format!("fn run(){{{annotation}{{}}}}"),
        ] {
            let mut grammar = crate::grammar::Parser::new(include_str!("../../corbo.ebnf"));
            grammar.parse().unwrap();
            let mut source = crate::cst::consumer::Source::new(&input);
            let result = crate::cst::consumer::Parser::new(grammar.grammar, &mut source)
                .parse_production("source_file");
            assert!(result.is_err(), "removed annotation accepted: {input}");
        }
    }
}

/// Check async headers, yield and consuming await preserve their original syntax
/// and postfix nesting. Later state-machine/ownership analysis must see the actual
/// order and boundaries, not infer them from an enclosing call string.
#[test]
fn async_components_retain_cst_spans_and_postfix_order() {
    let Expression::Question(question) = expression("work(1).await?") else {
        panic!()
    };
    let Expression::Await(awaited) = &*question.operand else {
        panic!()
    };
    assert_eq!(awaited.syntax.production_name(), "await_expression");
    assert_eq!(
        (
            awaited.span.start,
            awaited.span.end,
            awaited.span.line,
            awaited.span.column
        ),
        (0, 13, 1, 1)
    );
    assert!(matches!(&*awaited.operand, Expression::Call(_)));
    assert_eq!(question.span.end, 14);
    let Statement::Yield(yielded) = Builder::new()
        .statement(&cst("yield_instruction", "yield;"))
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(yielded.syntax.production_name(), "yield_instruction");
    assert_eq!(yielded.span.end, 6);
    let Type::Named(ty) = Builder::new().ty(&cst("TYPE", "work<str>")).unwrap() else {
        panic!()
    };
    assert_eq!(ty.path.segments[0].name.text, "work");
    assert_eq!(ty.path.segments[0].type_arguments.len(), 1);
}

/// Check new syntax creates its dedicated declaration and implicit destination
/// using the original NEW token as provenance. No fn keyword, explicit receiver or
/// source return type should be invented while constructing the AST.
#[test]
fn dedicated_constructor_keeps_source_and_implicit_self() {
    let source = cst(
        "source_file",
        "struct Config{port:u16;new(port:u16){self.port=port;}}fn run(){let config=Config::new(8080);}",
    );
    let file = Builder::new().source_file(&source).unwrap();
    let Item::Struct(config) = &file.items[0] else {
        panic!()
    };
    let StructMember::Constructor(constructor) = &config.members[1] else {
        panic!()
    };
    assert_eq!(constructor.name.text, "new");
    assert_eq!(
        constructor.syntax.production_name(),
        "constructor_definition"
    );
    assert_eq!(constructor.receiver.syntax.production_name(), "NEW");
    assert_eq!(constructor.parameters.len(), 1);
}

/// Reject attempts to reuse reserved new as an ordinary identifier or old method
/// constructor form. The dedicated source representation must be the one consumed
/// by normal declaration/type/ownership stages.
#[test]
fn new_is_reserved_for_dedicated_constructor_syntax() {
    for input in [
        "fn new(){}",
        "struct Item{fn new(){}}",
        "struct Item{new(self){}}",
        "struct Item{async new(){}}",
        "struct Item{new()Item{}}",
        "fn run(){let new=1;}",
        "fn run(new:i64){}",
        "struct Item{new:i64;}",
        "fn run(value:Item){value.new();}",
    ] {
        let mut grammar = crate::grammar::Parser::new(include_str!("../../corbo.ebnf"));
        grammar.parse().unwrap();
        let mut source = crate::cst::consumer::Source::new(input);
        assert!(
            crate::cst::consumer::Parser::new(grammar.grammar, &mut source)
                .parse()
                .is_err(),
            "{input}"
        );
    }
    let source = cst(
        "source_file",
        "struct Item{pub new(){}}fn newer(){let newest=Item::new();}",
    );
    Builder::new().source_file(&source).unwrap();
}

/// Verify intrinsic read and !send remain separate located type qualifiers in
/// the supported order. Completed-value restriction semantics are left to later
/// stages; the AST must preserve exactly the declaration the user wrote.
#[test]
fn type_read_qualifiers_preserve_source_and_combine_with_non_send() {
    for input in [
        "struct Item:read{new(){}}",
        "struct Item:read !send{new(){}}",
        "enum Item:read{Value}",
        "enum Item:read !send{Value}",
    ] {
        let source = cst("source_file", input);
        let file = Builder::new().source_file(&source).unwrap();
        let (read, not_send) = match &file.items[0] {
            Item::Struct(s) => (&s.read, &s.not_send),
            Item::Enum(e) => (&e.read, &e.not_send),
            _ => panic!(),
        };
        let read = read.as_ref().unwrap();
        assert_eq!(read.syntax, *find_syntax(&source, "READ_QUALIFIER"));
        assert_eq!(not_send.is_some(), input.contains("!send"));
        if let Some(not_send) = not_send {
            assert_eq!(not_send.syntax.production_name(), "NON_SEND_MARKER");
        }
    }
}

/// Check `[T]` retains a concrete element type node and its independent provenance.
/// The builder must not replace unsized syntax by a host array, capacity argument
/// or name-based growing-storage annotation.
#[test]
fn unsized_sequence_type_keeps_its_element_cst_and_source_location() {
    let tree = cst("TYPE", "[[u8]]");
    let Type::Sequence(outer) = Builder::new().ty(&tree).unwrap() else {
        panic!()
    };
    assert_eq!(outer.syntax.production_name(), "SEQUENCE_TYPE");
    assert_eq!(outer.span, tree.span());
    let Type::Sequence(inner) = outer.element.as_ref() else {
        panic!()
    };
    assert!(matches!(
        inner.element.as_ref(),
        Type::Builtin(BuiltinType {
            kind: BuiltinTypeKind::U8,
            ..
        })
    ));
    assert!(inner.span.start > outer.span.start);
    assert!(inner.span.end < outer.span.end);
}

/// Check is alternatives, with requirements and enum generic annotations share
/// ordinary located type/header components. Their allowed-type and method constraints
/// must survive construction for normal resolved signature checking.
#[test]
fn builds_allowed_type_constraints_and_annotated_enums_from_saved_cst() {
    let input = "#(type:I is i8 | i16 | i32 | i64 | isize | u8 | u16 | u32 | u64 | usize)enum Bound{Unbounded,Included(I),Excluded(I)}";
    let syntax = cst("enum_definition", input);
    let value = Builder::new().enumeration(&syntax).unwrap();
    let Annotation::Type(annotation) = &value.annotations[0] else {
        panic!()
    };
    let restriction = annotation.restriction.as_ref().unwrap();
    assert_eq!(restriction.alternatives.len(), 10);
    assert_eq!(restriction.syntax.production_name(), "type_restriction");
    assert_eq!(restriction.span, restriction.syntax.span());
    assert_eq!(value.syntax, syntax);
    let syntax = cst(
        "feature_type_annotation",
        "#(type:T is A | B with {fn len(self: read) usize;} | {fn size(self) u64;})",
    );
    let Annotation::FeatureType(annotation) = Builder::new().annotation(&syntax).unwrap() else {
        panic!()
    };
    assert_eq!(annotation.restriction.unwrap().alternatives.len(), 2);
    assert_eq!(annotation.blocks.len(), 2);
    let Annotation::Type(plain) = Builder::new()
        .annotation(&cst("TYPE_ANNOTATION", "#(type:T)"))
        .unwrap()
    else {
        panic!()
    };
    assert!(plain.restriction.is_none());
}

/// Reject malformed is lists and an is/with sequence outside the selected syntax.
/// The builder must not silently reinterpret an empty restriction as unconstrained
/// or reorder source clauses while discarding diagnostic locations.
#[test]
fn rejects_empty_or_misordered_type_restrictions() {
    for input in [
        "#(type:T is)",
        "#(type:T is u8 |)",
        "#(type:T with {fn f();} is u8)",
        "#(type:T is u8 with)",
    ] {
        let mut grammar = crate::grammar::Parser::new(include_str!("../../corbo.ebnf"));
        grammar.parse().unwrap();
        let mut source = crate::cst::consumer::Source::new(input);
        assert!(
            crate::cst::consumer::Parser::new(grammar.grammar, &mut source)
                .parse_production("function_annotation")
                .is_err(),
            "{input}"
        );
    }
}

/// Verify bracket intervals own exactly one ordinary range call, with receiver and
/// endpoints appearing once. Index access remains its own form; duplicate expression
/// children would duplicate IDs and could later duplicate acquisition/evaluation.
#[test]
fn bracket_ranges_build_one_located_ordinary_call_and_keep_indexing_distinct() {
    let syntax = cst("expression", "data[1..5]");
    let Expression::RangeAccess(range) = Builder::new().expression(&syntax).unwrap() else {
        panic!()
    };
    assert_eq!((range.span.start, range.span.end), (0, 10));
    assert_eq!(range.call.arguments.len(), 2);
    assert_eq!(integer(&range.call.arguments[0].value), "1");
    assert_eq!(integer(&range.call.arguments[1].value), "5");
    let Expression::FieldAccess(method) = &*range.call.callee else {
        panic!()
    };
    assert_eq!(method.field.text, "range");
    assert_eq!((method.field.span.start, method.field.span.end), (6, 8));
    assert_eq!(
        method.field.syntax.production_name(),
        "RANGE_ACCESS_OPERATOR"
    );
    assert_eq!(name(&method.receiver), "data");
    assert!(matches!(expression("data[1]"), Expression::Index(_)));
    assert!(matches!(
        expression("make()[start()..end()].value"),
        Expression::FieldAccess(_)
    ));
    let statement = Builder::new()
        .statement(&cst("instruction", "data[1..5];"))
        .unwrap();
    assert!(matches!(
        statement,
        Statement::Expression(ExpressionStatement {
            expression: Expression::RangeAccess(_),
            ..
        })
    ));
}

/// Reject open-ended/inclusive or otherwise unselected bracket-range spellings.
/// For-range syntax must not accidentally broaden the separately validated
/// receiver.range(start, end) bracket API.
#[test]
fn rejects_unselected_bracket_range_forms() {
    for input in [
        "data[..5]",
        "data[1..]",
        "data[..]",
        "data[1..=5]",
        "data[1...5]",
        "data[1..2..3]",
    ] {
        let mut grammar = crate::grammar::Parser::new(include_str!("../../corbo.ebnf"));
        grammar.parse().unwrap();
        let mut source = crate::cst::consumer::Source::new(input);
        assert!(
            crate::cst::consumer::Parser::new(grammar.grammar, &mut source)
                .parse_production("expression")
                .is_err(),
            "{input}"
        );
    }
}

/// Check explicit generic arguments on lowercase callable path segments survive
/// qualification with their own ranges. Specialization must not depend on assuming
/// only uppercase type-owner names can carry angle-bracket arguments.
#[test]
fn lowercase_callable_type_arguments_reuse_located_path_segments() {
    for source in ["f<u8>(3)", "module::identity<u8>(3)"] {
        let Expression::Call(call) = expression(source) else {
            panic!()
        };
        let Expression::Name(name) = &*call.callee else {
            panic!()
        };
        let segment = name.path.segments.last().unwrap();
        assert_eq!(segment.type_arguments.len(), 1);
        assert_eq!(segment.span.end, source.find('>').unwrap() + 1);
        assert_eq!(call.span.end, source.len());
        assert_eq!(name.path.span.end, segment.span.end);
    }
    assert!(matches!(expression("a<b"), Expression::Binary(_)));
    assert!(matches!(expression("Box<u8>::new()"), Expression::Call(_)));
}

/// Verify true/false have their unique literal interpretation while longer
/// identifiers with those prefixes remain intact. Reservation must remove the
/// literal/name ambiguity without truncating valid identifier text.
#[test]
fn boolean_literal_words_are_reserved_and_longer_names_keep_their_spelling() {
    for (spelling, expected) in [("true", true), ("false", false)] {
        let Expression::Literal(Literal::Boolean(value)) = expression(spelling) else {
            panic!("expected a boolean literal");
        };
        assert_eq!(value.value, expected);
    }
    for spelling in ["true_value", "falseValue"] {
        assert_eq!(name(&expression(spelling)), spelling);
    }
    for source in [
        "fn true(){}",
        "fn main(){let false=1;}",
        "struct Data{true:i64;}",
    ] {
        let mut grammar = crate::grammar::Parser::new(include_str!("../../corbo.ebnf"));
        grammar.parse().unwrap();
        let mut input = crate::cst::consumer::Source::new(source);
        assert!(
            crate::cst::consumer::Parser::new(grammar.grammar, &mut input)
                .parse()
                .is_err(),
            "{source}"
        );
    }
    let source = cst(
        "source_file",
        "const VALUE:bool=true;fn test(value:bool)bool{return value;}fn main(){let result=test(false);}",
    );
    Builder::new().source_file(&source).unwrap();
}

/// Check native fragments preserve opaque text, separately typed operand syntax,
/// header literals and original locations. The AST builder must consume CST native
/// recognition rather than implementing a second native/source scanner.
#[test]
fn native_components_reuse_recognized_text_operands_headers_and_locations() {
    let input = "@c++(includes={\"stdint.h\"}) {\n/* ${ignored} */ ${value} = 42;\n}";
    let syntax = cst("native_instruction", input);
    let Statement::Native(native) = Builder::new().statement(&syntax).unwrap() else {
        panic!()
    };
    assert_eq!(native.language, NativeLanguage::Cpp);
    assert_eq!(native.includes[0].value, "stdint.h");
    let operands: Vec<_> = native
        .parts
        .iter()
        .filter_map(|p| match p {
            NativePart::Operand(v) => Some(v),
            _ => None,
        })
        .collect();
    assert_eq!(operands.len(), 1);
    assert_eq!(name(operands[0]), "value");
    assert_eq!(operands[0].span().line, 2);
    assert_eq!(native.syntax, syntax);
    assert!(
        native
            .parts
            .iter()
            .any(|p| matches!(p, NativePart::Text(t) if t.text.contains("${ignored}")))
    );
}

/// Verify addrof and valueof retain their normal source/type expression children.
/// Unchecked eligibility and actual storage validity remain semantic responsibilities;
/// the AST should not invent references, owners or backing allocations.
#[test]
fn native_address_expressions_keep_existing_place_and_type_nodes() {
    let Expression::AddressOf(pointer) = expression("addrof(value.field)") else {
        panic!()
    };
    assert!(matches!(&*pointer.source, Expression::FieldAccess(_)));
    let Expression::ValueOf(value) = expression("valueof<i64>(address)") else {
        panic!()
    };
    assert!(matches!(
        value.ty,
        Type::Builtin(BuiltinType {
            kind: BuiltinTypeKind::I64,
            ..
        })
    ));
    assert_eq!(name(&value.address), "address");
}

/// Check explicit () in value and type positions yields distinct unit components
/// with their own original syntax. It must not be conflated with an empty generic
/// argument list, a missing return expression or an ordinary tuple.
#[test]
fn explicit_unit_components_keep_their_cst_and_source_locations() {
    let source = "fn unit() () { return (); }";
    let file = Builder::new()
        .source_file(&cst("source_file", source))
        .unwrap();
    let declaration = match &file.items[0] {
        Item::Function(f) => f,
        other => panic!("{other:?}"),
    };
    let ty = declaration.header.return_type.as_ref().unwrap();
    assert!(matches!(ty, Type::Unit(_)));
    assert_eq!(ty.syntax().production_name(), "UNIT_TYPE");
    assert_eq!(ty.span().column, 11);
    let value = match &declaration.body.statements[0] {
        Statement::Return(r) => r.value.as_ref().unwrap(),
        other => panic!("{other:?}"),
    };
    assert!(matches!(value, Expression::Unit(_)));
    assert_eq!(value.syntax().production_name(), "unit_expression");
    assert_eq!(value.span().column, 23);
}

/// Verify callable return relationships occupy their suffix position and keep
/// each input source/range. The builder records the declaration without executing
/// the body or interpreting a source name as a resolved parameter identity.
#[test]
fn provisional_return_annotation_preserves_suffix_syntax_and_locations() {
    let source =
        "fn choose(flag:bool,a:Data,b:Data) Data\n#(return: a | b) {if flag{return a;}return b;}";
    let Item::Function(function) = Builder::new()
        .item(&cst("function_definition", source))
        .unwrap()
    else {
        panic!()
    };
    let annotation = function.header.return_annotation.as_ref().unwrap();
    assert_eq!(annotation.relationship, ReturnRelationship::OneOf);
    assert_eq!(
        annotation
            .sources
            .iter()
            .map(|source| source.path.segments[0].text.as_str())
            .collect::<Vec<_>>(),
        vec!["a", "b"]
    );
    assert_eq!(annotation.span.line, 2);
    assert_eq!(annotation.syntax.production_name(), "return_annotation");
    let method = cst(
        "method_definition",
        "fn pair(self,b:Data)(Data,Data) #(return: (self,b)){return (self,b);}",
    );
    let mut cursor = Cursor::new(&method);
    let header = Builder::new()
        .method_header(cursor.expect("method_header_definition").unwrap())
        .unwrap();
    assert_eq!(
        header.return_annotation.as_ref().unwrap().relationship,
        ReturnRelationship::Together
    );
    assert_eq!(
        header.return_annotation.as_ref().unwrap().sources[0]
            .path
            .segments[0]
            .text,
        "self"
    );
}

/// Check self return-source syntax reaches the same unambiguous production in
/// methods/requirements. Duplicate CST interpretations would make the shared
/// annotation interface unreliable before any ownership conformance check.
#[test]
fn provisional_return_self_has_unique_shared_productions() {
    for (root, source) in [
        ("TYPE", "Self"),
        ("source_file", "struct Item{const VALUE:usize=Self::SIZE;}"),
        ("return_source", "self"),
        ("return_annotation", "#(return:self)"),
        ("expression", "self"),
        (
            "method_header_definition",
            "fn keep(self)Self #(return:self)",
        ),
        (
            "method_definition",
            "fn keep(self)Self #(return:self){return self;}",
        ),
    ] {
        cst(root, source);
    }
}

/// Verify nested return-source field paths retain individual identifiers and the
/// whole source range. Later conformance must distinguish a field from its parent
/// and siblings using saved resolution, not parse a joined path string again.
#[test]
fn provisional_return_field_paths_keep_segment_and_source_locations() {
    let source = "fn pair(a:Left,b:Right)(Item,Item)\n#(return:(a.left,b.right.deep)){return (a.left,b.right.deep);}";
    let Item::Function(function) = Builder::new()
        .item(&cst("function_definition", source))
        .unwrap()
    else {
        panic!()
    };
    let annotation = function.header.return_annotation.as_ref().unwrap();
    assert_eq!(annotation.relationship, ReturnRelationship::Together);
    for (path, expected) in annotation.sources.iter().zip(["a.left", "b.right.deep"]) {
        assert_eq!(&source[path.span.start..path.span.end], expected);
        assert_eq!(path.span.line, 2);
        assert_eq!(path.syntax.production_name(), "return_source");
        assert_eq!(
            path.path
                .segments
                .iter()
                .map(|name| name.text.as_str())
                .collect::<Vec<_>>()
                .join("."),
            expected
        );
        for name in &path.path.segments {
            assert_eq!(&source[name.span.start..name.span.end], name.text);
        }
    }
}

/// Reject the removed conditional syntax at the shared parser boundary, including
/// fields, joint groups and callable headers. It must not survive as ignored AST
/// metadata or be accepted only by one declaration form.
#[test]
fn return_annotations_reject_removed_when_clauses() {
    let mut grammar = crate::grammar::Parser::new(include_str!("../../corbo.ebnf"));
    grammar.parse().unwrap();
    for (root, input) in [
        ("return_annotation", "#(return:a when flag)"),
        ("return_annotation", "#(return:a when flag|b when !flag)"),
        ("return_annotation", "#(return:self.left when self.flag)"),
        ("return_annotation", "#(return:(a when flag,b))"),
        (
            "function_header_definition",
            "fn choose(flag:bool,a:Data)Data #(return:a when flag)",
        ),
        (
            "method_header_definition",
            "fn choose(self)Self #(return:self when self.flag)",
        ),
        (
            "source_file",
            "struct Item{new(flag:bool,value:i64) #(return:value when flag){}}",
        ),
    ] {
        let mut source = crate::cst::consumer::Source::new(input);
        assert!(
            crate::cst::consumer::Parser::new(grammar.grammar.clone(), &mut source)
                .parse_production(root)
                .is_err(),
            "{root} accepted the removed clause: {input}"
        );
    }
}

/// Removing the guard spelling must leave ordinary input names intact, with the
/// same source provenance and path representation as any other return source.
#[test]
fn return_annotations_accept_when_as_an_ordinary_source_name() {
    let source = "fn identity(when:Data)Data\n#(return:when){return when;}";
    let Item::Function(function) = Builder::new()
        .item(&cst("function_definition", source))
        .unwrap()
    else {
        panic!()
    };
    let annotation = function.header.return_annotation.as_ref().unwrap();
    assert_eq!(annotation.sources.len(), 1);
    let input = &annotation.sources[0].path;
    assert_eq!(input.segments[0].text, "when");
    assert_eq!(input.span.line, 2);
    assert_eq!(&source[input.span.start..input.span.end], "when");
}

#[test]
fn scoped_selection_preserves_the_key_and_requires_a_partial_path() {
    let source = "fn get(data:[i64],i:usize)i64\n#(return: partial data in scope(i%2: unique)){return data[i%2];}";
    let Item::Function(function) = Builder::new()
        .item(&cst("function_definition", source))
        .unwrap()
    else {
        panic!()
    };
    let annotation = function.header.return_annotation.as_ref().unwrap();
    let input = &annotation.sources[0];
    assert!(input.partial);
    assert_eq!(input.path.segments[0].text, "data");
    let Some(Expression::Binary(key)) = &input.unique else {
        panic!("lost acquisition key")
    };
    assert_eq!(key.operator.kind, BinaryOperatorKind::Remainder);
    assert_eq!(key.span.line, 2);
    assert_eq!(input.syntax.production_name(), "return_source");

    let mut grammar = crate::grammar::Parser::new(include_str!("../../corbo.ebnf"));
    grammar.parse().unwrap();
    for invalid in [
        "#(return:data in scope(i:unique))",
        "#(return:partial data in scope(unique:i))",
        "#(return:partial data in scope(i))",
    ] {
        let mut source = crate::cst::consumer::Source::new(invalid);
        assert!(crate::cst::consumer::Parser::new(grammar.grammar.clone(), &mut source)
            .parse_production("return_annotation")
            .is_err(), "{invalid}");
    }
}
