# Full hex — current pipeline profile

## Result and provenance

The unchanged full hex client completes the ordinary source-to-native pipeline.
Compilation takes **333.559354 s**; the complete command takes
**334.025535 s**, with peak RSS **259.02 MiB**.
The generated binary actually exits **42**, after the fixture's assertions.
Its SHA-256 matches the historical full-client binary:
`5a08fde2e391ad51d16c5bfe8476367f73e2090003dfe850b2061ac0594a39a8`.

This is the current **dependency-first** producer, with initial validated state
functions and provisional return annotations. Main-first level scheduling and
contract-only caller enforcement are not enabled in the production driver.
This profile does not claim that cutover is complete.

Measured on macOS-27.3-arm64-arm-64bit-Mach-O, with rustc 1.100.1 (20ddd0171 2026-11-25), using the debug Rust compiler and
normal release native profile. The collector checks the original client, hex,
isolated-client and Result fixture hashes, and compiler/source hashes before and
after the run. No compiler/test runs concurrently. No algorithm optimization was
applied during this measurement. No stage-dump writing was requested in this run.

Two external five-second stack samples were taken, one during ownership and one
during memory planning. The timings include any sampling perturbation. This is a
diagnostic observation, not an unsampled benchmark or an isolated before/after
speedup claim. Several compiler changes separate it from the historical Stage 80
measurements; those files remain unchanged.

```sh
python3 docs/measurements/80-time-hex-stages.py \
  --output docs/measurements/84-full-hex-current-stage-times.json
```

The raw JSON records the exact command, description, tool versions, source hashes
and all 192 balanced timing spans. It also retains all four existing SDK-related
native compile/link attempts; native time includes those attempts.

## Stage durations

| Stage | Wall seconds | Compilation share |
| --- | ---: | ---: |
| Source loading, parser/CST and AST | 19.812888 | 5.940% |
| Symbol resolution | 0.003885 | 0.001% |
| Type analysis | 0.056284 | 0.017% |
| Ownership validation | 103.862621 | 31.138% |
| Memory planning | 203.613969 | 61.043% |
| Constant evaluation | 0.004104 | 0.001% |
| Executable backend IR | 0.027791 | 0.008% |
| C++ emission | 0.001071 | 0.000% |
| Native compilation and linking | 6.157907 | 1.846% |
| Complete compilation | 333.559354 | 100% |

Minor orchestration, package setup and Program construction account for the
remaining time. Source loading contains 19.798635 s of CST parsing. Symbol/type,
constant and executable-IR stages are individually below 0.06 s in this workload.
Ownership and memory planning together account for
**92.18%** of compilation.

## Ownership: what the timers establish

- Contract/body evaluation: **103.840333 s** of the **103.862621 s** ownership stage.
- The standalone `main` entry including nested calls: **102.518428 s**.
- Saved callee graph traversal: 37 invocations, **68.293312 s exclusive time**.
- Initial state-function application: 41 invocations, **5.812195 s exclusive time**.
- Remaining body-evaluator exclusive time: **29.696700 s**.
- Return-contract conformance: **0.002425 s**; finalizer discharge:
  **0.011998 s**; final publication: **0.000049 s**.

Nested inclusive durations overlap. In particular, summing every call-graph
inclusive duration would double-count nested work. The three exclusive evaluator
categories above partition the saved body-evaluation spans, not native execution.
The labels `ownership.round.1` through `.12` are the current dependency-group
iterations; they do not mean twelve full sweeps over every callable. The current
acyclic entries are checked once, unlike the historical two-global-round run.

The ownership sample was inside `main` and its nested call graphs. It shows work
in conditional fact selection/binding, guard operations, map/set hashing and
allocation/copying. It does not assign a whole-stage percentage to each of those
operations. The clear measured cost remains repeated graph application in caller
contexts, rather than final publication or return-annotation checking.

## Memory: sampled hotspot and concrete redundant work

During the five-second memory sample, the main thread has 4,049 sampled stacks.
One large `Pass::collect` subtree contains 3,086 of them, including 3,056 under
`add_lifetime_point`. The expensive descendants include
`GuardedStorage::parents`, guard compatibility/conjunction queries, position-map
lookups and temporary set allocation/hashing. These are counts in this window,
not percentages attributed to the complete 203.613969-second stage.

Inspection of the sampled call path identifies redundant query work:

1. `Pass::collect` adds before/after instruction points, every intermediate
   resource point, exits and suspension/destruction points.
2. Each `add_lifetime_point` immediately scans guarded storage to collect parents.
3. Only afterwards does the planner sort and deduplicate the lifetime point IDs.

Thus an immutable observation mentioned in several lists triggers the same
parent query repeatedly. The final point set is already deduplicated; the
expensive parent-query work is not. `parents(point)` scans structural columns and
checks compatible child/parent guards, so repeating it is substantial work.

A first optimization candidate is to query parents once per unique retained
observation, after the existing point deduplication. Preserve all original action
and intermediate coordinates, exact guard compatibility, parent relationships,
zero-sized identities and lifetime/construction evidence. This candidate has
**not been implemented or timed** in this profiling task. Its expected benefit
must be established by tests and another serial unchanged full-client run.
It requires no language change or new ownership rule.

## Artifacts and deferred questions

- [Machine-readable timing/provenance](84-full-hex-current-stage-times.json)
- [Complete timing and resource-stat log](84-full-hex-current-stage-times.stderr.log)
- [Sampling commands and active-stage coordinates](84-full-hex-samples.json)
- [Ownership sampled stacks, demangled](84-full-hex-ownership.demangled.txt)
- [Memory sampled stacks, demangled](84-full-hex-memory.demangled.txt)
- [Deferred design questions](../design/deferred-contract-questions.md)

Further language/API questions are recorded for later discussion. They do not
block this completed profile or justify changing the measured client.
