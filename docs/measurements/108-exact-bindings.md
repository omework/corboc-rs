# 108 — Exact binding requests on the full hex client

[Stage 104](../stages/104-exact-bindings.md) removes eager construction of
the remaining accessible regions. The comparison includes indexing visits
in the memory walk and the cost of requests in backend lowering.

## Paired runs

The baseline was rebuilt from the pre-change working tree with its
[holder map](../stages/103-mask-origins.md) and without the temporary
diagnostic probes. Both compilers used the Cargo dev profile. Six serial
builds alternated order by pair, starting with the baseline. Each used a
fresh directory, the same source and std files, the default native profile
and ordinary stage timings. All six executables returned 42.

| Stage | Before (ms) | After (ms) | Change |
| --- | ---: | ---: | ---: |
| Address construction | 1,327.549 | 0.383 | -99.97% |
| Memory flow including placement | 1,311.005 | 1,308.046 | -0.23% |
| Memory planning | 2,643.209 | 1,313.258 | -50.32% |
| Ownership validation | 1,462.921 | 1,465.891 | +0.20% |
| Backend IR | 2,146.484 | 2,314.954 | +7.85% |
| Native toolchain | 6,282.606 | 6,141.001 | -2.25% |
| Complete build | 12,811.854 | 11,542.221 | -9.91% |

Each row uses the median of three builds per version. Address construction
and memory flow are both included in memory planning. The complete build
includes the native toolchain. [Raw observations](108-exact-bindings.json)
include both compiler hashes and the input hashes.

## Detailed runs

The earlier three builds with address counters took a median of
1,228.414 ms in address construction. Three more with the
new compiler took 0.450 ms. All six binaries returned 42.
The original counters included clocks on individual slot and projection
queries. The four remaining rows cover reservations, values, dependencies
and bounds. These batches ran separately and other stage durations shifted.
Use the paired runs above to compare end-to-end performance.

## Reproduction

Follow the [hex fixture instructions](../reproducers/std-hex/README.md).
Keep the fixture files and native toolchain identical across the two
compiler builds. Run each pair serially in separate working directories,
reversing order for the middle pair.

```sh
CORBO_TIMINGS=1 CORBO_ADDRESS_TIMINGS=0 "$compiler" build "$dir/client.crb" \
  --stdlib-dir "$dir/stdlib" -o "$dir/hex" 2>"$dir/timings.log"
"$dir/hex"
echo "$?"
```

Set `CORBO_ADDRESS_TIMINGS=1` for the separate breakdown. Compare each
stage by its enclosing timer and never add a child span to its parent.
