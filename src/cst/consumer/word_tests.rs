use super::*;

fn grammar(text: &str) -> Grammar {
    let mut parser = grammar::Parser::new(text);
    parser.parse().unwrap();
    parser.grammar
}

fn token(value: char, start: usize) -> cst::Node {
    cst::Node::Char(cst::Char {
        value,
        production_name: "CHAR".into(),
        start,
        end: start + 1,
        line: 2,
        column: start + 1,
    })
}

#[test]
fn accumulates_prefix_nodes_then_emits_a_named_word_with_source_metadata() {
    let grammar = grammar(r#"LET = "let";"#);
    let mut consumer = WordConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('l', 5)), State::Pending);
    assert_eq!(consumer.consume(&token('e', 6)), State::Pending);
    assert!(consumer.get().is_none());
    assert_eq!(consumer.consume(&token('t', 7)), State::Complete);
    let Some(cst::Node::Word(word)) = consumer.get() else {
        panic!("expected a word")
    };
    assert_eq!(
        (word.value.as_str(), word.production_name.as_str()),
        ("let", "LET")
    );
    assert_eq!((word.start, word.end, word.line, word.column), (5, 8, 2, 6));
    assert_eq!(consumer.accumulated().len(), 3);
    assert_eq!(consumer.consume(&token(';', 8)), State::Unmatched);
    assert_eq!(consumer.accumulated().len(), 3);
}

#[test]
fn refuses_a_nonprefix_character_without_discarding_the_accumulated_nodes() {
    let grammar = grammar(r#"LET = "let";"#);
    let mut consumer = WordConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('l', 0)), State::Pending);
    assert_eq!(consumer.consume(&token('x', 1)), State::Unmatched);
    assert_eq!(consumer.accumulated().len(), 1);
    assert!(consumer.get().is_none());
}

#[test]
fn preserves_shorter_words_while_a_longer_word_is_pending() {
    let grammar = grammar(r#"SHORT = "ab"; LONG = "abcd";"#);
    let mut consumer = WordConsumer::new(&grammar);
    for (start, value) in "abc".chars().enumerate() {
        assert_eq!(consumer.consume(&token(value, start)), State::Pending);
    }
    assert_eq!(consumer.finish(), State::Complete);
    let Some(cst::Node::Word(word)) = consumer.get() else {
        panic!("expected a word")
    };
    assert_eq!((word.value.as_str(), word.end), ("ab", 2));
    assert_eq!(consumer.accumulated().len(), 3);
}

#[test]
fn does_not_use_ad_hoc_breaking_characters() {
    let grammar = grammar(r#"ARROW = "=>";"#);
    let mut consumer = WordConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('=', 0)), State::Pending);
    assert_eq!(consumer.consume(&token('>', 1)), State::Complete);
    assert!(matches!(consumer.get(), Some(cst::Node::Word(word)) if word.value == "=>"));
}

#[test]
fn handles_unicode_prefixes_at_character_boundaries() {
    let grammar = grammar(r#"WORD = "é🦀";"#);
    let mut consumer = WordConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('é', 0)), State::Pending);
    assert_eq!(consumer.consume(&token('🦀', 1)), State::Complete);
    assert!(matches!(consumer.get(), Some(cst::Node::Word(word)) if word.end == 2));
}

#[test]
fn reset_and_clone_preserve_independent_buffers() {
    let grammar = grammar(r#"LEFT = "ab"; RIGHT = "ac";"#);
    let mut consumer = WordConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('a', 0)), State::Pending);
    let mut copy = consumer.clone_box();
    assert_eq!(consumer.consume(&token('b', 1)), State::Complete);
    assert_eq!(copy.consume(&token('c', 1)), State::Complete);
    assert!(matches!(consumer.get(), Some(cst::Node::Word(word)) if word.value == "ab"));
    consumer.reset();
    assert!(consumer.accumulated().is_empty());
    assert!(consumer.get().is_none());
    assert_eq!(copy.accumulated().len(), 2);
}

#[test]
fn rejects_ambiguous_closed_words_and_does_not_invent_words_at_eof() {
    let grammar = grammar(r#"FIRST = "ab"; SECOND = "ab";"#);
    let mut consumer = WordConsumer::new(&grammar);
    assert_eq!(consumer.consume(&token('a', 0)), State::Pending);
    assert_eq!(consumer.consume(&token('b', 1)), State::Rejected);
    assert!(consumer.get().is_none());
    assert_eq!(consumer.finish(), State::Rejected);
    consumer.reset();
    assert_eq!(consumer.consume(&token('a', 0)), State::Pending);
    assert_eq!(consumer.finish(), State::Unmatched);
    assert!(consumer.get().is_none());
}
