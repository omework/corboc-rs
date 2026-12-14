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

fn optional(node: grammar::Node) -> grammar::Node {
    grammar::Node::Optional(vec![node])
}

fn repeated(node: grammar::Node) -> grammar::Node {
    grammar::Node::Repeated(vec![node])
}

fn token(value: char, start: usize) -> cst::Node {
    cst::Node::Char(cst::Char {
        value,
        production_name: value.to_ascii_uppercase().to_string(),
        start,
        end: start + 1,
        line: 2,
        column: start + 1,
    })
}

fn feed(matcher: &mut dyn Matcher, input: &str) -> MatchResult {
    let mut state = MatchResult::NONE;
    for (start, value) in input.chars().enumerate() {
        state = matcher.matches(&token(value, start));
    }
    state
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

#[test]
fn an_absent_optional_replays_the_same_token_into_the_next_element() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(&grammar, vec![optional(literal("a")), literal("b")]);
    assert!(matcher.matches(&token('b', 8)).is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "b");
    assert_eq!(matcher.bound(), Some((8, 9)));
    assert!(matcher.is_unique_match());
}

#[test]
fn a_present_optional_does_not_replay_its_accepted_token() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(&grammar, vec![optional(literal("a")), literal("b")]);
    assert!(matcher.matches(&token('a', 0)).is(MatchResult::PENDING));
    assert!(matcher.matches(&token('b', 1)).is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "ab");
}

#[test]
fn the_same_token_can_pass_through_several_absent_optionals() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(
        &grammar,
        vec![
            optional(literal("a")),
            optional(literal("b")),
            optional(literal("c")),
            literal("x"),
        ],
    );
    assert!(feed(&mut matcher, "x").is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "x");
}

#[test]
fn an_absent_optional_can_hand_a_word_or_tree_to_its_next_matcher_unchanged() {
    let grammar = Grammar::new();
    for node in [
        cst::Node::Word(cst::Word {
            value: "value".into(),
            production_name: "VALUE".into(),
            start: 5,
            end: 10,
            line: 2,
            column: 7,
        }),
        cst::Node::Tree(cst::Tree {
            production_name: "VALUE".into(),
            subtrees: vec![token('é', 5)].into(),
            start: 5,
            end: 10,
            line: 2,
            column: 7,
        }),
    ] {
        let mut matcher = GroupMatcher::new(
            &grammar,
            vec![
                optional(literal("a")),
                grammar::Node::ProductionName("VALUE".into()),
            ],
        );
        assert!(matcher.matches(&node).is(MatchResult::MATCH));
        assert_eq!(
            format!("{:?}", matcher.node().unwrap()),
            format!("{:?}", vec![node])
        );
        assert_eq!(matcher.bound(), Some((5, 10)));
    }
}

#[test]
fn replay_must_still_match_the_following_required_element() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(&grammar, vec![optional(literal("a")), literal("b")]);
    assert!(feed(&mut matcher, "x").is(MatchResult::UNMATCH));
    assert!(matcher.node().is_none());
    assert_eq!(matcher.bound(), Some((0, 1)));
}

#[test]
fn a_started_but_incomplete_optional_cannot_be_replaced_by_an_absent_one() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(&grammar, vec![optional(group("ab")), group("ac")]);
    assert!(feed(&mut matcher, "ac").is(MatchResult::UNMATCH));
    assert!(matcher.node().is_none());
}

#[test]
fn optional_replays_all_lookahead_after_its_accepted_prefix() {
    let grammar = Grammar::new();
    let mut matcher =
        GroupMatcher::new(&grammar, vec![optional(repeated(group("ab"))), group("ac")]);
    assert!(feed(&mut matcher, "abac").is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "abac");
    assert_eq!(matcher.bound(), Some((3, 4)));
}

#[test]
fn nested_optional_replay_reaches_a_following_element_in_the_parent_group() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(
        &grammar,
        vec![
            grammar::Node::Group(vec![optional(literal("a"))]),
            literal("b"),
        ],
    );
    assert!(feed(&mut matcher, "b").is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "b");
}

#[test]
fn zero_repetitions_replay_the_terminating_token() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(&grammar, vec![repeated(literal("a")), literal("b")]);
    assert!(feed(&mut matcher, "b").is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "b");
}

#[test]
fn complete_repetitions_replay_only_the_terminating_token() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(&grammar, vec![repeated(literal("a")), literal("b")]);
    assert!(feed(&mut matcher, "aab").is(MatchResult::MATCH));
    let result = matcher.node().unwrap();
    assert_eq!(text(&result), "aab");
    assert_eq!(
        result.iter().map(node_bound).collect::<Vec<_>>(),
        vec![(0, 1), (1, 2), (2, 3)]
    );
}

#[test]
fn a_failed_partial_first_occurrence_is_replayed_in_full() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(&grammar, vec![repeated(group("ab")), group("ac")]);
    assert!(feed(&mut matcher, "ac").is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "ac");
}

#[test]
fn a_failed_partial_occurrence_after_complete_ones_is_replayed_in_full() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(&grammar, vec![repeated(group("ab")), group("ac")]);
    assert!(feed(&mut matcher, "ababac").is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "ababac");
    assert_eq!(matcher.bound(), Some((5, 6)));
}

#[test]
fn replay_can_cross_an_absent_optional_after_a_repetition() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(
        &grammar,
        vec![repeated(group("ab")), optional(literal("x")), group("ac")],
    );
    assert!(feed(&mut matcher, "abac").is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "abac");
}

#[test]
fn replay_can_flow_from_one_repetition_into_another() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(
        &grammar,
        vec![repeated(literal("a")), repeated(literal("b")), literal("c")],
    );
    assert!(feed(&mut matcher, "aabbc").is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "aabbc");
}

#[test]
fn replay_after_an_empty_body_advances_without_looping() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(
        &grammar,
        vec![
            repeated(grammar::Node::Empty),
            optional(grammar::Node::Empty),
            literal("b"),
        ],
    );
    assert!(feed(&mut matcher, "b").is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "b");
}

#[test]
fn eof_closes_a_partial_repetition_then_replays_its_suffix() {
    let grammar = Grammar::new();
    for input in ["a", "aba"] {
        let mut matcher = GroupMatcher::new(&grammar, vec![repeated(group("ab")), literal("a")]);
        assert!(feed(&mut matcher, input).is(MatchResult::PENDING));
        assert_eq!(text(&matcher.node().unwrap()), input);
        assert!(matcher.is_unique_match());
        assert_eq!(matcher.bound(), Some((input.len() - 1, input.len())));
    }
}

#[test]
fn eof_replay_can_close_a_following_trailing_optional() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(
        &grammar,
        vec![repeated(group("abc")), literal("a"), optional(literal("b"))],
    );
    assert!(feed(&mut matcher, "ab").is(MatchResult::PENDING));
    assert_eq!(text(&matcher.node().unwrap()), "ab");
    assert_eq!(matcher.bound(), Some((1, 2)));
}

#[test]
fn eof_replay_rejects_an_incomplete_following_required_group() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(&grammar, vec![repeated(group("abc")), group("abd")]);
    assert!(feed(&mut matcher, "ab").is(MatchResult::PENDING));
    assert!(matcher.node().is_none());
    assert!(!matcher.is_unique_match());
    assert_eq!(matcher.bound(), Some((1, 2)));
}

#[test]
fn replay_exposes_all_candidate_continuations_in_the_following_element() {
    let grammar = Grammar::new();
    for input in ["aaby", "aabcy"] {
        let mut matcher = GroupMatcher::new(
            &grammar,
            vec![
                repeated(group("abx")),
                grammar::Node::OneOf(vec![group("aab"), group("aabc")]),
                literal("y"),
            ],
        );
        assert!(feed(&mut matcher, input).is(MatchResult::MATCH));
        assert_eq!(text(&matcher.node().unwrap()), input);
    }
}

#[test]
fn replay_preserves_ambiguity_when_two_following_alternatives_complete() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(
        &grammar,
        vec![
            repeated(literal("a")),
            grammar::Node::OneOf(vec![
                literal("b"),
                grammar::Node::ProductionName("B".into()),
            ]),
        ],
    );
    assert!(feed(&mut matcher, "ab").is(MatchResult::MATCH));
    assert!(matcher.node().is_none());
    assert!(!matcher.is_unique_match());
}

#[test]
fn cloned_groups_keep_independent_replay_buffers() {
    let grammar = Grammar::new();
    let mut original = GroupMatcher::new(
        &grammar,
        vec![repeated(group("ab")), optional(literal("a")), literal("x")],
    );
    assert!(original.matches(&token('a', 5)).is(MatchResult::PENDING));
    let mut copy = original.clone_box();
    assert!(original.matches(&token('x', 6)).is(MatchResult::MATCH));
    assert!(copy.matches(&token('b', 6)).is(MatchResult::PENDING));
    assert!(copy.matches(&token('x', 7)).is(MatchResult::MATCH));
    assert_eq!(text(&original.node().unwrap()), "ax");
    assert_eq!(text(&copy.node().unwrap()), "abx");
    assert_eq!(original.bound(), Some((6, 7)));
    assert_eq!(copy.bound(), Some((7, 8)));
}

#[test]
fn source_commit_keeps_lookahead_beyond_the_completed_group() {
    let grammar = Grammar::new();
    let mut source = Source::new("abax");
    let mut matcher = GroupMatcher::new(&grammar, vec![repeated(group("ab")), literal("a")]);
    while let Some(node) = source.get_next_char() {
        if matcher
            .matches(&cst::Node::Char(node))
            .is(MatchResult::MATCH)
        {
            break;
        }
    }
    let result = matcher.node().unwrap();
    assert_eq!(text(&result), "aba");
    assert_eq!(matcher.bound(), Some((3, 4)));
    source.commit(node_bound(result.last().unwrap()).1).unwrap();
    assert_eq!(source.get_next_char().unwrap().value, 'x');
    assert!(source.get_next_char().is_none());
    assert!(matcher.matches(&token('z', 12)).is(MatchResult::MATCH));
    assert_eq!(matcher.bound(), Some((3, 4)));
    assert_eq!(text(&matcher.node().unwrap()), "aba");
}

#[test]
fn replay_preserves_unicode_character_positions_and_gaps_in_source_offsets() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(&grammar, vec![repeated(group("éx")), group("é🦀")]);
    assert!(matcher.matches(&token('é', 10)).is(MatchResult::PENDING));
    assert!(matcher.matches(&token('🦀', 17)).is(MatchResult::MATCH));
    let result = matcher.node().unwrap();
    assert_eq!(text(&result), "é🦀");
    assert_eq!(
        result.iter().map(node_bound).collect::<Vec<_>>(),
        vec![(10, 11), (17, 18)]
    );
    assert_eq!(matcher.bound(), Some((17, 18)));
}

#[test]
fn normalized_grammar_builds_replayable_optional_and_repeated_groups() {
    for (definition, input) in [
        (r#"VALUE = ["a"], "b";"#, "b"),
        (r#"VALUE = {"a"}, "b";"#, "aab"),
        (r#"VALUE = {"a", "b"}, "a", "c";"#, "abac"),
    ] {
        let mut parser = grammar::Parser::new(definition);
        parser.parse().unwrap();
        let production = parser.grammar.get("VALUE").unwrap();
        let mut matcher = get_matcher(&parser.grammar, &production.children[0]).unwrap();
        assert!(
            feed(matcher.as_mut(), input).is(MatchResult::MATCH),
            "{definition}"
        );
        assert_eq!(text(&matcher.node().unwrap()), input);
    }
}
