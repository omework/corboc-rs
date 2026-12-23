# Deduplicated parent queries — implementation and full hex comparison

## Change and preserved evidence

`Pass::add_lifetime_point` now collects runtime observation IDs without querying
parents. `Pass::collect` sorts/deduplicates those IDs, then runs the existing
`GuardedStorage::parents(point)` query once per unique retained point during this
collection. The parent map is fully built before its first consumer.

The exact same before/after instruction, intermediate action/settlement, exit and
suspension/destruction observations contribute. The runtime-observation filter,
query guards and parent/component relationships are unchanged. Different points
are not merged because they share facts, a source site or a scope. No ownership
proof, construction/return/cleanup/cancellation witness, budget, placement rule,
reservation, initialized bound or restitution relationship is removed.

For immutable observations, the parent union over all occurrences equals the
union over unique IDs: repeated set insertion contributes no additional evidence.
The change avoids recomputation; it does not cache instruction snapshots, rewrite
saved ownership resources or change later point-specific lifetime queries.

[The exact production patch](85-parent-query-change.diff) was reconstructed and
checked against the baseline source SHA-256. Only `src/memory/planner.rs` and its
regression-test file differ between the two recorded compiler source manifests.

## Verification

- **149 memory unit tests pass**, including the three focused lifetime tests.
  Two new source-driven regressions compare the complete retained point set and
  parent union against a finite oracle running the old repeated-query calculation.
  They exercise reversed/repeated references, conditional enum payloads, nested
  and zero-sized components, calls, exits and async cancellation points. They also
  check that coordinate gathering leaves the parent map empty until collection.
- Native cleanup/retention/forwarding/restitution and suspended-parent cancellation
  tests both pass through the normal source-to-native pipeline.
- The unchanged full hex package builds and actually exits **42**. Its native
  binary SHA-256 is identical to the baseline:
  `5a08fde2e391ad51d16c5bfe8476367f73e2090003dfe850b2061ac0594a39a8`.
- All **192 timing spans** close and every stage/callee timer call count matches
  the baseline. The collector rechecks compiler/source and fixture hashes after
  completion. No test is ignored and no analysis/resource guard is changed.

[Commands, results and full verification logs](85-parent-query-verification.json).
The focused three tests are included in the 149-test suite, not additional tests
that should be added to that count.

## Full-client timings

| Stage | Before (seconds) | After (seconds) |
| --- | ---: | ---: |
| Source loading / CST / AST | 19.812888 | 20.441373 |
| Symbols | 0.003885 | 0.004212 |
| Type analysis | 0.056284 | 0.058939 |
| Ownership validation | 103.862621 | 106.235465 |
| Memory planning | 203.613969 | 198.519206 |
| Constant evaluation | 0.004104 | 0.004178 |
| Executable backend IR | 0.027791 | 0.027085 |
| C++ emission | 0.001071 | 0.001163 |
| Native compile/link | 6.157907 | 6.101709 |
| Complete compilation | 333.559354 | 331.412892 |

Memory planning falls by **5.094763 s (2.50%)** in this observation. Complete
compilation falls by **2.146462 s (0.64%)**. Ownership, which this change does not
alter, rises by **2.372844 s (2.28%)**. The complete command, including setup and
teardown outside the root compilation timer, changes from **334.025535 s** to
**331.824319 s**. Peak RSS changes from **259.02 MiB** to **256.98 MiB**.

This is a **modest observed difference**, not a demonstrated repeatable speedup.
One diagnostic pair cannot separate a small timing change from normal variance.
The redundant query removal and exact evidence equivalence are established by
code/test checks; the timings do not establish that it solves overall latency.
The full workload still spends approximately 198.5 seconds in memory planning.

## Method and remaining measured hotspot

Both runs use the same frozen full hex client/module/Result hashes, debug Rust
compiler profile, normal release native profile, host and tool versions. No
other compiler/test job runs alongside either measurement. Each build includes
two external five-second stack samples with a requested 1 ms interval: one late
in ownership and one approximately 14 seconds into memory. Sampling perturbation
is included. No smaller client, native hex replacement or ownership shortcut is
used. Four existing SDK-related native compile/link attempts remain in both logs.

The baseline window catches `Pass::collect` / `add_lifetime_point` / guarded parent
queries. At the similar offset in the new run, all 4,027 sampled main-thread stacks
share the `Pass::run` result-slot search and `co_live` path. Its descendants include
`coexist_with_scopes`, storage-condition queries and guard-conjunction checking.
This identifies another placement-query hotspot to investigate; it does not assign
that five-second window's proportions to the whole memory stage. No additional
optimization to that path is implemented here.

The producer remains **dependency-first with initial state functions**. The
unfinished main-first contract-only cutover is not being presented as complete.
Unrelated language/API questions remain in the deferred discussion document.

## Artifacts

- [Baseline profile](84-full-hex-profile.md) and [raw timings](84-full-hex-current-stage-times.json)
- [After timings and source/compiler provenance](85-full-hex-deduplicated-stage-times.json)
- [After timing/resource-stat log](85-full-hex-deduplicated-stage-times.stderr.log)
- [Machine-readable comparison](85-parent-query-comparison.json)
- [After sample commands and active-stage coordinates](85-full-hex-samples.json)
- [After ownership sampled stacks](85-full-hex-ownership.demangled.txt)
- [After memory sampled stacks](85-full-hex-memory.demangled.txt)

Reproduce the build measurement with the already built debug compiler:

```sh
python3 docs/measurements/80-time-hex-stages.py \
  --output docs/measurements/85-full-hex-deduplicated-stage-times.json
```

The saved sampling metadata records the actual separate `/usr/bin/sample`
commands; invoking the collector alone does not reproduce those observers.
