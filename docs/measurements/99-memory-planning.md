# 99 — Full hex client and memory planning

The unchanged [full client](../reproducers/std-hex/client.crb) built through
the ordinary driver and returned **42** in each run. Its checks include
round trips, invalid input, short buffers and empty input. [The timing
data](99-memory-planning.json) records the source, compiler and executable
hashes, host, timing counts, inclusive times and self times in nanoseconds.
The compiler used Cargo's dev profile and the ordinary optimized native
profile on macOS arm64.

| Inclusive wall time in seconds | Baseline 10145db | After point 4 | Final |
| --- | ---: | ---: | ---: |
| Compilation | 79.929 | 48.632 | 44.870 |
| Source loading | 19.576 | 20.846 | 20.892 |
| CST within source loading | 19.560 | 20.836 | 20.877 |
| Ownership validation | 2.605 | 2.742 | 2.755 |
| Memory planning | 51.962 | 18.843 | 15.165 |
| Ownership consumer preparation within planning | 7.671 | 8.704 | 5.708 |
| Lifetime projection within planning | Uninstrumented | 4.402 | 3.730 |
| Native compilation and link | 5.701 | 6.112 | 5.969 |

Memory planning took **70.8% less time** and the full build took **43.9%
less time** than the baseline. Each column represents one serial run with
no competing compiler or test jobs. These samples describe this fixture
and host. They do not establish an average or a guarantee for other programs.
Nested spans are already included in their parent. Running the generated
program and building the Rust compiler are outside the compilation timer.

Point 4 replaced repeated scans with a single physical projection and
changed-address lookups on each edge. The baseline and point 4 executables
were byte-identical. The final run also includes the call and deferred
placement fixes, metadata changes and the narrower indexed-child query.
Its executable hash differs. All three native executions returned the same
success code. CST construction now occupies the largest measured stage.

## Reproduce the final measurement

Run from the repository root after other builds and tests have ended.

```sh
cargo build
dir=$(mktemp -d)
mkdir -p "$dir/stdlib/encoding/hex"
cp docs/reproducers/std-hex/client.crb "$dir/client.crb"
cp docs/reproducers/std-hex/hex.crb "$dir/stdlib/encoding/hex/hex.crb"
cp stdlib/src/result.crb "$dir/stdlib/result.crb"
CORBO_TIMINGS=1 target/debug/corboc-rs build "$dir/client.crb" \
    --stdlib-dir "$dir/stdlib" -o "$dir/hex" 2>"$dir/timings.log"
status=0
"$dir/hex" || status=$?
test "$status" -eq 42
shasum -a 256 "$dir/hex"
```

The measured directory was `/tmp/corbo-rhs-normal-profile`. The timing
parser is `parse_timings` in [the stage timer](80-time-hex-stages.py).
It validates nested spans and accounts for time inside child spans.
See [Stage 95](../stages/95-memory-planning.md) for proof coverage and
the broader regression boundary.
