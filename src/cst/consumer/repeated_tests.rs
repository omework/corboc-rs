use super::*;

#[test]
fn repeated_occurrences_preserve_optional_tail_partitions_for_the_following_element() {
    let grammar = Grammar::new();
    let pattern = vec![
        literal("a"),
        grammar::Node::Repeated(vec![grammar::Node::Group(vec![
            literal("b"), grammar::Node::Optional(vec![literal("c")]),
        ])]),
        literal("d"),
    ];
    for input in ["abd", "abcd", "abcbcd", "abcbd"] {
        let mut matcher = GroupMatcher::new(&grammar, pattern.clone());
        matcher.enable_alternatives();
        for (start,value) in input.chars().enumerate() {
            assert!(!matcher.matches(&token(value,start)).contains(MatchResult::UNMATCH),"{input}");
        }
        assert_eq!(text(&matcher.node().unwrap()), input);
    }
}

#[test]
fn nullable_occurrences_do_not_create_an_extra_zero_width_continuation() {
    let grammar = Grammar::new();
    let pattern = vec![grammar::Node::Repeated(vec![grammar::Node::Optional(vec![literal("a")])]),literal("b")];
    for input in ["b","ab","aab"] {
        let mut matcher=GroupMatcher::new(&grammar,pattern.clone());
        matcher.enable_alternatives();
        for (start,value) in input.chars().enumerate(){matcher.matches(&token(value,start));}
        assert_eq!(text(&matcher.node().unwrap()),input);
    }
}

fn literal(text: &str) -> grammar::Node {
    grammar::Node::Terminal(text.into())
}

fn pair() -> grammar::Node {
    grammar::Node::Group(vec![literal("a"), literal("b")])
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

fn read_remaining(source: &mut Source) -> String {
    std::iter::from_fn(|| source.get_next_char())
        .map(|node| node.value)
        .collect()
}

#[test]
fn first_nonmatching_token_closes_zero_occurrences_without_consuming_it() {
    let grammar = Grammar::new();
    let mut matcher = RepeatedMatcher::new(&grammar, &literal("a"));
    assert_eq!(matcher.bound(), None);
    assert!(!matcher.is_unique_match());

    assert!(matcher.matches(&token('x', 5)).is(MatchResult::MATCH));
    assert!(matcher.node().unwrap().is_empty());
    assert!(matcher.is_unique_match());
    assert_eq!(
        text(&matcher.pending.iter().cloned().collect::<Vec<_>>()),
        "x"
    );
    assert_eq!(matcher.bound(), Some((5, 6)));
    assert!(matcher.matches(&token('a', 8)).is(MatchResult::MATCH));
    assert!(matcher.node().unwrap().is_empty());
    assert_eq!(matcher.bound(), Some((5, 6)));
}

#[test]
fn node_closes_zero_repetitions_without_reading_a_token() {
    let grammar = Grammar::new();
    let mut matcher = RepeatedMatcher::new(&grammar, &literal("a"));

    assert!(matcher.node().unwrap().is_empty());
    assert!(matcher.is_unique_match());
    assert_eq!(matcher.bound(), None);
    assert!(matcher.matches(&token('a', 0)).is(MatchResult::MATCH));
    assert_eq!(matcher.bound(), None);
}

#[test]
fn complete_literal_occurrences_restart_with_a_fresh_matcher() {
    let grammar = Grammar::new();
    let mut matcher = RepeatedMatcher::new(&grammar, &literal("a"));
    for start in 0..3 {
        assert_eq!(
            matcher.matches(&token('a', start)),
            MatchResult::MATCH | MatchResult::PENDING
        );
        assert!(!matcher.is_unique_match());
    }
    assert!(matcher.matches(&token('x', 3)).is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "aaa");
    assert_eq!(matcher.bound(), Some((3, 4)));
    assert!(matcher.matches(&token('a', 4)).is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "aaa");
    assert_eq!(matcher.bound(), Some((3, 4)));
}

#[test]
fn group_occurrences_are_added_only_after_the_whole_group_matches() {
    let grammar = Grammar::new();
    let mut matcher = RepeatedMatcher::new(&grammar, &pair());
    for (start, value) in "abab".chars().enumerate() {
        assert_eq!(
            matcher.matches(&token(value, start)),
            MatchResult::MATCH | MatchResult::PENDING
        );
        let expected = match start {
            0 => "",
            1 | 2 => "ab",
            _ => "abab",
        };
        assert_eq!(text(&matcher.result), expected);
    }
    assert!(matcher.matches(&token('x', 4)).is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "abab");
}

#[test]
fn restart_does_not_skip_the_first_a_in_aab() {
    let grammar = Grammar::new();
    let mut source = Source::new("aab");
    let start = source.position();
    let mut matcher = RepeatedMatcher::new(&grammar, &pair());

    let a = cst::Node::Char(source.get_next_char().unwrap());
    assert_eq!(
        matcher.matches(&a),
        MatchResult::MATCH | MatchResult::PENDING
    );
    let second_a = cst::Node::Char(source.get_next_char().unwrap());
    assert!(matcher.matches(&second_a).is(MatchResult::MATCH));
    assert!(matcher.node().unwrap().is_empty());
    assert_eq!(matcher.bound(), Some((1, 2)));

    source.commit(start).unwrap();
    assert_eq!(read_remaining(&mut source), "aab");
}

#[test]
fn failed_partial_occurrence_after_a_complete_one_is_replayed_in_full() {
    let grammar = Grammar::new();
    let mut source = Source::new("abac");
    let mut matcher = RepeatedMatcher::new(&grammar, &pair());
    while let Some(node) = source.get_next_char() {
        if matcher
            .matches(&cst::Node::Char(node))
            .is(MatchResult::MATCH)
        {
            break;
        }
    }
    let result = matcher.node().unwrap();
    assert_eq!(text(&result), "ab");
    assert_eq!(matcher.bound(), Some((3, 4)));
    source.commit(node_bound(result.last().unwrap()).1).unwrap();
    assert_eq!(read_remaining(&mut source), "ac");
}

#[test]
fn restart_never_skips_an_incomplete_attempt_after_a_valid_prefix() {
    let grammar = Grammar::new();
    let mut source = Source::new("abaab");
    let mut matcher = RepeatedMatcher::new(&grammar, &pair());
    while let Some(node) = source.get_next_char() {
        if matcher
            .matches(&cst::Node::Char(node))
            .is(MatchResult::MATCH)
        {
            break;
        }
    }
    let result = matcher.node().unwrap();
    assert_eq!(text(&result), "ab");
    source.commit(node_bound(result.last().unwrap()).1).unwrap();
    assert_eq!(read_remaining(&mut source), "aab");
}

#[test]
fn node_keeps_the_last_complete_occurrence_before_an_incomplete_tail() {
    let grammar = Grammar::new();
    let mut source = Source::new("aba");
    let mut matcher = RepeatedMatcher::new(&grammar, &pair());
    while let Some(node) = source.get_next_char() {
        assert_eq!(
            matcher.matches(&cst::Node::Char(node)),
            MatchResult::MATCH | MatchResult::PENDING
        );
    }
    let result = matcher.node().unwrap();
    assert_eq!(text(&result), "ab");
    assert_eq!(matcher.bound(), Some((2, 3)));
    source.commit(node_bound(result.last().unwrap()).1).unwrap();
    assert_eq!(read_remaining(&mut source), "a");
}

#[test]
fn node_does_not_turn_a_partial_group_into_an_occurrence() {
    let grammar = Grammar::new();
    let mut source = Source::new("a");
    let start = source.position();
    let mut matcher = RepeatedMatcher::new(&grammar, &pair());
    let a = cst::Node::Char(source.get_next_char().unwrap());
    matcher.matches(&a);

    assert!(matcher.node().unwrap().is_empty());
    assert_eq!(matcher.bound(), Some((0, 1)));
    source.commit(start).unwrap();
    assert_eq!(read_remaining(&mut source), "a");
}

#[test]
fn oneof_body_is_delegated_to_its_own_matcher() {
    let grammar = Grammar::new();
    let mut matcher = RepeatedMatcher::new(
        &grammar,
        &grammar::Node::OneOf(vec![literal("a"), literal("b")]),
    );
    for (start, value) in "abba".chars().enumerate() {
        assert_eq!(
            matcher.matches(&token(value, start)),
            MatchResult::MATCH | MatchResult::PENDING
        );
    }
    assert!(matcher.matches(&token('x', 4)).is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "abba");
}

#[test]
fn delayed_boundary_restarts_at_the_first_unconsumed_node_not_the_last_one() {
    let grammar = Grammar::new();
    let mut source = Source::new("abx");
    let mut matcher = RepeatedMatcher::new(
        &grammar,
        &grammar::Node::OneOf(vec![
            literal("a"),
            grammar::Node::Group(vec![literal("a"), literal("b"), literal("c")]),
        ]),
    );
    for _ in 0..2 {
        let node = cst::Node::Char(source.get_next_char().unwrap());
        assert_eq!(
            matcher.matches(&node),
            MatchResult::MATCH | MatchResult::PENDING
        );
    }
    let x = cst::Node::Char(source.get_next_char().unwrap());
    assert!(matcher.matches(&x).is(MatchResult::MATCH));
    let result = matcher.node().unwrap();
    assert_eq!(text(&result), "a");
    assert_eq!(matcher.bound(), Some((2, 3)));
    source.commit(node_bound(result.last().unwrap()).1).unwrap();
    assert_eq!(read_remaining(&mut source), "bx");
}

#[test]
fn node_can_resolve_a_delayed_occurrence_then_restart_on_buffered_nodes() {
    let grammar = Grammar::new();
    let mut matcher = RepeatedMatcher::new(
        &grammar,
        &grammar::Node::OneOf(vec![
            literal("a"),
            grammar::Node::Group(vec![literal("a"), literal("b")]),
        ]),
    );
    assert_eq!(
        matcher.matches(&token('a', 0)),
        MatchResult::MATCH | MatchResult::PENDING
    );
    assert_eq!(
        matcher.matches(&token('a', 1)),
        MatchResult::MATCH | MatchResult::PENDING
    );

    assert_eq!(text(&matcher.node().unwrap()), "aa");
    assert!(matcher.pending.is_empty());
    assert!(matcher.is_unique_match());
    assert_eq!(matcher.bound(), Some((1, 2)));
    assert_eq!(text(&matcher.node().unwrap()), "aa");
}

#[test]
fn node_can_finalize_a_nullable_tail_in_the_current_occurrence() {
    let grammar = Grammar::new();
    let mut matcher = RepeatedMatcher::new(
        &grammar,
        &grammar::Node::Group(vec![
            literal("a"),
            grammar::Node::Optional(vec![literal("b")]),
        ]),
    );
    assert_eq!(
        matcher.matches(&token('a', 0)),
        MatchResult::MATCH | MatchResult::PENDING
    );
    assert_eq!(text(&matcher.node().unwrap()), "a");
    assert_eq!(matcher.bound(), Some((0, 1)));
}

#[test]
fn empty_body_terminates_without_a_zero_progress_loop() {
    let grammar = Grammar::new();
    for pattern in [grammar::Node::Empty, grammar::Node::Group(vec![])] {
        let mut matcher = RepeatedMatcher::new(&grammar, &pattern);
        assert!(matcher.is_unique_match());
        assert!(matcher.node().unwrap().is_empty());
        assert!(matcher.matches(&token('a', 0)).is(MatchResult::MATCH));
        assert_eq!(matcher.bound(), None);
    }
}

#[test]
fn nullable_body_consumes_values_and_stops_when_an_occurrence_is_empty() {
    let grammar = Grammar::new();
    let mut matcher = RepeatedMatcher::new(&grammar, &grammar::Node::Optional(vec![literal("a")]));
    for start in 0..2 {
        assert_eq!(
            matcher.matches(&token('a', start)),
            MatchResult::MATCH | MatchResult::PENDING
        );
    }
    assert!(matcher.matches(&token('x', 2)).is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "aa");
    assert_eq!(matcher.bound(), Some((2, 3)));
}

#[test]
fn nested_repetition_does_not_loop_when_the_inner_match_is_empty() {
    let grammar = Grammar::new();
    let mut matcher = RepeatedMatcher::new(&grammar, &grammar::Node::Repeated(vec![literal("a")]));
    for start in 0..2 {
        assert_eq!(
            matcher.matches(&token('a', start)),
            MatchResult::MATCH | MatchResult::PENDING
        );
    }
    assert!(matcher.matches(&token('x', 2)).is(MatchResult::MATCH));
    assert_eq!(text(&matcher.node().unwrap()), "aa");
    assert_eq!(matcher.bound(), Some((2, 3)));
}

#[test]
fn existing_named_trees_remain_nested_and_keep_their_source_bounds() {
    let grammar = Grammar::new();
    let mut matcher = RepeatedMatcher::new(&grammar, &grammar::Node::ProductionName("ITEM".into()));
    for (start, end, value) in [(5, 9, 'a'), (10, 16, 'b')] {
        let node = cst::Node::Tree(cst::Tree {
            production_name: "ITEM".into(),
            subtrees: vec![token(value, start)].into(),
            start,
            end,
            line: 1,
            column: start + 1,
        });
        assert_eq!(
            matcher.matches(&node),
            MatchResult::MATCH | MatchResult::PENDING
        );
    }
    assert!(matcher.matches(&token('x', 16)).is(MatchResult::MATCH));
    let result = matcher.node().unwrap();
    assert_eq!(result.len(), 2);
    for (node, expected) in result.iter().zip([(5, 9, "a"), (10, 16, "b")]) {
        let cst::Node::Tree(tree) = node else {
            panic!("tree was flattened")
        };
        assert_eq!(
            (tree.start, tree.end, text(&tree.subtrees)),
            (expected.0, expected.1, expected.2.into())
        );
    }
    assert_eq!(matcher.bound(), Some((16, 17)));
}

#[test]
fn factory_delegates_normalized_repeated_contents_by_node_type() {
    for (definition, input, expected) in [
        (r#"VALUE = {"a"};"#, "aa!", "aa"),
        (r#"VALUE = {"a", "b"};"#, "abab!", "abab"),
        (r#"VALUE = {"a" | "b"};"#, "abba!", "abba"),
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
        assert_eq!(text(&matcher.node().unwrap()), expected);
    }
}

#[test]
fn malformed_or_unsupported_repeated_contents_are_rejected() {
    let grammar = Grammar::new();
    for nodes in [vec![], vec![literal("a"), literal("b")]] {
        assert!(get_matcher(&grammar, &grammar::Node::Repeated(nodes)).is_none());
    }
    let mut matcher = RepeatedMatcher::new(
        &grammar,
        &grammar::Node::SpecialSequence("not implemented".into()),
    );
    assert!(matcher.node().is_none());
    assert!(matcher.matches(&token('a', 0)).is(MatchResult::UNMATCH));
    assert_eq!(matcher.bound(), None);
}

#[test]
fn oneof_can_resolve_an_open_repetition_when_node_is_requested() {
    let grammar = Grammar::new();
    let mut matcher = OneOfMatcher::new(
        &grammar,
        vec![grammar::Node::Repeated(vec![literal("a")]), literal("b")],
    );
    for start in 0..2 {
        assert_eq!(
            matcher.matches(&token('a', start)),
            MatchResult::MATCH | MatchResult::PENDING
        );
    }
    assert_eq!(text(&matcher.node().unwrap()), "aa");
    assert!(matcher.is_unique_match());
    assert_eq!(matcher.bound(), Some((1, 2)));
}

#[test]
fn group_node_can_close_a_trailing_repetition_without_an_extra_token() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(
        &grammar,
        vec![literal("a"), grammar::Node::Repeated(vec![literal("b")])],
    );
    assert!(matcher.matches(&token('a', 0)).is(MatchResult::PENDING));
    assert_eq!(text(&matcher.node().unwrap()), "a");
    assert_eq!(matcher.bound(), Some((0, 1)));
}
