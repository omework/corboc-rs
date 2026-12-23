# Full hex — profiling parallel ownership validation

## Scope and result

The user asked to stay focused on profiling parallel ownership validation and
park the parameter-annotation detour. The current production body checker now
runs independent acyclic bodies in bounded workers over dependency frontiers.
It retains the existing body/contract semantics, saved graph application,
recursive certificates and finalizer checks. This is **dependency-first**, not
the unfinished main-first contract-only producer. No new Corbo syntax or
parameter post-state interpretation was introduced for this measurement.

Actual body concurrency reaches **4** with four workers, and **1** in the control.
Both unchanged full hex builds complete the normal pipeline and actually exit
**42**. Their compiler, collector, source and fixture hashes are identical; native
binary hashes also match each other and the historical full-client binary:
`5a08fde2e391ad51d16c5bfe8476367f73e2090003dfe850b2061ac0594a39a8`.

Ownership changes from **96.324118 s to 94.658002 s** (1.666116 s / **1.73%**
lower in this pair). Complete compilation changes from **329.823186 s to
328.764766 s** (1.058421 s / **0.32%** lower). This is a small observed difference,
not an established repeatable speedup or a resolution of ownership latency.

## Stage timings

| Stage | One worker (seconds) | Four workers (seconds) |
| --- | ---: | ---: |
| Source loading/CST/AST | 20.988486 | 20.939306 |
| Type analysis | 0.059396 | 0.058740 |
| Ownership validation | 96.324118 | 94.658002 |
| Memory planning | 206.438498 | 206.919316 |
| Constant evaluation | 0.004123 | 0.004139 |
| Executable backend IR | 0.027149 | 0.027193 |
| C++ emission | 0.001142 | 0.001160 |
| Native compilation/linking | 5.952970 | 6.133275 |
| Complete compilation | 329.823186 | 328.764766 |

Complete command elapsed time is 330.150335 / 328.772109 s.
Peak RSS is 260.52 / 262.75 MiB.
Symbols and minor orchestration are retained in the raw data. Both commands keep
the existing SDK-related native compile/link attempts.

## Actual frontier overlap

| Dependency frontier | Bodies | One-worker wall seconds | Four-worker wall seconds | Peak concurrent bodies, one/four |
| --- | ---: | ---: | ---: | ---: |
| 0 | 8 | 0.069542 | 0.053150 | 1 / 4 |
| 1 | 3 | 1.190017 | 0.943888 | 1 / 3 |
| 2 | 1 | 95.043915 | 93.640872 | 1 / 1 |

The first frontier contains independent leaves; the next contains four/encode/
decode; the last contains main. All frontiers finish before the next starts.
The timing intervals therefore verify real worker overlap, not just a configured
thread count or a parallel test harness.

The root ownership timer measures elapsed wall time. Child-worker durations
can overlap; parent self time subtracts their interval union. Summed worker
elapsed durations are not CPU time and must not be added as compiler wall time.
Each run retains 183 balanced spans and 12 local body checks. Normalizing the
worker-count suffix, all stage/callee timer call counts match, including **37**
saved callee-graph applications and **41** initial state-function applications.

## Why ownership is still slow

The largest body is main (declaration 130 in the frozen fixture):

| Body check | One worker | Four workers |
| --- | ---: | ---: |
| main, including nested work | 95.008535 s | 93.605953 s |
| Share of ownership stage | 98.63% | 98.89% |

Main's body runs alone in the final dependency frontier. The current checker still
applies general callee graphs in that caller context. Parallel validation of the
other bodies cannot split this shared evolving state or remove its repeated work.
Those graph timers also include ongoing proof recording; they are not pure CFG
dispatch costs. Earlier CPU samples identified guarded resource publication/query
work inside that evaluation, separately from the tiny final Program publication.

The other two frontier wall times improve by approximately **0.263 s** combined.
Most of the observed 1.666-second total ownership difference is a change in main's
single-worker duration (approximately 1.403 s), not overlap of independent bodies.
One diagnostic pair cannot attribute that variation to parallelism. With the
control's body durations, even perfect overlap of the leaf and middle-frontier
checks saves only roughly a quarter second. The remaining performance target is
work inside main: repeated callee application and guarded proof-recording queries.
No language annotation decision is needed merely to identify that target.

## Correctness and implementation boundary

The production worker pool uses the same evolving equation checker for one or
many workers, with private identity arenas/ledgers/guard domains. Semantic and
identity lookup prerequisites are immutable. Lookup metadata contains no allocator
or current ownership snapshot. All jobs join before stable-order identity/effect
publication. Recursive/cleanup components retain their existing sequential
fixed-point solver, original budgets and finalizer discharge. Saved construction,
return, call, cleanup/cancellation and lifetime witnesses remain in the shared
resources; there is no success fallback or dropped proof to obtain these timings.

All **1,526 library tests** pass. Focused one/four-worker checks compare actions,
call receipts and input effects and reject invalid bodies without publication.
Native cleanup/restitution and cancellation checks pass. The native timing test
retains real execution and persisted-output checks with the new frontier/body
labels. The unchanged full hex workload covers success/error/odd/empty and
unchanged-output assertions through actual native execution.

The main-first contract-only cutover is still separate incomplete work; these
measurements do not claim its completion. The previous parameter-field annotation
proposal is parked following the user's correction about retained values and
restituted elements. No new syntax or default was added.

## Reproduction and artifacts

Both runs use debug Rust compiler, default release native profile, on macOS-27.3-arm64-arm-64bit-Mach-O, with rustc 1.100.1 (20ddd0171 2026-11-25) and Apple clang version 17.0.0 (clang-1700.3.19.1).
They execute serially with no concurrent test/build or stack sampling. The same
compiler binary is used for both, and all source/compiler/collector/fixture hashes
are rechecked. This is one before/after pair, not a statistical benchmark. Comparing
to an older compiler also includes identity/scheduling changes and would not
isolate worker-count effects.

```sh
CORBO_OWNERSHIP_WORKERS=1 python3 docs/measurements/80-time-hex-stages.py \
  --output docs/measurements/88-full-hex-workers-1.json
CORBO_OWNERSHIP_WORKERS=4 python3 docs/measurements/80-time-hex-stages.py \
  --output docs/measurements/88-full-hex-workers-4.json
```

- [One-worker timing/provenance](88-full-hex-workers-1.json)
- [Four-worker timing/provenance](88-full-hex-workers-4.json)
- [One-worker raw log](88-full-hex-workers-1.stderr.log)
- [Four-worker raw log](88-full-hex-workers-4.stderr.log)
- [Machine-readable comparison](88-ownership-worker-comparison.json)
- [One-worker frontier summary](88-workers-1-summary.json)
- [Four-worker frontier summary](88-workers-4-summary.json)
- [Timing-summary utility](88-summarize-ownership-workers.py)
- [Verification commands and logs](88-production-parallel-verification.json)
