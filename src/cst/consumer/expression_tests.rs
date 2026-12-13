use super::*;

fn parse(root: &str, input: &str) -> Result<cst::Node, ParseError> {
    let mut grammar = grammar::Parser::new(include_str!("../../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut source = Source::new(input);
    Parser::new(grammar.grammar, &mut source).parse_production(root)
}

fn text(node: &cst::Node) -> String {
    match node {
        cst::Node::Char(node) => node.value.to_string(),
        cst::Node::Word(node) => node.value.clone(),
        cst::Node::Tree(node) => node.subtrees.iter().map(text).collect(),
    }
}

fn name(node: &cst::Node) -> &str {
    match node {
        cst::Node::Char(node) => &node.production_name,
        cst::Node::Word(node) => &node.production_name,
        cst::Node::Tree(node) => &node.production_name,
    }
}

fn find<'a>(node: &'a cst::Node, production: &str, spelling: &str) -> &'a cst::Tree {
    fn search<'a>(node: &'a cst::Node, production: &str, spelling: &str) -> Option<&'a cst::Tree> {
        let cst::Node::Tree(tree) = node else {
            return None;
        };
        if tree.production_name == production && text(node) == spelling {
            return Some(tree);
        }
        tree.subtrees
            .iter()
            .find_map(|node| search(node, production, spelling))
    }
    search(node, production, spelling)
        .unwrap_or_else(|| panic!("missing {production} for {spelling:?}"))
}

fn parts(node: &cst::Tree) -> Vec<String> {
    node.subtrees.iter().map(text).collect()
}

#[test]
fn a_single_number_has_exactly_the_proposed_cst_chain() {
    let node = parse("expression", "1").unwrap();
    let mut current = &node;
    for expected in [
        "expression",
        "bool_or_expression",
        "bool_and_expression",
        "equality_expression",
        "relational_expression",
        "bool_not_expression",
        "arithmetical_operation",
        "bitwise_or_expression",
        "bitwise_xor_expression",
        "bitwise_and_expression",
        "shift_expression",
        "additive_expression",
        "multiplicative_expression",
        "unary_numeric_expression",
        "primary_expression",
        "LITERAL",
        "LITERAL_INT",
    ] {
        assert_eq!(name(current), expected);
        let cst::Node::Tree(tree) = current else {
            panic!("expected a tree for {expected}")
        };
        assert_eq!(
            tree.subtrees.len(),
            1,
            "{expected} must forward one operand"
        );
        current = &tree.subtrees[0];
    }
    assert_eq!(name(current), "DIGIT");
    assert!(matches!(current, cst::Node::Char(node) if node.value == '1'));
}

#[test]
fn assignment_values_enter_the_same_expression_chain() {
    let node = parse("assignment_value", "1").unwrap();
    let cst::Node::Tree(tree) = &node else {
        unreachable!()
    };
    assert_eq!(tree.production_name, "assignment_value");
    assert_eq!(tree.subtrees.len(), 1);
    assert_eq!(name(&tree.subtrees[0]), "expression");
    assert_eq!(text(&node), "1");
}

#[test]
fn multiplication_stays_inside_the_right_additive_operand() {
    let node = parse("expression", "1+2*3").unwrap();
    let addition = find(&node, "additive_expression", "1+2*3");
    assert_eq!(parts(addition), ["1", "+", "2*3"]);
    assert_eq!(name(&addition.subtrees[0]), "multiplicative_expression");
    assert_eq!(name(&addition.subtrees[2]), "multiplicative_expression");
    assert_eq!(
        parts(find(&node, "multiplicative_expression", "2*3")),
        ["2", "*", "3"]
    );
}

#[test]
fn parentheses_reenter_expression_and_override_precedence() {
    let node = parse("expression", "(1+2)*3").unwrap();
    assert_eq!(
        parts(find(&node, "multiplicative_expression", "(1+2)*3")),
        ["(1+2)", "*", "3"]
    );
    let grouped = find(&node, "primary_expression", "(1+2)");
    assert_eq!(
        grouped.subtrees.iter().map(name).collect::<Vec<_>>(),
        ["LEFT_PARENT", "expression", "RIGHT_PARENT"]
    );
    assert_eq!(
        parts(find(&node, "additive_expression", "1+2")),
        ["1", "+", "2"]
    );
}

#[test]
fn boolean_equality_and_comparison_layers_preserve_precedence() {
    let node = parse("expression", "1<2&&3==3||0").unwrap();
    assert_eq!(
        parts(find(&node, "bool_or_expression", "1<2&&3==3||0")),
        ["1<2&&3==3", "||", "0"]
    );
    assert_eq!(
        parts(find(&node, "bool_and_expression", "1<2&&3==3")),
        ["1<2", "&&", "3==3"]
    );
    assert_eq!(
        parts(find(&node, "equality_expression", "3==3")),
        ["3", "==", "3"]
    );
    assert_eq!(
        parts(find(&node, "relational_expression", "1<2")),
        ["1", "<", "2"]
    );
}

#[test]
fn shift_and_bitwise_layers_preserve_precedence() {
    let node = parse("expression", "1+2<<3&4^5|6").unwrap();
    assert_eq!(
        parts(find(&node, "bitwise_or_expression", "1+2<<3&4^5|6")),
        ["1+2<<3&4^5", "|", "6"]
    );
    assert_eq!(
        parts(find(&node, "bitwise_xor_expression", "1+2<<3&4^5")),
        ["1+2<<3&4", "^", "5"]
    );
    assert_eq!(
        parts(find(&node, "bitwise_and_expression", "1+2<<3&4")),
        ["1+2<<3", "&", "4"]
    );
    assert_eq!(
        parts(find(&node, "shift_expression", "1+2<<3")),
        ["1+2", "<<", "3"]
    );
}

#[test]
fn unary_numeric_operators_and_boolean_negation_keep_their_existing_levels() {
    let node = parse("expression", "-1+~2").unwrap();
    assert_eq!(
        parts(find(&node, "unary_numeric_expression", "-1")),
        ["-", "1"]
    );
    assert_eq!(
        parts(find(&node, "unary_numeric_expression", "~2")),
        ["~", "2"]
    );
    let node = parse("expression", "!1").unwrap();
    assert_eq!(parts(find(&node, "bool_not_expression", "!1")), ["!", "1"]);
}

#[test]
fn repeated_operators_remain_flat_sequences_in_the_cst() {
    let node = parse("expression", "1-2-3").unwrap();
    assert_eq!(
        parts(find(&node, "additive_expression", "1-2-3")),
        ["1", "-", "2", "-", "3"]
    );
}

#[test]
fn primary_expression_preserves_existing_operand_forms() {
    for (input, operand) in [
        ("1.5", "LITERAL"),
        (r#""hello world""#, "LITERAL"),
        ("'a'", "LITERAL"),
        ("(1,2)", "tuple_expression"),
        ("foo()", "call"),
        ("foo()?", "question_expression"),
        ("foo", "reference_expression"),
        ("obj.field", "reference_expression"),
        ("foo::bar", "reference_expression"),
        ("make().field", "reference_expression"),
        ("items[1]", "indexed_place_expression"),
        ("obj.items[1].field[2]", "indexed_place_expression"),
        ("|x|{}", "closure_expression"),
    ] {
        let node = parse("expression", input).unwrap_or_else(|error| panic!("{input}: {error}"));
        let primary = find(&node, "primary_expression", input);
        assert_eq!(primary.subtrees.len(), 1, "{input}");
        assert_eq!(name(&primary.subtrees[0]), operand, "{input}");
        assert_eq!(text(&node), input);
    }
}

#[test]
fn formerly_ambiguous_numeric_assignments_and_returns_parse_in_full_files() {
    for input in [
        "fn main() { let x = 1; }",
        "fn main() { return 1; }",
        "fn main() { let x = 1 + 2 * 3; return (1 + 2) * 3; }",
        "fn main() { if 1 < 2 { return 1; } }",
    ] {
        let node = parse("source_file", input).unwrap_or_else(|error| panic!("{input}: {error}"));
        assert_eq!(text(&node), input);
    }
}

#[test]
fn malformed_operator_sequences_still_fail_without_a_partial_cst() {
    for input in ["1+", "*1", "1&&", "1==", "(1+2", "1 2"] {
        assert!(parse("expression", input).is_err(), "{input}");
    }
}

#[test]
fn references_and_indexed_places_are_disjoint_complete_operands() {
    for (input, reference) in [
        ("foo", true),
        ("obj.field", true),
        ("obj.field.member", true),
        ("pkg::foo", true),
        ("make().field", true),
        ("items[1]", false),
        ("obj.items[1].field[2]", false),
    ] {
        assert_eq!(
            parse("reference_expression", input).is_ok(),
            reference,
            "{input}"
        );
        assert_eq!(
            parse("indexed_place_expression", input).is_ok(),
            !reference,
            "{input}"
        );
    }
}

#[test]
fn assignment_targets_keep_the_original_place_expression_path() {
    for input in ["foo", "obj.field", "items[1]", "obj.items[1].field[2]"] {
        let node = parse("assignment_target", input).unwrap();
        let cst::Node::Tree(target) = &node else {
            unreachable!()
        };
        assert_eq!(target.subtrees.len(), 1);
        assert_eq!(name(&target.subtrees[0]), "place_expression");
        assert_eq!(text(&node), input);
    }
    for input in ["pkg::foo", "make().field"] {
        assert!(parse("assignment_target", input).is_err(), "{input}");
    }
}

#[test]
fn calls_keep_the_call_target_wrapper_around_the_shared_reference() {
    for (input, target_text) in [
        ("foo()", "foo"),
        ("obj.method()", "obj.method"),
        ("pkg::foo()", "pkg::foo"),
    ] {
        let node = parse("expression", input).unwrap();
        let call = find(&node, "call", input);
        assert_eq!(
            call.subtrees.iter().map(name).collect::<Vec<_>>(),
            ["call_target", "call_arguments"]
        );
        let target = find(&node, "call_target", target_text);
        assert_eq!(target.subtrees.len(), 1);
        assert_eq!(name(&target.subtrees[0]), "reference_expression");
        assert_eq!(text(&node), input);
    }
}

#[test]
fn reference_and_indexed_values_parse_in_complete_statements() {
    for input in [
        "fn main() { let x = value; }",
        "fn main() { return obj.field; }",
        "fn main() { obj.field = value; }",
        "fn main() { items[1].field = values[2]; }",
        "fn main() { return pkg::foo; }",
        "fn main() { return make().field; }",
    ] {
        let node = parse("source_file", input).unwrap_or_else(|error| panic!("{input}: {error}"));
        assert_eq!(text(&node), input);
    }
}

#[test]
fn factoring_does_not_add_indexing_to_calls_or_qualified_references() {
    for input in [
        "make()[1]",
        "pkg::foo[1]",
        "items[]",
        "items[1",
        "obj..field",
    ] {
        assert!(parse("expression", input).is_err(), "{input}");
    }
}
