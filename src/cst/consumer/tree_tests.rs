use super::*;

fn grammar(text: &str) -> Grammar {
    let mut parser = grammar::Parser::new(text);
    parser.parse().unwrap();
    parser.grammar
}

fn token(value: char, start: usize) -> cst::Node {
    cst::Node::Char(cst::Char {
        value,
        production_name: value.to_ascii_uppercase().to_string(),
        start,
        end: start + 1,
        line: 3,
        column: start + 1,
    })
}

fn tree(consumer: &dyn Consumer) -> cst::Tree {
    let Some(cst::Node::Tree(tree)) = consumer.get() else {
        panic!("expected a completed tree")
    };
    tree
}

fn text(nodes: &[cst::Node]) -> String {
    nodes
        .iter()
        .map(|node| match node {
            cst::Node::Char(node) => node.value,
            _ => panic!("expected characters"),
        })
        .collect()
}

#[test]
fn builds_a_named_tree_and_preserves_input_hierarchy_and_metadata() {
    let grammar = grammar("VALUE = A, B, C;");
    let nodes = vec![
        token('a', 5),
        cst::Node::Word(cst::Word {
            value: "already parsed".into(),
            production_name: "B".into(),
            start: 10,
            end: 24,
            line: 4,
            column: 7,
        }),
        cst::Node::Tree(cst::Tree {
            production_name: "C".into(),
            subtrees: vec![token('é', 26)].into(),
            start: 25,
            end: 30,
            line: 5,
            column: 1,
        }),
    ];
    let mut consumer = TreeConsumer::new(&grammar);
    assert!(!consumer.is_valid());
    assert!(consumer.get().is_none());
    assert_eq!(consumer.consume(&nodes[0]), State::Pending);
    assert_eq!(consumer.consume(&nodes[1]), State::Pending);
    assert_eq!(consumer.consume(&nodes[2]), State::Complete);
    assert!(consumer.is_valid());
    let result = tree(&consumer);
    assert_eq!(result.production_name, "VALUE");
    assert_eq!(
        (result.start, result.end, result.line, result.column),
        (5, 30, 3, 6)
    );
    assert_eq!(format!("{:?}", result.subtrees), format!("{nodes:?}"));
}

#[test]
fn recognizes_terminal_text_on_both_char_and_word_inputs() {
    let grammar = grammar(r#"PAIR = "a", "b"; DECL = "let", NAME;"#);
    let mut chars = TreeConsumer::new(&grammar);
    assert_eq!(chars.consume(&token('a', 0)), State::Pending);
    assert_eq!(chars.consume(&token('b', 1)), State::Complete);
    assert_eq!(tree(&chars).production_name, "PAIR");
    let mut words = TreeConsumer::new(&grammar);
    assert_eq!(
        words.consume(&cst::Node::Word(cst::Word {
            value: "let".into(),
            production_name: "LET".into(),
            start: 4,
            end: 7,
            line: 1,
            column: 5,
        })),
        State::Pending
    );
    let name = cst::Node::Tree(cst::Tree {
        production_name: "NAME".into(),
        subtrees: vec![].into(),
        start: 8,
        end: 10,
        line: 1,
        column: 9,
    });
    assert_eq!(words.consume(&name), State::Complete);
    assert_eq!(tree(&words).production_name, "DECL");
}

#[test]
fn does_not_reparse_the_contents_of_a_tree_as_terminal_text() {
    let grammar = grammar(r#"VALUE = "a", "b";"#);
    let mut consumer = TreeConsumer::new(&grammar);
    let parsed = cst::Node::Tree(cst::Tree {
        production_name: "OTHER".into(),
        subtrees: vec![token('a', 0)].into(),
        start: 0,
        end: 1,
        line: 1,
        column: 1,
    });
    assert_eq!(consumer.consume(&parsed), State::Unmatched);
    assert!(consumer.get().is_none());
}

#[test]
fn selects_resolvable_productions_when_the_index_has_no_matching_key() {
    let grammar = grammar("VALUE = ? any unicode character ?;");
    assert!(grammar.index.is_empty());
    let mut consumer = TreeConsumer::new(&grammar);
    let mut node = token('🦀', 7);
    let cst::Node::Char(char) = &mut node else {
        unreachable!()
    };
    char.production_name.clear();
    assert_eq!(consumer.consume(&node), State::Complete);
    assert_eq!(text(&tree(&consumer).subtrees), "🦀");
}

#[test]
fn resolver_candidates_must_still_match_the_input() {
    let grammar = grammar("VALUE = ? U+000A ?;");
    let mut consumer = TreeConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('x', 0)), State::Unmatched);
    assert!(consumer.get().is_none());
    assert!(!consumer.is_valid());
}

#[test]
fn deduplicates_candidates_selected_by_both_text_and_production_name() {
    let grammar = grammar(r#"VALUE = ("a", B) | (A, C);"#);
    let mut consumer = TreeConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('a', 0)), State::Pending);
    assert_eq!(consumer.candidates.len(), 1);
    assert_eq!(consumer.consume(&token('b', 1)), State::Complete);
    assert_eq!(text(&tree(&consumer).subtrees), "ab");
}

#[test]
fn keeps_multiple_production_candidates_until_one_survives() {
    let grammar = grammar("AB = A, B; AC = A, C;");
    let mut consumer = TreeConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('a', 0)), State::Pending);
    assert_eq!(consumer.candidates.len(), 2);
    assert!(consumer.get().is_none());
    assert_eq!(consumer.consume(&token('c', 1)), State::Complete);
    assert_eq!(tree(&consumer).production_name, "AC");
}

#[test]
fn completed_candidates_stop_consuming_while_other_candidates_continue() {
    let grammar = grammar("SHORT = A; LONG = A, B;");
    let mut consumer = TreeConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('a', 5)), State::Pending);
    assert_eq!(consumer.consume(&token('x', 6)), State::Complete);
    let result = tree(&consumer);
    assert_eq!(result.production_name, "SHORT");
    assert_eq!(text(&result.subtrees), "a");
    assert_eq!((result.start, result.end), (5, 6));
    assert_eq!(text(&consumer.accumulated()), "ax");
}

#[test]
fn eof_selects_a_complete_candidate_over_an_incomplete_one() {
    let grammar = grammar("SHORT = A; LONG = A, B;");
    let mut consumer = TreeConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('a', 0)), State::Pending);
    assert_eq!(consumer.finish(), State::Complete);
    assert_eq!(tree(&consumer).production_name, "SHORT");
    assert_eq!(consumer.accumulated().len(), 1);
}

#[test]
fn eof_closes_a_pending_repetition_without_an_extra_token() {
    let grammar = grammar("VALUE = {A};");
    let mut consumer = TreeConsumer::new(&grammar);
    for start in 0..3 {
        assert_eq!(consumer.consume(&token('a', start)), State::Pending);
    }
    assert_eq!(consumer.finish(), State::Complete);
    assert_eq!(text(&tree(&consumer).subtrees), "aaa");
    assert_eq!(tree(&consumer).end, 3);
    assert_eq!(consumer.finish(), State::Complete);
}

#[test]
fn eof_rejects_an_incomplete_construction() {
    let grammar = grammar("VALUE = A, B;");
    let mut consumer = TreeConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('a', 0)), State::Pending);
    assert_eq!(consumer.finish(), State::Rejected);
    assert!(consumer.get().is_none());
    assert!(!consumer.is_valid());
    assert_eq!(consumer.finish(), State::Rejected);
}

#[test]
fn ambiguity_between_closed_productions_is_rejected() {
    let grammar = grammar("FIRST = A; SECOND = A;");
    let mut consumer = TreeConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('a', 0)), State::Rejected);
    assert!(consumer.get().is_none());
    assert!(!consumer.is_valid());
}

#[test]
fn ambiguity_within_one_closed_production_is_rejected() {
    let grammar = grammar(r#"VALUE = "a" | A;"#);
    let mut consumer = TreeConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('a', 0)), State::Rejected);
    assert!(consumer.get().is_none());
}

#[test]
fn eof_does_not_discard_ambiguous_complete_branches_as_if_they_were_incomplete() {
    let grammar = grammar(r#"AMBIGUOUS = "a" | A; LONG = A, B;"#);
    let mut consumer = TreeConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('a', 0)), State::Pending);
    assert_eq!(consumer.finish(), State::Rejected);
    assert!(consumer.get().is_none());
}

#[test]
fn a_failed_started_construction_rejects_and_stays_frozen_until_reset() {
    let grammar = grammar("VALUE = A, B;");
    let mut consumer = TreeConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('a', 0)), State::Pending);
    assert_eq!(consumer.consume(&token('x', 1)), State::Rejected);
    assert_eq!(consumer.consume(&token('b', 2)), State::Rejected);
    assert_eq!(text(&consumer.accumulated()), "ax");
    assert!(consumer.get().is_none());
    consumer.reset();
    assert!(consumer.accumulated().is_empty());
    assert_eq!(consumer.consume(&token('a', 5)), State::Pending);
    assert_eq!(consumer.consume(&token('b', 6)), State::Complete);
    assert_eq!(tree(&consumer).start, 5);
}

#[test]
fn no_candidate_returns_unmatched_and_preserves_the_original_input() {
    let grammar = grammar("VALUE = A, B;");
    let mut consumer = TreeConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('x', 0)), State::Unmatched);
    assert_eq!(text(&consumer.accumulated()), "x");
    assert_eq!(consumer.finish(), State::Unmatched);
    assert!(consumer.get().is_none());
}

#[test]
fn completed_consumers_leave_new_input_for_the_next_construction() {
    let grammar = grammar("VALUE = A;");
    let mut consumer = TreeConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('a', 0)), State::Complete);
    assert_eq!(consumer.consume(&token('b', 1)), State::Unmatched);
    assert_eq!(text(&consumer.accumulated()), "a");
    assert_eq!(text(&tree(&consumer).subtrees), "a");
    consumer.reset();
    assert!(consumer.get().is_none());
    assert!(!consumer.is_valid());
}

#[test]
fn construction_errors_cannot_silently_remove_a_resolver_candidate() {
    let grammar = grammar("BAD = ? unknown ?; GOOD = ? any unicode character ?;");
    let mut consumer = TreeConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('a', 0)), State::Rejected);
    assert!(consumer.get().is_none());
}

#[test]
fn a_later_unsupported_group_element_is_rejected_before_consumption_starts() {
    let grammar = grammar("VALUE = A, ? unknown ?;");
    let mut consumer = TreeConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('a', 0)), State::Rejected);
    assert!(consumer.get().is_none());
}

#[test]
fn stages_use_only_their_configured_productions() {
    let grammar = grammar(r#"A = "a"; KEYWORD = "keyword"; VALUE = A; value = A;"#);
    let mut assembled = TreeConsumer::new(&grammar);
    assert_eq!(assembled.consume(&token('a', 0)), State::Complete);
    assert_eq!(tree(&assembled).production_name, "VALUE");
    let mut syntax = TreeConsumer::with_productions(&grammar, &grammar.syntaxical);
    assert_eq!(syntax.consume(&token('a', 0)), State::Complete);
    assert_eq!(tree(&syntax).production_name, "value");
    syntax.reset();
    assert_eq!(syntax.consume(&token('a', 5)), State::Complete);
    assert_eq!(tree(&syntax).production_name, "value");
    assembled.reset();
    let mut raw = token('a', 0);
    let cst::Node::Char(node) = &mut raw else {
        unreachable!()
    };
    node.production_name.clear();
    assert_eq!(assembled.consume(&raw), State::Unmatched);
}

#[test]
fn the_syntax_stage_wraps_an_already_assembled_tree_without_flattening_it() {
    let grammar = grammar("VALUE = A; value = VALUE;");
    let mut assembled = TreeConsumer::new(&grammar);
    assert_eq!(assembled.consume(&token('a', 0)), State::Complete);
    let value = assembled.get().unwrap();
    let mut syntax = TreeConsumer::with_productions(&grammar, &grammar.syntaxical);
    assert_eq!(syntax.consume(&value), State::Complete);
    let result = tree(&syntax);
    assert_eq!(result.production_name, "value");
    assert_eq!(
        format!("{:?}", result.subtrees),
        format!("{:?}", vec![value])
    );
}

#[test]
fn unsupported_definitions_outside_this_stage_do_not_poison_it() {
    let grammar = grammar("VALUE = A; bad = ? unknown ?;");
    let mut consumer = TreeConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('a', 0)), State::Complete);
    assert_eq!(tree(&consumer).production_name, "VALUE");
}

#[test]
fn an_empty_match_does_not_emit_a_tree_without_consuming_input() {
    let grammar = grammar("VALUE = [? U+000A ?];");
    let mut consumer = TreeConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('a', 0)), State::Unmatched);
    assert!(consumer.get().is_none());
    assert!(!consumer.is_valid());
}

#[test]
fn eof_before_any_input_does_not_invent_an_empty_tree() {
    let grammar = grammar("VALUE = {A};");
    let mut consumer = TreeConsumer::new(&grammar);
    assert_eq!(consumer.finish(), State::Unmatched);
    assert!(consumer.accumulated().is_empty());
    assert!(consumer.get().is_none());
}

#[test]
fn cloned_consumers_preserve_independent_candidate_matchers() {
    let grammar = grammar("AB = A, B; AC = A, C;");
    let mut original = TreeConsumer::new(&grammar);
    assert_eq!(original.consume(&token('a', 0)), State::Pending);
    let mut copy = original.clone_box();
    assert_eq!(original.consume(&token('b', 1)), State::Complete);
    assert_eq!(copy.consume(&token('c', 1)), State::Complete);
    assert_eq!(tree(&original).production_name, "AB");
    assert_eq!(tree(copy.as_ref()).production_name, "AC");
    assert_eq!(text(&original.accumulated()), "ab");
    assert_eq!(text(&copy.accumulated()), "ac");
}

#[test]
fn a_borrowed_consumer_clone_outlives_the_original_consumer() {
    let grammar = grammar("VALUE = A, B;");
    let mut copy = {
        let mut original = TreeConsumer::new(&grammar);
        assert_eq!(original.consume(&token('a', 0)), State::Pending);
        original.clone_box()
    };
    assert_eq!(copy.consume(&token('b', 1)), State::Complete);
    assert_eq!(tree(copy.as_ref()).production_name, "VALUE");
}

#[test]
fn builds_trees_with_optional_and_repeated_group_replay() {
    for (definition, input) in [
        ("VALUE = [A], B;", "b"),
        ("VALUE = {A}, B;", "aab"),
        ("VALUE = {A, B}, A, C;", "abac"),
    ] {
        let grammar = grammar(definition);
        let mut consumer = TreeConsumer::new(&grammar);
        let mut state = State::Unmatched;
        for (start, value) in input.chars().enumerate() {
            state = consumer.consume(&token(value, start));
        }
        assert_eq!(state, State::Complete, "{definition}");
        assert_eq!(text(&tree(&consumer).subtrees), input);
    }
}

#[test]
fn accepted_tree_bounds_allow_source_to_replay_unaccepted_lookahead() {
    let grammar = grammar(r#"VALUE = {"a", "b"}, "a";"#);
    let mut source = Source::new("abax");
    let mut consumer = TreeConsumer::new(&grammar);
    while let Some(node) = source.get_next_char() {
        if consumer.consume(&cst::Node::Char(node)) == State::Complete {
            break;
        }
    }
    let result = tree(&consumer);
    assert_eq!(text(&result.subtrees), "aba");
    assert_eq!(result.end, 3);
    assert_eq!(text(&consumer.accumulated()), "abax");
    assert_eq!((source.position(), source.committed()), (4, 0));
    source.commit(result.end).unwrap();
    assert_eq!(source.get_next_char().unwrap().value, 'x');
}
