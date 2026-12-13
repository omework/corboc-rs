use super::*;

fn literal(text: &str) -> grammar::Node {
    grammar::Node::Terminal(text.into())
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

fn text(nodes: &[cst::Node]) -> String {
    nodes
        .iter()
        .map(|node| match node {
            cst::Node::Char(node) => node.value,
            _ => panic!("expected a character in this literal pattern"),
        })
        .collect()
}

fn one_match_two_pending() -> grammar::Node {
    grammar::Node::OneOf(vec![
        literal("a"),
        grammar::Node::Group(vec![literal("a"), literal("b")]),
        grammar::Node::Group(vec![literal("a"), literal("c")]),
    ])
}

#[test]
fn node_selects_the_only_complete_oneof_and_cleans_two_pending_candidates() {
    let grammar = Grammar::new();
    let grammar::Node::OneOf(alternatives) = one_match_two_pending() else {
        unreachable!()
    };
    let mut matcher = OneOfMatcher::new(&grammar, alternatives);
    assert_eq!(
        matcher.matches(&token('a', 5)),
        MatchResult::MATCH | MatchResult::PENDING
    );
    assert_eq!(matcher.candidates.len(), 3);

    assert_eq!(text(&matcher.node().unwrap()), "a");
    assert_eq!(matcher.candidates.len(), 1);
    assert!(matcher.is_unique_match());
    assert_eq!(matcher.bound(), Some((5, 6)));
    assert_eq!(text(&matcher.node().unwrap()), "a");

    assert!(matcher.matches(&token('b', 6)).is(MatchResult::MATCH));
    assert_eq!(matcher.bound(), Some((5, 6)));
    assert_eq!(text(&matcher.node().unwrap()), "a");
}

#[test]
fn node_rejects_a_oneof_with_only_incomplete_candidates() {
    let grammar = Grammar::new();
    let mut matcher = OneOfMatcher::new(
        &grammar,
        vec![
            grammar::Node::Group(vec![literal("a"), literal("b")]),
            grammar::Node::Group(vec![literal("a"), literal("c")]),
        ],
    );
    assert!(matcher.matches(&token('a', 5)).is(MatchResult::PENDING));

    assert!(matcher.node().is_none());
    assert!(matcher.candidates.is_empty());
    assert!(matcher.state.is(MatchResult::UNMATCH));
    assert_eq!(matcher.bound(), Some((5, 6)));
    assert!(matcher.matches(&token('b', 6)).is(MatchResult::UNMATCH));
    assert_eq!(matcher.bound(), Some((5, 6)));
}

#[test]
fn node_keeps_multiple_complete_candidates_without_choosing_one() {
    let grammar = Grammar::new();
    let mut matcher = OneOfMatcher::new(
        &grammar,
        vec![literal("a"), grammar::Node::ProductionName("A".into())],
    );
    assert!(matcher.matches(&token('a', 5)).is(MatchResult::MATCH));

    assert!(matcher.node().is_none());
    assert_eq!(matcher.candidates.len(), 2);
    assert!(!matcher.is_unique_match());
    assert!(matcher.node().is_none());
    assert_eq!(matcher.bound(), Some((5, 6)));
}

#[test]
fn node_does_not_expose_a_partial_group() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(&grammar, vec![literal("a"), literal("b")]);
    assert!(matcher.matches(&token('a', 5)).is(MatchResult::PENDING));
    assert_eq!(text(&matcher.paths[0].result), "a");

    assert!(matcher.node().is_none());
    assert!(matcher.state.is(MatchResult::UNMATCH));
    assert_eq!(matcher.bound(), Some((5, 6)));
    assert!(matcher.matches(&token('b', 6)).is(MatchResult::UNMATCH));
    assert_eq!(matcher.bound(), Some((5, 6)));
}

#[test]
fn node_resolves_an_optional_with_one_match_and_two_pending_candidates() {
    let grammar = Grammar::new();
    let mut matcher = OptionalMatcher::new(&grammar, &one_match_two_pending());
    assert!(matcher.matches(&token('a', 5)).is(MatchResult::PENDING));

    assert_eq!(text(&matcher.node().unwrap()), "a");
    assert!(matcher.is_unique_match());
    assert!(matcher.inner.as_ref().unwrap().is_unique_match());
    assert_eq!(matcher.bound(), Some((5, 6)));
    assert!(matcher.matches(&token('x', 6)).is(MatchResult::MATCH));
    assert_eq!(matcher.bound(), Some((5, 6)));
}

#[test]
fn node_cannot_turn_a_started_incomplete_optional_into_an_empty_match() {
    let grammar = Grammar::new();
    let mut matcher = OptionalMatcher::new(
        &grammar,
        &grammar::Node::Group(vec![literal("a"), literal("b")]),
    );
    assert!(matcher.matches(&token('a', 5)).is(MatchResult::PENDING));

    assert!(matcher.node().is_none());
    assert!(matcher.state.is(MatchResult::UNMATCH));
    assert_eq!(matcher.bound(), Some((5, 6)));
    assert!(matcher.matches(&token('b', 6)).is(MatchResult::UNMATCH));
}

#[test]
fn node_accepts_an_unstarted_optional_as_a_valid_empty_construction() {
    let grammar = Grammar::new();
    let mut matcher = OptionalMatcher::new(&grammar, &literal("a"));

    assert!(matcher.node().unwrap().is_empty());
    assert!(matcher.is_unique_match());
    assert_eq!(matcher.bound(), None);
    assert!(matcher.matches(&token('a', 5)).is(MatchResult::MATCH));
    assert!(matcher.node().unwrap().is_empty());
    assert_eq!(matcher.bound(), None);
}

#[test]
fn node_closes_a_group_with_a_trailing_optional_without_a_new_token() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(
        &grammar,
        vec![literal("a"), grammar::Node::Optional(vec![literal("b")])],
    );
    assert!(matcher.matches(&token('a', 5)).is(MatchResult::PENDING));

    assert_eq!(text(&matcher.node().unwrap()), "a");
    assert!(matcher.is_unique_match());
    assert_eq!(matcher.paths[0].cursor, 2);
    assert_eq!(matcher.bound(), Some((5, 6)));
}

#[test]
fn node_does_not_ignore_a_missing_required_element_after_an_optional() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(
        &grammar,
        vec![
            literal("a"),
            grammar::Node::Optional(vec![literal("b")]),
            literal("c"),
        ],
    );
    assert!(matcher.matches(&token('a', 5)).is(MatchResult::PENDING));

    assert!(matcher.node().is_none());
    assert!(!matcher.is_unique_match());
    assert_eq!(matcher.bound(), Some((5, 6)));
}

#[test]
fn node_cleans_nested_matchers_and_propagates_their_complete_construction() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(
        &grammar,
        vec![grammar::Node::Group(vec![grammar::Node::Optional(vec![
            one_match_two_pending(),
        ])])],
    );
    assert_eq!(matcher.matches(&token('a', 5)), MatchResult::MATCH | MatchResult::PENDING);

    assert_eq!(text(&matcher.node().unwrap()), "a");
    assert!(matcher.is_unique_match());
    assert_eq!(matcher.bound(), Some((5, 6)));
}

#[test]
fn node_finalizes_pending_candidates_instead_of_discarding_them_blindly() {
    let grammar = Grammar::new();
    let mut matcher = OneOfMatcher::new(
        &grammar,
        vec![
            literal("a"),
            grammar::Node::Group(vec![
                literal("a"),
                grammar::Node::Optional(vec![literal("b")]),
            ]),
        ],
    );
    assert_eq!(
        matcher.matches(&token('a', 5)),
        MatchResult::MATCH | MatchResult::PENDING
    );

    // Both alternatives can finish: the second one has an absent optional tail.
    assert!(matcher.node().is_none());
    assert_eq!(matcher.candidates.len(), 2);
    assert!(!matcher.is_unique_match());
    assert!(
        matcher
            .candidates
            .iter()
            .all(|candidate| candidate.is_unique_match())
    );
}

#[test]
fn node_can_select_an_empty_oneof_result_without_reading_a_token() {
    let grammar = Grammar::new();
    let mut matcher = OneOfMatcher::new(
        &grammar,
        vec![grammar::Node::Optional(vec![literal("a")]), literal("b")],
    );

    assert!(matcher.node().unwrap().is_empty());
    assert!(matcher.is_unique_match());
    assert_eq!(matcher.candidates.len(), 1);
    assert_eq!(matcher.bound(), None);
}

#[test]
fn node_cleanup_preserves_source_lookahead_and_last_checked_bounds() {
    let grammar = Grammar::new();
    let mut source = Source::new("ab");
    let mut matcher = OptionalMatcher::new(
        &grammar,
        &grammar::Node::OneOf(vec![
            literal("a"),
            grammar::Node::Group(vec![literal("a"), literal("b"), literal("c")]),
            grammar::Node::Group(vec![literal("a"), literal("b"), literal("d")]),
        ]),
    );
    while let Some(token) = source.get_next_char() {
        assert!(
            matcher
                .matches(&cst::Node::Char(token))
                .is(MatchResult::PENDING)
        );
    }
    assert_eq!(source.position(), 2);
    assert_eq!(matcher.bound(), Some((1, 2)));

    let result = matcher.node().unwrap();
    assert_eq!(text(&result), "a");
    assert_eq!(matcher.bound(), Some((1, 2)));
    source.commit(node_bound(result.last().unwrap()).1).unwrap();
    let replayed = source.get_next_char().unwrap();
    assert_eq!((replayed.value, replayed.start, replayed.end), ('b', 1, 2));
}
