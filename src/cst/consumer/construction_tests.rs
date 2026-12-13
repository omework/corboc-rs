use super::*;

fn literal() -> grammar::Node {
    grammar::Node::Terminal("a".into())
}

fn unsupported() -> grammar::Node {
    grammar::Node::SpecialSequence("unknown".into())
}

fn token() -> cst::Node {
    cst::Node::Char(cst::Char {
        value: 'a',
        production_name: "A".into(),
        start: 0,
        end: 1,
        line: 1,
        column: 1,
    })
}

#[test]
fn oneof_does_not_discard_an_unsupported_alternative_in_either_order() {
    let grammar = Grammar::new();
    for nodes in [
        vec![literal(), unsupported()],
        vec![unsupported(), literal()],
    ] {
        assert!(get_matcher(&grammar, &grammar::Node::OneOf(nodes.clone())).is_none());
        let mut matcher = OneOfMatcher::new(&grammar, nodes);
        assert!(matcher.matches(&token()).is(MatchResult::UNMATCH));
        assert!(matcher.node().is_none());
        assert_eq!(matcher.bound(), None);
        assert_eq!(matcher.matches_all(&[token()]), None);
    }
}

#[test]
fn unsupported_definitions_fail_through_every_composite() {
    let grammar = Grammar::new();
    let bad_choice = grammar::Node::OneOf(vec![literal(), unsupported()]);
    for definition in [
        grammar::Node::Group(vec![literal(), unsupported()]),
        grammar::Node::Group(vec![bad_choice.clone()]),
        grammar::Node::Optional(vec![bad_choice.clone()]),
        grammar::Node::Repeated(vec![bad_choice.clone()]),
        grammar::Node::Except(vec![literal()], vec![bad_choice.clone()]),
        grammar::Node::Except(vec![bad_choice], vec![literal()]),
    ] {
        assert!(
            get_matcher(&grammar, &definition).is_none(),
            "{definition:?}"
        );
    }
}

#[test]
fn malformed_nested_nodes_cannot_be_hidden_by_a_valid_alternative() {
    let grammar = Grammar::new();
    for malformed in [
        grammar::Node::Optional(vec![]),
        grammar::Node::Repeated(vec![literal(), literal()]),
        grammar::Node::Except(vec![literal(), literal()], vec![]),
        grammar::Node::Except(vec![], vec![literal(), literal()]),
        grammar::Node::Sequence(vec![literal()]),
        grammar::Node::Comma,
        grammar::Node::Minus,
        grammar::Node::Pipe,
    ] {
        let definition = grammar::Node::OneOf(vec![literal(), malformed]);
        assert!(
            get_matcher(&grammar, &definition).is_none(),
            "{definition:?}"
        );
    }
}

#[test]
fn a_later_group_construction_failure_is_detected_before_consuming_any_input() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(&grammar, vec![literal(), unsupported()]);
    assert!(matcher.matches(&token()).is(MatchResult::UNMATCH));
    assert!(matcher.node().is_none());
    assert_eq!(matcher.bound(), None);
    assert_eq!(matcher.matches_all(&[token()]), None);
}

#[test]
fn optional_and_repeated_cannot_turn_a_bad_choice_into_an_empty_success() {
    let grammar = Grammar::new();
    let bad_choice = grammar::Node::OneOf(vec![literal(), unsupported()]);
    let mut optional = OptionalMatcher::new(&grammar, &bad_choice);
    let mut repeated = RepeatedMatcher::new(&grammar, &bad_choice);
    for matcher in [
        &mut optional as &mut dyn Matcher,
        &mut repeated as &mut dyn Matcher,
    ] {
        assert!(matcher.node().is_none());
        assert!(matcher.matches(&token()).is(MatchResult::UNMATCH));
        assert_eq!(matcher.bound(), None);
    }
}

#[test]
fn valid_but_nonmatching_alternatives_are_still_eliminated_normally() {
    let grammar = Grammar::new();
    let definition = grammar::Node::OneOf(vec![
        grammar::Node::SpecialSequence("U+000A".into()),
        literal(),
    ]);
    let mut matcher = get_matcher(&grammar, &definition).unwrap();
    assert!(matcher.matches(&token()).is(MatchResult::MATCH));
    assert_eq!(matcher.node().unwrap().len(), 1);
    assert!(matcher.is_unique_match());
}

#[test]
fn valid_empty_patterns_still_construct_and_resolve() {
    let grammar = Grammar::new();
    for definition in [
        grammar::Node::Empty,
        grammar::Node::Group(vec![]),
        grammar::Node::Optional(vec![grammar::Node::Empty]),
        grammar::Node::Repeated(vec![grammar::Node::Empty]),
        grammar::Node::Except(vec![], vec![literal()]),
    ] {
        let mut matcher = get_matcher(&grammar, &definition).unwrap();
        assert!(matcher.node().unwrap().is_empty(), "{definition:?}");
    }
}
