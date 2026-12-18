# 05 — Grammar matchers

Implementation: `Matcher`, `MatchResult`, matcher implementations and private
factory functions in [consumer.rs](../../src/cst/consumer.rs).

## Interface and ownership

The central methods are:

```rust
fn matches(&mut self, token: &cst::Node) -> MatchResult;
fn node(&mut self) -> Option<Vec<cst::Node>>;
fn bound(&self) -> Option<(usize, usize)>;
fn is_unique_match(&self) -> bool;
fn matches_all(&self, tokens: &[cst::Node]) -> Option<bool>;
```

Matchers own their candidate state and accumulated CST fragments. Structural
matchers borrow the immutable grammar. `node()` is mutable because finalization
can discard incomplete candidates or settle optional/repeated boundaries.

`Some(vec![])` is a valid empty match. `None` means no unique complete
construction can be returned. Neither result should be inferred by testing
whether an internal result vector is empty.

`bound()` reports the last checked token's start and exclusive end, including a
failed check. It is not necessarily the accepted output boundary.

## Flag semantics

`MatchResult` is a bit set with `NONE = 0`, `MATCH = 1`, `PENDING = 2`, and
`UNMATCH = 4`.

| Check | Meaning |
| --- | --- |
| `result.is(MATCH)` | Exactly the `MATCH` flag is present |
| `result.contains(MATCH)` | A complete possibility exists, possibly alongside pending alternatives |
| `result.is(MATCH \| PENDING)` | A complete prefix and a possible continuation coexist |
| `is_unique_match()` | The matcher can select one complete construction |

`MATCH` alone is not a general uniqueness guarantee: a `OneOfMatcher` can retain
several complete alternatives. Callers must also consider `is_unique_match()`
or the result of `node()`.

Completed candidates are retained and are not fed additional tokens. Pending
candidates continue independently. Failed candidates are removed before an
alternative's aggregate result is calculated.

## Primitive matchers

| Matcher | Accepted input |
| --- | --- |
| `ProductionNameMatcher` | Any CST node whose production name equals the expected name |
| `TerminalMatcher` | A `Char` or `Word` whose value equals the complete terminal text |
| `SpecialSequenceMatcher` | One `Char` satisfying a registered predicate |

Production-name matching does not reinterpret a recognized node's contents.
Terminal matching does not concatenate tree children or progressively match a
multi-character terminal against several `Char` nodes; the word stage supplies
the corresponding `Word` view.

Supported special-sequence descriptions, after trimming, are `U+000A`,
`U+000D`, `U+005C`, and `any unicode character`. Other descriptions cause matcher
construction to fail. A word/tree containing one character is not automatically
accepted by a special-sequence predicate.

## Structural matchers

### OneOf

Each arm has its own matcher and CST construction. Arms are not assumed to be
exclusive. One completed arm can remain alongside pending arms. Finalization
asks the arms for their complete nodes, drops incomplete arms, and succeeds only
when a single complete candidate remains. Multiple complete arms remain ambiguous.

### Group

A group represents an ordered sequence. Each active path contains a cursor,
current child matcher, accumulated result, original pending nodes and a count of
checked input. Branching can create several independent paths.

When a child completes, the group advances its cursor and transfers the child's
accepted nodes into the group result. Nodes beyond the accepted end remain
pending and are offered to the next child.

For `"a", ["b"], "c"`, input `a c` must offer `c` to the optional, obtain an empty
optional result, and then offer that same `c` to the final terminal. Completing
the optional must not discard the lookahead token.

### Optional

The factory supplies the matcher for the optional's inner grammar node. A first
failed check can mean the optional is absent. Once an inner occurrence has
started, an incomplete result cannot be replaced with an empty success.
Finalization may recover the unique complete arm of an inner alternative whose
other arms are still pending.

### Repeated

The matcher retains complete occurrences and attempts the next occurrence from
its beginning. Failure of that attempt terminates at the last complete prefix;
the unaccepted suffix remains available to the containing group.

A repetition can report `MATCH | PENDING`: it can stop now or continue. Nullable
bodies must not cause endless zero-width repetition. Exhaustive continuation
branches marked as requiring extension must make progress before they can close.

### Except

For `included - excluded`, first construct the included result. Then check
whether the excluded matcher recognizes exactly the original accepted input
sequence, excluding lookahead. Reject the included result if it does.

Excluded CST ambiguity does not matter to language membership. `matches_all`
checks recognition of a fixed whole sequence without selecting its CST or
changing streaming state. `None` means that check is unsupported, and exclusion
validation rejects it. A limited character-view fallback handles character
aliases; arbitrary parsed trees remain opaque.

## Forking, prediction and supported definitions

`clone_box()` snapshots matching state. `fork()` exposes independent branches
when a surrounding group/parser must preserve alternatives.
`enable_alternatives()` enables nullable stop/continue paths for exhaustive
parser use. `expected_productions()` advertises names the current state can
accept next; it schedules construction without rebuilding those productions.
Group prediction includes following elements reachable through a complete child
alternative, even when other alternatives remain pending. Repetition prediction
also includes a fresh occurrence when the current occurrence can finish through
an optional suffix. The parser uses these names to filter unrelated named trees;
therefore they must describe continuation as well as the current child. Primitive
terminal/predicate input remains available separately.

The private factory recursively validates definitions, including branches that
matching might not reach. Optional/repeated nodes must contain exactly one
inner expression. Exception sides contain at most one root expression each.
An empty factor becomes an empty group. Legacy `Sequence` and standalone
punctuation variants have no matcher implementation.

## Tests

The [consumer test modules](../../src/cst/consumer) include dedicated suites for
`optional`, `repeated`, `except`, `special_sequence`, `replay`, `continuation`,
`clone`, `construction`, and `node` finalization behavior.

```sh
cargo test cst::consumer::matcher_tests
cargo test cst::consumer::replay_tests
```
