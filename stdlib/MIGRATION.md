# Standard library migration ledger

## Scope and source snapshot

The reference is `../corbo-lang/stdlib` from the compiler repository root:
**107 Corbo files, 20,949 source lines**. The migration targets this repository's
`stdlib/`, not the sibling project's historical sources or articles.

This ledger accounts for the complete library: containers, allocation, iteration,
text, encoding, compression, cryptography, I/O, networking, environment, time,
synchronization and runtime interfaces. Copying an old file or rewriting its
signatures does not count as completion. A completed API must pass the shared
source-to-binary pipeline and have meaningful behavior tests.

Source snapshot digest (sorted relative paths and file bytes, separated by NUL):
`2d7c3161025793978c889424806582244e164c08315dc2c0b9a389d417138adc`.

SPDX notices are preserved on rewritten files. `THIRD_PARTY_NOTICES.txt` is
retained for the reference's Go Zstandard adaptations.

## Current integration

The exception to the compiler freeze after 1431ae0 covers nested scoped
results and their placement (STD-054 and STD-056). The runtime is unchanged.
Run the package suite and the
[standalone native clients](tests/run.py) against the installed source tree.
[Stage 107](../docs/stages/107-stdlib-migration.md) documents storage, native
boundaries and test scope. The constant policy remains **provisional and to
be challenged**.

Hex and binary are now installed. Both the original full hex client and
the binary known-empty case pass. Historical failures, measurements and
their fixes remain in [Stage 80](../docs/stages/80-evolving-scope-state.md)
and [the issue ledger](../docs/ISSUES.md). The latest memory planner uses
[direct flow mutations](../docs/stages/106-storage-mutations.md).

Current source contracts include exact getters, alternatives, partial
sources and scoped unique index keys. Return contracts remain provisional.
Constant pointer bindings and OS calls live in visible unchecked std code.
See [native blocks](../docs/stages/65-native-blocks.md). Generated state
machines, finalizers and ABI adaptation remain compiler responsibilities.
Errors are explicitly typed. Automatic error absorption is deferred.

Native evidence names the tested platform or defaults to macOS. The
[Linux runner](tests/linux.sh) builds and executes clock, entropy, file,
loopback socket and epoll clients on both x86_64 and aarch64 Linux.
Windows file, socket, entropy and clock clients pass check. Windows execution,
general sequence insertion in loops, pop and the
higher-level TCP/UDP wrappers remain open. See the [reproducers](../docs/reproducers/std-freeze/README.md).
Private helper coverage is listed separately from public codec coverage.

[Stage 108](../docs/stages/108-scoped-handles.md) adds the approved
`std::Handle` and scoped address support. The buffered stream client
demonstrates ownership of a buffer alongside temporary stream acquisition.
[Stage 109](../docs/stages/109-buffered-streams.md) covers the blocking
and async adapters installed in `stdlib/src/io`. Both ran natively with scoped
handles and preserve the original failed stream result.
[Stage 110](../docs/stages/110-stdlib-streams-and-keys.md) covers iterator
chains, streaming Gzip and Zstandard and X.509 public-key extraction.
[Stage 111](../docs/stages/111-stdlib-records-and-verification.md) covers
target-enabled AES, GHASH and SHA-256, X.509 chain rejection and TLS stream
records. Full signed-chain acceptance is unverified.
[Stage 112](../docs/stages/112-http-streams.md) covers public HTTP request
and response parsing with clean EOF, typed errors and stream restitution.
[Public file operations](src/io/file.crb) ran on macOS, reached C++ emission
for both Linux targets and passed both Windows target checks.

The compiler freeze otherwise remains in place. Keep STD-013 open for the mixed
Boolean result and STD-014 open for returned socket owners. Do not install
the TCP and UDP candidates until their end-to-end regressions pass. The
platform socket layer has independent loopback tests.

Remaining dependencies are grouped by what prevents completion.

| Area | Remaining work |
| --- | --- |
| Collections, text, iteration | General repeated insertion, pop, generic indexing and same-type text ranges. Type-changing iterator inference and closure contracts remain open. |
| Socket wrappers | Escaping nested socket owners. See STD-014. |
| Async, synchronization, process APIs | Executor wake and blocking offload, channel and mutex lifetime contracts, argument and metric resources. |
| Cryptography and TLS | Full private-key export, signature and agreement verification, positive trust paths, handshake integration, additional hardware targets and external provider bindings. |
| Platforms | IOCP completion and cancellation, Windows emission and linking, native execution on Windows. |

### Reading the 107 source entries

| Status | Files | Evidence |
| --- | ---: | --- |
| Complete | 7 | Previously ported source with native regression coverage |
| Native | 62 | At least one migrated behavior ran on macOS or Linux, including private helpers |
| Windows | 5 | Checked on both Windows targets |
| Partial | 15 | A named part is available, with explicit gaps in the row |
| Blocked | 2 | TCP and UDP wrappers have reproducible compilation failures |
| Pending | 16 | Source still to port |

One reference file may map to multiple installed files or share an implementation
with another row. The counts measure the state of the source inventory.
They do not measure API parity or test coverage as a percentage.

## Boundary of the compiler freeze

| Dependency | Affected work |
| --- | --- |
| Ownership boundaries | Handles cover retained codec storage and the iterator source. Remaining gaps include captured callables (STD-047) and simultaneous dynamic ranges (STD-049). Issuer verification now reads its two ranges sequentially. |
| Slow native verification | Full P-256 point, signing, verification and agreement vectors. The short tests establish selected operations only. See [Stage 107](../docs/stages/107-stdlib-migration.md#p-256-keys-and-certificate-inputs). |
| Existing compiler limits | Repeated sequence insertion, pop, generic selection, text selection, socket owner placement, and multi-file policies. Assembly emission and foreign linking still limit the OpenSSL adapter. Hardware rounds use target intrinsics inside explicit native blocks. |
| Runtime or OS contracts | Executor wake and blocking offload, channel and mutex lifetime, process inputs, managed allocation counters and Windows completion and cancellation. The Linux tests cover synchronous loopback and readiness only. |

## File inventory

Markers below are a lexical inventory, not semantic analysis. `refs` includes
old `&` spellings; arrays/casts require deliberate rewrites or an approved API.
Pending files are not installed as invalid or stubbed Corbo modules.

| Reference group | Files |
| --- | ---: |
| bytes | 1 |
| collections | 3 |
| compression | 13 |
| crypto | 33 |
| encoding | 6 |
| env | 1 |
| io | 5 |
| iter | 1 |
| net | 14 |
| num | 1 |
| runtime | 1 |
| sync | 4 |
| sys | 19 |
| text | 3 |
| time | 2 |

| Reference path under src/ | Migration status | Old forms to address |
| --- | --- | --- |
| `bytes/content_eq.crb` | Complete — `src/bytes/content_eq.crb`, actual-source native regression | ordinary read contracts and checked scalar indexing |
| `collections/string_value.crb` | Pending | native C++, refs, fixed arrays |
| `collections/vector_value.crb` | Partial — std::Vector finite push, len, capacity, is_empty and explicit index | native C++, refs |
| `collections.crb` | Partial — Vector installed in src/collections.crb | refs, fixed arrays |
| `compression/gzip/entropy.crb` | Native — bounded Huffman lengths, canonical codes and dynamic selection | refs, fixed arrays, casts |
| `compression/gzip/gzip.crb` | Native — stored, fixed and dynamic coding, full default workspace, STD-030 timing limit | refs, fixed arrays, casts |
| `compression/gzip/stream.crb` | Native — scoped encoder and decoder, concatenated members, CRC rejection and reset | refs, casts |
| `compression/zstd/bits.crb` | Native private readers, normalized counts and FSE table construction | refs, fixed arrays, casts |
| `compression/zstd/checksum.crb` | Native private XXH64 checks | refs, casts |
| `compression/zstd/dictionary.crb` | Native private raw and formatted dictionary decoder, history hashing | refs, fixed arrays, casts |
| `compression/zstd/encode.crb` | Native — public LZ77 frame, checksum and raw dictionary encoding | refs, fixed arrays, casts |
| `compression/zstd/entropy.crb` | Native — one- and four-stream literal encoding, jump lengths and output bounds | refs, fixed arrays, casts |
| `compression/zstd/frame.crb` | Native — full envelope scanner, prefix, checksum extent, skippable and multi-block checks | refs, casts |
| `compression/zstd/huffman.crb` | Native private literal and Huffman readers, direct and compressed weights | refs, fixed arrays, casts |
| `compression/zstd/stream.crb` | Native — scoped encoder and decoder, backpressure, frame budgets and reset | refs, casts |
| `compression/zstd/tables.crb` | Native — all three predefined FSE tables | refs, fixed arrays |
| `compression/zstd/zstd.crb` | Native — public compression and decompression, raw dictionary, sequence reuse and concatenated frames | refs, fixed arrays, casts |
| `crypto/aes/aes.crb` | Native portable AES-128 and AES-256 block vectors | refs, fixed arrays, casts |
| `crypto/aes/cbc.crb` | Native — AES-256-CBC with padding, rejection and output clearing | refs, fixed arrays, casts |
| `crypto/aes/gcm.crb` | Native AES-128-GCM seal/open and AES-256-GCM seal | refs, fixed arrays, casts |
| `crypto/aes/ghash.crb` | Native portable GHASH | refs, fixed arrays, casts |
| `crypto/aes/hardware.crb` | Native — arm64 AES and carry-less multiplication, x86_64 C++ syntax checked | native asm, refs, fixed arrays |
| `crypto/argon2id/argon2id.crb` | Native — single lane and pass, minimal workspace, slow execution in STD-032 | refs, fixed arrays, casts |
| `crypto/argon2id/blake2b.crb` | Native private unkeyed BLAKE2b, two output sizes and multiblock input | refs, fixed arrays, casts |
| `crypto/md5/md5.crb` | Native — legacy checksum and streaming | refs, fixed arrays, casts |
| `crypto/p256/der.crb` | Native private canonical signature framing | refs, fixed arrays, casts |
| `crypto/p256/key_der.crb` | Partial — native SPKI and unencrypted SEC1 and PKCS#8 private imports, successful private export unverified | refs, fixed arrays, casts |
| `crypto/p256/p256.crb` | Partial — native public DER and PEM, private scalar sampling and import, full agreement unverified | refs, fixed arrays, casts |
| `crypto/p256/point.crb` | Partial — native curve equation, addition and both bit transitions, full scalar multiplication unverified | refs, fixed arrays, casts |
| `crypto/p256/signature.crb` | Partial — native RFC 6979 nonce and invalid signature tests, full signing and verification built but unverified | refs, fixed arrays, casts |
| `crypto/p256/words.crb` | Partial — native field and order arithmetic, inversion unverified | refs, fixed arrays, casts |
| `crypto/pbkdf2/pbkdf2.crb` | Native — SHA-256, two rounds and partial second block | refs, fixed arrays, casts |
| `crypto/pkcs8/pkcs8.crb` | Native — PBES2 DER and PEM round trips, iteration limit and malformed envelopes | refs, fixed arrays, casts |
| `crypto/random/random.crb` | Native Unix fill, Windows checked | refs |
| `crypto/rsa/rsa.crb` | Native — public and private PKCS#1, SPKI, PrivateKeyInfo, wrapped and traditional PEM | refs, fixed arrays, casts |
| `crypto/sha256/compression.crb` | Native portable rolling schedule | refs, fixed arrays, casts |
| `crypto/sha256/hardware.crb` | Native — arm64 SHA2 with portable override, x86_64 C++ syntax checked | native asm, refs, fixed arrays |
| `crypto/sha256/hkdf.crb` | Native — extract and expand, RFC 5869 case 1 | refs, fixed arrays, casts |
| `crypto/sha256/hmac.crb` | Native — hmac and hmac_parts | refs, fixed arrays |
| `crypto/sha256/sha256.crb` | Native — digest, streaming, snapshot, owned Digest | refs, fixed arrays, casts |
| `crypto/sha3/permutation.crb` | Native — Keccak-f shared by all rates | refs, fixed arrays |
| `crypto/sha3/sha3.crb` | Native — SHA3-224, 256, 384 and 512 | refs, fixed arrays, casts |
| `crypto/sha3/shake.crb` | Native — SHAKE128 and SHAKE256 | refs |
| `crypto/sha384/hkdf.crb` | Native — complete extract and two-block expansion | refs, fixed arrays |
| `crypto/sha384/hmac.crb` | Native — HMAC via extract and expand | refs, fixed arrays |
| `crypto/sha512/compression.crb` | Native — rolling 80-round schedule | refs, fixed arrays, casts |
| `crypto/sha512/sha512.crb` | Native — Sha384 and Sha512, owned digests | refs, fixed arrays, casts |
| `crypto/x509/certificate.crb` | Partial — native v3 DER and PEM, dates, input binding, usage and path bounds. Key import and export available. Issuer and path rejection native, successful trust path unverified | refs, fixed arrays, casts |
| `crypto/x509/extensions.crb` | Native private extension parsing, SAN and usage checks | refs, fixed arrays, casts |
| `crypto/x509/identity.crb` | Native — DNS syntax, wildcard matching and validity dates | refs, casts |
| `encoding/base64/base64.crb` | Native — encode, decode and decode_wrapped | refs, fixed arrays |
| `encoding/binary/binary.crb` | Native — integer, boolean and float prefixes | refs, casts |
| `encoding/binary/orders.crb` | Native — BigEndian, LittleEndian and NativeEndian | refs |
| `encoding/der/der.crb` | Native — bounds, canonical forms and serialization helpers | refs, casts |
| `encoding/hex/hex.crb` | Native — original full client | refs, casts |
| `encoding/pem/pem.crb` | Native — wrapping, label and payload validation | refs, fixed arrays, casts |
| `env/args.crb` | Pending | refs |
| `io/asyn/buffered/buffered.crb` | Native — STD-046 | Handle, owned window, typed errors |
| `io/asyn/file.crb` | Pending — blocking File is available. Dispatch and completion need the std worker binding | refs, casts |
| `io/buffered/buffered.crb` | Native — STD-046 | Handle, owned window, typed errors |
| `io/file.crb` | Native — bounded public File, typed failures, positioned and sequential I/O, metadata and path operations (STD-031) | refs, fixed arrays, casts |
| `io/options.crb` | Complete — `src/io/options.crb` | ordinary ownership and public methods |
| `iter/iter.crb` | Partial — scoped Iter, Filter, same-type Map, Reduce and Collect. See STD-047 | refs, casts |
| `net/asyn/tcp/socket.crb` | Pending | refs |
| `net/asyn/udp/socket.crb` | Pending | refs |
| `net/http/http.crb` | Native — [bounded request and response streams](../docs/stages/112-http-streams.md), raw fields, trailers and restitution tested natively. Public factories preserve Some, clean EOF and typed failures (STD-054, STD-056) | refs, fixed arrays, casts |
| `net/ipv4/address.crb` | Native — numeric endpoints and SocketAddr::parse | numeric native conversions visible in std |
| `net/socket.crb` | Complete — src/net/socket.crb | ordinary error payloads, metadata, checked native scalar conversions |
| `net/tcp/socket.crb` | Blocked — STD-014, candidate outside installed sources | refs |
| `net/tls/codec.crb` | Partial — native hello, certificate framing and server key rejection, positive path pending | refs, fixed arrays, casts |
| `net/tls/handshake.crb` | Partial — private Finished and CertificateVerify framing, no authenticated session | refs, fixed arrays, casts |
| `net/tls/keys/keys.crb` | Native — transcript, HKDF schedule, record keys and Finished verification | refs, fixed arrays, casts |
| `net/tls/openssl/connection.crb` | Pending | refs, casts |
| `net/tls/openssl/openssl.crb` | Pending | native asm, refs |
| `net/tls/record/record.crb` | Partial — native plaintext and protected stream operations, TCP wrapper pending | refs, fixed arrays, casts |
| `net/tls/transport.crb` | Native — generic streams, cleartext fragmentation and coalesced protected messages. No TCP wrapper | refs, casts |
| `net/udp/socket.crb` | Blocked — STD-014, candidate outside installed sources | refs |
| `num/min.crb` | Complete — `src/num/min.crb` | ordinary syntax rewrite |
| `runtime/metrics/metrics.crb` | Pending | native C++, refs |
| `sync/asyn/channel/channel.crb` | Pending | native C++, refs |
| `sync/asyn/mutex.crb` | Pending | native C++, refs, casts |
| `sync/channel/channel.crb` | Pending | native C++, refs |
| `sync/mutex.crb` | Pending | native C++, refs, casts |
| `sys/file.crb` | Native — valid_file_path | refs |
| `sys/net/asyn/iocp.crb` | Pending | native asm, refs, fixed arrays, casts |
| `sys/net/asyn/socket.crb` | Pending | refs, fixed arrays, casts |
| `sys/net/reactor/iocp.crb` | Pending | native asm, refs |
| `sys/net/reactor/queue.crb` | Partial — native kqueue and epoll, task wake pending | native asm |
| `sys/net/socket.crb` | Native — Unix PlatformSocket TCP and UDP, Windows checked | refs, fixed arrays, casts |
| `sys/time/time.crb` | Native POSIX clock and pause, Windows checked | native boundary rewrite |
| `sys/unix/file.crb` | Native — File descriptor owner, permissions and operations | refs, casts |
| `sys/unix/linux/x86_64/file.crb` | Native Linux x86_64 and aarch64 via shared POSIX file module | native asm, refs |
| `sys/unix/linux/x86_64/socket/abi.crb` | Native Linux x86_64 and aarch64 via shared POSIX socket module | native asm, refs, casts |
| `sys/unix/native/file.crb` | Native — POSIX paths, buffers, offsets, metadata and sync | visible native C++ scalar ABI |
| `sys/unix/native/socket/abi.crb` | Native — POSIX endpoints and byte transfers | native asm, refs, casts |
| `sys/unix/random/random.crb` | Native — bounded getentropy chunks | native asm, refs |
| `sys/win/file.crb` | Windows x86_64 and aarch64 checked, sequential and positioned handles | refs |
| `sys/win/native/file.crb` | Windows checked — Win32 byte transfers, metadata and path operations | native asm, refs, fixed arrays |
| `sys/win/native/file_security.crb` | Windows checked — requested permissions and opened descriptor comparison | native asm, refs, fixed arrays |
| `sys/win/native/positioned.crb` | Windows checked — OVERLAPPED companion and per-operation event | native asm, refs |
| `sys/win/native/socket/abi.crb` | Partial — Windows checked synchronous Winsock calls, IOCP pending | native asm, refs, casts |
| `sys/win/random/random.crb` | Windows x86_64 and aarch64 checked | native asm, refs |
| `text/slice_error.crb` | Complete — `src/text/slice_error.crb` | ordinary syntax rewrite |
| `text/split.crb` | Partial — private UTF-8 split cursor tested natively, public str iterator pending | refs |
| `text/utf8.crb` | Complete — `src/text/utf8.crb` | ordinary syntax rewrite |
| `time/asyn/asyn.crb` | Pending | refs, casts |
| `time/time.crb` | Complete — Duration, Instant, Timer and sleep installed | current contracts, shared repeated-result storage |
