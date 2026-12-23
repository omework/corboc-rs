# 102 — Callable memory planning on the full hex client

The [Stage 98 planner](../stages/98-callable-memory-flow.md) enters callees
from the execution graph. This sample includes flow-based lookups, the
changes to placement and coverage, and the removal of action markers.
The comparison measures all of those changes together. It cannot isolate
the cost of recording the action numbers.

Median memory planning fell from 9.446 s to 8.470 s (10.3%). Of the
0.977 s difference, 0.872 s is in the flow walk excluding placement.
Physical placement stayed near 0.72 s. The three native binaries matched
the baseline byte for byte.

## Build times in seconds

The baseline is the median of the three post-parser builds in
[measurement 101](101-transition-network.md). A negative change indicates
a shorter stage. Nested times overlap their parents. Placement now runs
inside the flow walk, so the flow row uses exclusive time for both samples.
The other rows use inclusive time. Each median is calculated independently.

| Stage | Baseline | Run 1 | Run 2 | Run 3 | Median | Change |
|---|---:|---:|---:|---:|---:|---:|
| compilation | 18.45719 | 17.49734 | 17.45414 | 17.44098 | 17.45414 | -5.4% |
| package_graph | 0.00022 | 0.00028 | 0.00021 | 0.00022 | 0.00022 | +0.2% |
| source_loading | 0.18465 | 0.19047 | 0.18370 | 0.18404 | 0.18404 | -0.3% |
| grammar | 0.00435 | 0.00590 | 0.00421 | 0.00425 | 0.00425 | -2.3% |
| grammar.network | 0.00389 | 0.00510 | 0.00392 | 0.00390 | 0.00392 | +0.8% |
| cst | 0.17324 | 0.17622 | 0.17230 | 0.17263 | 0.17263 | -0.4% |
| ast | 0.00110 | 0.00110 | 0.00112 | 0.00112 | 0.00112 | +1.5% |
| program | 0.00119 | 0.00120 | 0.00120 | 0.00120 | 0.00120 | +0.7% |
| symbols | 0.00402 | 0.00400 | 0.00398 | 0.00399 | 0.00399 | -0.8% |
| types | 0.05877 | 0.05837 | 0.05845 | 0.05798 | 0.05837 | -0.7% |
| ownership | 2.74470 | 2.75621 | 2.74503 | 2.74858 | 2.74858 | +0.1% |
| memory | 9.44601 | 8.48338 | 8.46950 | 8.45287 | 8.46950 | -10.3% |
| memory.flow | 5.07079 | 4.22265 | 4.19919 | 4.19821 | 4.19919 | -17.2% |
| memory.placement | 0.71947 | 0.72182 | 0.72115 | 0.71720 | 0.72115 | +0.2% |
| memory.linking | 0.00422 | 0.00405 | 0.00405 | 0.00406 | 0.00405 | -3.9% |
| memory.addresses | 3.65254 | 3.53404 | 3.54430 | 3.53257 | 3.53404 | -3.2% |
| constants | 0.00420 | 0.00415 | 0.00408 | 0.00419 | 0.00415 | -1.4% |
| backend_ir | 0.00609 | 0.00604 | 0.00607 | 0.00602 | 0.00604 | -0.8% |
| cpp_emission | 0.00125 | 0.00126 | 0.00122 | 0.00124 | 0.00124 | -0.4% |
| native | 5.98854 | 5.98259 | 5.97119 | 5.97114 | 5.97119 | -0.3% |

## Verification and reproduction

Repeat the [staged build](99-memory-planning.md#reproduce-the-final-measurement)
three times in fresh directories using the Cargo dev compiler on macOS
arm64. The normal native build runs with `CORBO_TIMINGS=1`. Build the
compiler before timing, with no tests running during the measurement.
Run each executable separately. All three returned the expected exit
status 42. The [raw timings and hashes](102-callable-memory-flow.json)
record the compiler, source fixture and native output for comparison.

A separate stage dump for `fn main() i64 { let n = 42; return n; }`
contained seven memory steps before and after the action markers were
removed. The marker count went from eleven to zero. The assignment
retained its three semantic actions. A unit test also stops the walker
immediately after the assignment and checks the updated storage state
before advancing the cursor or choosing physical slots.
