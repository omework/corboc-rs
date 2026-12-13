use super::*;

fn read_all(source: &mut Source) -> Vec<cst::Char> {
    std::iter::from_fn(|| source.get_next_char()).collect()
}

fn snapshot(token: &cst::Char) -> (char, usize, usize, usize, usize) {
    (
        token.value,
        token.start,
        token.end,
        token.line,
        token.column,
    )
}

fn buffered_text(source: &Source) -> String {
    source.buffered().iter().map(|token| token.value).collect()
}

#[test]
fn reading_buffers_tokens_without_committing_even_at_eof() {
    let mut source = Source::new("abc");
    assert_eq!((source.position(), source.committed()), (0, 0));
    assert!(source.buffered().is_empty());

    assert_eq!(read_all(&mut source).len(), 3);
    assert_eq!((source.position(), source.committed()), (3, 0));
    assert_eq!(buffered_text(&source), "abc");
    assert!(source.get_next_char().is_none());
    assert_eq!(source.buffered().len(), 3);

    source.reset();
    assert_eq!(source.position(), 0);
    assert_eq!(source.get_next_char().unwrap().value, 'a');
    assert_eq!(source.buffered().len(), 3);
}

#[test]
fn commit_releases_only_the_prefix_and_replays_lookahead() {
    let mut source = Source::new("abcd");
    for _ in 0..3 {
        source.get_next_char().unwrap();
    }

    source.commit(1).unwrap();
    assert_eq!((source.position(), source.committed()), (1, 1));
    assert_eq!(buffered_text(&source), "bc");
    let b = source.get_next_char().unwrap();
    let c = source.get_next_char().unwrap();
    let d = source.get_next_char().unwrap();
    assert_eq!((b.value, b.start, b.end), ('b', 1, 2));
    assert_eq!((c.value, c.start, c.end), ('c', 2, 3));
    assert_eq!((d.value, d.start, d.end), ('d', 3, 4));
    assert_eq!(buffered_text(&source), "bcd");
    assert_eq!((source.position(), source.committed()), (4, 1));
}

#[test]
fn rewind_repositions_within_buffered_input_but_cannot_cross_commit() {
    let mut source = Source::new("abc");
    read_all(&mut source);
    source.commit(1).unwrap();

    source.rewind(2).unwrap();
    assert_eq!(source.get_next_char().unwrap().value, 'c');
    source.rewind(1).unwrap();
    assert_eq!(source.get_next_char().unwrap().value, 'b');
    assert_eq!(source.rewind(0), Err(SourceError::BeforeCommit));
    assert_eq!(source.position(), 2);
    assert_eq!(buffered_text(&source), "bc");
}

#[test]
fn commit_all_commits_the_current_position_not_the_furthest_read() {
    let mut source = Source::new("abc");
    read_all(&mut source);
    source.rewind(1).unwrap();

    source.commit_all().unwrap();
    assert_eq!((source.position(), source.committed()), (1, 1));
    assert_eq!(buffered_text(&source), "bc");
    assert_eq!(source.get_next_char().unwrap().value, 'b');

    source.rewind(3).unwrap();
    source.commit_all().unwrap();
    assert_eq!((source.position(), source.committed()), (3, 3));
    assert!(source.buffered().is_empty());
    assert!(source.get_next_char().is_none());
    source.commit(3).unwrap();
}

#[test]
fn invalid_operations_leave_the_buffer_and_positions_unchanged() {
    let mut source = Source::new("abcd");
    source.get_next_char().unwrap();

    assert_eq!(source.rewind(2), Err(SourceError::BeyondRead));
    assert_eq!(source.commit(2), Err(SourceError::BeyondRead));
    assert_eq!((source.position(), source.committed()), (1, 0));
    assert_eq!(buffered_text(&source), "a");

    source.rewind(0).unwrap();
    assert_eq!(source.commit(1), Err(SourceError::BeyondRead));
    assert_eq!((source.position(), source.committed()), (0, 0));
    assert_eq!(buffered_text(&source), "a");

    source.get_next_char().unwrap();
    source.commit(1).unwrap();
    assert_eq!(source.commit(0), Err(SourceError::BeforeCommit));
    assert_eq!(source.rewind(0), Err(SourceError::BeforeCommit));
    assert_eq!((source.position(), source.committed()), (1, 1));
    assert!(source.buffered().is_empty());
    let b = source.get_next_char().unwrap();
    assert_eq!((b.value, b.start, b.end), ('b', 1, 2));
}

#[test]
fn unicode_offsets_remain_absolute_character_offsets_after_commit() {
    let mut source = Source::new("é🐦Z");
    assert_eq!(read_all(&mut source).len(), 3);
    assert_eq!(source.position(), 3);

    source.commit(1).unwrap();
    let bird = source.get_next_char().unwrap();
    assert_eq!((bird.value, bird.start, bird.end), ('🐦', 1, 2));
    source.commit(2).unwrap();
    let z = source.get_next_char().unwrap();
    assert_eq!((z.value, z.start, z.end), ('Z', 2, 3));
    source.commit_all().unwrap();
    assert_eq!((source.position(), source.committed()), (3, 3));
    assert!(source.buffered().is_empty());
}

#[test]
fn replay_preserves_line_and_column_metadata_without_duplicating_tokens() {
    let mut source = Source::new("\né\n🦀\r\nZ");
    let original = read_all(&mut source);

    source.reset();
    let replayed = read_all(&mut source);
    assert_eq!(
        replayed.iter().map(snapshot).collect::<Vec<_>>(),
        original.iter().map(snapshot).collect::<Vec<_>>(),
    );
    assert_eq!(source.buffered().len(), original.len());

    source.rewind(3).unwrap();
    assert_eq!(
        read_all(&mut source)
            .iter()
            .map(snapshot)
            .collect::<Vec<_>>(),
        original[3..].iter().map(snapshot).collect::<Vec<_>>(),
    );
    source.commit(3).unwrap();
    assert_eq!(
        snapshot(&source.get_next_char().unwrap()),
        snapshot(&original[3])
    );
}

#[test]
fn fresh_reading_after_replay_uses_the_unchanged_raw_frontier() {
    let mut source = Source::new("a\nbc");
    let first = source.get_next_char().unwrap();
    let newline = source.get_next_char().unwrap();

    source.reset();
    assert_eq!(snapshot(&source.get_next_char().unwrap()), snapshot(&first));
    assert_eq!(
        snapshot(&source.get_next_char().unwrap()),
        snapshot(&newline)
    );
    let b = source.get_next_char().unwrap();
    let c = source.get_next_char().unwrap();
    assert_eq!(snapshot(&b), ('b', 2, 3, 2, 1));
    assert_eq!(snapshot(&c), ('c', 3, 4, 2, 2));
    assert_eq!(source.buffered().len(), 4);
}

#[test]
fn comments_preserve_absolute_offsets_and_replay_metadata() {
    let text = "a// note\nb// tail";
    let mut source = Source::new(text);
    let original = read_all(&mut source);
    assert_eq!(
        original.iter().map(|token| token.value).collect::<String>(),
        "ab"
    );
    assert_eq!(source.position(), text.chars().count());
    assert_eq!(
        original[1].start,
        text.chars().position(|c| c == 'b').unwrap()
    );

    source.commit(original[0].end).unwrap();
    assert_eq!(
        snapshot(&source.get_next_char().unwrap()),
        snapshot(&original[1])
    );
    assert!(source.get_next_char().is_none());
    source.commit_all().unwrap();
    assert_eq!(source.committed(), text.chars().count());
    assert!(source.buffered().is_empty());
}

#[test]
fn reset_replays_from_the_last_commit() {
    let mut source = Source::new("abcdef");
    read_all(&mut source);
    source.commit(2).unwrap();
    assert_eq!(source.get_next_char().unwrap().value, 'c');
    assert_eq!(source.get_next_char().unwrap().value, 'd');

    source.reset();
    assert_eq!(source.position(), 2);
    assert_eq!(source.get_next_char().unwrap().value, 'c');
    source.commit(3).unwrap();
    let d = source.get_next_char().unwrap();
    assert_eq!((d.value, d.start, d.end), ('d', 3, 4));
}

#[test]
fn committing_at_eof_keeps_eof_and_absolute_positions_stable() {
    for text in ["", "ab"] {
        let mut source = Source::new(text);
        read_all(&mut source);
        source.commit_all().unwrap();
        assert!(source.buffered().is_empty());
        source.reset();
        source.rewind(text.len()).unwrap();
        assert!(source.get_next_char().is_none());
        assert_eq!(
            (source.position(), source.committed()),
            (text.len(), text.len())
        );
    }
}

#[test]
fn consumer_can_commit_the_shorter_oneof_result_and_replay_all_lookahead() {
    let grammar = Grammar::new();
    let mut source = Source::new("abx");
    let mut matcher = OneOfMatcher::new(
        &grammar,
        vec![
            grammar::Node::Terminal("a".into()),
            grammar::Node::Group(vec![
                grammar::Node::Terminal("a".into()),
                grammar::Node::Terminal("b".into()),
                grammar::Node::Terminal("c".into()),
            ]),
        ],
    );

    for _ in 0..2 {
        let token = cst::Node::Char(source.get_next_char().unwrap());
        assert_eq!(
            matcher.matches(&token),
            MatchResult::MATCH | MatchResult::PENDING
        );
    }
    let token = cst::Node::Char(source.get_next_char().unwrap());
    assert!(matcher.matches(&token).is(MatchResult::MATCH));
    assert!(matcher.is_unique_match());
    assert_eq!(matcher.bound(), Some((2, 3)));

    let result = matcher.node().unwrap();
    let (_, end) = node_bound(result.last().unwrap());
    assert_eq!(end, 1);
    source.commit(end).unwrap();
    assert_eq!(buffered_text(&source), "bx");
    let b = source.get_next_char().unwrap();
    let x = source.get_next_char().unwrap();
    assert_eq!((b.value, b.start, b.end), ('b', 1, 2));
    assert_eq!((x.value, x.start, x.end), ('x', 2, 3));
    assert!(source.get_next_char().is_none());
}
