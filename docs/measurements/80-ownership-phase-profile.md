# Full hex — ownership phase timing and stage inspection files

## Scope

The user deferred typed checkpoint reload/resume so profiling could proceed.
This run uses the normal full compiler pipeline and saves inspection results
with `--dump-stages`. It does not execute ownership from a restored artifact.
The approved future reload design remains deferred in
[the design record](../design/persisted-stage-artifacts.md).

Only optional diagnostics were added: stage-result writing and ownership phase,
round and callable timers. No ownership rule, graph traversal, convergence
condition, proof, allocation decision or optimization was changed. The unfinished
reload codec and its dependencies were removed from the compiler.

```sh
cargo build --bin corboc-rs
python3 docs/measurements/80-time-hex-stages.py \
  --output docs/measurements/80-ownership-phase-times.json \
  --dump-stages target/stage-results/full-hex
```

The script checks the original full client/module/Result hashes, records source
and compiler hashes and uses the debug Rust compiler with the normal release
native profile. No other test or compilation runs concurrently. Stage writing
is timed as `dump.STAGE`, separately from ownership analysis. Native execution
is checked after the build. The prior 433.66-second whole-stage profile is
preserved unchanged.

## Completed ownership measurements

| Phase | Wall seconds |
| --- | ---: |
| Input/prerequisite checks and concrete-body selection | 0.000677 |
| Shape/schema construction | 0.000294 |
| Primitive-program lowering and cleanup registration | 0.005813 |
| Contract/finalizer setup | 0.000178 |
| **Contract convergence rounds** | **203.223355** |
| Finalizer discharge | 0.012015 |
| Successful proof publication | 0.000034 |
| Remaining ownership self time | 0.000105 |
| **Complete ownership stage** | **203.242470** |

The contract loop evaluates 12 top-level concrete callable entries in each of
two rounds; these evaluations also apply their nested called graphs:

| Round | All callable bodies | `main` inclusive | `main` graph evaluation | `main` contract-effect collection |
| --- | ---: | ---: | ---: | ---: |
| 1 | 100.734561 s | 99.414876 s | 99.381192 s | 0.033602 s |
| 2 | 102.488730 s | 101.142124 s | 101.108864 s | 0.033178 s |

`main` accounts for 200.557000 seconds, approximately **98.68%** of ownership
time. Its graph-evaluation timer includes entry-state construction, shared
primitive validation, applying called graphs in the caller's ownership context
and proof production. It is not just the local statements of `main`, and it is
not execution time of the generated program. The standalone validation of
`decode`, `encode`, helpers, constructors and concrete variants is recorded
separately in the raw body observations.

These observations establish that complete graph evaluation under `main` is
repeated in both global contract rounds. They do not yet attribute that cost
within the evaluator to guard operations, primitive transitions or proof-column
publication. Finalizer verification and the final publication step are not the
large costs in this workload. No fix is applied during this measurement.

## Inspection outputs

Run directory:
`target/stage-results/full-hex/compile-50870-0/`.
`index.tsv` lists each output, source, size and the invocation's completion state.
These are inspection-only Debug files, exact C++ source and a native executable
copy. They are not reusable typed checkpoints. The ownership result itself is
137,986,540 bytes and takes **0.755827 s** to write, outside ownership timing.

Verification before this full run: the inspection regression passes, both timing
regressions pass (including saved-native execution returning 42), and all four
driver unit tests pass. Tests preserve emitted C++ with/without dumps, validate
successful-stage boundaries, failed invocation status, absence of failed-stage
outputs, I/O failure reporting, balanced timing records and copied native bytes
and permissions.

## Full-run verification

The full command finishes in **430.539493 s** with peak RSS **301.72 MiB**.
Ownership takes 203.242470 s and memory planning 200.770448 s. All inspection
writing takes **0.885437 s**, including 0.755827 s for ownership; these writes
are explicitly separate from ownership computation. This single observation is
not a performance improvement claim relative to the preceding runs.

All **19 stage-result files** are complete in the run directory above; the index
has `complete` status. Their combined size is recorded in
[the output inventory](80-ownership-phase-output-inventory.json). The emitted
C++ is 164,874 bytes, and the native executable copy is 175,704 bytes with its
executable permissions retained. Both the normal executable and the persisted
copy actually exit **42**. Their SHA-256 matches the preceding uninstrumented
full build: `5a08fde2e391ad51d16c5bfe8476367f73e2090003dfe850b2061ac0594a39a8`.

The recorded compiler/source hashes are rechecked after the run. All timing
entries close, child intervals lie within their parents, and self durations
sum exactly to the compilation-root duration. Reload/resume remains deferred;
no standalone ownership execution from these inspection files is claimed.

Raw files:
[timing data](80-ownership-phase-times.json) and
[complete diagnostic log](80-ownership-phase-times.stderr.log).
