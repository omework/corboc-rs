# 100 — Full hex build with flow-driven memory planning

Compared `56bdb2e2eb` with the [Stage 96 planner](../stages/96-flow-memory-state.md).
The unchanged client, hex codec and Result module went through the normal
build pipeline. Both binaries exited with **42**. Their SHA-256 digests
match. The [measurement data](100-flow-memory.json) includes
the input and executable digests, host, per-stage call counts, inclusive
times and self times in nanoseconds.

| Inclusive wall time in seconds | Before | After |
| --- | ---: | ---: |
| Complete compilation | 41.1964 | 39.1216 |
| Package graph | 0.0004 | 0.0011 |
| Source loading | 19.0388 | 20.8135 |
| ↳ CST construction | 19.0239 | 20.7986 |
| ↳ AST construction | 0.0013 | 0.0014 |
| Program | 0.0015 | 0.0016 |
| Symbols | 0.0038 | 0.0041 |
| Types | 0.0545 | 0.0589 |
| Ownership | 2.5381 | 2.7539 |
| Memory planning | 14.0409 | 9.4867 |
| ↳ Ownership consumer preparation | 5.2700 | — |
| ↳ Lifetime projection | 3.4622 | — |
| ↳ Flow walk and mutations | — | 5.0815 |
| ↳ Placement | — | 0.7282 |
| ↳ Linking storage | — | 0.0044 |
| ↳ Bounded addresses | — | 3.6716 |
| Constants | 0.0038 | 0.0042 |
| Backend IR | 0.0056 | 0.0062 |
| C++ emission | 0.0012 | 0.0013 |
| Native compilation and link | 5.4979 | 5.9803 |

Memory planning took **32.4% less time** and the full build took
**5.0% less time** in these samples. Each column represents one
serial build on the same host, outside the test runs. Treat the difference
as an observation for this workload. The Rust compiler build and execution
of the generated program are outside the timer.

Indented rows are included in the parent time. A dash means that timer
was absent. The old planner measured only its preparation and projection
passes separately. The new walk resolves operands and records lifetime
membership as it applies each instruction. Placement still resolves
cross-body dependencies after the walk. Comparing the complete memory
stage accounts for both the removed passes and the work retained there.

## Reproduction

Use the [same staged fixture and build commands](99-memory-planning.md#reproduce-the-final-measurement)
in each checkout. Use Cargo's dev compiler and the default native profile
on the same machine. Let other builds and tests finish first. Pass the
contents of each timings.log to `parse_timings` in the
[stage timer](80-time-hex-stages.py). Compare its grouped `inclusive_ns`
for compilation and memory. Check that the generated binary returns 42
and neither former preparation timer appears in the new log.
