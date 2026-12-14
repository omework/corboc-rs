# 04 — Fixed terminal word recognition

Implementation: `WordConsumer` in [consumer.rs](../../src/cst/consumer.rs).
Its constructor is internal; parser integration uses cloned consumer states for
different starting positions.

## Input, output and retained state

The consumer accepts `cst::Node::Char`, retaining both the accumulated spelling
and the original character nodes. It recognizes fixed multi-character terminals
such as keywords and operators. General `NAME`, numeric and string-literal
productions are assembled by later grammar matchers.

The output is a `cst::Node::Word` with the original start location and accepted
end boundary. A word can have an empty production name when it represents a
literal terminal embedded in a larger grammar expression rather than a named
entry in `Grammar::identifiers`.

State includes the current word, original nodes, a last-complete checkpoint,
fixed-word and proper-prefix sets, and a `State` value. Clones share the immutable
word/prefix sets through `Rc`; each clone retains independent accumulated state.

## Prefix and checkpoint algorithm

Initialization walks terminal definitions in `identifiers`, `assembled` and
`syntaxical`, collecting terminal strings longer than one character and their
proper UTF-8-safe prefixes. This vocabulary comes from the grammar, rather than
a hardcoded list of breaking characters.

For each offered character, the consumer tests the extended spelling:

| Condition | Behavior |
| --- | --- |
| It is a proper prefix of a longer terminal | Accept the character and remain `Pending` |
| It is exact, with at most one matching named word | Record a checkpoint |
| It is exact and cannot extend, with a unique/unnamed interpretation | Finish with `Complete` |
| It is neither exact nor a prefix | Do not accept this character; finish at the checkpoint or return `Unmatched` |
| Exact named alternatives remain ambiguous and cannot extend | `Rejected` |

An exact prefix of a longer terminal can be both a saved checkpoint and a
pending current word. For example, recognition must distinguish a complete
short operator from its longer extension without losing either boundary.

## Finalization and replay

`finish()` selects the last unique complete checkpoint. It returns `Unmatched`
if no checkpoint exists, and preserves `Rejected` once reached.

`accumulated()` retains every character accepted into the attempted spelling,
including a prefix suffix beyond the selected checkpoint. The character that
first failed the prefix test is not appended. The caller must replay the
unaccepted suffix and separately offered lookahead after the accepted end.

`get()` yields a word only after `Complete`. `reset()` clears spelling, original
nodes, checkpoint and status while retaining the shared vocabulary sets.

The initial/reset state is `Consumed`; ordinary successful accumulation returns
`Pending` or `Complete`. `Consumed` does not itself expose a completed word.

## Quoted literals and limitations

The parser disables word recognition inside quoted content. Raw character nodes
remain available to string/character literal productions. Failure to find a word
does not imply that the input is a string literal or a valid identifier.

The parser also exposes exact terminal alternatives directly from active word
states, preserving ambiguity that a standalone word consumer cannot select.
See [Parser](07-parser.md).

## Tests

[word_tests.rs](../../src/cst/consumer/word_tests.rs) covers prefixes, checkpoints,
named/unnamed terminals, Unicode and replay. Snapshot independence is covered in
[clone_tests.rs](../../src/cst/consumer/clone_tests.rs).

```sh
cargo test cst::consumer::word_tests
```
