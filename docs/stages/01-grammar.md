# 01 — Grammar preparation

Implementation: [grammar.rs](../../src/grammar.rs).
Language grammar: [corbo.ebnf](../../src/corbo.ebnf).

## Interface and lifetime

`grammar::Parser::new(source: &str)` owns a copy of the EBNF text.
`parse(&mut self) -> Result<(), grammar::Error>` populates its public `grammar`
field. The resulting `Grammar` is moved into the source-language parser.

Grammar parsing is setup work. AST construction and symbol resolution do not
receive or consult this grammar.

## Data representation

`Production` contains a name and a `Vec<grammar::Node>`. `grammar::Node` models
terminals, production references, groups, alternatives, optionals, repetitions,
exceptions, empty expressions and special sequences.

Structural EBNF parentheses produce a group. A quoted `"("` is a terminal;
these have different representations and matching behavior.

`Grammar` partitions productions as follows, in this classification order:

| Field | Classification |
| --- | --- |
| `chars` | Exactly one terminal containing one Unicode scalar value |
| `syntaxical` | Remaining productions whose name is entirely lowercase |
| `identifiers` | Remaining productions with exactly one terminal child |
| `assembled` | Remaining productions |

`syntaxical` is the current public field spelling. The `identifiers` partition
means fixed terminal words, such as keywords; it is not the set of user-defined
identifier spellings recognized by productions such as `NAME`.

`Grammar::get(name)` searches all four partitions. Duplicate production names
are rejected when productions are added.

## Candidate index

```rust
pub enum Term {
    Terminal(String),
    ProductionName(String),
    Empty,
}
```

`Grammar::index` maps a starting `Term` to a set of candidate production names.
For example, `Term::Terminal("+".into())` locates productions that directly
start with that terminal; `Term::ProductionName("NAME".into())` locates
productions starting with an already-recognized `NAME` node.

This is a candidate index, not proof that a complete production matches. Its
keys retain production references rather than expanding every reference into
terminal characters. Consumers and parser prediction complete recognition.

`Grammar::resolvable` records productions containing starting forms that need
matching beyond a direct index key, including special sequences, legacy
sequences and exceptions. Tree-consumer initialization includes these candidates.

`starting_terms` handles optional/repeated prefixes and selected nullable group
forms. It is an implementation-specific starting-term calculation, not a
general FIRST/FOLLOW analysis or proof that the grammar is unambiguous.

## Normalization and matcher boundary

Sequences and alternatives are represented by `Group` and `OneOf` nodes. At the
matcher factory boundary, a production's children must be empty or contain one
root grammar expression. A group represents a multi-element sequence.

The grammar representation also retains legacy variants such as `Sequence` and
punctuation nodes. Representability in `grammar::Node` does not mean the CST
matcher factory supports that variant. Parser preflight checks reachable matcher
definitions separately; see [Matchers](05-matchers.md).

## Errors and limits

The grammar parser currently reports `grammar::Error::Malformed`, without a
structured source span. Its internal text cursor is a UTF-8 byte cursor; this is
separate from the character offsets used for Corbo source locations.

Production ordering is not a general ambiguity-resolution rule. A grammar that
admits two distinct complete CSTs can still fail later with `ParseError::Ambiguous`.

## Tests

Grammar parsing, normalization, classification and index tests live in
[grammar.rs](../../src/grammar.rs).

```sh
cargo test grammar::
```

## Type layout constant expressions

`T::SIZE` and `T::ALIGN` reuse named `reference_expression` paths. Primary
expressions now use that single path alternative instead of also offering
constant/variant alternatives for the same spelling. Those productions remain
available in their dedicated grammar contexts. Restricted constant arithmetic
uses REMOTE_CONST for both Self and other qualified owners.

Added productions support sequence/tuple types, partial selections and explicitly
specialized generated future types as operands:

```ebnf
LAYOUT_PROPERTY = "SIZE" | "ALIGN";
COMPOUND_LAYOUT_TYPE = SEQUENCE_TYPE | SPECIALIZED_FUTURE_LAYOUT_TYPE
    | LEFT_PARENT, TYPE, COMMA, TYPE, { COMMA, TYPE }, RIGHT_PARENT;
type_layout_expression = ( COMPOUND_LAYOUT_TYPE | PARTIAL_TYPE ),
    DOUBLE_COLON, LAYOUT_PROPERTY;
```

Both `primary_expression` and `const_numeric_operand` accept the new expression.
See [Stage 50](50-type-layout-constants.md) for type/name resolution and numeric
publication; the parser does not resolve a type or compute a size.

## Reserved boolean words

`true` and `false` are reserved literal words, alongside the reserved constructor
word `new`. `RESERVED_NAME` is excluded at identifier uses; `NAME` retains its
lexical spelling production. This avoids duplicate name/literal CSTs while
preserving identifiers such as `true_value` and `falseValue`. The parser continues
to assemble productions through its existing character, word and tree stages.
