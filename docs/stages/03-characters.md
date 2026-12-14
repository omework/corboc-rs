# 03 — Character recognition

Implementation: `CharConsumer` in [consumer.rs](../../src/cst/consumer.rs).
Integration: `Stages::seed` in [parser.rs](../../src/cst/consumer/parser.rs).

## Contract

Input is `cst::Node::Char`. Output is the same character value and location with
a production name corresponding to a single-character terminal definition.
The consumer borrows `Grammar`; its constructor is internal to the CST module.
The supported public source-to-CST entry point is `cst::consumer::Parser`.

Recognition performs the following operations:

1. Construct `Term::Terminal(character.value.to_string())`.
2. Look up candidates in `Grammar::index`.
3. Keep only candidates present in `Grammar::chars`.
4. Clone the input character metadata and assign each matching production name.

It does not scan all character productions or interpret a higher production's
grammar recursively. A nonempty production name indicates a recognized view;
there is no separate `is_production` flag.

## Alternatives and lifecycle

One source character may have several named views. Candidate names are sorted
for deterministic iteration. `get()` returns the first view for the standalone
consumer contract; the parser seeds all internally retained alternatives.
That first view is not a global ambiguity-resolution decision.

| Situation | `consume` result |
| --- | --- |
| At least one character production matches | `Complete` |
| No terminal index entry exists | `Rejected` |
| Index candidates contain no character production | `Unmatched` |
| Input is not a character node | `Unmatched` |
| Consumer already holds a completed value | `Unmatched` |

`is_valid()` checks that the stored character has a production name.
`accumulated()` exposes the selected stored view. `reset()` clears both the
selected value and alternatives. `clone_box()` snapshots the consumer state.

## Parser integration detail

The parser preserves the raw character edge as well as named alternatives.
Its current word seeding feeds the original raw `Char` node to `WordConsumer`,
while independently registering the named character views. `WordConsumer`
accepts character nodes without requiring a production name.

An unmatched low-level view therefore does not, by itself, reject the complete
source. Higher grammar constructs can still accept the original primitive.

## Tests

Character-view integration is covered by
[parser_tests.rs](../../src/cst/consumer/parser_tests.rs), including
`handles_single_character_aliases_without_selecting_one_arbitrarily` and
`preserves_original_characters_when_a_keyword_prefix_is_part_of_a_name`.
