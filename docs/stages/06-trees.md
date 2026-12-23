# 06 — Tree construction

Implementation: `TreeConsumer`, `TreeCandidate` and `State` in
[consumer.rs](../../src/cst/consumer.rs).

## Input and output

`TreeConsumer` consumes existing CST nodes: primitive characters, words and
completed named production trees. Its matchers check production names and
literal values according to the grammar. It does not read `Source` or reparse
the source text inside completed trees.

Public constructors select the production partition:

```rust
TreeConsumer::new(&grammar); // grammar.assembled
TreeConsumer::with_productions(&grammar, &grammar.syntaxical);
```

Consumers implement `consume`, `is_valid`, `get`, `accumulated`, `reset` and
`clone_box`. `TreeConsumer` additionally exposes `finish()` for explicit
finalization without inventing an EOF token.

## Candidate initialization

On the first input node, candidate names come from:

1. `index[Term::ProductionName(node.production_name())]`, if named;
2. `index[Term::Terminal(value)]`, for primitive character/word values;
3. `Grammar::resolvable`.

Candidates are filtered by the selected production partition, sorted by name,
and instantiated using the matcher factory. An unsupported candidate definition
rejects initialization; it is not silently discarded to manufacture uniqueness.

Each candidate retains a production name, matcher, match result and optional
completed CST. Closed candidates keep their trees and stop consuming lookahead.

## Consumer states

| State | Tree-consumer meaning |
| --- | --- |
| `Unmatched` | No construction started from the offered input |
| `Pending` | At least one candidate still requires resolution |
| `Complete` | Exactly one closed, nonempty construction is available |
| `Rejected` | A started construction failed, a definition is unsupported, or closed alternatives cannot become unique |
| `Consumed` | Shared consumer state; not a normal tree-consumer result |

`get()` yields the selected tree only after completion. `accumulated()` contains
original input examined by the stage, including unaccepted lookahead; it is not
an accepted-token count.

## CST construction and finalization

`make_tree` uses the selected production name, accepted matcher nodes, the first
child's start/line/column, and the last child's end. It requires a nonempty
fragment. The parser emits nullable named trees at an accepting graph state.

`finish()` finalizes independent matcher branches and collects complete trees.
One unique completed candidate succeeds; multiple closed constructions reject.
It neither reads nor commits source input. Resetting clears all candidate and
accumulation state while retaining the grammar/partition configuration.

## Full-file parsing

The [transition network](97-transition-network.md) reuses the same
`make_tree` constructor. It stores alternatives as paths of child edge
IDs and resolves ambiguity at the complete root. The standalone
`TreeConsumer` keeps its own unique-result policy.

## Tests

[tree_tests.rs](../../src/cst/consumer/tree_tests.rs) covers production selection,
locations, EOF, ambiguity, reset, invalid definitions and reusable results.

```sh
cargo test cst::consumer::tree_tests
```
