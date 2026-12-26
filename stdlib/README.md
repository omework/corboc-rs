# Corbo standard library

The standard library is being rewritten from `../corbo-lang/stdlib` for the
current Corbo syntax, Zero Ref ownership model and shared compiler pipeline.
[The migration ledger](MIGRATION.md) covers all 107 reference source files and
records the remaining interface decisions. This is not yet a complete std.

The implemented APIs are:

| Module | API | Behavior |
| --- | --- | --- |
| `std::Handle` | `Handle<T>::new(value)`, `deref`, `*handle` | Exclusive scoped access. A holder inherits the limit and `!send`. [Example](tests/handle.crb) |
| `std::bytes` | `content_eq(left: read [u8], right: read [u8])` | Equal initialized lengths and bytes, including empty ranges |
| `std::num` | `min_i64(left, right)` | Minimum of two signed 64-bit inputs |
| `std::text` | `SliceError` | OutOfBounds / NotCharBoundary variants |
| `std::text` | `Utf8Error` | InvalidEncoding variant |
| `std::time` | `Duration` | Dedicated nanosecond constructor, from_nanos/from_millis/from_secs, read as_nanos |
| `std` | `Result<T,E>`, `Option<T>` | Ordinary annotated enums, unit payloads and shared question propagation |
| `std::io::buffered`, `std::io::asyn::buffered` | `BufReader<E,T>`, `BufWriter<E,T>`, `BufferedError<E>` | Scoped stream access, read-ahead, short writes and explicit flush |
| `std::io` | `File`, `FileError`, `FileStats`, `FileMode`, `FilePerm`, `SeekFrom` | Bounded paths, sequential and positioned I/O, seek, metadata, sync, truncate, rename and delete |
| `std::sys::time` | `clock()`, `pause(nanos)` | POSIX monotonic nanoseconds and bounded blocking waits |
| `std::time` | `Instant` | now/after/elapsed/remaining using ordinary typed results |
| `std::time` | `Timer`, `sleep` | after/at, reusable read wait and blocking monotonic sleep |
| `std::net::http` | request, response, Request, Response, ParseError, framing limits | [Bounded HTTP/1 messages](../docs/stages/112-http-streams.md). Ok(Some) carries the stream, Ok(None) signals clean EOF and Err preserves the failure. |
| `std::net::ipv4` | `Addr`, `SocketAddr`, `from_parts` | Network-order octet packing, numeric endpoints and decimal SocketAddr::parse |
| `std::net` | `SocketError`, `Datagram`, `datagram` | OS error codes, receive byte counts and decoded sender metadata |
| `std::sys::unix::native` | `stats`, `seek`, `close`, `sync_all`, `unsupported_permissions` | POSIX descriptor metadata, checked offsets/handles, close and sync contracts |
| `std::iter` | iter, Iter, Filter, Map, Reduce | Scoped input, same-type mapping, empty reduction and collection into a retaining sink |
| `std::Vector<T>` | new, len, capacity, is_empty, push, index | Finite insertions and explicit element selection |
| `std::encoding` | hex, binary, base64, der, pem | Caller-owned initialized output and explicit errors |
| `std::compression::gzip`, `std::compression::zstd` | Encoder, Decoder | Caller-owned staging and scratch through handles. See [streaming contracts](../docs/stages/110-stdlib-streams-and-keys.md). |
| `std::compression::zstd` | compress, decompress, compress_with_dictionary, decompress_with_dictionary, Params | Caller-owned initialized workspace of 36,864 u64 words for compression and 131,072 bytes for decoding |
| `std::compression::gzip` | decompress, compress, Params | Native decoding with CRC and size checks. Public encoding with a 36,864-word workspace and short workspace rejection |
| `std::crypto::aes` | cbc_encrypt_padded, cbc_decrypt_padded | AES-256-CBC, checked key and IV lengths, PKCS#7 padding |
| `std::crypto::pkcs8` | encrypt_der, decrypt_der, encrypt_pem, decrypt_pem | PBES2 with caller-bounded iteration count on input |
| `std::crypto::aes` | AES128GCM, AES256GCM, Tag | Detached authentication with initialized output and target-enabled AES and GHASH |
| `std::net::tls` | Certificate::from_message, context_range, der_range, extensions_range, server_key | Checked framing and server path rejection. Successful trust path unverified |
| `std::net::tls::keys` | Transcript, HKDF, traffic_secret, verify_finished | TLS 1.3 SHA-256 schedule through record keys and Finished |
| `std::net::tls::record` | encode_plaintext, decode_plaintext, read_record, write_record, RecordCipher | Bounded blocking streams and protected records with sticky failure |
| `std::crypto::sha256` | Sha256, digest, Digest, hmac, hmac_parts, hkdf_extract, hkdf_expand | Portable and target-enabled streaming, snapshots and bounded output |
| `std::crypto::sha512` | Sha384, Sha512, digest384, digest512 | Separate owned digests and shared compression |
| `std::crypto::sha384` | hmac, hkdf_extract, hkdf_expand | HMAC and HKDF with SHA-384 |
| `std::crypto::pbkdf2` | derive_sha256 | HMAC-SHA-256 output into initialized bytes |
| `std::crypto::sha3` | digest224/256/384/512, shake128/256 | SHA-3 streams and extendable output |
| `std::crypto::md5` | Md5, digest | Legacy checksum interoperability only |
| `std::crypto::random` | fill | OS entropy on Unix |
| `std::crypto::argon2id` | Params, derive | Caller supplies initialized blocks of 128 u64 words each. The small test is very slow. |
| `std::crypto::rsa` | public/private DER and PEM import and export | Parse and wrap canonical PKCS#1 syntax. Key arithmetic is outside this API |
| `std::crypto::p256` | spki_point_offset, PublicKey, SigningKey, EphemeralKey | Public DER and PEM, scalar sampling, unencrypted SEC1 and PKCS#8 imports. Full signature and agreement operations are experimental and unverified. |
| `std::crypto::x509` | Certificate, PublicKey, validate_server_chain, validate_server_path | Parse v3, import SEC1, round-trip DER and PEM, reject invalid paths. Successful signed chains remain unverified. |
| `std::crypto::x509` | valid_dns_name | DNS syntax only |
| `std::sys::unix` | File | Open, read, write, positioned operations, metadata, sync, truncate, rename and delete |
| `std::sys::net` | PlatformSocket | Unix TCP and UDP with automatic cleanup, Windows checked only |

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
on the development macOS target and in x86_64 and aarch64 Linux containers. Windows file, socket, clock and entropy sources pass check for both supported target spellings. Windows native emission remains unavailable. Timer/sleep use the shared finite repeated-result placement
proof, with native success and injected clock-failure coverage.
Primitive `[T]` queries `len(self: read) usize` and `capacity(self: read) usize`
are available. Derived ranges report only their narrowed capacity; finite push
and scalar indexing/writes execute natively. General repeated insertion and
incoming-prefix finalization are still unfinished.
String, the remaining collection APIs and executor bindings are pending.

## Buffered streams

The [blocking](src/io/buffered/buffered.crb) and
[async](src/io/asyn/buffered/buffered.crb) modules accept a
caller-created `Handle<T>`. Each reader or writer owns a 1 KiB window.
Call `flush()` before releasing a writer. Dropping a reader discards
read-ahead and restores the stream at its current position.

The installed modules preserve a failed operation as
`BufferedError::Stream(Result::Err(error))`. A stalled nonempty write
returns `BufferedError::WriteZero`. See the [file client](tests/buffered_file.crb) and
[Stage 109](../docs/stages/109-buffered-streams.md) for examples.

## Record streams and target instructions

Record I/O uses ordinary read and write constraints. For example,
`record::read_record<IoError,Reader>(source,wire)` reads one frame. It
leaves any subsequent frame in the stream. See [Stage 111](../docs/stages/111-stdlib-records-and-verification.md)
for failure semantics, target selection and certificate verification limits.

## Running the migration tests

```sh
cargo build
cargo build --offline --release
cargo test --test packages
python3 stdlib/tests/run.py
python3 stdlib/tests/run.py buffered_reader buffered_writer buffered_file async_buffered
python3 stdlib/tests/run.py iter iter_owned cert_key cert_point
python3 stdlib/tests/run.py --compiler target/release/corboc-rs gzip_stream stream_limits zstd_stream
python3 stdlib/tests/run.py --compiler target/release/corboc-rs record_io protected_io flight cert_chain cert_issuer cert_policy tls_path
python3 stdlib/tests/run.py --compiler target/release/corboc-rs --cpu native sha256 stream hmac hkdf aes ghash gcm gcm256 cbc
python3 stdlib/tests/run.py hex base64 bits pem
python3 stdlib/tests/run.py private_scalar private_der private_pem key_errors nonce multiply_step
python3 stdlib/tests/run.py cert_der cert_pem path_rules http_limits http_body http_errors finished
python3 stdlib/tests/run.py http http_input http_fixed http_chunk http_outcomes zstd_frame
python3 stdlib/tests/run.py public_file public_file_errors
python3 stdlib/tests/targets.py
sh stdlib/tests/linux.sh
```

The `--extended` option adds four P-256 clients. They can also be named directly.
`scalar`, `agreement`, `sign` and `ecdsa`. These can take hours. Set
`--run-timeout SECONDS` to choose a native time limit per client. Build
and execution have separate deadlines. A timeout counts as a failure.
Keep the full vectors separate from the nonce, key input and bit-step
checks when reporting results.

The Linux script requires Docker with support for the selected architectures.
Pass `amd64` or `arm64` to run a single architecture. It builds the frozen
compiler offline inside the container, mounts inputs read-only and tests
loopback with external networking disabled.

The targets script checks the platform, GCM and SHA-256 clients for Windows and
emits C++ for Linux on x86_64 and aarch64. The main runner executes native
clients on macOS and accepts individual client names. Allow extra time for
Argon2id. Its eight-block test took over ten minutes on the development host. The split case checks UTF-8 piece boundaries on initialized bytes. It covers
the private cursor only. The reactor case checks the private readiness queue. The hello case checks handshake framing. Each runs in a fresh temporary
directory. The sockets client needs local loopback access. The zstd case
checks private framing, checksum and table helpers. The fse, huffman and literals cases check Zstandard entropy and literal decoding. The identity and extensions cases exercise private X.509 helpers. See [Stage 107](../docs/stages/107-stdlib-migration.md)
for test limits and [the ledger](MIGRATION.md) for missing APIs.

Errors are ordinary declared types. `?` propagates compatible failures; changes
of error type are written explicitly. Cumulative std::Error absorption and implicit
from conversion are deferred; [the design record](../docs/design/error-absorption.md)
retains the discussed representation and placement ideas.

The constant policy remains **provisional, to be challenged**. Rewritten files
retain their SPDX notices; [third-party notices](THIRD_PARTY_NOTICES.txt) are
preserved for the Zstandard adaptations.
