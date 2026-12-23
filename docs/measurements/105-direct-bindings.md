# 105 — Direct binding lookups on the full hex client

On the unchanged full hex fixture, median address construction fell
51.4% from 4.230 s to 2.056 s. Memory planning fell
38.2% and the entire native build fell 12.9%. All six generated
executables matched the baseline SHA-256 and returned 42.

## Ordinary builds

Each column reports the median of three Cargo dev compiler builds on
macOS arm64 with stage timing enabled and detailed address counters off.
The baseline is [measurement 104](104-address-coverage.md). These are
separate runs on the same input. A negative change means less time.
Nested stages are included in the parent and each median is independent.
Small differences elsewhere can reflect run-to-run variation.

| Stage | Before (s) | After (s) | Change (s) |
| --- | ---: | ---: | ---: |
| `compilation` | 18.069729 | 15.746804 | -2.322925 |
| `package_graph` | 0.000237 | 0.000234 | -0.000003 |
| `source_loading` | 0.186762 | 0.183957 | -0.002805 |
| `grammar` | 0.004230 | 0.004301 | +0.000070 |
| `grammar.network` | 0.003918 | 0.003924 | +0.000007 |
| `source_read` | 0.000150 | 0.000136 | -0.000014 |
| `cst` | 0.175248 | 0.172548 | -0.002700 |
| `ast` | 0.001163 | 0.001145 | -0.000018 |
| `program` | 0.001204 | 0.001203 | -0.000001 |
| `symbols` | 0.004042 | 0.003999 | -0.000044 |
| `types` | 0.059370 | 0.058347 | -0.001023 |
| `ownership` | 2.821228 | 2.760262 | -0.060966 |
| `ownership.lowering` | 0.006734 | 0.006783 | +0.000048 |
| `memory` | 5.694928 | 3.518319 | -2.176608 |
| `memory.flow` | 1.466024 | 1.452485 | -0.013539 |
| `memory.placement` | 0.735681 | 0.732354 | -0.003327 |
| `memory.linking` | 0.004222 | 0.004105 | -0.000117 |
| `memory.addresses` | 4.230180 | 2.056215 | -2.173965 |
| `constants` | 0.004182 | 0.004139 | -0.000044 |
| `backend_ir` | 2.897391 | 3.234347 | +0.336956 |
| `cpp_emission` | 0.001286 | 0.001265 | -0.000021 |
| `native` | 6.294646 | 5.961319 | -0.333326 |

The largest observed increase was backend IR, up 0.337 s. The stage
timers do not establish its cause. Native compilation and linking were
0.333 s faster. The overall median includes both changes. These samples
describe one fixture and host.

## Detailed builds

Each ordinary run was followed by a run with address counters enabled.
Use the ordinary runs above for pipeline comparisons.

| Address timer (s) | Pair 1 | Pair 2 | Pair 3 | Median |
| --- | ---: | ---: | ---: | ---: |
| Ordinary | 2.06903 | 2.05621 | 2.05351 | 2.05621 |
| Detailed | 2.04770 | 2.05232 | 2.04775 | 2.04775 |

Across 1,607 evaluated states, 8,716 of 14,990 candidate slot
lookups reused a current answer (58.1%). The remaining 6,274 resolved the
guarded roots once per slot. This includes empty answers. Resolving
descendants no longer repeats 6,585 root queries. Reusing the exact
root's storage eliminated 5,287 separate symbol storage queries.
Component storage queries fell from 20,624 to 8,632. The planner
still published 9,792 region visits, the same count as the baseline.

[Stage 100](../stages/100-direct-bindings.md) describes the index and its
invalidation rules. `Geometry` now includes symbol and region publication.
The hit timer counts accesses. Its duration cannot measure the work avoided.
Self time excludes nested phases. Percentages use the detailed outer median.

| Phase | Calls | Inclusive ms | Self ms | Self share |
| --- | ---: | ---: | ---: | ---: |
| Reservations | 12 | 0.018 | 0.018 | 0.00% |
| Values | 12 | 0.325 | 0.325 | 0.02% |
| Dependencies | 12 | 0.005 | 0.005 | 0.00% |
| Bounds | 12 | 0.007 | 0.007 | 0.00% |
| Coverage | 12 | 2047.052 | 4.041 | 0.20% |
| Geometry | 1,607 | 2026.105 | 340.570 | 16.63% |
| SlotScan | 16,597 | 59.165 | 59.165 | 2.89% |
| BindingIndex | 12 | 16.930 | 16.930 | 0.83% |
| BindingHits | 8,716 | 0.219 | 0.219 | 0.01% |
| Roots | 6,274 | 330.075 | 330.075 | 16.12% |
| Descendants | 6,274 | 530.518 | 65.693 | 3.21% |
| RepeatedRoots | 0 | 0.000 | 0.000 | 0.00% |
| ComponentStorage | 8,632 | 464.994 | 464.994 | 22.71% |
| Active | 5,565 | 123.653 | 123.653 | 6.04% |
| Initialized | 5,503 | 117.448 | 117.448 | 5.74% |
| Pieces | 5,431 | 72.972 | 57.030 | 2.79% |
| SequenceBounds | 1,684 | 15.942 | 15.942 | 0.78% |
| Holes | 1,736 | 191.839 | 30.120 | 1.47% |
| HoleAvailability | 4,055 | 132.917 | 132.917 | 6.49% |
| HoleMembership | 4,055 | 28.839 | 28.839 | 1.41% |
| Symbols | 1,988 | 231.075 | 24.221 | 1.18% |
| SymbolAvailability | 1,988 | 206.873 | 206.873 | 10.10% |
| SymbolStorage | 0 | 0.000 | 0.000 | 0.00% |
| Regions | 9,792 | 29.422 | 29.422 | 1.44% |

The largest remaining individual address query is component storage
at 465 ms of self time across 8,632 calls. Resolving roots on misses
accounts for 330 ms. Geometry's 341 ms of self time includes cursor work
and publication outside the individually timed queries.

## Reproduction and verification

Follow the [paired build instructions](104-address-coverage.md#reproduction)
with the same fixture in a fresh directory for each build. The suite
finished before measurement began. The [raw observations](105-direct-bindings.json)
include the compiler hash, input hashes, inclusive and self timings,
instrumented counts, native hashes and exit codes. The baseline revision
in that file is the parent of the working tree measured here.

`cargo test --no-fail-fast -- --test-threads=8` passed 1,904 tests.
The focused coverage tests exercise forward and backward jumps, disjoint
regions, masking, restitution, frozen indices and absent locations. Unit
test builds compare each reused answer with fresh guarded resolution.
