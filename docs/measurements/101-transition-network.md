# 101 — Recursive transition network on the full hex client

The [Stage 97 parser](../stages/97-transition-network.md) took a median
of **177.13 ms** for graph construction and all three CSTs.
The previous measurement took 20.799 s for CSTs,
including its per-file setup. That gives a **117.4×** ratio on this
fixture. The median full build took **18.457 s**,
a **52.8%** reduction against the previous sample.

| Wall time in seconds | Before | Run 1 | Run 2 | Run 3 |
|---|---:|---:|---:|---:|
| Complete compilation | 39.121637 | 18.471152 | 18.457191 | 18.431194 |
| Source loading | 20.813472 | 0.192028 | 0.184654 | 0.183682 |
| ↳ EBNF grammar | 0.010086 | 0.006245 | 0.004347 | 0.004282 |
| ↳ Network and word table | — | 0.005297 | 0.003892 | 0.003883 |
| ↳ CST construction | 20.798629 | 0.177151 | 0.173238 | 0.172268 |
| ↳ AST construction | 0.001413 | 0.001103 | 0.001103 | 0.001102 |
| Network plus CST | 20.798629 | 0.182448 | 0.177129 | 0.176151 |
| Program | 0.001614 | 0.001195 | 0.001175 | 0.001211 |
| Symbols | 0.004120 | 0.004019 | 0.004019 | 0.004026 |
| Types | 0.058855 | 0.058922 | 0.058768 | 0.058121 |
| Ownership | 2.753888 | 2.744702 | 2.744324 | 2.747551 |
| Memory planning | 9.486701 | 9.459991 | 9.446009 | 9.444152 |
| Constants | 0.004219 | 0.004205 | 0.004214 | 0.004177 |
| Backend IR | 0.006209 | 0.006092 | 0.006086 | 0.006154 |
| C++ emission | 0.001293 | 0.001246 | 0.001235 | 0.001249 |
| Native compilation and link | 5.980301 | 5.988538 | 5.996457 | 5.970655 |

The baseline is the [previous full build](100-flow-memory.md) on
`cb0f25c653`. The three new builds ran serially on the same
host after the test suites finished. All four executables returned 42.
Their SHA-256 digests match. The input hashes, compiler hashes,
stage counts, inclusive times and self times are in the
[measurement data](101-transition-network.json).

Indented rows are already included in source loading. Network plus CST
is a comparison subtotal. The EBNF grammar timer is separate in both
versions. The earlier parser had no dedicated network timer. The new
`grammar.network` span includes preflight, graph compilation and word
table setup once. Each `cst` span includes input classification, seeding,
recognition, root selection and trivia attachment. Compiler construction
and execution of the generated program are outside the build timer.

This compares a single archived baseline with three new builds of one
workload. Changes outside parsing include normal timing variation.
The ratio measures this implementation as a whole, including shared
child paths, indexed dispatch and trivia lookup.

## CST comparison

A separate local harness ran the public Parser on all 14 installed std
sources and 17 Corbo reproducers in the repository. For each file it
compared the bytes of Rust's compact Debug output for the whole
`Result<cst::Node, ParseError>` before and after the change. The 30
successful CSTs matched, including locations, tree names and trivia.
Both parsers reported the same ambiguity for
[empty-closure.crb](../reproducers/ast-mutations/empty-closure.crb).
The data file records source and result hashes for each file.
The output format is only used for this comparison.

## Reproduction

Use the [staged build commands](99-memory-planning.md#reproduce-the-final-measurement)
with the dev compiler, normal native build settings and a fresh output
directory per run. Keep the complete client, codec and Result source
unchanged. Parse each timing log with `parse_timings` from the
[stage timer](80-time-hex-stages.py). Sum the grouped inclusive
nanoseconds for `grammar.network` and `cst` in each build before taking
the median. Check one network construction, three file parses and
native exit status 42.
