# 97 — Parsing with a recursive transition network

The grammar determines which symbols a parser position can accept. Compile
the reachable definitions once, before reading source, and retain every
continuation of each named call. Each file has its own positions, pending
calls, completed edges and CST. The package shares the immutable definitions
and the word prefix table.

A call waits for a particular production at a particular input position.
Completion resumes only those callers, including callers that registered
before the callee was predicted. A later caller can consume previously
completed edges. A recursive call joins the same entry in that table.
An accepting state can still have outgoing transitions. Keep every distinct
child sequence until the requested root covers the remaining input.

## Compiling the grammar

[The builder](../../src/cst/consumer/network.rs) assigns a local rule ID
to each reachable name. It validates the same normalized grammar factors
as the standalone matchers. Unreachable invalid definitions do not block
an independent root. Missing and unsupported productions are diagnosed
before reading input. Grammar and graph remain immutable for the build.
The standalone parser compiles the root selected by each public invocation.

| Grammar construct | Graph operation |
|---|---|
| Sequence or group | Connect each factor to the next |
| Choice | Branch from a common entry to a common exit |
| Optional | Add a path to the exit without consuming input |
| Repetition | Use a private loop head, a bypass and a back edge requiring progress |
| Named production | Suspend at the destination and request the callee at this position |
| Literal | Look up the spelling of a raw character or word in this state's terminal table |
| Special sequence | Apply a compiled character predicate or accept a native body edge |
| Exception | Mark the beginning, recognize the included factor and check the complete marked sequence against the exclusion |

The builder follows ordinary zero-width paths in advance. A state can
therefore accept the current prefix and have outgoing transitions. A
factor boundary that needs the current cursor remains explicit. For
example, in `({A} | B), C`, a loop back to the choice entry would permit
`A B C`. The private loop head can only start another A or continue to C.

## How a caller resumes

Consider this small grammar.

```ebnf
A = "a";
B = "b";
C = "c";
leaf = A;
left = leaf, B;
right = leaf, C;
source_file = left | right;
```

On input `ac`, both callers request `leaf` at zero. The first request
starts recognition. The second shares that invocation. Completing
`leaf` at one gives both callers the same child edge. They resume at
different graph states. Only the right caller has a continuation for C
at one. If the leaf completed first, registering a caller also checks
the existing completions. A lookup never scans callers waiting for
unrelated names at the same offset.

[The parser](../../src/cst/consumer/parser.rs) keeps these identities
separate across work items.

- The rule, starting position and current state describe the active
  production and the transitions it can take.
- The current position determines where the next input must start.
- A path ID identifies the ordered list of completed child edges.
  Extending it adds one link shared by every branch with that prefix.
- A mark ID preserves a stack of nested repetition and exclusion
  boundaries. Exiting a factor restores the enclosing mark.

A call is predicted once per rule and position. An item is processed once
per complete identity. Two paths that differ in a named child remain
distinct even at an identical input position. Two graph routes that
produce exactly the same ordered children share one completion. This
avoids hashing a complete nested CST to deduplicate each step.

## Termination and source fidelity

A repeated nullable expression can always stop. Returning to the loop
head requires progress in significant input. A required named empty
factor can still produce a zero-width child. A same-span recursive
wrapper cannot contain itself. Recursion over smaller child spans is
allowed, including a left-recursive rule resumed by an existing base
case. The work queue keeps continuations independent of the Rust call
stack. Highly ambiguous grammars can still produce many distinct trees.

Raw characters, keyword prefixes, aliases and character classes remain
available concurrently. The grammar's contiguous lexical definitions
depend only on primitive views. Drain those transitions before releasing
the longest candidates per lexical name and start. Equal-length choices
keep their different CSTs. Source gaps stop contiguous matching. Quoted
text and opaque native bodies retain their existing handling. Trivia is
attached by binary search over ordered source offsets after selection.

The root must be unique and span all significant input. The original
offsets, line and column are retained. The parser commits only on success
and rewinds failed input. Normal AST construction and later stages use
the same CST API as before.

## Verification

- `cargo test --lib -- cst::consumer::parser::network_tests` inspects
  optional paths, alternative entries and recursive return destinations.
- `cargo test --lib -- cst::consumer::parser_tests` covers the source
  transaction, ambiguity, aliases, trivia, exclusions, nullable loops,
  recursion and reuse after failure.
- `cargo test --test packages -- hex_candidate` checks a single network
  build before three file parses and executes the native output.

The [full hex measurement](../measurements/101-transition-network.md)
records the separate graph and CST timings and the source corpus comparison.
