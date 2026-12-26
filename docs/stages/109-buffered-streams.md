# Stage 109 — Buffered streams with scoped handles

The [blocking](../../stdlib/src/io/buffered/buffered.crb) and
[async](../../stdlib/src/io/asyn/buffered/buffered.crb) adapters use the
same [byte window](../../stdlib/src/io/window/window.crb). Both modules
are installed in `stdlib/src`. The clients import them through the ordinary
package driver and run through native execution.

## Ownership at the call site

```corbo
use std::{Handle,Result};
use std::io::buffered::BufReader;

// Inside a function with a stream and an initialized output sequence
{
    let reader = BufReader<FileError,File>::new(Handle::new(file));
    match reader.read(output) {
        Result::Ok(count) => {
            // Consume output[0..count].
        },
        Result::Err(error) => {
            // Handle the read failure.
        }
    }
}
// file is available here, at its actual stream position.
```

The caller creates the handle. Both `new` and the compatibility spelling
`from_tcp` take `stream: retain Handle<T>` and declare `#(return: stream)`.
The adapter owns the handle and the window definitively under CORE-07.
The handle acquires the original stream temporarily. Its scope limit and
`!send` propagate to the adapter. A call such as `self.stream.read(...)`
uses ordinary method forwarding. Releasing the last holder returns access to
the same stream. The stream keeps its own cleanup responsibility.

The first type argument is the stream's error type E. The second is a type
T satisfying the relevant method constraint.

| Adapter | Required stream operation |
| --- | --- |
| Reader | `fn read(self, buffer: [u8]) Result<usize,E>` |
| Writer | `fn write(self, buffer: read [u8]) Result<usize,E>` |

The async module requires the corresponding `async fn` signatures.
Constructors stay synchronous. `from_tcp` uses the ordinary constraint.
The TCP wrapper migration remains separate.

## Byte window

Configure at least 1 KiB of region capacity per window, for example with
`#(datastack:region_size=1K)`. Each adapter initializes 1,024 bytes in its
own region through a finite set of pushes. Region reservation alone leaves
the sequence empty. Larger region limits do not increase the initialized
window size. The previous caller-supplied scratch buffer and its zero-size
mode are absent. A caller wanting unbuffered I/O can use the stream directly.

The valid interval is `[start, end)` within the initialized sequence. A stream
must report at most the length of the supplied range. Empty requests return
zero without touching the stream.

- A reader drains cached bytes before attempting another stream operation.
  With an empty window, a request at least as large as the window goes
  straight to the stream. A smaller request causes one refill. A zero-byte
  refill returns zero. Dropping the reader discards unread bytes without
  rewinding the stream.
- A writer accepts the prefix that fits. The next nonempty write flushes
  an already full window before accepting input. `flush()` advances
  `start` after each confirmed write. On a stream error or `WriteZero`,
  the next flush retries only the unsent suffix. A complete flush resets
  both cursors. Callers must flush explicitly. Drop performs no I/O.
- Async reads and writes await the underlying stream only when needed.
  Flush binds the pending range to a local before awaiting the write.
  That keeps the exact range live through suspension and ends the
  acquisition before the next iteration. Both source modules use checked
  Corbo for all buffering operations.

## Typed stream failures

The historical `Stream(E)` arm would require transferring E out of a
matched result. In the current language, a match binding temporarily
acquires the payload. Returning that binding inside a newly allocated error
would leave it owing restitution to a dead local result. Validation rejects
the escape.

The implementation first wraps the stream's entire result, examines
the success arm, and returns the intact wrapper on failure. Only failures
escape as `BufferedError::Stream(Result::Err(error))`. The caller can inspect
a typed error, including an OS code, without requiring E to implement clone.
The tradeoff is the extra result arm in caller patterns. `WriteZero` stays
distinct. See
[STD-046](../ISSUES.md#std-046--buffered-streams).

[Automatic enum copying](../../ASSIGNMENT_OPERATORS_REVISION.md#deferred-improvement--automatic-copying-of-enums)
is deferred until after the std migration. The adapter must work for
arbitrary stream errors, including errors that own resources.

## Verification

```sh
cargo build
python3 stdlib/tests/run.py buffered_reader buffered_writer buffered_file async_buffered handle files
```

| Client | Evidence on macOS arm64 |
| --- | --- |
| [buffered_reader](../../stdlib/tests/buffered_reader.crb) | Empty requests, cached prefix, direct read, typed error, EOF and restored source. Also checks rejection of masked access, send and scope escape. |
| [buffered_writer](../../stdlib/tests/buffered_writer.crb) | Short write, typed failure, zero progress, exact retry, full window, prefix count, explicit flush and pending bytes at drop. |
| [buffered_file](../../stdlib/tests/buffered_file.crb) | Write, flush, seek, partial read, restored file cursor, EOF, cleanup and deletion. |
| [async_buffered](../../stdlib/tests/async_buffered.crb) | Dropped unpolled read, yielding I/O, cached bytes, error, short write and resumed flush. |

The file client also passed Windows x86-64 checking and Linux x86-64
C++ emission. Those checks cover cross-compilation stages only.

The async client uses a test-only native block to drive the local task
with `corbo_task_block_on`. The driver constructs the adapters before
starting the async body. Constructing the stream and even a single reader
inside the async body still encounters a backend placement diagnostic.
See the [local construction reproducer](../reproducers/std-freeze/clients/buffered_local.crb).
The std executor API remains pending.
