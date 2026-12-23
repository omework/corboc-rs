# Evolving-state hex measurement method

Run [the script](80-measure-evolving-hex.py) only after tests and compiler builds
finish, so both versions get the same serial workload and no concurrent test
compilation. Preserve a debug executable of the earlier compiler before rebuilding
the current executable. The script does not build either compiler or choose a
source subset.

```sh
python3 docs/measurements/80-measure-evolving-hex.py \
  --baseline /path/to/preserved/corboc-rs \
  --current target/debug/corboc-rs \
  --output docs/measurements/80-evolving-flow-hex.json
```

The fixture hashes are fixed in the script. It copies the complete original
client, isolated import, hex module and Result source without edits. Each version
runs the same isolated `check` and complete-client `build`, using its own output
filename. No timeout, analysis limit override or native hex implementation is
used. Successful full builds execute their actual binary; the complete client
must exit with 42 after all its assertions.

The JSON records compiler/fixture/source hashes, host/toolchain/profile, complete
commands, wall-clock time, macOS `/usr/bin/time -lp` maximum RSS in bytes, actual
exit codes, diagnostics and artifact existence. Peak RSS is the tool's maximum
resident-set statistic, not the sum of simultaneously resident processes. A single
serial pair is a reproducible observation, not a statistically established speedup.
A baseline that fails before native generation did not perform the same amount of
successful work; report that difference explicitly rather than calling the ratio
a completed-workload speedup.

macOS resource-stat access is required. In a restricted sandbox, `time` can fail
`sysctl kern.clockrate`, omit RSS and even report a nonzero status after a
successful compiler command. The script refuses that incomplete sample; rerun
with resource-stat access rather than treating it as a compiler failure. The
initial sandboxed attempt was cancelled and is excluded from the final pair.

Correctness acceptance remains separate: full shared-pipeline regression suites,
all required ownership and placement witnesses, and unchanged guards. Faster
rejection is not successful native support. Earlier resource-only measurements
remain historical failed runs; this record must not overwrite their results.
