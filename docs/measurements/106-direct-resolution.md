# 106 — Direct component storage and compiler lookups on the full hex client

Median component storage resolution took **186.502 ms** for 8,632 queries,
down from 464.994 ms (59.9% less time). Every detailed address
counter recorded the same number of calls as [measurement 105](105-direct-bindings.md).
All six executables returned 42 and matched the baseline SHA-256.

The full build took **13.640 s**, down 13.4% from 15.747 s. The largest
changes were in backend IR generation (1.099 s less) and memory planning
(0.914 s less). Ownership validation stayed near 2.76 s. Within address
construction the largest remaining self times were geometry work outside
the named queries (323 ms) and guarded root resolution (289 ms).

## Ordinary builds

Each column reports the median of three builds with the Cargo dev compiler
on macOS arm64, stage timing enabled and detailed address counters off.
The change is after minus before. Child stages overlap their parent. Each
median is independent. The baseline uses the same source hashes and host
architecture. These samples cover one workload and include toolchain noise.

| Stage | Before (s) | After (s) | Change (s) |
| --- | ---: | ---: | ---: |
| `compilation` | 15.746804 | 13.640099 | -2.106705 |
| `package_graph` | 0.000234 | 0.000264 | +0.000031 |
| `source_loading` | 0.183957 | 0.187206 | +0.003250 |
| `grammar` | 0.004301 | 0.004284 | -0.000017 |
| `grammar.network` | 0.003924 | 0.003909 | -0.000015 |
| `source_read` | 0.000136 | 0.000140 | +0.000004 |
| `cst` | 0.172548 | 0.175517 | +0.002969 |
| `ast` | 0.001145 | 0.001112 | -0.000033 |
| `program` | 0.001203 | 0.001443 | +0.000240 |
| `symbols` | 0.003999 | 0.003229 | -0.000769 |
| `types` | 0.058347 | 0.049924 | -0.008423 |
| `ownership` | 2.760262 | 2.757168 | -0.003095 |
| `ownership.lowering` | 0.006783 | 0.006838 | +0.000056 |
| `memory` | 3.518319 | 2.604478 | -0.913842 |
| `memory.flow` | 1.452485 | 1.301786 | -0.150699 |
| `memory.placement` | 0.732354 | 0.697080 | -0.035274 |
| `memory.linking` | 0.004105 | 0.004068 | -0.000038 |
| `memory.addresses` | 2.056215 | 1.296237 | -0.759978 |
| `constants` | 0.004139 | 0.000402 | -0.003736 |
| `backend_ir` | 3.234347 | 2.135461 | -1.098886 |
| `cpp_emission` | 0.001265 | 0.001348 | +0.000084 |
| `native` | 5.961319 | 5.895208 | -0.066112 |

The three new total times were 13.785, 13.640, 13.624 s. Native
compilation and linking took 5.951, 5.883, 5.895 s respectively.
Subtracting the native timer **within each run** gives a median through C++
emission of 9.790 s before and 7.757 s after. This
comparison includes the cost of building the indexes. Stage timings cannot
isolate the contribution of any one index to the total.

## Detailed builds

Each ordinary run was followed by a build with detailed address counters.

| Address timer (s) | Pair 1 | Pair 2 | Pair 3 | Median |
| --- | ---: | ---: | ---: | ---: |
| Ordinary | 1.31716 | 1.29621 | 1.29624 | 1.29624 |
| Detailed | 1.31954 | 1.31721 | 1.31110 | 1.31721 |

The planner evaluated 1,607 states, reused 8,716 current slot answers,
resolved the remaining 6,274 root sets and published 9,792 region
visits per build. A component query includes selecting the storage value,
checking presence and filtering alternatives by guard. Its timer covers
all of that work. [Stage 101](../stages/101-direct-resolution.md) describes
the exact keys and when a mutation requires a new answer.

| Query | Calls per build | Before (ms) | After (ms) | Change (ms) |
| --- | ---: | ---: | ---: | ---: |
| `Roots` | 6,274 | 330.075 | 288.973 | -41.102 |
| `ComponentStorage` | 8,632 | 464.994 | 186.502 | -278.492 |
| `Active` | 5,565 | 123.653 | 49.965 | -73.688 |
| `Initialized` | 5,503 | 117.448 | 39.802 | -77.646 |
| `SequenceBounds` | 1,684 | 15.942 | 9.152 | -6.790 |
| `HoleAvailability` | 4,055 | 132.917 | 52.057 | -80.860 |
| `SymbolAvailability` | 1,988 | 206.873 | 76.102 | -130.771 |
| `Regions` | 9,792 | 29.422 | 29.293 | -0.129 |

Self time excludes nested phases. Percentages use the median detailed
`memory.addresses` time. Small differences from 100% reflect independent
medians, timer overhead and rounding.

| Phase | Calls | Inclusive ms | Self ms | Self share |
| --- | ---: | ---: | ---: | ---: |
| Reservations | 12 | 0.019 | 0.019 | 0.00% |
| Values | 12 | 0.335 | 0.335 | 0.03% |
| Dependencies | 12 | 0.006 | 0.006 | 0.00% |
| Bounds | 12 | 0.007 | 0.007 | 0.00% |
| Coverage | 12 | 1316.386 | 4.025 | 0.31% |
| Geometry | 1,607 | 1300.049 | 323.048 | 24.53% |
| SlotScan | 16,597 | 58.288 | 58.288 | 4.43% |
| BindingIndex | 12 | 12.557 | 12.557 | 0.95% |
| BindingHits | 8,716 | 0.224 | 0.224 | 0.02% |
| Roots | 6,274 | 288.973 | 288.973 | 21.94% |
| Descendants | 6,274 | 252.394 | 65.724 | 4.99% |
| RepeatedRoots | 0 | 0.000 | 0.000 | 0.00% |
| ComponentStorage | 8,632 | 186.502 | 186.502 | 14.16% |
| Active | 5,565 | 49.965 | 49.965 | 3.79% |
| Initialized | 5,503 | 39.802 | 39.802 | 3.02% |
| Pieces | 5,431 | 57.306 | 48.154 | 3.66% |
| SequenceBounds | 1,684 | 9.152 | 9.152 | 0.69% |
| Holes | 1,736 | 100.667 | 30.169 | 2.29% |
| HoleAvailability | 4,055 | 52.057 | 52.057 | 3.95% |
| HoleMembership | 4,055 | 18.367 | 18.367 | 1.39% |
| Symbols | 1,988 | 100.381 | 24.278 | 1.84% |
| SymbolAvailability | 1,988 | 76.102 | 76.102 | 5.78% |
| SymbolStorage | 0 | 0.000 | 0.000 | 0.00% |
| Regions | 9,792 | 29.293 | 29.293 | 2.22% |

## Reproduction and verification

Follow the [paired build instructions](104-address-coverage.md#reproduction)
in fresh directories using the unchanged full fixture. Run each executable
and compare its exit status and SHA-256 with the baseline. The [raw
observations](106-direct-resolution.json) include the parent revision,
compiler hash, fixture hashes, nested timings, counters and native results.

`cargo test --no-fail-fast -- --test-threads=8` passed 1,908 tests.
The suite completed before the six measured builds. Tests compare direct
and ordered resolution, including branch changes, cached misses, reverse
visits, placement candidates, scope overrides and predicate domains.
