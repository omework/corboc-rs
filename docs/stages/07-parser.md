# 07 — Parser orchestration and complete CST

Implementation: [parser.rs](../../src/cst/consumer/parser.rs), re-exported from
`cst::consumer`.

## Public interface

```rust
pub fn new(grammar: Grammar, source: &mut Source) -> Parser<'_>;
pub fn parse(&mut self) -> Result<cst::Node, ParseError>;
pub fn parse_production(&mut self, root: &str) -> Result<cst::Node, ParseError>;
```

The parser owns the grammar and borrows mutable source state. `parse()` requests
`source_file`; `parse_production` selects another root. Both require a complete
match of the remaining input. They do not return the first valid prefix.

## Execution sequence

1. Traverse productions reachable from the requested root and validate matcher
   construction, including nested alternatives.
2. Read the remaining source with comment skipping temporarily disabled.
3. Classify whitespace/comments as trivia outside quotes. Preserve all original
   characters, and disable word recognition inside quoted content.
4. Seed raw character edges, named character views and exact word views.
5. Predict required named productions and schedule matching branches until the
   work queue is exhausted.
6. Select a unique complete root satisfying lexical maximality constraints.
7. Flatten selected primitive/word wrappers, attach trivia and commit input.

The implementation buffers the remaining input before matching. Its consumer
interfaces are incremental, but a public parse call is not a bounded-memory,
incrementally publishing file parser.

## Shared recognition state

`Input` owns original characters, significant characters, per-position word
enablement and trivia. `Stages` maintains:

| Structure | Purpose |
| --- | --- |
| `edges` | Completed CST nodes with significant-input start/end positions and an ambiguity flag |
| `by_start` | Completed edges beginning at a position |
| `waiting` | Branches waiting for more input at a position |
| `work` | Branch/edge pairs still to consume |
| `predicted` | Already-requested production/position pairs |
| `consumed` | Already-consumed production/start/input-edge combinations |

An edge's positions index significant input; its CST node retains absolute
source bounds. A branch owns a single-production tree consumer and matcher
snapshots, its original start/current position and consumed edge IDs.

Raw nodes and completed lower-stage interpretations coexist. A higher production
can choose the appropriate already-built interpretation. No single greedy word
or character-class choice determines the whole parse.

Nullable productions can create zero-width named tree edges. Prediction and
consumption deduplication, plus same-bound recursive-cycle checks, prevent
unbounded rescheduling of equivalent constructions.

Pending branches receive named tree edges only when their matchers expect that
production. Completed prefixes are published independently, so unrelated trees
are not needed as lookahead. Feeding them previously produced a combinatorial
number of duplicate continuations for partial parameters followed by another
parameter. Primitive Char/Word inputs retain terminal/predicate matching.
Expected names include reachable following group elements and the next repeated
occurrence when the current occurrence can finish through a nullable suffix.
This preserves token replay and alternatives without dropping valid chained
component expressions. An ambiguous completed alternative does not prevent
scheduling the next required element.

## Lexical boundaries and ambiguity

Primitive character productions and selected character-composed lexical
productions are identified from the grammar. Contiguous lexical productions
cannot bridge trivia gaps. Maximal completed spans are selected for the same
production and starting location, while differently named interpretations remain
available for surrounding syntax to distinguish.

More than one distinct complete root, or an ambiguity flag carried into that
root, produces `ParseError::Ambiguous`. The AST builder does not choose between
such CSTs. Source order of alternative definitions is not a priority rule.

## Output representation

The owned [CST API](../../src/cst/mod.rs) exposes `production_name()`, `span()`,
`children()` and `token_value()`. `token_value()` is available only for primitive
`Char`/`Word` nodes. A production such as `NAME` may still be a tree; its name
does not guarantee a particular enum variant.

Trivia is retained in trees named `__trivia`, identified by `is_trivia()`.
Quoted whitespace and `//` remain literal content, not trivia. Tree children are
shared through `Arc<Vec<Node>>`; parser edits use copy-on-write. Retaining a CST
tree in the AST therefore does not duplicate its whole subtree.

## Failure and source transaction

| Error | Meaning |
| --- | --- |
| `MissingProduction` | Requested/referenced production is absent |
| `UnsupportedProduction` | A reachable definition cannot construct its matcher |
| `UnexpectedInput { start, end }` | No complete root; reports furthest input or EOF |
| `Ambiguous { production, start, end }` | Multiple complete interpretations remain |
| `Source` | Source rewind/commit failed |

On successful parsing, the entire accepted remaining range is committed. A
matching error rewinds to the original logical start and keeps input buffered.
Preflight errors occur before source reading.

## Current limits and tests

Regression tests parse full multi-parameter headers with partial types, repeated
occurrences with optional suffixes, and chained component operands. Reserved
words, nullable lookahead, genuine root ambiguity and recursive productions
remain covered. There is currently no public parse budget or timeout.

Alternative preservation and fixed-sequence membership checks can be expensive;
the implementation makes no linear-time guarantee for arbitrary EBNF grammars.

[parser_tests.rs](../../src/cst/consumer/parser_tests.rs) covers integration,
trivia, ambiguity, source transactions and nullability.
[expression_tests.rs](../../src/cst/consumer/expression_tests.rs) covers expression
precedence and access factoring.

```sh
cargo test cst::consumer::parser_tests
cargo test cst::consumer::expression_tests
```


Exact grammar terminals containing quotes (such as '"linux"' in a target
condition) continue through the existing word consumer from their opening quote.
No new words are seeded inside literal/native content. This preserves opaque
strings while allowing full-source conditional sections, rather than relying on
hand-built condition ASTs. Parser regressions cover both cases.

Constant paths containing underscores use the existing reference expression chain.
Its root/qualified segments admit a disjoint UNDERSCORED_CONST_NAME lexical
class; names already recognized as STRUCT_NAME keep that representation. This avoids duplicate CSTs
for uppercase names while allowing FileMode::READ_ONLY in ordinary expressions,
not only in constant declarations. AST and semantic name resolution are shared.

Nonlexical branches apply Matcher::accepts_primitive to raw character/word inputs.
This mirrors expected_productions filtering for named tree inputs: a completed
nullable prefix does not consume unrelated lookahead. Groups and repetitions also
predict primitive inputs reachable after nullable elements. Lexical stopping and
maximal-token rules remain unchanged. The longer generic-header and complete IPv4
source regressions are described in [Stage 69](69-parser-growth-blocker.md).
