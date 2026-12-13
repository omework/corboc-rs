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
        line: 2,
        column: start + 1,
    })
}

fn text(matcher: &mut dyn Matcher) -> String {
    matcher
        .node()
        .unwrap()
        .iter()
        .map(|node| match node {
            cst::Node::Char(node) => node.value,
            _ => panic!("expected a character"),
        })
        .collect()
}

fn choice() -> grammar::Node {
    grammar::Node::OneOf(vec![group("ab"), group("ac")])
}

fn snapshot<'a>(grammar: &'a Grammar, definition: &grammar::Node) -> Box<dyn Matcher + 'a> {
    let mut temporary = get_matcher(grammar, definition).unwrap();
    temporary.matches(&token('a', 5));
    temporary.clone_box()
}

#[test]
fn every_matcher_can_be_cloned_before_matching_and_after_completion() {
    let grammar = Grammar::new();
    for definition in [
        literal("a"),
        grammar::Node::ProductionName("A".into()),
        grammar::Node::SpecialSequence("any unicode character".into()),
        grammar::Node::OneOf(vec![literal("a"), literal("b")]),
        grammar::Node::Group(vec![literal("a")]),
        grammar::Node::Optional(vec![literal("a")]),
        grammar::Node::Repeated(vec![literal("a")]),
        grammar::Node::Except(vec![literal("a")], vec![literal("x")]),
    ] {
        let mut original = get_matcher(&grammar, &definition).unwrap();
        let mut untouched = original.clone();
        original.matches(&token('a', 3));
        assert_eq!(untouched.bound(), None, "{definition:?}");
        assert_eq!(original.bound(), Some((3, 4)));
        let mut pending = original.clone();
        assert_eq!(text(pending.as_mut()), "a");
        assert_eq!(text(original.as_mut()), "a");
        let mut complete = original.clone();
        assert!(complete.matches(&token('x', 9)).is(MatchResult::MATCH));
        assert_eq!(complete.bound(), Some((3, 4)));
        assert_eq!(text(complete.as_mut()), "a");
        assert_eq!(untouched.bound(), None);
        untouched.matches(&token('a', 20));
        assert_eq!(untouched.bound(), Some((20, 21)));
        assert_eq!(original.bound(), Some((3, 4)));
    }
}

#[test]
fn borrowed_matcher_snapshot_outlives_the_original_instance() {
    let grammar = Grammar::new();
    for definition in [
        group("ab"),
        choice(),
        grammar::Node::Optional(vec![choice()]),
        grammar::Node::Repeated(vec![group("ab")]),
        grammar::Node::Except(vec![choice()], vec![literal("x")]),
    ] {
        let mut copy = snapshot(&grammar, &definition);
        copy.matches(&token('b', 6));
        assert_eq!(text(copy.as_mut()), "ab", "{definition:?}");
        assert_eq!(copy.bound(), Some((6, 7)));
    }
}

#[test]
fn cloned_pending_composites_can_choose_different_alternatives() {
    let grammar = Grammar::new();
    for definition in [
        choice(),
        grammar::Node::Optional(vec![choice()]),
        grammar::Node::Group(vec![choice()]),
        grammar::Node::Except(vec![choice()], vec![literal("x")]),
    ] {
        let mut left = snapshot(&grammar, &definition);
        let mut right = left.clone();
        left.matches(&token('b', 6));
        assert_eq!(right.bound(), Some((5, 6)));
        right.matches(&token('c', 6));
        assert_eq!(text(left.as_mut()), "ab", "{definition:?}");
        assert_eq!(text(right.as_mut()), "ac", "{definition:?}");
    }
}

#[test]
fn finalizing_a_clone_does_not_prune_original_candidates() {
    let grammar = Grammar::new();
    let definition = grammar::Node::OneOf(vec![literal("a"), group("ab")]);
    let mut original = snapshot(&grammar, &definition);
    let mut copy = original.clone();
    assert_eq!(text(copy.as_mut()), "a");
    assert!(!original.is_unique_match());
    assert!(original.matches(&token('x', 6)).is(MatchResult::MATCH));
    assert_eq!(original.bound(), Some((6, 7)));
    assert_eq!(copy.bound(), Some((5, 6)));
    assert_eq!(text(original.as_mut()), "a");
}

#[test]
fn group_snapshot_preserves_every_live_continuation() {
    let grammar = Grammar::new();
    let definition = grammar::Node::Group(vec![
        grammar::Node::OneOf(vec![literal("a"), group("ab")]),
        literal("c"),
    ]);
    let mut short = snapshot(&grammar, &definition);
    let mut long = short.clone();
    assert!(short.matches(&token('c', 6)).is(MatchResult::MATCH));
    assert!(long.matches(&token('b', 6)).is(MatchResult::PENDING));
    assert!(long.matches(&token('c', 7)).is(MatchResult::MATCH));
    assert_eq!(text(short.as_mut()), "ac");
    assert_eq!(text(long.as_mut()), "abc");
}

#[test]
fn repetition_clone_owns_its_partial_occurrence_and_lookahead_buffer() {
    let grammar = Grammar::new();
    let definition = grammar::Node::Repeated(vec![group("ab")]);
    let mut accepted = snapshot(&grammar, &definition);
    let mut failed = accepted.clone();
    accepted.matches(&token('b', 6));
    failed.matches(&token('x', 6));
    assert_eq!(text(accepted.as_mut()), "ab");
    assert_eq!(text(failed.as_mut()), "");
    assert_eq!(accepted.bound(), Some((6, 7)));
    assert_eq!(failed.bound(), Some((6, 7)));
}

#[test]
fn rejected_composite_snapshots_remain_rejected_and_frozen() {
    let grammar = Grammar::new();
    for (definition, input) in [
        (grammar::Node::OneOf(vec![literal("a")]), "x"),
        (group("ab"), "ax"),
        (grammar::Node::Optional(vec![group("ab")]), "ax"),
        (
            grammar::Node::Except(vec![literal("a")], vec![literal("a")]),
            "a",
        ),
    ] {
        let mut original = get_matcher(&grammar, &definition).unwrap();
        for (start, value) in input.chars().enumerate() {
            original.matches(&token(value, start));
        }
        assert!(original.node().is_none());
        let bound = original.bound();
        let mut copy = original.clone();
        assert!(copy.matches(&token('a', 9)).is(MatchResult::UNMATCH));
        assert!(copy.node().is_none());
        assert_eq!(copy.bound(), bound);
    }
}

#[test]
fn finalizing_a_group_snapshot_preserves_the_original_pending_paths() {
    let grammar = Grammar::new();
    let definition = grammar::Node::Group(vec![
        grammar::Node::OneOf(vec![literal("a"), group("ab")]),
        literal("b"),
    ]);
    let mut original = snapshot(&grammar, &definition);
    assert_eq!(
        original.matches(&token('b', 6)),
        MatchResult::MATCH | MatchResult::PENDING
    );
    let mut copy = original.clone();
    assert_eq!(text(copy.as_mut()), "ab");
    assert!(copy.is_unique_match());
    assert!(original.matches(&token('b', 7)).is(MatchResult::MATCH));
    assert!(original.node().is_none());
    assert!(!original.is_unique_match());
    assert_eq!(original.bound(), Some((7, 8)));
    assert_eq!(copy.bound(), Some((6, 7)));
}

#[test]
fn cloning_an_ambiguous_match_does_not_arbitrarily_select_a_cst() {
    let grammar = Grammar::new();
    let definition = grammar::Node::Group(vec![grammar::Node::OneOf(vec![
        literal("a"),
        grammar::Node::ProductionName("A".into()),
    ])]);
    let mut original = snapshot(&grammar, &definition);
    let mut copy = original.clone();
    assert!(copy.node().is_none());
    assert!(original.node().is_none());
    assert!(!copy.is_unique_match());
    assert_eq!(copy.bound(), Some((5, 6)));
}
