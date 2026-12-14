use super::*;

fn literal(text: &str) -> grammar::Node {
    grammar::Node::Terminal(text.into())
}

fn token(value: char, start: usize) -> cst::Node {
    cst::Node::Char(cst::Char {
        value,
        production_name: String::new(),
        start,
        end: start + 1,
        line: 1,
        column: start + 1,
    })
}

fn text(nodes: &[cst::Node]) -> String {
    nodes
        .iter()
        .map(|node| match node {
            cst::Node::Char(node) => node.value,
            _ => panic!("expected a character in this literal pattern"),
        })
        .collect()
}

#[test]
fn optional_absent_on_the_first_token_is_an_empty_frozen_match() {
    let grammar = Grammar::new();
    let mut matcher = OptionalMatcher::new(&grammar, &literal("a"));
    assert_eq!(matcher.bound(), None);
    assert!(!matcher.is_unique_match());

    assert!(matcher.matches(&token('x', 5)).is(MatchResult::MATCH));
    assert!(matcher.is_unique_match());
    assert!(matcher.node().unwrap().is_empty());
    assert_eq!(matcher.bound(), Some((5, 6)));
    assert!(matcher.matches(&token('a', 8)).is(MatchResult::MATCH));
    assert!(matcher.node().unwrap().is_empty());
    assert_eq!(matcher.bound(), Some((5, 6)));
}

#[test]
fn optional_accumulates_until_its_whole_content_matches() {
    let grammar = Grammar::new();
    let mut matcher = OptionalMatcher::new(
        &grammar,
        &grammar::Node::Group(vec![literal("a"), literal("b")]),
    );

    assert!(matcher.matches(&token('a', 0)).is(MatchResult::PENDING));
    assert!(!matcher.is_unique_match());
    assert!(matcher.matches(&token('b', 1)).is(MatchResult::MATCH));
    assert!(matcher.is_unique_match());
    assert_eq!(text(&matcher.node().unwrap()), "ab");
    assert_eq!(matcher.bound(), Some((1, 2)));
    assert!(matcher.matches(&token('x', 2)).is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "ab");
    assert_eq!(matcher.bound(), Some((1, 2)));
}

#[test]
fn optional_partial_content_fails_instead_of_becoming_absent() {
    let grammar = Grammar::new();
    let mut matcher = OptionalMatcher::new(
        &grammar,
        &grammar::Node::Group(vec![literal("a"), literal("b")]),
    );

    assert!(matcher.matches(&token('a', 0)).is(MatchResult::PENDING));
    assert!(matcher.matches(&token('x', 1)).is(MatchResult::UNMATCH));
    assert!(!matcher.is_unique_match());
    assert!(matcher.node().is_none());
    assert_eq!(matcher.bound(), Some((1, 2)));
    assert!(matcher.matches(&token('b', 2)).is(MatchResult::UNMATCH));
    assert!(matcher.node().is_none());
    assert_eq!(matcher.bound(), Some((1, 2)));
}

#[test]
fn pending_candidates_count_as_started_even_without_a_selected_cst() {
    let grammar = Grammar::new();
    let mut matcher = OptionalMatcher::new(
        &grammar,
        &grammar::Node::OneOf(vec![
            grammar::Node::Group(vec![literal("a"), literal("b")]),
            grammar::Node::Group(vec![literal("a"), literal("c")]),
        ]),
    );

    assert!(matcher.matches(&token('a', 0)).is(MatchResult::PENDING));
    assert!(!matcher.is_unique_match());
    assert!(matcher.matches(&token('x', 1)).is(MatchResult::UNMATCH));
    assert_eq!(matcher.bound(), Some((1, 2)));
}

#[test]
fn factory_uses_optional_semantics_for_a_normalized_grammar_pattern() {
    let mut parser = grammar::Parser::new(r#"VALUE = ["a", "b"];"#);
    parser.parse().unwrap();
    let production = parser.grammar.get("VALUE").unwrap();
    let mut matcher = get_matcher(&parser.grammar, &production.children[0]).unwrap();

    assert!(matcher.matches(&token('x', 0)).is(MatchResult::MATCH));
    assert!(matcher.is_unique_match());
    assert!(matcher.node().unwrap().is_empty());
}

#[test]
fn optional_factory_delegates_terminal_group_and_oneof_contents() {
    for (definition, input) in [
        (r#"VALUE = ["a"];"#, "a"),
        (r#"VALUE = ["a", "b"];"#, "ab"),
        (r#"VALUE = ["a" | "b"];"#, "b"),
    ] {
        let mut parser = grammar::Parser::new(definition);
        parser.parse().unwrap();
        let production = parser.grammar.get("VALUE").unwrap();
        let mut matcher = get_matcher(&parser.grammar, &production.children[0]).unwrap();
        let mut result = MatchResult::NONE;
        for (start, value) in input.chars().enumerate() {
            result = matcher.matches(&token(value, start));
        }
        assert!(result.is(MatchResult::MATCH), "{definition}");
        assert!(matcher.is_unique_match());
        assert_eq!(text(&matcher.node().unwrap()), input);
    }
}

#[test]
fn optional_can_delegate_directly_to_another_optional() {
    for value in ['a', 'x'] {
        let grammar = Grammar::new();
        let mut matcher =
            OptionalMatcher::new(&grammar, &grammar::Node::Optional(vec![literal("a")]));
        assert!(matcher.matches(&token(value, 0)).is(MatchResult::MATCH));
        assert_eq!(
            text(&matcher.node().unwrap()),
            if value == 'a' { "a" } else { "" }
        );
        assert_eq!(matcher.bound(), Some((0, 1)));
    }
}

#[test]
fn empty_optional_content_finishes_without_checking_a_token() {
    let grammar = Grammar::new();
    for inner in [grammar::Node::Empty, grammar::Node::Group(vec![])] {
        let mut matcher = OptionalMatcher::new(&grammar, &inner);
        assert!(matcher.is_unique_match());
        assert_eq!(matcher.bound(), None);
        assert!(matcher.matches(&token('x', 0)).is(MatchResult::MATCH));
        assert_eq!(matcher.bound(), None);
        assert!(matcher.node().unwrap().is_empty());
    }
}

#[test]
fn boundary_failure_can_select_a_complete_prefix_and_preserve_source_lookahead() {
    let grammar = Grammar::new();
    let mut source = Source::new("abx");
    let mut matcher = OptionalMatcher::new(
        &grammar,
        &grammar::Node::OneOf(vec![
            literal("a"),
            grammar::Node::Group(vec![literal("a"), literal("b"), literal("c")]),
        ]),
    );

    for _ in 0..2 {
        let token = cst::Node::Char(source.get_next_char().unwrap());
        assert!(matcher.matches(&token).is(MatchResult::PENDING));
    }
    let token = cst::Node::Char(source.get_next_char().unwrap());
    assert!(matcher.matches(&token).is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "a");
    assert_eq!(matcher.bound(), Some((2, 3)));
    let nodes = matcher.node().unwrap();
    source.commit(node_bound(nodes.last().unwrap()).1).unwrap();
    assert_eq!(source.get_next_char().unwrap().value, 'b');
    assert_eq!(source.get_next_char().unwrap().value, 'x');
}

#[test]
fn consumer_can_replay_the_token_checked_by_an_absent_optional() {
    let grammar = Grammar::new();
    let mut source = Source::new("c");
    let mut matcher = OptionalMatcher::new(&grammar, &literal("b"));
    let c = source.get_next_char().unwrap();
    assert!(matcher.matches(&cst::Node::Char(c)).is(MatchResult::MATCH));
    assert!(matcher.node().unwrap().is_empty());
    let (start, _) = matcher.bound().unwrap();
    source.commit(start).unwrap();
    let replayed = source.get_next_char().unwrap();
    assert_eq!((replayed.value, replayed.start, replayed.end), ('c', 0, 1));
}

#[test]
fn failed_optional_does_not_commit_or_drop_the_source_buffer() {
    let grammar = Grammar::new();
    let mut source = Source::new("ax");
    let mut matcher = OptionalMatcher::new(
        &grammar,
        &grammar::Node::Group(vec![literal("a"), literal("b")]),
    );
    let a = cst::Node::Char(source.get_next_char().unwrap());
    let x = cst::Node::Char(source.get_next_char().unwrap());
    assert!(matcher.matches(&a).is(MatchResult::PENDING));
    assert!(matcher.matches(&x).is(MatchResult::UNMATCH));
    assert_eq!(source.committed(), 0);
    assert_eq!(source.buffered().len(), 2);
    source.reset();
    assert_eq!(source.get_next_char().unwrap().value, 'a');
    assert_eq!(source.get_next_char().unwrap().value, 'x');
}

#[test]
fn optional_preserves_an_existing_named_tree_and_its_bounds() {
    let grammar = Grammar::new();
    let mut matcher = OptionalMatcher::new(&grammar, &grammar::Node::ProductionName("BODY".into()));
    let tree = cst::Node::Tree(cst::Tree {
        production_name: "BODY".into(),
        subtrees: vec![token('x', 6)].into(),
        start: 5,
        end: 20,
        line: 1,
        column: 6,
    });
    assert!(matcher.matches(&tree).is(MatchResult::MATCH));
    assert_eq!(matcher.bound(), Some((5, 20)));
    let result = matcher.node().unwrap();
    let cst::Node::Tree(tree) = &result[0] else {
        panic!("tree was replaced")
    };
    assert_eq!(tree.production_name, "BODY");
    assert_eq!((tree.start, tree.end), (5, 20));
    assert_eq!(text(&tree.subtrees), "x");
}

#[test]
fn unsupported_optional_content_is_not_silently_treated_as_absent() {
    let grammar = Grammar::new();
    for inner in [
        grammar::Node::SpecialSequence("not implemented".into()),
        grammar::Node::Group(vec![grammar::Node::SpecialSequence(
            "not implemented".into(),
        )]),
    ] {
        let mut matcher = OptionalMatcher::new(&grammar, &inner);
        assert!(matcher.matches(&token('x', 0)).is(MatchResult::UNMATCH));
        assert!(!matcher.is_unique_match());
        assert_eq!(matcher.bound(), None);
    }
}

#[test]
fn optional_factory_requires_one_normalized_inner_node() {
    let grammar = Grammar::new();
    for children in [vec![], vec![literal("a"), literal("b")]] {
        assert!(get_matcher(&grammar, &grammar::Node::Optional(children)).is_none());
    }
}
