# Guarded byte access on known empty input

Both clients pass the normal source-to-binary pipeline in
[Stage 96](../../stages/96-flow-memory-state.md). The codec remains a
migration fixture outside installed std.

[binary.crb](binary.crb) provides byte and canonical boolean reads and
writes with ordinary sequence operations. [empty.crb](empty.crb)
exercises the original OWN-011 failure. At zero length the operation
must return BufferTooSmall before reading the first byte. A separate
unconditional index on a known empty input must fail ownership
validation and leave no executable.

[client.crb](client.crb) also checks nonempty reads and writes,
invalid booleans, narrowed and empty intervals, and the original bytes
after restitution. Both clients must exit with 42. These tests establish
the behavior of those programs. They make no general claim about
numeric predicate inference.

Run the regressions from the repository root.

```sh
cargo test --test packages -- guarded_empty_binary migrated_std_binary_bytes
```
