# 107 — Direct ownership lookups on the full hex client

[Stage 102](../stages/102-ownership-exit-indexes.md) indexes owners,
restitution relationships and selection parents as scope state changes.
The baseline is `f74c4f2`, the compiler used for
[measurement 106](106-direct-resolution.md). We reran that binary
alongside the changed compiler. The previous 2.757 s is a historical
reference. Percentages below use the new paired runs.

## Normal pipeline

Median of three ordinary native builds per compiler. Each pair ran the
baseline first, then the changed compiler. The ownership time includes
index updates. The main body is part of ownership and ownership is part
of compilation. Each row has its own median.

| Stage | Before (s) | After (s) | Change |
| --- | ---: | ---: | ---: |
| Ownership validation | 2.757 | 1.458 | -47.1% |
| Main body | 2.443 | 1.194 | -51.1% |
| Full native build | 13.719 | 12.424 | -9.4% |

## Inside ownership

Three additional pairs used temporary copies with nested timers and visit
counters. Each timer pauses its parent. Self times below exclude timed
children. The two relationship timers cover survivor rebasing and the
last check for dangling targets. Extra probes cost time, especially when
visiting large numbers of bindings. Use the ordinary runs for the net gain.

| Work | Before (ms) | After (ms) | Change |
| --- | ---: | ---: | ---: |
| Find ready ending positions | 683.612 | 246.721 | -63.9% |
| Rebase and check restitution links | 506.787 | 29.126 | -94.3% |
| Prune ending selections | 301.938 | 3.966 | -98.7% |
| Merge child outputs | 145.427 | 34.413 | -76.3% |
| Drive finalization | 317.651 | 329.531 | +3.7% |
| Record observations and witnesses | 322.667 | 324.254 | +0.5% |
| Begin instructions | 194.411 | 199.965 | +2.9% |

| Visits per detailed build | Before | After |
| --- | ---: | ---: |
| Labels examined for ending positions | 31,214 | 929 |
| Readiness checks | 448 | 448 |
| Relationship queries | 714 | 714 |
| Regions sent through guarded relationship evaluation | 40,527 | 447 |
| Ending selections | 127 | 127 |
| Labels examined for those selections | 17,006 | 10 |

Region visits count calls into guarded relationship evaluation during
rebasing and dangling checks. Index maintenance and consistency checks
on changed roots are separate work. The selection counter measures
lexical cleanup only. A selection can still reach scope exit after its
temporary projection was already discarded.

The four targeted operations together fell from 1,637.8 to 314.2 ms
(median of the sums). The largest remaining measured costs are driving
finalization and recording observations and witnesses. Finalization took
11.9 ms more in these samples. These measurements do not isolate the
cost of updating each index from other work inside those operations.

## Reproduction and verification

Use Cargo dev builds on macOS arm64 with the
[full hex fixture](../reproducers/std-hex/README.md) in fresh directories.
Run the following command for each compiler with detailed address timing
disabled. Execute the result, check the exit code and compare SHA-256.

```sh
CORBO_TIMINGS=1 CORBO_ADDRESS_TIMINGS=0 "$compiler" build "$dir/client.crb" \
  --stdlib-dir "$dir/stdlib" -o "$dir/hex" 2>"$dir/timings.log"
```

[Raw observations](107-ownership-exits.json) include input and compiler
hashes, all ordinary stage times, separate probe timings and visit counts.
The normal compiler emits stage timings. Only the measurement copies had
the internal probes. These measurements cover one workload and include
normal host and native toolchain variance.

All twelve builds recorded 4,756 observations including 2,459 in main.
All executables returned 42 and had the same SHA-256 as measurement 106.
Before profiling, `cargo test --no-fail-fast -- --test-threads=8` passed
1,912 tests including all 145 backend tests.
