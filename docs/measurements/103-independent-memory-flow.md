# 103 — Full hex client after separating memory from semantic proofs

The [Stage 99 planner](../stages/99-independent-memory-flow.md) reads
execution flow, committed state and mutations. Relative to
[measurement 102](102-callable-memory-flow.md), median memory planning
fell from 8.470 s to 5.593 s, a 34.0% reduction. Median compilation fell
from 17.454 s to 17.287 s, a 1.0% change. Three runs are insufficient to
establish a repeatable overall speedup of that size.

## Where the time went

- Flow traversal excluding placement fell by 3.484 s. Physical placement
  and linking remained close to the previous measurements.
- Executable operand and cleanup preparation now runs in backend IR.
  Backend IR rose by 2.822 s. The previous timing included that work in
  memory planning. The two measurements use different stage boundaries.
- Building addresses and guarded coverage rose by 0.623 s. At 4.157 s it
  accounts for about 74% of memory time. The stage timer does not separate
  address construction from coverage or establish the cause of the increase.
- The median of each run's combined ownership, memory and backend IR time
  went from 11.221 s to 11.164 s, about 57 ms less. Native compilation and
  linking also varied between samples.

## Seconds per build

Each baseline is the median of the three runs in measurement 102. The
flow row excludes nested placement time. Other rows are inclusive.
Medians are calculated separately for each row.

| Stage | Baseline | Run 1 | Run 2 | Run 3 | Median | Change |
|---|---:|---:|---:|---:|---:|---:|
| compilation | 17.45414 | 17.53506 | 17.28739 | 17.24462 | 17.28739 | -1.0% |
| package_graph | 0.00022 | 0.00086 | 0.00018 | 0.00032 | 0.00032 | +46.1% |
| source_loading | 0.18404 | 0.20393 | 0.18606 | 0.18269 | 0.18606 | +1.1% |
| grammar | 0.00425 | 0.00993 | 0.00414 | 0.00441 | 0.00441 | +3.7% |
| cst | 0.17263 | 0.18446 | 0.17456 | 0.17103 | 0.17456 | +1.1% |
| ast | 0.00112 | 0.00123 | 0.00112 | 0.00108 | 0.00112 | -0.2% |
| program | 0.00120 | 0.00167 | 0.00135 | 0.00118 | 0.00135 | +12.3% |
| symbols | 0.00399 | 0.00422 | 0.00405 | 0.00394 | 0.00405 | +1.6% |
| types | 0.05837 | 0.06100 | 0.05852 | 0.05773 | 0.05852 | +0.3% |
| ownership | 2.74858 | 2.77534 | 2.74223 | 2.74083 | 2.74223 | -0.2% |
| memory | 8.46950 | 5.65028 | 5.59347 | 5.57303 | 5.59347 | -34.0% |
| memory.flow | 4.19919 | 0.71951 | 0.71568 | 0.71083 | 0.71568 | -83.0% |
| memory.placement | 0.72115 | 0.71784 | 0.71558 | 0.71148 | 0.71558 | -0.8% |
| memory.linking | 0.00405 | 0.00406 | 0.00402 | 0.00402 | 0.00402 | -0.7% |
| memory.addresses | 3.53404 | 4.20779 | 4.15725 | 4.14571 | 4.15725 | +17.6% |
| constants | 0.00415 | 0.00408 | 0.00415 | 0.00407 | 0.00408 | -1.6% |
| backend_ir | 0.00604 | 2.87440 | 2.82790 | 2.82331 | 2.82790 | +46691.8% |
| cpp_emission | 0.00124 | 0.00129 | 0.00125 | 0.00124 | 0.00125 | +0.7% |
| native | 5.97119 | 5.94750 | 5.85892 | 5.84646 | 5.85892 | -1.9% |

## Reproduction and verification

Follow the [full hex build commands](99-memory-planning.md#reproduce-the-final-measurement)
three times in fresh directories. This used the Cargo dev compiler on
macOS arm64 with the ordinary native build and `CORBO_TIMINGS=1`.
Compiler builds and test runs finished before measurement. The baseline
includes the Stage 98 working tree changes recorded in measurement 102.
The [raw results](103-independent-memory-flow.json) include source hashes,
per-stage counts and nanosecond timings. Input hashes matched the baseline.
Each executable returned 42 and had the same SHA-256 as the baseline.

```text
a91363f82d9b80b35a384234d214b7ee7553e2793a4d5f380ab467af14255ac1
```

The complete `cargo test --no-fail-fast -- --test-threads=8` run passed
1,688 library tests, 145 backend tests, 27 evolving-state tests, 35 package
tests, 3 runtime tests and 2 documentation tests. There were no failures
or ignored tests.
