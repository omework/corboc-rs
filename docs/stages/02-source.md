# 02 — Source reading, buffering and locations

Implementation: `Source` and `SourceError` in
[consumer.rs](../../src/cst/consumer.rs), and
[source::Span](../../src/source.rs).

## Input and output

`Source::new(text: &str)` owns the complete text as a `String`. Its logical
character stream emits owned `cst::Char` values through
`get_next_char(&mut self) -> Option<cst::Char>`.

Each emitted character carries its value, an initially empty production name,
absolute `start`/`end` offsets and line/column metadata. Source reading performs
no grammar-production classification.

The implementation maintains both a UTF-8 byte cursor for accessing the string
and a character cursor for public bounds. Buffering does not turn the source
into a file-backed stream; the original string remains owned by `Source`.

## Cursor and buffer contract

| API | Meaning |
| --- | --- |
| `position()` | Absolute character offset of the next logical read |
| `committed()` | Earliest offset still eligible for replay |
| `buffered()` | Emitted characters retained in a `VecDeque` |
| `rewind(start)` | Reposition within the already-read, uncommitted range |
| `reset()` | Replay from the current committed boundary |
| `commit(end)` | Release buffered characters ending at or before `end`, then replay any lookahead after it |
| `commit_all()` | Commit through the current logical read position |

Reading after `rewind` first returns buffered values, preserving their original
metadata. It does not recalculate line/column positions.

`rewind` rejects positions before the commit boundary or beyond the physical
read cursor. `commit` rejects positions before the commit boundary or beyond
the current logical read position. These produce `BeforeCommit` and
`BeyondRead` respectively.

Consumers must commit the accepted construction boundary. A matcher's last
checked token can be lookahead that was rejected and must remain replayable.

## Comment handling

The standalone source reader starts with line-comment skipping enabled.
Consequently, its emitted character sequence can have gaps in absolute offsets.

The parser temporarily disables that behavior while collecting input. It needs
original characters to distinguish comments from quoted `//` text and to
preserve trivia in the CST. The parser restores the previous setting afterward.
This switch is internal; no public setter currently exists.

## Location representation

```rust
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub column: usize,
}
```

`end` is exclusive. Character offsets count Unicode scalar values, rather than
bytes or grapheme clusters. Ordinary character locations use one-based line and
column numbers. The current reader records an LF character after advancing its
line counter, so that LF node has the next line and column zero. Later stages
preserve this existing metadata; they do not repair it by rereading source.

`first.through(last)` preserves the first span's start, line and column and
replaces its end with `last.end`. It does not validate ordering or file identity.

## Tests

[source_tests.rs](../../src/cst/consumer/source_tests.rs) covers buffering,
rewinding, commit boundaries, lookahead and Unicode offsets.

```sh
cargo test cst::consumer::source_tests
```
