# Hex migration regression

The original candidate and complete client are retained byte-for-byte, including
success, round trips, short buffers, invalid/odd input, unchanged output on errors
and empty-input cases. They now pass the normal evolving ownership/resource
pipeline. The complete native build returns 42; the isolated module also reaches
native compilation. Both package regressions are active. This directory is a
reproducer, not an installed std API.

Create a temporary std directory containing the repository's
`stdlib/src/result.crb` as `result.crb` and this `hex.crb` as
`encoding/hex/hex.crb`. Use it with the ordinary driver:

```sh
corboc-rs check --stdlib-dir /tmp/hex-stdlib docs/reproducers/std-hex/isolated.crb
corboc-rs build --stdlib-dir /tmp/hex-stdlib docs/reproducers/std-hex/client.crb -o /tmp/hex-client
/tmp/hex-client # exit code 42
```

[Stage 80](../../stages/80-evolving-scope-state.md) records normal flow,
recursive contracts, memory/backend consumers and the paired measurement. Its
[measurement script](../../measurements/80-measure-evolving-hex.py) verifies the
preserved fixture hashes and runs baseline/current commands serially.

Historical failures remain in the issue ledger (STD-012/MEM-006) and earlier
measurement JSON files: shared histories reached 5.98 GiB and the ownership
budget; compact facts used roughly 298 MiB but still failed. These were incomplete
resource-only migrations. They are not the current compiler result or an equal
completed-workload speed comparison. No budget increase, native hex replacement,
loop cap or omitted error case resolves the current tests.
