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

1. Validate definitions reachable from the selected root. Compile their
   [recursive transition network](97-transition-network.md) and word prefixes.
   The package driver shares this immutable parser across all files.
2. Read the remaining source with comment skipping temporarily disabled.
3. Classify whitespace and comments outside quotes as trivia. Preserve
   original characters, quoted content and opaque native bodies.
4. Seed raw character and word edges and named interpretations.
5. Start the root rule at position zero. Follow compiled transitions,
   waking callers by requested production and position.
6. Select a unique complete CST after maximal lexical matches.
7. Flatten selected primitive and word wrappers, attach trivia and commit.

The parser buffers the remaining input. Significant positions index this
buffer. Each CST node retains its absolute location in the original source.
The API commits the file as one transaction.

## Shared recognition state

| Structure | Purpose |
|---|---|
| `Network` | Immutable rule entries, transitions, predicates, exclusion checks and accepting states |
| `edges` | Existing nodes and their exclusive end positions |
| `raw` | Character and word alternatives available at each position |
| `calls` | Prediction status, callers and completed edges per rule and start |
| `paths`, `marks` | Shared child sequences and nested factor boundaries |
| `seen`, `accepted` | Deduplication of graph items and distinct completions |
| `lexical`, `longest`, `work` | Primitive and lexical closure, maximal tokens and pending syntax |

A continuation records the caller's destination and its child sequence.
No matcher snapshot is required to resume it. A named zero-width edge
can satisfy a required factor. Repetition takes another iteration only
after input progress. A tree cannot wrap the same production recursively
over the same span. A recursive call over a larger span remains valid.

## Lexical boundaries and ambiguity

Primitive character productions and selected character-composed lexical
productions are identified from the grammar. Contiguous lexical productions
cannot bridge trivia gaps. Maximal completed spans are selected for the same
production and starting location, while differently named interpretations remain
available for surrounding syntax to distinguish.

More than one distinct complete root produces `ParseError::Ambiguous`. The AST builder does not choose between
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
| `UnsupportedProduction` | A reachable definition contains an unsupported factor |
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

Primitive transitions use literal lookup and the saved special-sequence
predicates. The earlier scheduling issue and its regressions are recorded
in [Stage 69](69-parser-growth-blocker.md). See
[Stage 97](97-transition-network.md) for the current algorithm and profile.
