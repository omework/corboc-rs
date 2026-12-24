# 109 — Full hex client after placement query changes

The [three placement changes](../stages/105-placement-queries.md) reduced
median memory planning by 442 ms. The flow walk outside placement stayed
within 5 ms of its previous median. Storage observation production was unchanged.

## Paired measurements

Both compilers used the Cargo dev profile and the default native profile.
The baseline was built from `48b1b2e` before editing the planner. Six serial
builds alternated the order of the two versions by pair. Each build used a
fresh directory with identical source and std files. All six executables
returned 42. The [raw observations](109-placement-queries.json) include the
input hashes, compiler hashes, build order and individual timings.

| Stage | Before (ms) | After (ms) | Change |
|---|---:|---:|---:|
| Flow walk excluding placement | 595.052 | 599.826 | +0.80% |
| Placement | 683.928 | 238.384 | -65.14% |
| Address construction | 0.378 | 0.364 | -3.74% |
| Plan linking | 4.185 | 4.151 | -0.82% |
| **Memory planning** | **1,285.074** | **843.300** | **-34.38%** |
| Ownership validation | 1,444.517 | 1,445.800 | +0.09% |
| Backend IR | 2,268.728 | 2,258.075 | -0.47% |
| Native toolchain | 6,090.487 | 6,121.605 | +0.51% |
| **Complete build** | **11,324.097** | **10,943.167** | **-3.36%** |

Each row is the median of three runs per version. For the first row,
subtract `memory.placement` from `memory.flow` within each run before taking
the median. Enclosing timers include their children. Small differences
outside placement can reflect run variation. The earlier
[1,313.258 ms measurement](108-exact-bindings.md) used the same fixture.
Percentages here use the freshly measured baseline.

## What changed on this input

A separate diagnostic build ran `check` on the same client. It compared
the optimized results with exhaustive searches during planning. Its times
are excluded from the table.

- All 616 resource, birth and hold candidates already had placements.
  The optimized search had zero unbound candidates, including children.
  The old search produced the same empty set.
- All 204 final independent reservations reused a scope. Recomputing each
  scope from the final membership confirmed the same answer every time.
- Across 183 pairs, exhaustive scanning visited 337,910 runtime coordinates.
  The interval intersections yielded the exact same candidate sets, all
  empty for this client. Other programs have real overlaps. The native
  regression and exhaustive interval tests cover those paths.

Running `emit-cpp` with both measured compilers on the same input directory
produced byte-identical C++ for the full client. Both files had SHA-256
`c5decfe736a0f245e6c427346be6bb977a0ba08d2d0d2ca4e425e8ee3a4d9988`.

## Reproduction

Build both compiler versions with `cargo build`. Follow the
[fixture instructions](../reproducers/std-hex/README.md) to prepare a new
directory for each build. Use the same native toolchain throughout. Run the
baseline first for pairs one and three and the modified compiler first for
pair two. Run the regression suite separately.

```sh
CORBO_TIMINGS=1 CORBO_ADDRESS_TIMINGS=0 "$compiler" build "$dir/client.crb" \
  --stdlib-dir "$dir/stdlib" -o "$dir/hex" 2>"$dir/timings.log"
"$dir/hex"
echo "$?"
```
