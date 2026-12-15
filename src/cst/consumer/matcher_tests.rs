use super::*;
use std::{cell::Cell, collections::VecDeque, rc::Rc};

#[test]
fn lexical_terminal_exclusion_uses_saved_spelling_and_keeps_syntax_opaque() {
    let mut parser = grammar::Parser::new(include_str!("../../corbo.ebnf"));
    parser.parse().unwrap();
    let mut grammar = parser.grammar;
    grammar.syntaxical.insert(
        "syntax".into(),
        grammar::Production {
            name: "syntax".into(),
            children: vec![production("NAME")],
        },
    );
    for (name, value, rejected) in [
        ("NAME", "await", true),
        ("NAME", "yield", true),
        ("NAME", "awaiting", false),
        ("syntax", "await", false),
    ] {
        let token = cst::Node::from_tree(
            name,
            value.chars().map(|c| character(c, "")).collect(),
            crate::source::Span {
                end: value.len(),
                ..Default::default()
            },
        );
        let mut matcher = ExceptMatcher::new(
            &grammar,
            vec![production(name)],
            vec![grammar::Node::OneOf(vec![
                grammar::Node::Terminal("await".into()),
                grammar::Node::Terminal("yield".into()),
            ])],
        );
        assert_eq!(
            matcher.matches(&token).is(MatchResult::UNMATCH),
            rejected,
            "{name}: {value}"
        );
        assert_eq!(matcher.node().is_none(), rejected);
    }
}

#[derive(Clone)]
struct ScriptedMatcher {
    results: VecDeque<MatchResult>,
    calls: Rc<Cell<usize>>,
    state: MatchResult,
    nodes: Vec<cst::Node>,
    bound: Option<(usize, usize)>,
}

impl Matcher for ScriptedMatcher {
    fn matches(&mut self, token: &cst::Node) -> MatchResult {
        self.calls.set(self.calls.get() + 1);
        if self.state.is(MatchResult::MATCH) {
            return self.state;
        }
        self.bound = Some(node_bound(token));
        self.state = self.results.pop_front().expect("unexpected extra call");
        if !self.state.contains(MatchResult::UNMATCH) {
            self.nodes.push(token.clone());
        }
        self.state
    }

    fn node(&mut self) -> Option<Vec<cst::Node>> {
        self.state
            .is(MatchResult::MATCH)
            .then(|| self.nodes.clone())
    }

    fn bound(&self) -> Option<(usize, usize)> {
        self.bound
    }

    fn is_unique_match(&self) -> bool {
        self.state.is(MatchResult::MATCH)
    }

    fn clone_box<'a>(&self) -> Box<dyn Matcher + 'a> where Self: 'a {
        Box::new(self.clone())
    }
}

fn scripted(results: Vec<MatchResult>) -> (Box<dyn Matcher>, Rc<Cell<usize>>) {
    let calls = Rc::new(Cell::new(0));
    let matcher = ScriptedMatcher {
        results: results.into(),
        calls: calls.clone(),
        state: MatchResult::NONE,
        nodes: vec![],
        bound: None,
    };
    (Box::new(matcher), calls)
}

fn character(value: char, name: &str) -> cst::Node {
    cst::Node::Char(cst::Char {
        value,
        production_name: name.into(),
        start: 0,
        end: 1,
        line: 1,
        column: 1,
    })
}

fn names(nodes: &[cst::Node]) -> Vec<&str> {
    nodes
        .iter()
        .map(|node| match node {
            cst::Node::Char(node) => node.production_name.as_str(),
            cst::Node::Word(node) => node.production_name.as_str(),
            cst::Node::Tree(node) => node.production_name.as_str(),
        })
        .collect()
}

fn production(name: &str) -> grammar::Node {
    grammar::Node::ProductionName(name.into())
}

fn with_candidates<'a>(
    grammar: &'a Grammar,
    candidates: Vec<Box<dyn Matcher + 'a>>,
) -> OneOfMatcher<'a> {
    let mut matcher = OneOfMatcher::new(grammar, vec![]);
    matcher.candidates = candidates;
    matcher.initialized = true;
    matcher
}

#[test]
fn oneof_aggregates_only_surviving_candidates() {
    let grammar = Grammar::new();
    let mut matcher = OneOfMatcher::new(&grammar, vec![production("A"), production("B")]);
    let token = character('b', "B");

    let result = matcher.matches(&token);
    assert!(result.is(MatchResult::MATCH));
    assert!(!result.contains(MatchResult::UNMATCH));
    assert!(matcher.is_unique_match());
    assert_eq!(names(&matcher.node().unwrap()), vec!["B"]);
    assert_eq!(matcher.candidates.len(), 1);

    // A completed matcher keeps its construction, rather than consuming again.
    assert!(matcher.matches(&character('c', "C")).is(MatchResult::MATCH));
    assert_eq!(names(&matcher.node().unwrap()), vec!["B"]);
}

#[test]
fn oneof_keeps_a_complete_candidate_while_another_remains_pending() {
    for reverse in [false, true] {
        let grammar = Grammar::new();
        let (short, short_calls) = scripted(vec![MatchResult::MATCH]);
        let (long, long_calls) = scripted(vec![MatchResult::PENDING, MatchResult::UNMATCH]);
        let mut candidates = vec![short, long];
        if reverse {
            candidates.reverse();
        }
        let mut matcher = with_candidates(&grammar, candidates);

        assert_eq!(
            matcher.matches(&character('a', "A")),
            MatchResult::MATCH | MatchResult::PENDING
        );
        assert!(!matcher.is_unique_match());
        assert!(matcher.result.is_empty());
        assert_eq!(matcher.candidates.len(), 2);

        assert!(matcher.matches(&character('b', "B")).is(MatchResult::MATCH));
        assert!(matcher.is_unique_match());
        assert_eq!(names(&matcher.node().unwrap()), vec!["A"]);
        assert_eq!((short_calls.get(), long_calls.get()), (1, 2));
    }
}

#[test]
fn oneof_eliminates_failed_candidates_during_pending_recognition() {
    let grammar = Grammar::new();
    let (failed, failed_calls) = scripted(vec![MatchResult::UNMATCH, MatchResult::MATCH]);
    let (pending, pending_calls) = scripted(vec![MatchResult::PENDING, MatchResult::UNMATCH]);
    let mut matcher = with_candidates(&grammar, vec![failed, pending]);

    assert!(
        matcher
            .matches(&character('b', "B"))
            .is(MatchResult::PENDING)
    );
    assert!(
        matcher
            .matches(&character('a', "A"))
            .is(MatchResult::UNMATCH)
    );
    assert!(!matcher.is_unique_match());
    assert_eq!((failed_calls.get(), pending_calls.get()), (1, 2));
}

#[test]
fn oneof_does_not_restart_an_exhausted_attempt() {
    let grammar = Grammar::new();
    let mut matcher = OneOfMatcher::new(&grammar, vec![production("A")]);

    assert!(
        matcher
            .matches(&character('b', "B"))
            .is(MatchResult::UNMATCH)
    );
    assert!(
        matcher
            .matches(&character('a', "A"))
            .is(MatchResult::UNMATCH)
    );
    assert!(!matcher.is_unique_match());
}

#[test]
fn oneof_does_not_choose_between_multiple_complete_candidates() {
    let grammar = Grammar::new();
    let mut matcher = OneOfMatcher::new(
        &grammar,
        vec![grammar::Node::Terminal("a".into()), production("A")],
    );

    assert!(matcher.matches(&character('a', "A")).is(MatchResult::MATCH));
    assert!(!matcher.is_unique_match());
    assert_eq!(matcher.candidates.len(), 2);
    assert!(matcher.node().is_none());
}

#[test]
fn oneof_keeps_a_candidate_that_itself_matched_and_remains_pending() {
    let grammar = Grammar::new();
    let (candidate, calls) = scripted(vec![
        MatchResult::MATCH | MatchResult::PENDING,
        MatchResult::PENDING,
        MatchResult::MATCH,
    ]);
    let mut matcher = with_candidates(&grammar, vec![candidate]);

    assert_eq!(
        matcher.matches(&character('a', "A")),
        MatchResult::MATCH | MatchResult::PENDING
    );
    assert!(!matcher.is_unique_match());
    assert!(
        matcher
            .matches(&character('b', "B"))
            .is(MatchResult::PENDING)
    );
    assert!(matcher.matches(&character('c', "C")).is(MatchResult::MATCH));
    assert!(matcher.is_unique_match());
    assert_eq!(names(&matcher.node().unwrap()), vec!["A", "B", "C"]);
    assert_eq!(calls.get(), 3);
}

#[test]
fn empty_oneof_fails_without_being_reinitialized() {
    let grammar = Grammar::new();
    let mut matcher = OneOfMatcher::new(&grammar, vec![]);

    assert!(
        matcher
            .matches(&character('a', "A"))
            .is(MatchResult::UNMATCH)
    );
    assert!(
        matcher
            .matches(&character('b', "B"))
            .is(MatchResult::UNMATCH)
    );
    assert!(!matcher.is_unique_match());
}

#[test]
fn group_accumulates_a_sequence_and_freezes_the_complete_result() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(&grammar, vec![production("A"), production("B")]);

    assert!(matcher.state.is(MatchResult::NONE));
    assert!(
        matcher
            .matches(&character('a', "A"))
            .is(MatchResult::PENDING)
    );
    assert_eq!(matcher.paths[0].cursor, 1);
    assert_eq!(names(&matcher.paths[0].result), vec!["A"]);
    assert!(!matcher.is_unique_match());

    assert!(matcher.matches(&character('b', "B")).is(MatchResult::MATCH));
    assert_eq!(matcher.paths[0].cursor, 2);
    assert_eq!(names(&matcher.node().unwrap()), vec!["A", "B"]);
    assert!(matcher.is_unique_match());
    assert!(matcher.matches(&character('c', "C")).is(MatchResult::MATCH));
    assert_eq!(names(&matcher.node().unwrap()), vec!["A", "B"]);
}

#[test]
fn group_stops_permanently_after_a_mismatch() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(&grammar, vec![production("A"), production("B")]);

    assert!(
        matcher
            .matches(&character('a', "A"))
            .is(MatchResult::PENDING)
    );
    assert!(
        matcher
            .matches(&character('x', "X"))
            .is(MatchResult::UNMATCH)
    );
    assert!(
        matcher
            .matches(&character('b', "B"))
            .is(MatchResult::UNMATCH)
    );
    assert!(matcher.paths.is_empty());
    assert!(matcher.node().is_none());
}

#[test]
fn group_keeps_its_pending_child_and_exposes_the_partial_construction() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(
        &grammar,
        vec![
            grammar::Node::Group(vec![production("A"), production("B")]),
            production("C"),
        ],
    );

    assert!(
        matcher
            .matches(&character('a', "A"))
            .is(MatchResult::PENDING)
    );
    assert_eq!(matcher.paths[0].cursor, 0);
    assert_eq!(matcher.paths[0].current.as_ref().unwrap().bound(), Some((0, 1)));
    assert!(matcher.paths[0].current.is_some());

    assert!(
        matcher
            .matches(&character('b', "B"))
            .is(MatchResult::PENDING)
    );
    assert_eq!(matcher.paths[0].cursor, 1);
    assert_eq!(names(&matcher.paths[0].result), vec!["A", "B"]);
    assert!(matcher.matches(&character('c', "C")).is(MatchResult::MATCH));
    assert_eq!(names(&matcher.node().unwrap()), vec!["A", "B", "C"]);
}

#[test]
fn group_uses_the_unique_oneof_construction_before_advancing() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(
        &grammar,
        vec![
            grammar::Node::OneOf(vec![
                grammar::Node::Group(vec![production("A"), production("B")]),
                grammar::Node::Group(vec![production("A"), production("C")]),
            ]),
            production("D"),
        ],
    );

    assert!(
        matcher
            .matches(&character('a', "A"))
            .is(MatchResult::PENDING)
    );
    assert_eq!(matcher.paths[0].cursor, 0);
    assert!(
        matcher
            .matches(&character('b', "B"))
            .is(MatchResult::PENDING)
    );
    assert_eq!(matcher.paths[0].cursor, 1);
    assert_eq!(names(&matcher.paths[0].result), vec!["A", "B"]);
    assert!(matcher.matches(&character('d', "D")).is(MatchResult::MATCH));
    assert_eq!(names(&matcher.node().unwrap()), vec!["A", "B", "D"]);
}

#[test]
fn group_does_not_accept_an_ambiguous_oneof_as_an_empty_child() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(
        &grammar,
        vec![
            grammar::Node::OneOf(vec![grammar::Node::Terminal("a".into()), production("A")]),
            production("B"),
        ],
    );

    assert!(
        matcher
            .matches(&character('a', "A"))
            .is(MatchResult::PENDING)
    );
    assert_eq!(matcher.paths.len(), 2);
    assert!(matcher.paths.iter().all(|path| path.cursor == 1));
    assert!(matcher.node().is_none());
    assert!(!matcher.is_unique_match());
}

#[test]
fn group_preserves_existing_word_and_nested_tree_nodes() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(
        &grammar,
        vec![grammar::Node::Terminal("fn".into()), production("BODY")],
    );
    let word = cst::Node::Word(cst::Word {
        value: "fn".into(),
        production_name: "FN".into(),
        start: 3,
        end: 5,
        line: 2,
        column: 4,
    });
    let tree = cst::Node::Tree(cst::Tree {
        production_name: "BODY".into(),
        subtrees: vec![character('x', "X")].into(),
        start: 6,
        end: 12,
        line: 2,
        column: 7,
    });

    assert!(matcher.matches(&word).is(MatchResult::PENDING));
    assert!(matcher.matches(&tree).is(MatchResult::MATCH));
    let result = matcher.node().unwrap();
    let cst::Node::Word(word) = &result[0] else {
        panic!("word was replaced")
    };
    assert_eq!(word.value, "fn");
    assert_eq!((word.start, word.end, word.line, word.column), (3, 5, 2, 4));
    let cst::Node::Tree(tree) = &result[1] else {
        panic!("tree was flattened")
    };
    assert_eq!(tree.production_name, "BODY");
    assert_eq!(
        (tree.start, tree.end, tree.line, tree.column),
        (6, 12, 2, 7)
    );
    assert_eq!(names(&tree.subtrees), vec!["X"]);
}

#[test]
fn group_handles_empty_elements_without_requesting_an_extra_node() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(
        &grammar,
        vec![
            grammar::Node::Empty,
            grammar::Node::Group(vec![grammar::Node::Empty]),
            production("A"),
            grammar::Node::Group(vec![grammar::Node::Empty]),
        ],
    );

    assert_eq!(matcher.paths[0].cursor, 2);
    assert!(matcher.matches(&character('a', "A")).is(MatchResult::MATCH));
    assert_eq!(matcher.paths[0].cursor, 4);
    assert_eq!(names(&matcher.node().unwrap()), vec!["A"]);

    let mut empty = GroupMatcher::new(&grammar, vec![]);
    assert!(empty.is_unique_match());
    assert!(empty.matches(&character('x', "X")).is(MatchResult::MATCH));
    assert!(empty.node().unwrap().is_empty());
}

#[test]
fn group_fails_explicitly_when_an_element_has_no_matcher_yet() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(
        &grammar,
        vec![grammar::Node::SpecialSequence("not implemented".into())],
    );

    assert!(
        matcher
            .matches(&character('x', "X"))
            .is(MatchResult::UNMATCH)
    );
    assert!(!matcher.is_unique_match());
}

fn located_char(value: char, name: &str, start: usize, end: usize) -> cst::Node {
    cst::Node::Char(cst::Char {
        value,
        production_name: name.into(),
        start,
        end,
        line: 1,
        column: start + 1,
    })
}

#[test]
fn named_matcher_records_checks_including_failure_and_freezes_after_success() {
    let mut matcher = ProductionNameMatcher::new("A".into());
    assert_eq!(matcher.bound(), None);

    assert!(
        matcher
            .matches(&located_char('b', "B", 2, 3))
            .is(MatchResult::UNMATCH)
    );
    assert_eq!(matcher.bound(), Some((2, 3)));
    assert!(matcher.node().is_none());

    let tree = cst::Node::Tree(cst::Tree {
        production_name: "A".into(),
        subtrees: vec![].into(),
        start: 5,
        end: 20,
        line: 1,
        column: 6,
    });
    assert!(matcher.matches(&tree).is(MatchResult::MATCH));
    assert_eq!(matcher.bound(), Some((5, 20)));

    assert!(
        matcher
            .matches(&located_char('x', "X", 30, 31))
            .is(MatchResult::MATCH)
    );
    assert_eq!(matcher.bound(), Some((5, 20)));
}

#[test]
fn terminal_matcher_records_tree_and_word_bounds_without_overwriting_a_match() {
    let mut matcher = TerminalMatcher::new("a".into());
    assert_eq!(matcher.bound(), None);

    let tree = cst::Node::Tree(cst::Tree {
        production_name: "A".into(),
        subtrees: vec![].into(),
        start: 5,
        end: 20,
        line: 1,
        column: 6,
    });
    assert!(matcher.matches(&tree).is(MatchResult::UNMATCH));
    assert_eq!(matcher.bound(), Some((5, 20)));

    let word = cst::Node::Word(cst::Word {
        production_name: "A".into(),
        value: "a".into(),
        start: 25,
        end: 26,
        line: 1,
        column: 26,
    });
    assert!(matcher.matches(&word).is(MatchResult::MATCH));
    assert_eq!(matcher.bound(), Some((25, 26)));

    assert!(
        matcher
            .matches(&located_char('x', "X", 30, 31))
            .is(MatchResult::MATCH)
    );
    assert_eq!(matcher.bound(), Some((25, 26)));
}

#[test]
fn group_bound_tracks_the_last_token_rather_than_the_entire_construction() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(
        &grammar,
        vec![
            grammar::Node::Group(vec![production("A"), production("B")]),
            production("C"),
        ],
    );
    assert_eq!(matcher.bound(), None);

    assert!(
        matcher
            .matches(&located_char('a', "A", 2, 3))
            .is(MatchResult::PENDING)
    );
    assert_eq!(matcher.bound(), Some((2, 3)));
    assert!(
        matcher
            .matches(&located_char('b', "B", 8, 9))
            .is(MatchResult::PENDING)
    );
    assert_eq!(matcher.paths[0].cursor, 1);
    assert_eq!(matcher.bound(), Some((8, 9)));
    assert!(
        matcher
            .matches(&located_char('c', "C", 14, 15))
            .is(MatchResult::MATCH)
    );
    assert_eq!(matcher.bound(), Some((14, 15)));

    let nodes = matcher.node().unwrap();
    assert_eq!(node_bound(&nodes[0]), (2, 3));
    assert_eq!(node_bound(&nodes[2]), (14, 15));
    assert!(
        matcher
            .matches(&located_char('x', "X", 20, 21))
            .is(MatchResult::MATCH)
    );
    assert_eq!(matcher.bound(), Some((14, 15)));
}

#[test]
fn failed_group_retains_the_failing_token_bound_separately_from_accepted_nodes() {
    let grammar = Grammar::new();
    let mut matcher = GroupMatcher::new(&grammar, vec![production("A"), production("B")]);

    assert!(
        matcher
            .matches(&located_char('a', "A", 2, 3))
            .is(MatchResult::PENDING)
    );
    assert!(
        matcher
            .matches(&located_char('x', "X", 8, 9))
            .is(MatchResult::UNMATCH)
    );
    assert_eq!(matcher.bound(), Some((8, 9)));
    assert!(matcher.paths.is_empty());
    assert!(matcher.node().is_none());

    assert!(
        matcher
            .matches(&located_char('b', "B", 14, 15))
            .is(MatchResult::UNMATCH)
    );
    assert_eq!(matcher.bound(), Some((8, 9)));
}

#[test]
fn oneof_candidates_keep_independent_bounds_during_lookahead() {
    let grammar = Grammar::new();
    let mut matcher = OneOfMatcher::new(
        &grammar,
        vec![
            production("A"),
            grammar::Node::Group(vec![production("A"), production("B")]),
        ],
    );
    assert_eq!(matcher.bound(), None);

    assert_eq!(
        matcher.matches(&located_char('a', "A", 2, 3)),
        MatchResult::MATCH | MatchResult::PENDING,
    );
    assert_eq!(matcher.bound(), Some((2, 3)));
    for candidate in &matcher.candidates {
        assert_eq!(candidate.bound(), Some((2, 3)));
    }

    assert!(
        matcher
            .matches(&located_char('x', "X", 8, 9))
            .is(MatchResult::MATCH)
    );
    assert!(matcher.is_unique_match());
    assert_eq!(matcher.bound(), Some((8, 9)));
    assert_eq!(matcher.candidates[0].bound(), Some((2, 3)));
    assert_eq!(node_bound(&matcher.node().unwrap()[0]), (2, 3));

    assert!(
        matcher
            .matches(&located_char('y', "Y", 14, 15))
            .is(MatchResult::MATCH)
    );
    assert_eq!(matcher.bound(), Some((8, 9)));
    assert_eq!(matcher.candidates[0].bound(), Some((2, 3)));
}

#[test]
fn exhausted_oneof_keeps_its_last_actual_check_bound() {
    let grammar = Grammar::new();
    let mut matcher = OneOfMatcher::new(&grammar, vec![production("A")]);

    assert!(
        matcher
            .matches(&located_char('x', "X", 2, 3))
            .is(MatchResult::UNMATCH)
    );
    assert_eq!(matcher.bound(), Some((2, 3)));
    assert!(
        matcher
            .matches(&located_char('a', "A", 8, 9))
            .is(MatchResult::UNMATCH)
    );
    assert_eq!(matcher.bound(), Some((2, 3)));
}

#[test]
fn empty_groups_do_not_record_a_token_that_was_not_checked() {
    let grammar = Grammar::new();
    let mut empty = GroupMatcher::new(&grammar, vec![]);
    assert_eq!(empty.bound(), None);
    assert!(
        empty
            .matches(&located_char('x', "X", 2, 3))
            .is(MatchResult::MATCH)
    );
    assert_eq!(empty.bound(), None);

    let mut matcher = GroupMatcher::new(
        &grammar,
        vec![grammar::Node::Empty, production("A"), grammar::Node::Empty],
    );
    assert_eq!(matcher.bound(), None);
    assert!(
        matcher
            .matches(&located_char('a', "A", 8, 9))
            .is(MatchResult::MATCH)
    );
    assert_eq!(matcher.bound(), Some((8, 9)));
}
