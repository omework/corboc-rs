# Stage 112 — Bounded HTTP/1 streams

## Ownership and message boundaries

[Request and Response](../../stdlib/src/net/http/message.crb) each own an
initialized start line, the header section and a body reader. The body
reader owns a scoped, non-send Handle to the source. Its structural read
contract accepts an initialized byte destination and returns
`Result<usize,E>`. Creating the handle masks the source. Dropping the
message relinquishes it without draining unread data. A caller that wants
the next message must finish the current body first.

The private constructor establishes all fields. A single call to
`read_head` distinguishes clean EOF before any input, a complete validated
head and a parse failure. Only the complete head permits field access.
The public factories take a retained Handle and declare `#(return: stream)`.
For a source T with read error E, `http::request<E,T>` returns
`Result<Option<Request<E,T>>,ParseError<Result<usize,E>>>`.
`http::response<E,T>` uses Response in the same position.

```corbo
match http::request<Fault,Source>(Handle::new(source)) {
    Result::Ok(Option::Some(req)) => {
        let method := req.method();
        if method.len() == 0 { return 1; }
    },
    Result::Ok(Option::None) => { return 0; },
    Result::Err(error) => { return 2; }
}
```

Only Some carries the handle. None means the stream ended before the
first byte. On None or Err, the local message is finalized before control
returns to the caller. A partial head never escapes. See the executable
[request client](../../stdlib/tests/http_fixed.crb) and
[outcome checks](../../stdlib/tests/http_outcomes.crb).

## Shared compiler guarantees

A scoped target inside a variant exists only while that variant is active.
During callable input registration, `ConditionalFact::unique_under` selects
one distinct value under the current reachability guard. Equal leaves
coalesce. An empty guard, conflicting targets or a missing required target
cannot establish an origin. This applies to both storage and external
target registration, including the implicit constructor for the outer Ok.
The original presence guard stays attached to the input.

The message exists before parsing selects an exit. A tentative inline
placement of a child depends on the exact storage place of its parent.
When the planner places that parent in a different result slot, it
withdraws the dependent placement and retries from the original reservation.
If the lifetimes conflict, the existing linked placement supplies stable
storage. This happens before execution. No live payload changes address.
The memory regression uses ordinary nested enums without a stream or Handle.

| Accessor | Result | Extent |
| --- | --- | --- |
| Request.method | read acquisition of [u8] | Original ASCII token |
| Request.target | read acquisition of [u8] | Request target without spaces |
| Response.reason | read acquisition of [u8] | Bytes after the required space following the status code, possibly empty |
| headers | read acquisition of Headers | Validated fields in wire order |
| Headers.name(i) | Option of read [u8] | Original spelling before the colon |
| Headers.value(i) | Option of read [u8] | Bytes after the colon, trimmed of surrounding spaces and tabs |
| body | Option of BodyReader | Present for an explicit length including zero, or chunked transfer |

A range narrows the source field at runtime. The return annotation names
that field, so the caller ends the acquisition before asking for another
part of it. The compiler rejects a write through the range and rejects
returning it as independent storage. End each access in its own block or
match arm. No acquired slice is stored in a struct field.

```corbo
{
    let method := request.method();
    if method.len() == 0 { return 1; }
}
{
    let target := request.target();
    if target.len() == 0 { return 2; }
}
```

Header ordinals start at zero. Repeated names keep separate ordinals.
A missing ordinal yields None. A present field containing only optional
whitespace yields Some with length zero. The lookup scans the validated
lines up to the requested ordinal. It stores no auxiliary index and does
no UTF-8 conversion.

## Reading and framing

[Input and BodyReader](../../stdlib/src/net/http/stream.crb) use one
initialized byte per delimiter read. A pending CR requires LF on the next
iteration. Zero bytes during a line, after CR or before a declared payload
ends are unexpected EOF. A count larger than the offered destination fails
with InvalidReadCount. On transport failure the parser carries the original
failed result in `ParseError::Read(Result::Err(e))`. The match inspects
success without taking a temporary error payload out of an owned result.

The start line and chunk scratch each use 8,192 initialized bytes. Headers
and trailers each use up to 32,768 bytes including every CRLF, with at
most 100 fields. The test clients configure 64 KiB per region. The stream
collects strict lines under these budgets, then passes the complete section
through the same Section and Framing operations as the in-memory parser.
This rejects folded lines, repeated lengths, unsupported transfer encodings
and conflicting framing. The same whitespace removal applies to framing
and public values.

A nonempty body read limits the destination to the smaller of its length
and the remaining wire count. The two native scalar conversions only widen
usize to u64 or narrow an already bounded count. Chunk sizes and extensions
use the existing payload parser. The next nonempty read consumes the previous
chunk delimiter, then the next size. A zero chunk consumes the trailers
and rejects framing fields there. A completed reader returns zero on every
subsequent read. Discard a failed message. Response framing follows headers.
The caller supplies HEAD or other request-specific context. Connection-close
framing is outside this API.

## Verification

```sh
python3 stdlib/tests/run.py --compiler target/release/corboc-rs --cpu native \
    http_limits http http_body http_errors http_input http_fixed http_chunk http_outcomes
```

The outcomes client reuses one source after clean EOF, a truncated head
and a transport error with its original payload. The limits client also checks the three negative ownership sources. The
input client tests clean EOF, truncation, transport errors, excessive
counts, bare LF and overflow of a line budget. The fixed and chunked
clients use one-byte sources, zero-length destinations, byte range access
and a sentinel immediately after the body. They check the original source
after the message scope ends. The preexisting in-memory clients cover
framing conflicts, malformed lines, invalid chunks and forbidden trailers.

All eight HTTP clients passed natively on macOS, including the negative
compilation checks run by http_limits. The minimal
[nested handle client](../reproducers/std-freeze/clients/nested_handle.crb)
also compiled and exited 42 independently of HTTP.

## Related migration checks

The reference Zstandard frame scanner is implemented in
[frame.crb](../../stdlib/src/compression/zstd/frame.crb). The new
`zstd_frame` native client checks every proper prefix of a multi-block
frame and a skippable frame. It includes a window descriptor, dictionary
ID, two-byte content size, a raw block, an RLE block and a checksum.
Both scans stop before a sentinel. Reserved flags and oversized blocks
fail. Decoding still owns checksum verification. This test runs separately
from the full streaming workspace benchmark.
