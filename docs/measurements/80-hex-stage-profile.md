# Full hex build — stage timing

This profile measures the normal full source-to-native command, using the same
client, hex module and Result source as the earlier 441.19-second measurement.
All four preserved fixture hashes are checked, including the isolated source
kept alongside the complete client. The prior measurement remains unchanged.

Only optional diagnostic timers were added. There is no optimization, language,
ownership, memory-placement, runtime or backend algorithm change. Before the run,
two new CLI tests verify observational behavior and failure boundaries, four
driver unit tests pass, and the preserved compiler and instrumented compiler emit
byte-identical C++ for the source smoke test.

Build the debug Rust compiler and finish other tests/builds before running:

```sh
cargo build --bin corboc-rs
python3 docs/measurements/80-time-hex-stages.py
```

On macOS this requires resource-stat access for `/usr/bin/time -lp`; the script
rejects an incomplete RSS sample (see MEASURE-001). The native build retains the
CLI's default release profile. The script uses a new temporary source/output
tree; it does not replace the client with an isolated subset or native hex code.

The normal command is executed with `CORBO_TIMINGS=1`. Its live stderr records
stage entry/exit, unique IDs, parent IDs and monotonic wall durations. The JSON
contains both inclusive and self time, obtained by subtracting direct child
durations. Every child must lie within its parent, all entries must close and
the sum of self durations must equal the compilation root. Parent/child times
are not added twice. Per-file CST/AST observations are aggregated by stage.

The external command time also includes startup/exit outside the compilation
root, reported separately. Native compiler timings include subprocess waits;
they are wall time, not measured CPU time. The original source hashes and
instrumented source hashes are both available, with the list of changed source
files. Successful native generation is followed by actual execution expecting 42.

Results are recorded after the full run in `80-hex-stage-times.json`, with the
complete diagnostic observations in `80-hex-stage-times.stderr.log`. A single
instrumented run identifies stage costs; it does not establish a general speedup
or resolve the cause within a costly stage. No optimization is applied here.

## Measured result

2026-12-21 UTC, macOS arm64, rustc 1.100.1, Apple clang 17. One serial run with
no concurrent test/build work. External command time: **433.658507 s**. The
compilation root accounts for 433.368274 s; process startup/exit outside that root
accounts for 0.290233 s. Peak RSS: **297.86 MiB** (312,328,192 bytes).

| Stage | Wall seconds | Share of external command |
| --- | ---: | ---: |
| Package/source loading, grammar, CST, AST and Program | 19.835 | 4.574% |
| Symbol resolution | 0.004 | 0.001% |
| Type resolution and analysis | 0.056 | 0.013% |
| Ownership validation | **206.507** | **47.620%** |
| Memory planning | **200.995** | **46.349%** |
| Constant evaluation | 0.004 | 0.001% |
| Executable backend IR | 0.027 | 0.006% |
| C++ emission | 0.001 | <0.001% |
| Native setup, compilation and linking | 5.921 | 1.365% |
| Remaining driver/disposal and external startup/exit | 0.309 | 0.071% |

Rounded rows can differ slightly from the exact sum. The JSON's integer
nanosecond accounting reconciles exactly. Ownership and memory planning together
take **407.501427 s, or 93.968%** of the whole command.

Source-loading detail (included in the first row): grammar 0.009733 s; three CST
constructions 19.819315 s; three AST builds 0.001305 s; Program/module assembly
0.001488 s; source reads 0.000212 s; remaining source-loader work 0.001943 s.
Package graph construction adds 0.001249 s. Type subpasses are in the raw JSON;
the complete type stage is only 0.055512 s, including its initial draft clone.

Native detail (included in the native row): setup 0.011035 s; generated program
1.161939 s; runtime platform 0.998391 s; runtime memory 1.781965 s; runtime async
1.491693 s; linking 0.469279 s; remaining native work 0.006445 s. Each compilation
unit and link has four observations: the existing macOS SDK fallback retried the
build. These figures aggregate all attempts; retries are not omitted.

The generated program actually exits **42**. Its SHA-256 is
`5a08fde2e391ad51d16c5bfe8476367f73e2090003dfe850b2061ac0594a39a8`, identical
to the native binary from the preceding uninstrumented full build. The prior
441.19-second observation remains recorded separately; this single timed run is
not evidence of an optimization or speedup.

The ownership timer encloses `OwnershipAnalyzer::resolve`; memory encloses
`MemoryPlanner::plan`. Their internal graph evaluation, guard/proof queries,
convergence rounds, publication and temporary-data destruction are not yet timed
separately. These results establish the costly stages, not the particular loop
or data structure responsible inside them. PERF-001 remains open.

[Raw measurements and source/compiler hashes](80-hex-stage-times.json) ·
[Complete timing/diagnostic log](80-hex-stage-times.stderr.log).
