# Full hex — local ownership state and direct field journal

One serial invocation of the ordinary build pipeline with the unchanged full hex fixture. Debug Rust compiler; same native profile and toolchain as measurement 89. No concurrent compiler/test jobs. No production ownership workers.

| Measurement | Before (89) | After (92) |
| --- | ---: | ---: |
| Ownership validation | 80.279 s | 23.697 s |
| Committed evolution recording (inside ownership) | 60.592 s | 1.352 s |
| Ordered witness recording (inside ownership) | 0.587 s | 0.584 s |
| Memory consumer preparation (inside memory) | 14.072 s | 90.271 s |
| Complete memory stage | 219.104 s | 777.109 s |
| Complete compilation | 326.253 s | 827.496 s |
| Native compilation/linking | 5.886 s | 5.855 s |

Peak RSS: 260.22 → 308.41 MiB.

All 43 body/finalizer diagnostic rows retain the same per-declaration observation counts: **18,098** total. The collector verified unchanged fixture/source/compiler hashes through the entire invocation and balanced timing spans. The actual generated native binary exited with **42**. Native SHA-256 matches the baseline: `5a08fde2e391ad51d16c5bfe8476367f73e2090003dfe850b2061ac0594a39a8`.

The producer remains sequential and dependency-first. This is not a main-first contract-only or parallel-body measurement. No analysis guard, proof requirement or fixture was reduced. The legacy derived publisher is test-only.

Measurements 90–92 are stopped diagnostic regressions, not completed native compilations. They exposed expensive repeated scope-overlay resolution, unbounded disposable answers and missing equal-value canonicalization. The final journal saves the committed current field directly, including explicit disappearance, with original namespace/declaration identities. Queries retain exact conditional stacks and guards.

**Ownership is faster; complete compilation is slower.** Memory consumer
preparation and physical lifetime queries regress with the saved read views.
PERF-007 remains open. The read-only [stack sample](93-memory-planning.sample.txt)
identifies repeated presence/initialization projection in physical lifetime
publication. One two-second OS stack sample and a process-resource observation
were taken during this long run; those diagnostics add some measurement overhead
and do not explain the hundreds of seconds of additional work.

These are paired observations, not a statistical repeatability or production-release compiler speed claim. Evolution time is included in ownership; consumer preparation is included in memory. Do not add these nested spans twice.

See [complete machine-readable timings](93-local-state-stage-times.json), [summary and all stage times](93-local-state-summary.json), [verification](93-local-state-verification.json), and [Stage 85](../stages/85-local-ownership-tracking.md).
