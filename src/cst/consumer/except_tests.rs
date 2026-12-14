use super::*;

fn literal(value: &str) -> grammar::Node {
    grammar::Node::Terminal(value.into())
}

fn group(value: &str) -> grammar::Node {
    grammar::Node::Group(
        value
            .chars()
            .map(|value| literal(&value.to_string()))
            .collect(),
    )
}

fn token(value: char, start: usize) -> cst::Node {
    cst::Node::Char(cst::Char {
        value,
        production_name: value.to_ascii_uppercase().to_string(),
        start,
        end: start + 1,
        line: 1,
        column: start + 1,
    })
}

fn tokens(value: &str) -> Vec<cst::Node> {
    value
        .chars()
        .enumerate()
        .map(|(start, value)| token(value, start))
        .collect()
}

fn text(nodes: &[cst::Node]) -> String {
    nodes
        .iter()
        .map(|node| match node {
            cst::Node::Char(node) => node.value,
            _ => panic!("expected a character"),
        })
        .collect()
}

fn except(
    grammar: &Grammar,
    included: grammar::Node,
    excluded: grammar::Node,
) -> ExceptMatcher<'_> {
    ExceptMatcher::new(grammar, vec![included], vec![excluded])
}

fn feed(matcher: &mut dyn Matcher, value: &str) -> MatchResult {
    let mut state = MatchResult::NONE;
    for node in tokens(value) {
        state = matcher.matches(&node);
    }
    state
}

#[test]
fn accepts_an_included_literal_outside_the_excluded_language() {
    let grammar = Grammar::new();
    let mut matcher = except(&grammar, literal("a"), literal("b"));
    assert_eq!(matcher.bound(), None);
    assert!(!matcher.is_unique_match());
    assert!(feed(&mut matcher, "a").is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "a");
    assert!(matcher.is_unique_match());
    assert_eq!(matcher.excluded.as_ref().unwrap().bound(), None);
}

#[test]
fn exact_excluded_literal_rejects_and_freezes_the_result() {
    let grammar = Grammar::new();
    let mut matcher = except(&grammar, literal("a"), literal("a"));
    assert!(matcher.matches(&token('a', 8)).is(MatchResult::UNMATCH));
    assert!(matcher.node().is_none());
    assert!(!matcher.is_unique_match());
    assert_eq!(matcher.bound(), Some((8, 9)));
    assert!(matcher.matches(&token('b', 9)).is(MatchResult::UNMATCH));
    assert_eq!(matcher.bound(), Some((8, 9)));
}

#[test]
fn inclusion_failure_does_not_consult_exclusion() {
    let grammar = Grammar::new();
    let mut matcher = except(&grammar, group("ab"), literal("x"));
    assert!(feed(&mut matcher, "ax").is(MatchResult::UNMATCH));
    assert!(matcher.node().is_none());
    assert_eq!(matcher.bound(), Some((1, 2)));
    assert_eq!(matcher.excluded.as_ref().unwrap().bound(), None);
}

#[test]
fn an_excluded_prefix_does_not_exclude_a_longer_included_sequence() {
    let grammar = Grammar::new();
    let mut matcher = except(&grammar, group("ab"), literal("a"));
    assert!(matcher.matches(&token('a', 0)).is(MatchResult::PENDING));
    assert!(matcher.matches(&token('b', 1)).is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "ab");
}

#[test]
fn an_excluded_longer_sequence_does_not_delay_or_reject_inclusion() {
    let grammar = Grammar::new();
    let mut matcher = except(&grammar, literal("a"), group("ab"));
    assert!(matcher.matches(&token('a', 4)).is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "a");
    assert_eq!(matcher.bound(), Some((4, 5)));
    assert!(matcher.matches(&token('b', 5)).is(MatchResult::MATCH));
    assert_eq!(matcher.bound(), Some((4, 5)));
}

#[test]
fn equal_complete_groups_are_excluded() {
    let grammar = Grammar::new();
    let mut matcher = except(&grammar, group("ab"), group("ab"));
    assert!(feed(&mut matcher, "ab").is(MatchResult::UNMATCH));
    assert!(matcher.node().is_none());
}

#[test]
fn an_excluded_group_incomplete_at_the_included_boundary_does_not_exclude() {
    let grammar = Grammar::new();
    let mut matcher = except(&grammar, group("ab"), group("abc"));
    assert!(feed(&mut matcher, "ab").is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "ab");
}

#[test]
fn exclusion_needs_existence_even_if_its_cst_is_ambiguous() {
    let grammar = Grammar::new();
    let alternatives = grammar::Node::OneOf(vec![
        literal("a"),
        grammar::Node::ProductionName("A".into()),
        group("abc"),
    ]);
    let mut ambiguous = get_matcher(&grammar, &alternatives).unwrap();
    feed(ambiguous.as_mut(), "a");
    assert!(ambiguous.node().is_none());

    let mut matcher = except(&grammar, literal("a"), alternatives);
    assert!(feed(&mut matcher, "a").is(MatchResult::UNMATCH));
    assert!(matcher.node().is_none());
}

#[test]
fn exclusion_can_choose_a_complete_longer_alternative_over_a_prefix() {
    let grammar = Grammar::new();
    let excluded = grammar::Node::OneOf(vec![literal("a"), group("ab")]);
    let mut matcher = except(&grammar, group("ab"), excluded);
    assert!(feed(&mut matcher, "ab").is(MatchResult::UNMATCH));
}

#[test]
fn ambiguous_prefixes_and_pending_longer_alternatives_do_not_exclude() {
    let grammar = Grammar::new();
    let excluded = grammar::Node::OneOf(vec![literal("a"), literal("a"), group("abc")]);
    let mut matcher = except(&grammar, group("ab"), excluded);
    assert!(feed(&mut matcher, "ab").is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "ab");
}

#[test]
fn exclusion_recognizes_nullable_group_prefixes_without_losing_input() {
    let grammar = Grammar::new();
    let excluded = grammar::Node::Group(vec![
        grammar::Node::Optional(vec![literal("a")]),
        literal("b"),
    ]);
    for input in ["b", "ab"] {
        let mut matcher = except(&grammar, group(input), excluded.clone());
        assert!(feed(&mut matcher, input).is(MatchResult::UNMATCH));
    }
}

#[test]
fn exclusion_checks_all_valid_group_partitions() {
    let grammar = Grammar::new();
    let excluded = grammar::Node::Group(vec![
        grammar::Node::OneOf(vec![literal("a"), group("ab")]),
        grammar::Node::Optional(vec![literal("b")]),
    ]);
    let mut matcher = except(&grammar, group("ab"), excluded);
    assert!(feed(&mut matcher, "ab").is(MatchResult::UNMATCH));
}

#[test]
fn repeated_exclusion_must_cover_the_entire_included_sequence() {
    let grammar = Grammar::new();
    for (input, excluded) in [("aa", true), ("ab", false)] {
        let mut matcher = except(
            &grammar,
            group(input),
            grammar::Node::Repeated(vec![literal("a")]),
        );
        let result = feed(&mut matcher, input);
        assert_eq!(result.is(MatchResult::UNMATCH), excluded);
        assert_eq!(matcher.node().is_none(), excluded);
    }
}

#[test]
fn repeated_exclusion_handles_alternative_occurrence_lengths() {
    let grammar = Grammar::new();
    let excluded =
        grammar::Node::Repeated(vec![grammar::Node::OneOf(vec![literal("a"), group("ab")])]);
    let mut matcher = except(&grammar, group("aba"), excluded);
    assert!(feed(&mut matcher, "aba").is(MatchResult::UNMATCH));
}

#[test]
fn empty_inclusion_is_accepted_only_when_empty_is_not_excluded() {
    let grammar = Grammar::new();
    let mut allowed = except(&grammar, grammar::Node::Empty, literal("a"));
    assert!(allowed.node().unwrap().is_empty());
    assert!(allowed.is_unique_match());
    assert_eq!(allowed.bound(), None);

    let mut rejected = ExceptMatcher::new(&grammar, vec![], vec![]);
    assert!(rejected.node().is_none());
    assert!(rejected.state.is(MatchResult::UNMATCH));
    assert_eq!(rejected.bound(), None);
}

#[test]
fn optional_inclusion_minus_empty_requires_a_present_value() {
    let grammar = Grammar::new();
    let included = grammar::Node::Optional(vec![literal("a")]);
    let mut empty = except(&grammar, included.clone(), grammar::Node::Empty);
    assert!(empty.node().is_none());
    let mut present = except(&grammar, included, grammar::Node::Empty);
    assert!(feed(&mut present, "a").is(MatchResult::MATCH));
    assert_eq!(text(&present.node().unwrap()), "a");
}

#[test]
fn repeated_inclusion_is_validated_when_node_closes_it() {
    let grammar = Grammar::new();
    let included = grammar::Node::Repeated(vec![literal("a")]);
    let mut empty = except(&grammar, included.clone(), grammar::Node::Empty);
    assert!(empty.node().is_none());
    let mut nonempty = except(&grammar, included, grammar::Node::Empty);
    assert!(feed(&mut nonempty, "aaa").is(MatchResult::PENDING));
    assert_eq!(text(&nonempty.node().unwrap()), "aaa");
    assert_eq!(nonempty.bound(), Some((2, 3)));
}

#[test]
fn nullable_excluded_prefix_does_not_exclude_nonempty_input() {
    let grammar = Grammar::new();
    let mut matcher = except(
        &grammar,
        literal("a"),
        grammar::Node::Optional(vec![literal("b")]),
    );
    assert!(feed(&mut matcher, "a").is(MatchResult::MATCH));
}

#[test]
fn lookahead_is_not_part_of_the_exclusion_and_remains_replayable() {
    let grammar = Grammar::new();
    let mut source = Source::new("abx");
    let included = grammar::Node::OneOf(vec![literal("a"), group("abc")]);
    let mut matcher = except(&grammar, included, group("ab"));
    while let Some(node) = source.get_next_char() {
        if matcher
            .matches(&cst::Node::Char(node))
            .is(MatchResult::MATCH)
        {
            break;
        }
    }
    let nodes = matcher.node().unwrap();
    assert_eq!(text(&nodes), "a");
    assert_eq!(matcher.bound(), Some((2, 3)));
    source.commit(node_bound(nodes.last().unwrap()).1).unwrap();
    let remaining: String = std::iter::from_fn(|| source.get_next_char())
        .map(|node| node.value)
        .collect();
    assert_eq!(remaining, "bx");
}

#[test]
fn finalizing_a_pending_inclusion_checks_its_complete_branch() {
    let grammar = Grammar::new();
    for excluded in [literal("a"), literal("b")] {
        let rejects = excluded == literal("a");
        let included = grammar::Node::OneOf(vec![literal("a"), group("ab"), group("ac")]);
        let mut matcher = except(&grammar, included, excluded);
        assert!(feed(&mut matcher, "a").is(MatchResult::PENDING));
        assert_eq!(matcher.node().is_none(), rejects);
        assert_eq!(matcher.bound(), Some((0, 1)));
    }
}

#[test]
fn nested_difference_uses_exact_language_membership() {
    let grammar = Grammar::new();
    let inner = grammar::Node::Except(
        vec![grammar::Node::OneOf(vec![literal("a"), literal("b")])],
        vec![literal("b")],
    );
    for (input, excluded) in [("a", true), ("b", false)] {
        let mut matcher = except(&grammar, literal(input), inner.clone());
        assert_eq!(feed(&mut matcher, input).is(MatchResult::UNMATCH), excluded);
    }
    let mut included = except(&grammar, inner, literal("x"));
    assert!(feed(&mut included, "a").is(MatchResult::MATCH));
    assert_eq!(text(&included.node().unwrap()), "a");
}

#[test]
fn accepted_named_tree_is_preserved_with_its_metadata_and_children() {
    let grammar = Grammar::new();
    let node = cst::Node::Tree(cst::Tree {
        production_name: "value".into(),
        subtrees: vec![token('a', 7)].into(),
        start: 7,
        end: 8,
        line: 3,
        column: 2,
    });
    let mut matcher = except(
        &grammar,
        grammar::Node::ProductionName("value".into()),
        literal("a"),
    );
    assert!(matcher.matches(&node).is(MatchResult::MATCH));
    let result = matcher.node().unwrap();
    assert_eq!(format!("{result:?}"), format!("{:?}", vec![node]));
    assert_eq!(matcher.bound(), Some((7, 8)));
}

#[test]
fn exclusion_checks_original_input_instead_of_the_rebuilt_cst() {
    struct WrappingMatcher(Option<cst::Node>);
    impl Matcher for WrappingMatcher {
        fn matches(&mut self, node: &cst::Node) -> MatchResult {
            let (start, end) = node_bound(node);
            self.0 = Some(cst::Node::Tree(cst::Tree {
                production_name: "wrapped".into(),
                subtrees: vec![node.clone()].into(),
                start,
                end,
                line: 1,
                column: 1,
            }));
            MatchResult::MATCH
        }
        fn node(&mut self) -> Option<Vec<cst::Node>> {
            self.0.clone().map(|node| vec![node])
        }
        fn bound(&self) -> Option<(usize, usize)> {
            self.0.as_ref().map(node_bound)
        }
        fn is_unique_match(&self) -> bool {
            self.0.is_some()
        }
        fn clone_box<'a>(&self) -> Box<dyn Matcher + 'a> where Self: 'a {
            unreachable!()
        }
    }
    let grammar = Grammar::new();
    let mut matcher = except(&grammar, literal("a"), literal("a"));
    matcher.included = Some(Box::new(WrappingMatcher(None)));
    assert!(feed(&mut matcher, "a").is(MatchResult::UNMATCH));
    assert!(matcher.node().is_none());
}

#[test]
fn membership_queries_do_not_mutate_or_depend_on_streaming_state() {
    let grammar = Grammar::new();
    let mut matcher = except(
        &grammar,
        grammar::Node::OneOf(vec![literal("a"), literal("b")]),
        literal("x"),
    );
    assert!(feed(&mut matcher, "a").is(MatchResult::MATCH));
    assert_eq!(matcher.matches_all(&tokens("b")), Some(true));
    assert_eq!(matcher.matches_all(&tokens("ab")), Some(false));
    assert_eq!(matcher.matches_all(&[]), Some(false));
    assert_eq!(matcher.bound(), Some((0, 1)));
    assert_eq!(text(&matcher.node().unwrap()), "a");
}

#[test]
fn malformed_or_unsupported_factors_fail_closed() {
    let grammar = Grammar::new();
    let unsupported = grammar::Node::SpecialSequence("not implemented".into());
    for (included, excluded) in [
        (vec![unsupported.clone()], vec![literal("a")]),
        (vec![literal("a")], vec![unsupported.clone()]),
        (vec![literal("a"), literal("b")], vec![literal("x")]),
        (vec![literal("a")], vec![literal("x"), literal("y")]),
    ] {
        let mut matcher = ExceptMatcher::new(&grammar, included, excluded);
        assert!(feed(&mut matcher, "a").is(MatchResult::UNMATCH));
        assert!(matcher.node().is_none());
        assert_eq!(matcher.bound(), None);
    }
    let excluded = grammar::Node::OneOf(vec![literal("x"), unsupported]);
    let mut matcher = except(&grammar, literal("a"), excluded);
    assert!(feed(&mut matcher, "a").is(MatchResult::UNMATCH));
    assert!(matcher.node().is_none());
}

#[test]
fn factory_supports_normalized_ebnf_exceptions() {
    for (definition, input, accepted) in [
        (r#"VALUE = ("a" | "b") - "b";"#, "a", true),
        (r#"VALUE = ("a" | "b") - "b";"#, "b", false),
        (r#"VALUE = ("a", "b") - "a";"#, "ab", true),
        (r#"VALUE = ("a", "b") - ("a", "b");"#, "ab", false),
        (r#"VALUE = - "a";"#, "", true),
        (r#"VALUE = "a" - ;"#, "a", true),
    ] {
        let mut parser = grammar::Parser::new(definition);
        parser.parse().unwrap();
        let production = parser.grammar.get("VALUE").unwrap();
        let mut matcher = get_matcher(&parser.grammar, &production.children[0]).unwrap();
        feed(matcher.as_mut(), input);
        assert_eq!(matcher.node().is_some(), accepted, "{definition}");
    }
}
