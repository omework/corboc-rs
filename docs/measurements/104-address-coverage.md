# 104 — Where the full hex client spends address construction time

The physical address table takes less than **0.4 ms** across all 12
bodies. The compiler spends **4.288 s** building access coverage. For
each point it determines which parts of each value are available through
each variable, including the holes left by temporary acquisitions.

The largest single query is finding component storage. It ran 20,624
times for 1.009 s. Resolving the current root took 0.685 s and repeating
that lookup during descendant enumeration took another 0.336 s.
Together these three account for about 47% of the detailed timer.

## Paired builds

All times below are seconds on macOS arm64. Each pair used the same compiler
and input files. No tests were running during these builds.

| Address timer | Pair 1 | Pair 2 | Pair 3 | Median |
|---|---:|---:|---:|---:|
| Ordinary | 4.26408 | 4.22367 | 4.23018 | 4.23018 |
| Detailed | 4.25473 | 4.28918 | 4.29321 | 4.28918 |

The median with detailed counters was 59 ms higher (1.4%). The direction
varied between pairs. Treat this difference as an observation that includes
run-to-run noise. Use the ordinary build for pipeline comparisons. Its
median memory planning time was 5.695 s and median full compilation was
18.070 s. [Measurement 103](103-independent-memory-flow.md) is the
previous baseline.

## How to read the profile

The outer timer covers the whole program. Each of the 12 concrete bodies
gets a table of bounded addresses. The first four rows below time that
table's reservations, value bindings, dependencies and containment checks.
The remainder concerns which parts of each value can be accessed through
each slot at each execution location.

- `Coverage` includes the visit index, `Geometry`, `Symbols` and `Regions`.
  Its self time includes bookkeeping across visits.
- `Geometry` runs once per evaluated state. `SlotScan` counts iterator
  advances including the final empty result for each state. `Roots` resolves
  the candidate slots. Some have no owned position at this location.
- `Descendants` includes `RepeatedRoots` and `ComponentStorage`. These count
  calls, including queries returning no matching storage. `Active` and
  `Initialized` test which components can contribute physical coverage.
- `Pieces` includes `SequenceBounds`. `Holes` includes `HoleMembership` and
  `HoleAvailability`. These retain the selection conditions that exclude
  masked elements and intervals.
- `Symbols` includes the availability and storage queries that map a source
  name to a usable address. `Regions` maps pieces through ABI layouts and
  records the corresponding bounded ranges.

The table reports independent medians in milliseconds. Use self time for
additive comparisons. Each share uses the median outer timer as denominator.
Timer overhead, setup and publication are included in the outer timer.

| Phase | Calls | Inclusive ms | Self ms | Self share |
|---|---:|---:|---:|---:|
| Reservations | 12 | 0.021 | 0.021 | 0.00% |
| Values | 12 | 0.352 | 0.352 | 0.01% |
| Dependencies | 12 | 0.006 | 0.006 | 0.00% |
| Bounds | 12 | 0.008 | 0.008 | 0.00% |
| Coverage | 12 | 4288.259 | 11.861 | 0.28% |
| Geometry | 1,607 | 3615.719 | 261.749 | 6.10% |
| SlotScan | 16,597 | 66.080 | 66.080 | 1.54% |
| Roots | 14,990 | 684.702 | 684.702 | 15.96% |
| Descendants | 6,585 | 1479.369 | 133.878 | 3.12% |
| RepeatedRoots | 6,585 | 336.116 | 336.116 | 7.84% |
| ComponentStorage | 20,624 | 1008.863 | 1008.863 | 23.52% |
| Active | 13,163 | 238.867 | 238.867 | 5.57% |
| Initialized | 13,045 | 235.991 | 235.991 | 5.50% |
| Pieces | 12,973 | 178.276 | 148.655 | 3.47% |
| SequenceBounds | 4,066 | 29.621 | 29.621 | 0.69% |
| Holes | 4,158 | 468.201 | 93.800 | 2.19% |
| HoleAvailability | 10,213 | 305.690 | 305.690 | 7.13% |
| HoleMembership | 10,213 | 68.712 | 68.712 | 1.60% |
| Symbols | 5,287 | 627.489 | 97.529 | 2.27% |
| SymbolAvailability | 5,287 | 461.090 | 461.090 | 10.75% |
| SymbolStorage | 5,287 | 68.870 | 68.870 | 1.61% |
| Regions | 9,792 | 33.191 | 33.191 | 0.77% |

## What to investigate first

1. [Root resolution](../../src/ownership/guarded_coverage.rs) retrieves the
   guarded alternatives for a slot. For each owned alternative,
   [descendant enumeration](../../src/ownership/evolving/publication_queries.rs)
   repeats the same lookup. Reuse the already resolved set within that slot
   and visit. Keep each guard attached to its own root and component path.
   The repeated lookup time is an upper bound on the direct saving from
   removing that lookup alone.
2. Component storage is the largest individual query. Measure repeated
   keys and time the underlying field read, guard coalescing and compatibility
   checks before deciding whether an index or cache would help. The number
   of calls alone does not establish how many results can be shared.
3. Investigate availability checks for symbols and sequence holes together.
   A missing component, a masked component and an available sibling must
   remain distinguishable on each path.

No lookup or storage rule was changed for this measurement. The timing
breakdown describes the current cost. It cannot establish the historical
cause of the increase from measurement 102.

## Reproduction

Build the Cargo dev compiler and follow the
[full hex fixture setup](99-memory-planning.md#reproduce-the-final-measurement).
Run three pairs in fresh directories with ordinary stage timing enabled.
For the first build in each pair set `CORBO_ADDRESS_TIMINGS=0`. For the
second build use the following command.

```sh
CORBO_TIMINGS=1 CORBO_ADDRESS_TIMINGS=1 target/debug/corboc-rs build \
  "$dir/client.crb" --stdlib-dir "$dir/stdlib" -o "$dir/hex" 2>"$dir/timings.log"
grep '^corboc-address' "$dir/timings.log"
```

[The timing reference](../stages/54-package-driver.md#address-construction-detail)
describes the output columns. [Raw measurements](104-address-coverage.json)
contain the fixture hashes, compiler binary hash, normal stage timings,
detailed phase counts and native results. All six executables returned 42
and matched the SHA-256 from measurement 103. The profiling change passed
1,689 library, 27 evolving-state and 35 package tests. These include nested
accounting and byte-for-byte C++ comparison with instrumentation disabled
and enabled.
