# Corbo standard library

The standard library is being rewritten from `../corbo-lang/stdlib` for the
current Corbo syntax, Zero Ref ownership model and shared compiler pipeline.
[The migration ledger](MIGRATION.md) covers all 107 reference source files and
records the remaining interface decisions. This is not yet a complete std.

The implemented APIs are:

| Module | API | Behavior |
| --- | --- | --- |
| `std::bytes` | `content_eq(left: read [u8], right: read [u8])` | Equal initialized lengths and bytes, including empty ranges |
| `std::num` | `min_i64(left, right)` | Minimum of two signed 64-bit inputs |
| `std::text` | `SliceError` | OutOfBounds / NotCharBoundary variants |
| `std::text` | `Utf8Error` | InvalidEncoding variant |
| `std::time` | `Duration` | Dedicated nanosecond constructor, from_nanos/from_millis/from_secs, read as_nanos |
| `std` | `Result<T,E>`, `Option<T>` | Ordinary annotated enums, unit payloads and shared question propagation |
| `std::io` | `FileStats`, `FileMode`, `FilePerm`, `SeekFrom` | Size metadata, access/creation flags, permissions and seek variants |
| `std::sys::time` | `clock()`, `pause(nanos)` | POSIX monotonic nanoseconds and bounded blocking waits |
| `std::time` | `Instant` | now/after/elapsed/remaining using ordinary typed results |
| `std::time` | `Timer`, `sleep` | after/at, reusable read wait and blocking monotonic sleep |
| `std::net::ipv4` | `Addr`, `SocketAddr`, `from_parts` | Network-order octet packing, endpoint construction and numeric metadata; text parsing pending |
| `std::net` | `SocketError`, `Datagram`, `datagram` | OS error codes, receive byte counts and decoded sender metadata |
| `std::sys::unix::native` | `stats`, `seek`, `close`, `sync_all`, `unsupported_permissions` | Darwin descriptor metadata, checked offsets/handles, close and sync contracts |

Use the source directory explicitly while working from this checkout:

```sh
corboc-rs check --stdlib-dir stdlib/src example.crb
corboc-rs build --stdlib-dir stdlib/src example.crb
```

```corbo
use std::num::min_i64;
use std::time::Duration;

fn main() i64 {
    let delay = Duration::from_millis(5);
    if delay.as_nanos() != 5000000 { return 1; }
    return min_i64(7, 3);
}
```

Ordinary argument acquisitions and restitution apply. Scalar assignments copy;
there is no user Copy trait, reference type or mut qualifier. Duration conversion
overflow is a fatal checked-arithmetic failure. Clock native execution is tested
on the development macOS target; its source selects Linux/macOS, without claiming
Windows execution. Timer/sleep use the shared finite repeated-result placement
proof, with native success and injected clock-failure coverage.
Primitive `[T]` queries `len(self: read) usize` and `capacity(self: read) usize`
are available. Derived ranges report only their narrowed capacity; finite push
and scalar indexing/writes execute natively. General repeated insertion and
incoming-prefix finalization are still unfinished.
Executor source bindings,
String and collection APIs remain pending.

Errors are ordinary declared types. `?` propagates compatible failures; changes
of error type are written explicitly. Cumulative std::Error absorption and implicit
from conversion are deferred; [the design record](../docs/design/error-absorption.md)
retains the discussed representation and placement ideas.

The constant policy remains **provisional, to be challenged**. Rewritten files
retain their SPDX notices; [third-party notices](THIRD_PARTY_NOTICES.txt) are
preserved for the subsequent compression migration.
