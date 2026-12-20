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
retained for the reference's Go Zstandard adaptations; those algorithms have
not yet been ported.

## Current integration

The initial batch implements `std::num::min_i64`, `std::text::SliceError`,
`std::text::Utf8Error`, `std::time::Duration`, `std::time::Instant`, the ordinary
`std::Result`/`std::Option` enums, shared I/O option types and the POSIX clock/pause
interface using current syntax and native blocks.
Duration is split from the old clock-dependent time file. Its dedicated
constructor and static factories retain checked u64 arithmetic; `as_nanos`
uses the ordinary `self: read` contract. Text error declarations do not imply
that String/UTF-8 conversion APIs are implemented.

`tests/packages.rs` imports these actual sources through CORBO_STDLIB_DIR and
checks/builds/runs them through the normal driver. It checks argument restitution,
unit enum selection, duration conversions and fatal overflow. There is no
alternate std parser or source-to-C++ path. The whole constant model remains
**provisional and to be challenged**.

## Native implementation and remaining boundaries

The selected source interface is `@c`, `@c++` and `@asm`, always inside
`unchecked`, with `addrof(value)` and inverse `valueof<T>(address)`. Address
operands enter C++ as constant pointer bindings: assigning the pointer is rejected,
while writing through it is possible. This is an unchecked responsibility boundary,
not a checked reference type or an inference of ownership from foreign bytes.

C++ blocks with scalar/address operands and addrof have source-to-binary tests.
C emission, assembly emission, valueof execution and direct aggregate operands
remain explicitly unsupported. See [Stage 65](../docs/stages/65-native-blocks.md).
These execution boundaries must be completed before the whole migration is done.

The runtime implementation is maintained in `native/runtime/`, and generated
C++ access helpers in `native/compiler-support.hpp`. The driver packages these
same public sources; there is no separate hidden compiler implementation.
Compiler-generated state machines, finalizers and ABI glue remain compiler work.

Sequence length, initialization/growth and finalization must use their shared
bounded sequence primitives. Native code cannot invent checked initialization,
move a live payload, discard restitution obligations or substitute native sizeof
for the compiler ABI. Platform and external interfaces retain explicit target,
effect and failure contracts.

Explicit `()` types/values and reserved return/break/continue are implemented.
Result/Option, I/O options and clock/Instant have source-to-native tests.
Timer/sleep is installed in src/time/timer.crb. The shared planner proves finite
reuse of repeated call-result storage, tracking origins across ownership
convergence and preserving original addresses. Native tests exercise repeated
waits, sleep, and clock failure inside wait with receiver restitution. No alternate
Timer implementation or hidden error allocation is used. Stage 70 documents it.

Cumulative Error integration and implicit from selection are deferred. Migration
continues with ordinary explicitly declared errors, compatible question propagation
and source-written mappings. No Error stub or hidden cumulative storage is installed.
The retained ideas are in [the design record](../docs/design/error-absorption.md).
The generic/IPv4 parser growth regressions are fixed through shared primitive
input prediction and recorded in stage 69.

The IPv4 batch packs octets in network order without assuming host byte order.
It preserves ports including zero and 65535, and retains input acquisitions only
for each ordinary call. Native conversions operate on scalars through addrof;
there is no aggregate memcpy or compiler-recognized address type. Source tests
check/build/run the installed complete module. SocketAddr::parse is not exported
yet: byte length/index access awaits the common sequence interface, alongside
Vector/String initialization and growth. `push(self, item: retain T)` is approved;
its shared inserted-possession representation and ownership primitive are
implemented, together with source call selection, typing and ownership lowering.
Finite prefixes pass check through memory and constants. Source-to-binary append,
finite repeated insertion and saved incoming-prefix finalization remain pending;
native growth authority now uses the validated ABI 3 bounded-position extension.
Finite link-cell insertions now retain stable item reservations through returns
and child scopes, including nested obligations and growing-field capacities.
Scalar cell initialization now uses the existing copy primitive with a fresh
checked destination, including raw `[u8]`; its earlier placement blocker is removed.
See [Stage 73](../docs/stages/73-sequence-item-placement.md).
The len/capacity queries and pop extraction require separate validation. See
STD-001 through STD-006 in [the issue ledger](../docs/ISSUES.md).

SocketError and Datagram are also installed: the Os variant preserves its i64
code, and datagram/count/sender retain the existing packed peer format. Native
scalar conversion checks count representability before writing usize. These data
APIs do not implement socket creation, send or receive. Their actual-source
check/build/run regression covers every error variant and sender/port boundaries.

Darwin descriptor operations now continue the migration after Timer: stats,
seek, close, sync_all and unsupported_permissions are ordinary std functions
with visible native implementation. Native ABI structs remain inside unchecked;
only typed scalar outputs cross into Corbo tuples. Handle/origin narrowing is
checked, negative errno status is preserved, close is not retried, and sync_all
retains fsync plus F_FULLFSYNC with EINTR retry. The native regression uses a real
temporary file, verifies byte counts and offsets, and checks invalid/closed
handles. Path and buffer operations remain pending the shared sequence interface.
This batch is Darwin-only; no Linux or Windows execution is claimed.

Other reference differences must be addressed as they are reached: source
references/mut, fixed-array forms, numeric casts, expression-valued if/match,
implicit returns and compiler-provided container names. Do not retain native
memcpy/sizeof or empty Vector/Pool declarations as substitutes for Corbo layouts
and ordinary std types. No additional language rule is inferred from old source.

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
| `bytes/content_eq.crb` | Pending | refs |
| `collections/string_value.crb` | Pending | native C++, refs, fixed arrays |
| `collections/vector_value.crb` | Pending | native C++, refs |
| `collections.crb` | Pending | refs, fixed arrays |
| `compression/gzip/entropy.crb` | Pending | refs, fixed arrays, casts |
| `compression/gzip/gzip.crb` | Pending | refs, fixed arrays, casts |
| `compression/gzip/stream.crb` | Pending | refs, casts |
| `compression/zstd/bits.crb` | Pending | refs, fixed arrays, casts |
| `compression/zstd/checksum.crb` | Pending | refs, casts |
| `compression/zstd/dictionary.crb` | Pending | refs, fixed arrays, casts |
| `compression/zstd/encode.crb` | Pending | refs, fixed arrays, casts |
| `compression/zstd/entropy.crb` | Pending | refs, fixed arrays, casts |
| `compression/zstd/frame.crb` | Pending | refs, casts |
| `compression/zstd/huffman.crb` | Pending | refs, fixed arrays, casts |
| `compression/zstd/stream.crb` | Pending | refs, casts |
| `compression/zstd/tables.crb` | Pending | refs, fixed arrays |
| `compression/zstd/zstd.crb` | Pending | refs, fixed arrays, casts |
| `crypto/aes/aes.crb` | Pending | refs, fixed arrays, casts |
| `crypto/aes/cbc.crb` | Pending | refs, fixed arrays, casts |
| `crypto/aes/gcm.crb` | Pending | refs, fixed arrays, casts |
| `crypto/aes/ghash.crb` | Pending | refs, fixed arrays, casts |
| `crypto/aes/hardware.crb` | Pending | native asm, refs, fixed arrays |
| `crypto/argon2id/argon2id.crb` | Pending | refs, fixed arrays, casts |
| `crypto/argon2id/blake2b.crb` | Pending | refs, fixed arrays, casts |
| `crypto/md5/md5.crb` | Pending | refs, fixed arrays, casts |
| `crypto/p256/der.crb` | Pending | refs, fixed arrays, casts |
| `crypto/p256/key_der.crb` | Pending | refs, fixed arrays, casts |
| `crypto/p256/p256.crb` | Pending | refs, fixed arrays, casts |
| `crypto/p256/point.crb` | Pending | refs, fixed arrays, casts |
| `crypto/p256/signature.crb` | Pending | refs, fixed arrays, casts |
| `crypto/p256/words.crb` | Pending | refs, fixed arrays, casts |
| `crypto/pbkdf2/pbkdf2.crb` | Pending | refs, fixed arrays, casts |
| `crypto/pkcs8/pkcs8.crb` | Pending | refs, fixed arrays, casts |
| `crypto/random/random.crb` | Pending | refs |
| `crypto/rsa/rsa.crb` | Pending | refs, fixed arrays, casts |
| `crypto/sha256/compression.crb` | Pending | refs, fixed arrays, casts |
| `crypto/sha256/hardware.crb` | Pending | native asm, refs, fixed arrays |
| `crypto/sha256/hkdf.crb` | Pending | refs, fixed arrays, casts |
| `crypto/sha256/hmac.crb` | Pending | refs, fixed arrays |
| `crypto/sha256/sha256.crb` | Pending | refs, fixed arrays, casts |
| `crypto/sha3/permutation.crb` | Pending | refs, fixed arrays |
| `crypto/sha3/sha3.crb` | Pending | refs, fixed arrays, casts |
| `crypto/sha3/shake.crb` | Pending | refs |
| `crypto/sha384/hkdf.crb` | Pending | refs, fixed arrays |
| `crypto/sha384/hmac.crb` | Pending | refs, fixed arrays |
| `crypto/sha512/compression.crb` | Pending | refs, fixed arrays, casts |
| `crypto/sha512/sha512.crb` | Pending | refs, fixed arrays, casts |
| `crypto/x509/certificate.crb` | Pending | refs, fixed arrays, casts |
| `crypto/x509/extensions.crb` | Pending | refs, fixed arrays, casts |
| `crypto/x509/identity.crb` | Pending | refs, casts |
| `encoding/base64/base64.crb` | Pending | refs, fixed arrays |
| `encoding/binary/binary.crb` | Pending | native asm, refs, casts |
| `encoding/binary/orders.crb` | Pending | refs |
| `encoding/der/der.crb` | Pending | refs, casts |
| `encoding/hex/hex.crb` | Pending | refs |
| `encoding/pem/pem.crb` | Pending | refs, fixed arrays, casts |
| `env/args.crb` | Pending | refs |
| `io/asyn/buffered/buffered.crb` | Pending | refs, casts |
| `io/asyn/file.crb` | Pending | refs, casts |
| `io/buffered/buffered.crb` | Pending | refs, casts |
| `io/file.crb` | Pending | refs, fixed arrays, casts |
| `io/options.crb` | Complete — `src/io/options.crb` | ordinary ownership and public methods |
| `iter/iter.crb` | Pending | refs, casts |
| `net/asyn/tcp/socket.crb` | Pending | refs |
| `net/asyn/udp/socket.crb` | Pending | refs |
| `net/http/http.crb` | Pending | refs, fixed arrays, casts |
| `net/ipv4/address.crb` | Partial — Addr/SocketAddr construction, metadata and from_parts in src/net/ipv4/address.crb; text parse pending | numeric native conversions visible in std |
| `net/socket.crb` | Complete — src/net/socket.crb | ordinary error payloads, metadata, checked native scalar conversions |
| `net/tcp/socket.crb` | Pending | refs |
| `net/tls/codec.crb` | Pending | refs, fixed arrays, casts |
| `net/tls/handshake.crb` | Pending | refs, fixed arrays, casts |
| `net/tls/keys/keys.crb` | Pending | refs, fixed arrays, casts |
| `net/tls/openssl/connection.crb` | Pending | refs, casts |
| `net/tls/openssl/openssl.crb` | Pending | native asm, refs |
| `net/tls/record/record.crb` | Pending | refs, fixed arrays, casts |
| `net/tls/transport.crb` | Pending | refs, casts |
| `net/udp/socket.crb` | Pending | refs |
| `num/min.crb` | Complete — `src/num/min.crb` | ordinary syntax rewrite |
| `runtime/metrics/metrics.crb` | Pending | native C++, refs |
| `sync/asyn/channel/channel.crb` | Pending | native C++, refs |
| `sync/asyn/mutex.crb` | Pending | native C++, refs, casts |
| `sync/channel/channel.crb` | Pending | native C++, refs |
| `sync/mutex.crb` | Pending | native C++, refs, casts |
| `sys/file.crb` | Pending | refs |
| `sys/net/asyn/iocp.crb` | Pending | native asm, refs, fixed arrays, casts |
| `sys/net/asyn/socket.crb` | Pending | refs, fixed arrays, casts |
| `sys/net/reactor/iocp.crb` | Pending | native asm, refs |
| `sys/net/reactor/queue.crb` | Pending | native asm |
| `sys/net/socket.crb` | Pending | refs, fixed arrays, casts |
| `sys/time/time.crb` | Partial — POSIX clock/pause in `src/sys/time/time.crb`; other platforms pending | native boundary rewrite |
| `sys/unix/file.crb` | Pending | refs, casts |
| `sys/unix/linux/x86_64/file.crb` | Pending | native asm, refs |
| `sys/unix/linux/x86_64/socket/abi.crb` | Pending | native asm, refs, casts |
| `sys/unix/native/file.crb` | Partial — stats/seek/close/sync_all/unsupported_permissions installed; path and buffer operations pending | visible native C++ scalar ABI |
| `sys/unix/native/socket/abi.crb` | Pending | native asm, refs, casts |
| `sys/unix/random/random.crb` | Pending | native asm, refs |
| `sys/win/file.crb` | Pending | refs |
| `sys/win/native/file.crb` | Pending | native asm, refs, fixed arrays |
| `sys/win/native/file_security.crb` | Pending | native asm, refs, fixed arrays |
| `sys/win/native/positioned.crb` | Pending | native asm, refs |
| `sys/win/native/socket/abi.crb` | Pending | native asm, refs, casts |
| `sys/win/random/random.crb` | Pending | native asm, refs |
| `text/slice_error.crb` | Complete — `src/text/slice_error.crb` | ordinary syntax rewrite |
| `text/split.crb` | Pending | refs |
| `text/utf8.crb` | Complete — `src/text/utf8.crb` | ordinary syntax rewrite |
| `time/asyn/asyn.crb` | Pending | refs, casts |
| `time/time.crb` | Complete — Duration, Instant, Timer and sleep installed | current contracts, shared repeated-result storage |

Array partial availability now accepts distinguishable element/byte-range loans
and scalar copies through source check/memory planning. Dynamic stored-composite
identity and executable element selection remain explicit boundaries; this does
not yet unblock executable Vector/String push. See
[Stage 74](../docs/stages/74-array-partial-availability.md).
