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

The byte batch adds ordinary Corbo `std::bytes::content_eq` with actual-source
check, C++ emission, native build and execution. It covers empty data, equal bytes,
first/middle/last mismatches, length mismatches and narrowed range capacities.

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

## Provisional return ownership declarations

The Stage 83 migration declares `#(return: left | right)` on min_i64, exact
self-field sources on Duration/FileStats/SocketAddr getters, and the retained
deadline on Timer construction/at. These are visible source contracts, consumed
by the ordinary signature/type/ownership pipeline. A caller's scalar assignment
still copies; direct returns preserve their source acquisition. Transporting a
retain input records identity and creates no restitution obligation.

The notation remains provisional. Element/variant-payload source selectors await
user decisions. Conditional `when` clauses have been removed from return
annotations; only source paths, alternatives and joint groups remain.
Contract-only caller enforcement remains unfinished. Do not broaden a selected
source to its whole parent or infer an extra public clause by inspecting the
callee body.
Nine affected driver integration cases pass, including imported selectors/getters,
IPv4/I/O metadata, duration overflow and Timer success/error restitution through
native execution. Two compiler native fixtures still require unselected return
source forms; this batch does not complete level analysis or std migration.
See [Stage 83](../docs/stages/83-return-annotations.md).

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
yet: its rewrite is still pending. Common sequence length and scalar index access
are now executable; Vector/String initialization and growth remain in progress. `push(self, item: retain T)` is approved;
its shared inserted-possession representation and ownership primitive are
implemented, together with source call selection, typing and ownership lowering.
Finite tracked prefixes now pass check, emission, build and native execution.
General repeated insertion and saved incoming-prefix finalization remain pending;
native growth authority now uses the validated ABI 3 bounded-position extension.
Finite link-cell insertions now retain stable item reservations through returns
and child scopes, including nested obligations and growing-field capacities.
Scalar cell initialization now uses the existing copy primitive with a fresh
checked destination, including raw `[u8]`; its earlier placement blocker is removed.
See [Stage 73](../docs/stages/73-sequence-item-placement.md).
The user approved read len/capacity queries; they are implemented through native
execution, with capacity restricted to the narrowed extent of partial ranges.
Pop extraction still requires a contract decision. See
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
handles. Path and buffer operations remain unported; completion of finite sequence
access does not implement their native resource contracts.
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
| `bytes/content_eq.crb` | Complete — `src/bytes/content_eq.crb`, actual-source native regression | ordinary read contracts and checked scalar indexing |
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
| `encoding/binary/binary.crb` | Blocked byte/bool candidate in `docs/reproducers/std-binary/` — guarded known-empty indexing loses its length predicate; OWN-011 | wider formats remain pending; full failed client preserved |
| `encoding/binary/orders.crb` | Pending | refs |
| `encoding/der/der.crb` | Pending | refs, casts |
| `encoding/hex/hex.crb` | Candidate in `docs/reproducers/std-hex/` now passes normal native compilation and the full client returns 42; compiler blockers STD-012/MEM-006 resolved by Stage 80 | full source retained; installation/migration remains separate |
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
and scalar copies through the complete native pipeline. Dynamic stored-composite
identity and uncertain competing runtime regions remain explicit boundaries; this does
not yet unblock executable Vector/String push. See
[Stage 74](../docs/stages/74-array-partial-availability.md).

The hex candidate is not a completed installed API. Its full combined client is
retained for diagnosis; ownership replay expansion and the isolated decoder's
RepeatedEscape are tracked separately in [the issue ledger](../docs/ISSUES.md).
No loop cap, native hex replacement or skipped semantic stage resolves them.
The approved scalar-prefix coverage proof is implemented and tested (Stage 76):
nibble retains four complete return witnesses and drops 24 redundant prefixes.
A complete-client retry still grew to about 5 GiB and was stopped. Shared
append-only histories are now implemented first. The unchanged complete client
ran 38.20 seconds at 5.98 GiB peak RSS and stopped at the existing ownership-state
budget; the isolated module still reaches RepeatedEscape in memory planning.
The subsequently approved compact representation separates current facts, access
effects and lifetime/requirement witnesses and shares immutable current snapshots
(Stage 78). A fresh full-client build took 28.63 seconds / 298.05 MiB and still
hit the unchanged ownership budget. Isolated decode took 11.37 seconds / 103.25 MiB
and still failed MEM-006. These are single-run observations, not a controlled
paired benchmark. Hex remains blocked with its complete client preserved. See
[the measurement](../docs/measurements/78-compact-ownership-hex.json).

After Stage 78's full hex measurement, migration resumed with the binary byte/bool
API candidate. Its module checks, but calling a guarded byte read with known empty
input is rejected before emission (OWN-011). The candidate, minimal reproducer and
full attempted native client are preserved under docs/reproducers/std-binary; no
incomplete API is installed. Shared guarded length/access requirements are the
next proof representation gap, not permission to relax bounds or use native code
to avoid validation.

Stage 79 implements CanBe and shared conditional acquisition relationships,
including boolean call/copy predicates. All required proofs and the original
state budget remain. The unchanged full client still fails ownership validation:
28.57 seconds / 356.70 MiB, compared serially on the same host with the saved
Stage 78 binary at 27.43 seconds / 298.00 MiB. This run shows no performance gain;
the kernel still checks each reachable combination. Isolated decode still fails
MEM-006 (11.42 seconds / 103.23 MiB). See
[Stage 79](../docs/stages/79-conditional-ownership.md) and
[the measurement](../docs/measurements/79-canbe-ownership-hex.json).
Hex and the OWN-011 binary candidate remain outside installed std; this batch
does not mark either migration complete or bypass its remaining proof obligations.


### Stage 80 normal integration

The approved evolving scope state and conditional stacks now drive normal
ownership flow, callable/cleanup/cancellation execution and proof consumers.
Canonical case enumeration and instruction ownership snapshots are test-only
oracles. Recursive input modes and correlated field/prefix equations retain
complete construction/lifetime/restitution witnesses and require discharged
simulation certificates. Memory queries consume saved resource fields directly.

The original complete hex client now builds and returns 42 through the normal
pipeline. Its native package regression is active, and the original isolated
module build checks success rather than the old RepeatedEscape diagnostic.
Neither source was shortened or replaced by a native algorithm. The compiler
blockers above are historical; Stage 80 records the final verification and paired
measurement. Installing the candidate and finishing other std modules remain
separate migration work. Binary's numeric-predicate issue OWN-011 remains explicit.
