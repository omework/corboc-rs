# Stage 110 — Iterator chains, streaming compression and certificate keys

This work uses compiler 1431ae0. The installed [buffered streams](109-buffered-streams.md)
retain caller-created handles and return the entire failed stream result.
Their clients now import `stdlib/src` directly. No compiler or runtime changes
are required for the additions below.

## Iterators

[Iter](../../stdlib/src/iter/iter.crb) holds a scoped `Handle<T>`. The source
must supply `next(self) Option<V>`. Construct the handle in the scope that
will use the chain.

```corbo
use std::Handle;
use std::iter::iter;

// Inside a function with a Counter and a destination
{
    let it = iter<i64,Counter>(Handle::new(source));
    let even = it.filter(|item: read i64| { item % 2 == 0 });
    let scaled = even.map(|item: i64| { item * 10 });
    let total = scaled.reduce(|a: i64, b: i64| { a + b });
    total.collect(destination);
}
```

Each adapter retains its predecessor and callable. Their joint return
contract carries both inputs into the new stage. Pulling from a filter
discards rejected items and returns the first accepted item. A reduction
seeds itself from the first item, yields at most once and needs no default
value. Collection consumes the chain. Its destination must supply
`push(self, item: retain V)`. It receives each successful item from
`next()?.break` directly. Early termination returns the source with its
actual cursor. The handle keeps the chain local and non-send.

The fluent `map` methods currently preserve the item type. The underlying
`Map<V,X,T,F>` distinguishes input and output types, but a general inferred
type-changing chain is still open. The [scalar client](../../stdlib/tests/iter.crb)
uses noncapturing closures. The [struct client](../../stdlib/tests/iter_owned.crb)
uses named functions and an owning sink. See STD-047 for two closure
limitations. The sink does not require the pending repeated sequence push.

## Streaming codecs

[Gzip](../../stdlib/src/compression/gzip/stream.crb) and
[Zstandard](../../stdlib/src/compression/zstd/stream.crb) use the
[shared cursor](../../stdlib/src/compression/stream/cursor.crb). Each
buffer argument below is a separate caller-created `Handle<[u8]>`,
except for the encoder workspace which is a `Handle<[u64]>`.
The codec owns its handles. The underlying sequences return to the
caller together at destruction. Initialize their usable prefixes before
construction. Capacity by itself is insufficient.

| Constructor | Arguments in order |
| --- | --- |
| Gzip Encoder | level, input, pending, workspace |
| Gzip Decoder | encoded, decoded |
| Zstandard Encoder | level, checksum, input, pending, workspace, dictionary |
| Zstandard Decoder | encoded, decoded, workspace, dictionary |

The input staging length sets the maximum uncompressed chunk. Pending
storage must hold at least twice that length plus 128 bytes. Gzip level
zero accepts an empty workspace. Other Gzip levels and Zstandard encoding
require 36,864 initialized words. The Zstandard decoder requires 131,072
scratch bytes per decoder. Pass a handle to an empty byte sequence for no
dictionary. The codec only reads dictionary contents.

`process(input, output, finish)` returns a typed result with the number
of bytes written. After each successful call, advance input by
`consumed()` and keep the unconsumed suffix. A zero-byte output can
still allow input consumption. The caller must drain the final output
until `finished()` becomes true.

1. Drain pending bytes from the previous call before filling staging.
2. Fill the remaining input space. Record EOF only when all offered bytes
   have been accepted and the caller supplied `finish`.
3. Encode a full chunk or the final prefix. Decode at most one member
   or frame per iteration. No bytes from an incomplete or invalid frame
   reach the output.
4. Save the produced count. A decoder retains any following encoded
   prefix for the next iteration. Resume draining at the saved offset.

An empty stream encodes a single empty member or frame. A decoder
distinguishes a truncated final prefix from a full input budget that
cannot hold a complete frame. Codec failure leaves the stream failed.
`reset()` clears progress, EOF and failure without replacing any handle.
Dropping the stream discards pending bytes.

## X.509 public keys

[PublicKey](../../stdlib/src/crypto/x509/key.crb) definitively owns the
validated P-256 key. SEC1 and DER import apply `?.return(...)` directly
to the fallible operation. This supplies a fresh error on failure and
lets the successful key enter the retaining constructor. For PEM, decode
the PUBLIC KEY block into caller scratch, distinguish insufficient space,
then use the same DER importer. See STD-042.

[Certificate.public_key()](../../stdlib/src/crypto/x509/encoded.crb)
imports the 65 bytes saved when parsing. A structurally valid encoding
can still contain an invalid point. The key test uses both and modifies
the original DER after parsing to check independent storage. The later
[verification work](111-stdlib-records-and-verification.md) covers
issuer links and path rejections. Import alone makes no trust decision.

## Verification

Run the clients through the normal build driver from the repository root.

```sh
cargo build --offline --release
python3 stdlib/tests/run.py --compiler target/release/corboc-rs buffered_reader buffered_writer buffered_file async_buffered handle files
python3 stdlib/tests/run.py --compiler target/release/corboc-rs iter iter_owned
python3 stdlib/tests/run.py --compiler target/release/corboc-rs gzip_stream stream_limits zstd_stream
python3 stdlib/tests/run.py --compiler target/release/corboc-rs cert_key cert_point cert_der cert_pem path_rules identity x509 extensions
```

The [Gzip](../../stdlib/tests/gzip_stream.crb) and
[Zstandard](../../stdlib/tests/zstd_stream.crb) clients force two frames,
an initially empty output window, a split header, a partial
drain, truncated input, sticky failure and reset. Gzip also checks a
bad checksum and successful reuse. The [limits client](../../stdlib/tests/stream_limits.crb)
checks exhausted frame budgets and empty final input. The full Zstandard
run takes minutes on macOS arm64. Its timeout applies to the native
executable separately from compilation. No reduced workspace substitutes
for that run.
