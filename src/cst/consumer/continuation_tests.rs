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

fn choice() -> grammar::Node {
    grammar::Node::OneOf(vec![literal("a"), group("ab")])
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

fn feed(matcher: &mut dyn Matcher, input: &str) -> MatchResult {
    let mut result = MatchResult::NONE;
    for (start, value) in input.chars().enumerate() {
        result = matcher.matches(&token(value, start));
    }
    result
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
fn completed_alternative_advances_while_the_longer_one_keeps_matching() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(&grammar, vec![choice(), literal("b")]);
    assert!(matcher.matches(&token('a', 0)).is(MatchResult::PENDING));
    assert_eq!(matcher.paths.len(), 2);
    assert_eq!(
        matcher
            .paths
            .iter()
            .map(|path| path.cursor)
            .collect::<Vec<_>>(),
        vec![1, 0]
    );
    assert_eq!(
        matcher.matches(&token('b', 1)),
        MatchResult::MATCH | MatchResult::PENDING
    );
    assert!(!matcher.is_unique_match());
    assert_eq!(text(&matcher.node().unwrap()), "ab");
    assert!(matcher.is_unique_match());
    assert_eq!(matcher.bound(), Some((1, 2)));
}

#[test]
fn following_element_can_select_either_alternative() {
    let grammar = Grammar::new();
    for input in ["ac", "abc"] {
        for reverse in [false, true] {
            let mut alternatives = vec![literal("a"), group("ab")];
            if reverse {
                alternatives.reverse();
            }
            let mut matcher = GroupMatcher::new(
                &grammar,
                vec![grammar::Node::OneOf(alternatives), literal("c")],
            );
            assert!(feed(&mut matcher, input).is(MatchResult::MATCH));
            assert!(matcher.is_unique_match());
            assert_eq!(text(&matcher.node().unwrap()), input);
        }
    }
}

#[test]
fn three_overlapping_alternatives_can_each_continue() {
    let grammar = Grammar::new();
    for input in ["ax", "abx", "abcx"] {
        let mut matcher = GroupMatcher::new(
            &grammar,
            vec![
                grammar::Node::OneOf(vec![literal("a"), group("ab"), group("abc")]),
                literal("x"),
            ],
        );
        assert!(feed(&mut matcher, input).is(MatchResult::MATCH));
        assert_eq!(text(&matcher.node().unwrap()), input);
    }
}

#[test]
fn nested_groups_expose_their_completed_and_pending_paths() {
    let grammar = Grammar::new();
    for input in ["ac", "abc"] {
        let mut matcher = GroupMatcher::new(
            &grammar,
            vec![
                grammar::Node::Group(vec![grammar::Node::Group(vec![choice()])]),
                literal("c"),
            ],
        );
        assert!(feed(&mut matcher, input).is(MatchResult::MATCH));
        assert_eq!(text(&matcher.node().unwrap()), input);
    }
}

#[test]
fn nested_oneof_alternatives_can_continue_independently() {
    let grammar = Grammar::new();
    for input in ["ac", "abc", "abdxc"] {
        let mut matcher = GroupMatcher::new(
            &grammar,
            vec![
                grammar::Node::OneOf(vec![choice(), group("abdx")]),
                literal("c"),
            ],
        );
        assert!(feed(&mut matcher, input).is(MatchResult::MATCH));
        assert_eq!(text(&matcher.node().unwrap()), input);
    }
}

#[test]
fn consecutive_choices_preserve_all_continuations() {
    let grammar = Grammar::new();
    for input in ["acx", "acdx", "abcx", "abcdx"] {
        let mut matcher = GroupMatcher::new(
            &grammar,
            vec![
                choice(),
                grammar::Node::OneOf(vec![literal("c"), group("cd")]),
                literal("x"),
            ],
        );
        assert!(feed(&mut matcher, input).is(MatchResult::MATCH));
        assert_eq!(text(&matcher.node().unwrap()), input);
    }
}

#[test]
fn group_does_not_choose_between_multiple_complete_constructions() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(
        &grammar,
        vec![
            grammar::Node::OneOf(vec![
                literal("a"),
                grammar::Node::ProductionName("A".into()),
            ]),
            literal("b"),
        ],
    );
    assert!(feed(&mut matcher, "ab").is(MatchResult::MATCH));
    assert!(!matcher.is_unique_match());
    assert!(matcher.node().is_none());
    assert_eq!(matcher.paths.len(), 2);
}

#[test]
fn a_complete_path_stops_consuming_while_other_paths_continue() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(&grammar, vec![choice(), literal("b")]);
    assert_eq!(
        feed(&mut matcher, "ab"),
        MatchResult::MATCH | MatchResult::PENDING
    );
    let completed = format!("{:?}", matcher.paths[0].result);
    assert!(matcher.matches(&token('x', 2)).is(MatchResult::MATCH));
    assert_eq!(format!("{:?}", matcher.node().unwrap()), completed);
    assert_eq!(matcher.bound(), Some((2, 3)));
    assert!(matcher.matches(&token('y', 3)).is(MatchResult::MATCH));
    assert_eq!(matcher.bound(), Some((2, 3)));
}

#[test]
fn failing_every_path_rejects_the_group_without_returning_a_partial_cst() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(&grammar, vec![choice(), literal("c")]);
    assert!(feed(&mut matcher, "abx").is(MatchResult::UNMATCH));
    assert!(matcher.node().is_none());
    assert_eq!(matcher.bound(), Some((2, 3)));
    assert!(matcher.matches(&token('c', 3)).is(MatchResult::UNMATCH));
    assert_eq!(matcher.bound(), Some((2, 3)));
}

#[test]
fn optional_wraps_each_present_alternative_without_finalizing_the_others() {
    let grammar = Grammar::new();
    for input in ["ac", "abc"] {
        let mut matcher = GroupMatcher::new(
            &grammar,
            vec![grammar::Node::Optional(vec![choice()]), literal("c")],
        );
        assert!(feed(&mut matcher, input).is(MatchResult::MATCH));
        assert_eq!(text(&matcher.node().unwrap()), input);
    }
}

#[test]
fn except_validates_each_included_alternative_before_it_continues() {
    let grammar = Grammar::new();
    for (input, accepted) in [("ac", false), ("abc", true)] {
        let mut matcher = GroupMatcher::new(
            &grammar,
            vec![
                grammar::Node::Except(vec![choice()], vec![literal("a")]),
                literal("c"),
            ],
        );
        let result = feed(&mut matcher, input);
        assert_eq!(result.is(MatchResult::MATCH), accepted);
        assert_eq!(matcher.node().is_some(), accepted);
    }
}
