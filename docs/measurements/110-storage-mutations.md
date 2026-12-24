# 110 — Physical storage mutations on the full hex client

[Stage 106](../stages/106-storage-mutations.md) replaces the owner-wide
observation cursor with direct changes to bindings, component links, scope
contexts and descriptor pins. The physical lifetime format and placement
rules are unchanged.

## Paired builds

| Stage | Before (ms) | After (ms) | Change |
|---|---:|---:|---:|
| **Flow excluding placement** | **591.833** | **351.546** | **−40.60%** |
| Placement | 236.918 | 247.308 | +4.39% |
| Address construction | 0.392 | 0.374 | −4.77% |
| Linking memory plans | 4.213 | 4.179 | −0.82% |
| **Memory planning** | **833.065** | **602.166** | **−27.72%** |
| Ownership validation | 1,446.392 | 1,434.838 | −0.80% |
| Backend IR | 2,280.213 | 2,284.411 | +0.18% |
| Native toolchain | 6,084.898 | 6,028.630 | −0.92% |
| **Full build** | **10,943.904** | **10,618.485** | **−2.97%** |

These are medians of three builds per version. Subtract placement from
the flow timer within each run before taking the median. Enclosing timers
include their children. The flow walk saved 240 ms. The placement timer
increased by 10 ms in this sample. The paired measurements do not identify
the cause of that increase.

The [previous measurement](109-placement-queries.md) reported 843.300 ms
for planning. The comparison above uses a fresh baseline with the same
compiler binary, commit `19c07c0`. The [raw results](110-storage-mutations.json)
include both compiler hashes, fixture hashes and individual stage times.

## Where the remaining flow time goes

Three additional builds used a separate compiler with nested timers. All
three executables returned 42. The timers covered 4,438 updates across 12
bodies, including nonphysical coordinates. Instrumentation adds overhead,
so these medians are separate from the paired comparison.

| Work | Median (ms) |
|---|---:|
| Open flow frames, including the storage and mask indexes | 27.763 |
| Resolve instruction operands | 38.999 |
| Apply symbolic mutations | 33.905 |
| **Resolve physical mutations** | **185.945** |
| ↳ Select the edits crossed since the previous coordinate | 12.590 |
| ↳ Resolve guarded bindings and prepare position updates | 158.904 |
| ↳ Resolve scope and pin changes | 10.251 |
| **Apply physical mutations** | **69.189** |
| ↳ Update bindings, contributors and component links | 58.705 |
| Close remaining intervals | 0.075 |

Indented rows are included in their parent. The largest measured cost is
preparing the changed bindings. That timer includes looking up the guarded
inputs and building the update list. It does not isolate the cost of each
lookup. The state applies those updates immediately in the same flow visit.

## Independent checks

A temporary diagnostic compiler ran the previous cursor alongside the
new planner on the same saved execution flow. For all 12 bodies and 4,426
physical coordinates it compared location mappings, compressed lifetimes,
scope contexts, pins, parent relationships and indexed children. The
tables agreed before late call holds. The normal pipeline still applies
late holds and verifies the resulting placements separately. The same
side-by-side assertions also passed in a separate run of all 183 memory
tests. The old implementation was present only in that temporary build.

The old cursor made 26,087 guarded position lookups on this client.
The new path needed 5,264 guarded inputs. Definite removals require no
such lookup. Of the 7,102 binding updates supplied to the state, 3,978
changed a position's guarded addresses. A change of position need not
change the lifetime of the underlying storage.

All six executables returned 42. With the same fixture directory, the
two ordinary compilers emitted identical C++ with SHA-256
`c5decfe736a0f245e6c427346be6bb977a0ba08d2d0d2ca4e425e8ee3a4d9988`.

## Reproduction

Build both versions with `cargo build`. Follow the
[fixture instructions](../reproducers/std-hex/README.md) with a fresh
directory for each run. Keep the default native profile and the same
toolchain. Run six builds serially, reversing order for the middle pair.
Run the diagnostic comparison and the test suite separately.

```sh
CORBO_TIMINGS=1 CORBO_ADDRESS_TIMINGS=0 "$compiler" build "$dir/client.crb" \
  --stdlib-dir "$dir/stdlib" -o "$dir/hex" 2>"$dir/timings.log"
"$dir/hex"
echo "$?"
```
