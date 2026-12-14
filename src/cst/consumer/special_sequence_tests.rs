use super::*;

fn token(value: char, start: usize) -> cst::Node {
    cst::Node::Char(cst::Char {
        value,
        production_name: "CHAR".into(),
        start,
        end: start + 1,
        line: 3,
        column: 7,
    })
}

fn special(description: &str) -> grammar::Node {
    grammar::Node::SpecialSequence(description.into())
}

#[test]
fn supported_codepoints_match_only_their_character() {
    for (description, expected) in [("U+000A", '\n'), ("U+000D", '\r'), ("U+005C", '\\')] {
        for value in ['\n', '\r', '\\', 'a', 'é'] {
            let mut matcher = SpecialSequenceMatcher::new(description).unwrap();
            let result = matcher.matches(&token(value, 12));
            assert_eq!(
                result.is(MatchResult::MATCH),
                value == expected,
                "{description}"
            );
            assert_eq!(matcher.node().is_some(), value == expected);
            assert_eq!(matcher.is_unique_match(), value == expected);
            assert_eq!(matcher.bound(), Some((12, 13)));
        }
    }
}

#[test]
fn any_unicode_character_accepts_ascii_multibyte_controls_and_combining_characters() {
    for value in [
        'a',
        'é',
        '漢',
        '🦀',
        '\u{0301}',
        '\0',
        '\n',
        '\r',
        '\\',
        '\u{10FFFF}',
    ] {
        let mut matcher = SpecialSequenceMatcher::new("any unicode character").unwrap();
        assert!(matcher.matches(&token(value, 4)).is(MatchResult::MATCH));
        assert_eq!(matcher.bound(), Some((4, 5)));
    }
}

#[test]
fn word_and_tree_nodes_are_rejected_even_if_they_contain_one_matching_character() {
    for description in ["any unicode character", "U+000A"] {
        let nodes = [
            cst::Node::Word(cst::Word {
                value: "\n".into(),
                production_name: "LF".into(),
                start: 5,
                end: 6,
                line: 3,
                column: 7,
            }),
            cst::Node::Tree(cst::Tree {
                production_name: "LF".into(),
                subtrees: vec![token('\n', 5)].into(),
                start: 5,
                end: 6,
                line: 3,
                column: 7,
            }),
        ];
        for node in nodes {
            let mut matcher = SpecialSequenceMatcher::new(description).unwrap();
            assert!(matcher.matches(&node).is(MatchResult::UNMATCH));
            assert!(matcher.node().is_none());
            assert_eq!(matcher.bound(), Some((5, 6)));
            assert_eq!(matcher.matches_all(&[node]), Some(false));
        }
    }
}

#[test]
fn matching_preserves_the_original_character_and_all_its_metadata() {
    let node = token('é', 9);
    let mut matcher = SpecialSequenceMatcher::new("any unicode character").unwrap();
    assert!(matcher.node().is_none());
    assert_eq!(matcher.bound(), None);
    assert!(!matcher.is_unique_match());
    assert!(matcher.matches(&node).is(MatchResult::MATCH));
    let expected = format!("{:?}", vec![node]);
    assert_eq!(format!("{:?}", matcher.node().unwrap()), expected);
    assert_eq!(format!("{:?}", matcher.node().unwrap()), expected);
}

#[test]
fn completed_match_does_not_consume_or_change_bounds_on_later_nodes() {
    let mut matcher = SpecialSequenceMatcher::new("U+000A").unwrap();
    assert!(matcher.matches(&token('\n', 5)).is(MatchResult::MATCH));
    assert!(matcher.matches(&token('x', 6)).is(MatchResult::MATCH));
    assert_eq!(matcher.bound(), Some((5, 6)));
    let result = matcher.node().unwrap();
    assert_eq!(result.len(), 1);
    let cst::Node::Char(node) = &result[0] else {
        panic!("expected a character")
    };
    assert_eq!(node.value, '\n');
}

#[test]
fn failed_checks_track_the_last_token_and_can_be_retried_like_other_primitives() {
    let mut matcher = SpecialSequenceMatcher::new("U+000A").unwrap();
    assert!(matcher.matches(&token('x', 5)).is(MatchResult::UNMATCH));
    assert_eq!(matcher.bound(), Some((5, 6)));
    assert!(matcher.node().is_none());
    assert!(matcher.matches(&token('\r', 6)).is(MatchResult::UNMATCH));
    assert_eq!(matcher.bound(), Some((6, 7)));
    assert!(matcher.matches(&token('\n', 7)).is(MatchResult::MATCH));
    assert_eq!(matcher.bound(), Some((7, 8)));
}

#[test]
fn description_padding_from_ebnf_is_ignored() {
    for description in [
        " U+000A ",
        "\tU+000D\n",
        " U+005C ",
        " any unicode character ",
    ] {
        assert!(SpecialSequenceMatcher::new(description).is_some());
    }
}

#[test]
fn unsupported_and_malformed_descriptions_fail_construction_and_factory_lookup() {
    let grammar = Grammar::new();
    for description in [
        "",
        " ",
        "not implemented",
        "U+0041",
        "U+",
        "U+ZZZZ",
        "U+D800",
        "any character",
    ] {
        assert!(
            SpecialSequenceMatcher::new(description).is_none(),
            "{description}"
        );
        assert!(
            get_matcher(&grammar, &special(description)).is_none(),
            "{description}"
        );
    }
}

#[test]
fn fixed_sequence_checks_require_exactly_one_matching_character() {
    for (description, value) in [
        ("U+000A", '\n'),
        ("U+000D", '\r'),
        ("U+005C", '\\'),
        ("any unicode character", 'é'),
    ] {
        let matcher = SpecialSequenceMatcher::new(description).unwrap();
        assert_eq!(matcher.matches_all(&[]), Some(false));
        assert_eq!(matcher.matches_all(&[token(value, 0)]), Some(true));
        assert_eq!(
            matcher.matches_all(&[token(value, 0), token(value, 1)]),
            Some(false)
        );
        assert_eq!(matcher.bound(), None);
        assert!(!matcher.is_unique_match());
    }
}

#[test]
fn fixed_sequence_checks_are_independent_of_the_streaming_result() {
    let mut matcher = SpecialSequenceMatcher::new("U+000A").unwrap();
    assert!(matcher.matches(&token('\n', 5)).is(MatchResult::MATCH));
    assert_eq!(matcher.matches_all(&[token('x', 7)]), Some(false));
    assert_eq!(matcher.matches_all(&[token('\n', 9)]), Some(true));
    assert_eq!(matcher.bound(), Some((5, 6)));
    assert_eq!(node_bound(&matcher.node().unwrap()[0]), (5, 6));
}

#[test]
fn cloned_matchers_keep_independent_constructions_and_bounds() {
    let matcher = SpecialSequenceMatcher::new("any unicode character").unwrap();
    let mut left = matcher.clone_box();
    let mut right = matcher.clone_box();
    assert!(left.matches(&token('a', 1)).is(MatchResult::MATCH));
    assert_eq!(right.bound(), None);
    assert!(right.node().is_none());
    assert!(right.matches(&token('b', 8)).is(MatchResult::MATCH));
    assert_eq!(left.bound(), Some((1, 2)));
    assert_eq!(right.bound(), Some((8, 9)));
    let mut completed = left.clone_box();
    assert!(completed.matches(&token('x', 12)).is(MatchResult::MATCH));
    assert_eq!(completed.bound(), Some((1, 2)));
}

#[test]
fn factory_supports_the_four_normalized_ebnf_descriptions() {
    for (definition, value) in [
        ("LF = ? U+000A ?;", '\n'),
        ("CR = ? U+000D ?;", '\r'),
        ("BACKSLASH = ? U+005C ?;", '\\'),
        ("UNICODE_CHAR = ? any unicode character ?;", '🦀'),
    ] {
        let mut parser = grammar::Parser::new(definition);
        parser.parse().unwrap();
        let name = definition.split_whitespace().next().unwrap();
        let production = parser.grammar.get(name).unwrap();
        let mut matcher = get_matcher(&parser.grammar, &production.children[0]).unwrap();
        assert!(matcher.matches(&token(value, 0)).is(MatchResult::MATCH));
    }
}

#[test]
fn special_sequences_integrate_with_group_optional_and_repeated() {
    for (definition, input, length) in [
        ("VALUE = ? U+000D ?, ? U+000A ?;", "\r\n", 2),
        ("VALUE = [? U+005C ?];", "\\", 1),
        ("VALUE = [? U+005C ?];", "", 0),
        ("VALUE = {? U+005C ?};", "\\\\!", 2),
    ] {
        let mut parser = grammar::Parser::new(definition);
        parser.parse().unwrap();
        let production = parser.grammar.get("VALUE").unwrap();
        let mut matcher = get_matcher(&parser.grammar, &production.children[0]).unwrap();
        for (start, value) in input.chars().enumerate() {
            matcher.matches(&token(value, start));
        }
        assert_eq!(matcher.node().unwrap().len(), length, "{definition}");
    }
}

#[test]
fn except_rejects_line_endings_but_accepts_other_unicode_characters() {
    let mut parser =
        grammar::Parser::new("VALUE = ? any unicode character ? - (? U+000A ? | ? U+000D ?);");
    parser.parse().unwrap();
    let production = parser.grammar.get("VALUE").unwrap();
    for value in ['\n', '\r', 'é', '🦀', '\\'] {
        let mut matcher = get_matcher(&parser.grammar, &production.children[0]).unwrap();
        let allowed = !matches!(value, '\n' | '\r');
        assert_eq!(
            matcher.matches(&token(value, 0)).is(MatchResult::MATCH),
            allowed
        );
        assert_eq!(matcher.node().is_some(), allowed);
    }
}
