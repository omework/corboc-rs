# 107 — Standard library migration with the compiler frozen

This snapshot predates [installed buffered streams](109-buffered-streams.md)
and [iterator chains, streaming compression and certificate keys](110-stdlib-streams-and-keys.md).
Use the migration ledger for current counts and module status.

The baseline is b719982. All installed Corbo files use the ordinary package
driver, typed contracts, validation, physical memory plan and native backend.
The source snapshot and individual migration status live in
[the ledger](../../stdlib/MIGRATION.md).

## Storage contracts

Vector owns a growing sequence. Each push takes a definitive item. Indexing
declares a partial source with the index as its uniqueness key. Length counts
initialized items. Capacity follows the region selected at construction.
Scalar reads copy on assignment. Tests use explicit method calls on Vector
and brackets on primitive sequences.

Algorithm workspaces use ordinary typed regions initialized once to the
required extent. SHA-256 replaces the oldest of sixteen schedule words only
after reading its dependencies. Snapshot initializes a separate hash state
and copies scalars. Finish consumes the state. HMAC feeds its pads directly
to the two hashers. HKDF uses the last completed output block as the next
read-only prefix. That acquisition ends before writing the new block. The
test checks all 42 bytes of RFC 5869 test case 1. Region sizes in the clients
are in bytes. Exhaustion retains the usual fatal bounds behavior.

Encoders accept initialized output bytes. DER checks both the enclosing
limit and the physical length. Base64 uses scalar quartet state. PEM checks
size before encoding, then expands from the end to insert line breaks.
Binary order helpers share prefix checks. Native order is selected using a
scalar on the target. Native scalar bit copies preserve float bit patterns.

## UTF-8 splitting

The private SplitCursor keeps the next byte offset, the leading-empty-piece
flag and the exhausted flag. Each step reads the same valid UTF-8 inputs
and produces a presence flag and two byte offsets. An empty piece differs
from exhaustion. For an empty separator the cursor skips continuation bytes
until it reaches the next scalar boundary. A nonempty match advances by the
full separator width. The split client checks overlapping candidates,
consecutive and trailing separators, empty text, repeated exhaustion and
one- through four-byte scalars.

No input is stored in a field. This operation assumes valid UTF-8 and
provides no escaping text view. A public str iterator still needs a way
to select a bounded text result and preserve its original storage.

## Native boundaries

The Unix file and socket interfaces keep ABI structures inside visible
unchecked blocks. File paths include exactly one final NUL. Empty transfers
never need to index byte zero. File cleanup closes a descriptor once. Socket
tests use only local ephemeral endpoints. PlatformSocket owns the live handle.
The separate Listener and UDP wrappers await verification of nested return
placement. IPv4 text parsing uses the existing 64-bit str address and byte
count inside unchecked code. It reads only initialized bytes. OS entropy
uses bounded getentropy chunks. The DNS syntax check makes no certificate
trust decision.

## Verification

Run `cargo test --test packages` and `python3 stdlib/tests/run.py` from the
root after `cargo build`. The runner builds clients into fresh temporary
directories and requires exit 42. Each case name is selectable. The zstd, fse
and identity cases compile ordinary packages containing exact copies of
the private module sources and a test main. They cover frame sizing,
XXH64, bit windows, predefined tables, normalized count decoding, DNS
matching and DER validity intervals. No complete compression or certificate
verification API is implied.
Successful vectors establish functional behavior for the tested inputs.
No constant-time, audit or full protocol claim follows from those tests.

The [frozen compiler reproducers](../reproducers/std-freeze/README.md)
record outstanding failures outside the installed library. The compiler
and runtime have no std-specific recognition for these ports.

### First migration batch against b719982

| Run | Result | Boundary |
| --- | ---: | --- |
| Package suite | 35 passed | Package resolution, driver and existing native regressions |
| Standalone native clients | 52 | Installed std sources |
| Historical native clients | 3 | Full hex, binary and empty input |
| Private native clients | 24 | Unchanged module files and an in-package test entry |
| Windows | 8 passed | Static check on two architectures |
| Linux | 8 passed | C++ emission on two architectures |

The 79 native clients were exercised incrementally during the port.
Each passing binary returned 42. The socket run required loopback access.
The Argon2id result came from rerunning the same linked binary after a
timeout. These counts exclude the deliberately failing examples under
`docs/reproducers/std-freeze`. The 16 historical source patches there
were checked for clean application without changing installed modules.

## Additional bounded algorithm state

SHA-384 and SHA-512 share eight chaining words, sixteen schedule words and
a split byte counter. Padding writes the original 128-bit bit count. The
HMAC-SHA-384 pad owns 128 initialized bytes. After the inner hash finishes,
XOR changes the pad for the outer hash. The digest replaces the prefix only
after the outer update returns. PBKDF2 keeps the complete previous digest
for the next round even if only one output byte remains. It computes the
one-based counter from the block offset and checks the output limit before
the first write. The HMAC and HKDF tests use Python-generated reference
bytes. One macOS run of the 50-byte HKDF-SHA-384 client took 24 seconds.
This remains a performance concern. The runner allows 240 seconds to compile each client. Execution normally has
a 90-second limit. Selected codec and key tests have 300 seconds, and the
Argon2id vector has 1,200 seconds.

The SHA-3 sponge owns 25 lanes, five column parities and 25 scratch lanes.
The SHA-3 and SHAKE suffixes are distinct. Streaming types use the names
`Sha3x224`, `Sha3x256`, `Sha3x384` and `Sha3x512` because type names in
the frozen grammar reject the old underscore. MD5 retains the existing
legacy checksum contract.

Zstandard bit readers check the bit extent before advancing. Reverse
reads exclude the terminal marker. The FSE builder places rare symbols at
the end, spreads the others and updates the normalized counts in place as
next-state counters. The caller supplies initialized, independent table
and count regions. A failed parse invalidates scratch contents. Empty
or short inputs and unsupported table sizes return failure before use.

X.509 validity requires two complete DER time elements, an inclusive
interval and a valid UTC calendar. Matching a wildcard consumes exactly
one label. No certificate-chain authentication is exposed by these helpers.

## Gzip workspace

The reference Huffman builder used two temporary arrays of 576 words.
The port uses five initialized words per alphabet entry in caller workspace.
The first two words per entry, grouped together, hold leaves and merged
weights. The next two hold parent indexes. The last group holds the code
lengths. The limit of 288 leaves is checked before offset arithmetic. Parent
links always point forward to a created internal node. Each merge decreases
the remaining root count. Stable weight ties choose the earliest node.
The entropy client checks a short workspace, an excessive depth, a valid
tree, a lone symbol and an empty alphabet with the same reused region.

The decoder narrows input and output at each member boundary. A distance
must fit the prefix produced in this member. Forward copying permits a
match to extend itself. The bit cursor preserves the first failure. The
member checks CRC32 and uncompressed size before advancing either prefix.
The gzip and dynamic native clients use independently compressed data and
exercise stored, fixed and dynamic blocks, concatenation, short output,
truncation, invalid coding and checksum mismatch.

Windows file, socket, clock and OS entropy clients passed check for both x86_64 and aarch64.
Windows target emission remains unsupported. The randomness binding requires
BCrypt at link time. No Windows execution is claimed.

## Bounded compression state

The Gzip encoder writes stored blocks or fixed codes and bounded LZ77
matches. Each hash head is initialized before use. A history link is valid
only after its position was recorded, and search stops when the distance
reaches the ring size. Level four and above can reuse the now-dead search
workspace to try a smaller dynamic literal block. The encoder compares the
entire cost before overwriting the first candidate. The public default
requires 36,864 initialized words. The deflate client verifies that the
public API rejects insufficient workspace. It exercises the member writer
with a smaller search window and checks every output byte for stored and
fixed coding. The entropy client tests code assignment. The encode_gzip client initializes
all 36,864 words in a 1 MiB region. It calls public compress with the
default parameters and verifies every byte of the 24-byte member. The
dynamic_encode client checks BTYPE, compression and exact round trip
of a four-symbol, 256-byte input. STD-030 records the larger timeout.

The Zstandard decoder consumes a literal section within its encoded length.
One stream must use all bits up to the marker. Four streams have separate
encoded limits and disjoint output slices. Compressed weights reuse the
normalized-count workspace once FSE construction finishes. The two
interleaved states emit no more than 255 explicit weights. The missing
power of two determines the last weight. Table expansion groups symbols
in increasing weight and symbol order. The huffman and literals clients
check direct nibbles, compressed weights, raw and repeated literals, reuse,
bad weights, missing markers and size mismatches. Remaining sequence and
frame operations are tracked separately in the ledger.

## Certificate extensions

The extension parser accepts at most 64 entries. It checks each canonical
identifier against the preceding bounded prefix. No array of identifier
offsets survives parsing. General names are all validated before returning
a match. The extension test checks CA depth, key usage, server usage, DNS
matching and malformed flags. A caller must discard partial properties
after any failure. A successful parse alone does not establish trust.

## P-256 encoding and BLAKE2b

The public SPKI helper accepts the body of the outer sequence, checks
both object identifiers and validates the bit string framing. The returned
offset does not attest that a point belongs to the curve. Signature
encoding consumes eight 32-bit limbs stored in u64 words, emitting the
minimal positive magnitude directly into a checked destination. Decoding
uses the shared DER unsigned-integer checks and clears stale leading bytes
only after successful validation. The tests cover the high sign bit,
nonminimal padding, a negative integer and truncated storage.

BLAKE2b stores eight chaining words and separate sixteen-word message and
work regions. Each message schedule fits in one word with four bits per
index. A full input block stays pending until another byte arrives or the
hash finishes. The blake test compares 32-byte and 16-byte outputs with
Python hashlib, including a split update across the 128-byte boundary.
Argon2id reuses this implementation for its variable-length hashes.

## Portable AES and TLS

Each AES column is a u32. The substitution operates on all four bytes
with per-byte masks and a fixed loop count. GHASH uses two u64 words
in network order. The first 128 message bits and the first 128 AAD bits
belong to separate padded streams. Their exact lengths in bits enter
the last block. GCM checks its key, tag, nonce and message sizes before
writing. A failed authentication leaves the caller's output intact. The
tests compare both AES block directions, the GHASH intermediate value,
a full AES-128-GCM message and the empty AES-256-GCM tag. The module
import form is `use std::crypto::aes;` followed by
`aes::AES128GCM::new(key)` or `aes::AES256GCM::new(key)`.
The checked sequence lengths replace the former fixed-array spelling.
A constructor given a key of the wrong length leaves its schedule
invalid. Operations then return LengthMismatch. A successful seal
returns an owned Tag whose data contains the 16 bytes.

RecordCipher owns an independent schedule and 12-byte IV. It derives
the nonce from the current direction's sequence and advances only on
success. Short destination errors are retryable. Authentication failure
closes further processing with a sticky failure. The protected client
checks direction, retry, authenticated close_notify and rejection after
close. The cleartext client checks ClientHello, alert metadata, truncated
bodies and overflow. No TCP transport or full TLS session is claimed.

Transcript snapshots preserve the running SHA-256 state. The key schedule
streams label fields into the hash, avoiding a 514-byte concatenation
buffer. Each output block reads the completed previous block before
writing new bytes. The two-block test compares 33 bytes against Python
HMAC including a one-byte context. The early secret uses two independent
zero inputs. Returned secret material owns its initialized bytes.

## TLS key schedule and handshake framing

The SHA-256 schedule derives handshake, master and direction-specific
traffic secrets. Record keys and IVs own 16 and 12 initialized bytes.
The schedule, traffic and verify clients use independently calculated
HMAC values. Finished verification tests a valid message, a changed
last byte and a short message. The hello fixture checks both hello
messages, SNI lengths and malformed share or extension encodings.
The share points to SEC1 bytes in the message by offset. Validation
of a peer's public key and trust chain belongs to the handshake.

## One-shot readiness

The queue keeps the scheduler token separate from the low readiness
bits on kqueue and epoll. Target conditions select entire native blocks.
The reactor fixture uses a pipe to check delivery, explicit rearming and
invalid tokens. It ran on macOS and on Linux x86_64 and aarch64. Registering a suspended task and waking it requires the
executor interface. The pipe test does not exercise task suspension.

## Certificate framing

Certificate::from_message validates the outer handshake length, the request
context, the list length and each nonempty entry. An owned sequence of 32
offsets stores the two half-open intervals per entry for at most eight
entries. The message remains independent. The certificate client checks
context and entry ranges, rejects truncated extension data and distinguishes
the unextended server profile from a certificate carrying extensions.
These offsets identify bytes for later DER checks. They confer no trust.

## Dictionary and finite workspace initialization

The dictionary fixture supplies four distinct tables plus one region reused
for Huffman weights and normalized FSE counts. A formatted dictionary must
supply an ID, four valid tables and three nonzero distances into its content.
Only after those checks succeed does the decoder install the logs and repeat
distances. Scratch contents are unspecified on failure. The dictionary client
verifies a valid header, an out-of-range distance, a raw dictionary and a
hash spanning the dictionary and input. It checks that an invalid distance
does not overwrite the previous state.

The public dictionary clients use the nine raw bytes `abcabcabc` with
a 15-byte input consisting of five repetitions of `abc`. At distance six
the decoder first reads from dictionary history, then continues with an
overlapping copy from its own output. The encoder checks all 24 frame bytes.
The decoder receives the independently specified frame and checks all 15
output bytes. This fixture also decodes with zstd 1.5.7 using the same raw
dictionary. The formatted dictionary path has private helper tests only.

```text
28 b5 2f fd 84 38 0f 00 00 00 3d 00
00 00 01 54 00 03 0c 09 d7 ac 65 b5
```

For an algorithm with a fixed workspace requirement the caller can initialize
a region in finite chunks. For example, eight calls adding 32 words each
initialize 256 words. Every insertion goes through the checked sequence
operation. Region capacity includes the compiler's item storage costs. The
number of initialized words and the capacity in bytes are distinct.

## Zstandard block and frame coding

The decode_zstd client initializes its full 128 KiB literal workspace
using ordinary sequence pushes. It decodes a skippable frame followed
by raw, run-length and compressed blocks in separate frames. It also
checks short workspace rejection. A frame's input and output cursors
advance together. Each decode_frame call receives a new output prefix
so a match cannot reach a previous frame. Only dictionary content
after the validated header can extend that history. Each block keeps
its input cursor, literal progress, written extent and first error.
Separate FSE cursors for lengths, offsets and matches permit table
reuse across sequences. The sequences test exercises the three RLE
tables, repeat modes, overlapping copy and an invalid bitstream marker.

The encoder uses a 4,096-entry hash table and 32,768 predecessor slots.
Only the heads need clearing. Each ring link becomes readable after its
position has been inserted. The decoder and encoder use the same length
and distance alphabets. The encode_zstd fixture checks all 23 bytes of
an encoded match and checksum. The expected frame was decoded independently
with zstd 1.5.7. The zentropy fixture compares a one-stream literal section
with a direct two-symbol weight table against independently decoded bytes.
It also checks an insufficient destination and a symbol beyond the direct
header alphabet. With 1,024 alternating bytes the block switches to four
streams. The client checks the 148-byte block, including all three jump
lengths, four end markers and the final zero sequence count. A 147-byte
destination is rejected before the first write. The reference zstd tool
decoded the expected block with frame header `28 b5 2f fd 60 00 03` to
the same 1,024 bytes. Large windows and streaming interfaces need separate
coverage. The complete native tests can take
minutes with a debug compiler.

## Padded CBC and password-protected key containers

Both CBC operations require 32 key bytes and 16 IV bytes. The old fixed
lengths are validated on entry with LengthMismatch. A bad PKCS#7 suffix
causes the decrypted prefix to be cleared before InvalidCiphertext is
returned. The test compares encryption with OpenSSL and checks decryption,
a changed IV, bad lengths and a short output. This portable implementation
has no timing or audit claim.

The PKCS#8 functions take initialized output and, for PEM, a separate DER
scratch buffer. Encryption gets salt and IV material from std randomness.
The parser checks PBES2 parameters and enforces the caller's iteration limit
before running PBKDF2-HMAC-SHA-256. A successful decryption checks the
PrivateKeyInfo envelope. CBC provides no authentication. The DER and PEM
fixtures use synthetic data and one iteration solely to test framing and
round trips. They exercise a changed identifier, a smaller work limit
and a malformed PEM boundary.

## HTTP and file paths

The private http test supplies complete lines without CRLF. It checks request
and response syntax, status extraction, decimal length overflow, hexadecimal
chunk sizes and conflicting or repeated length declarations. The private BodyCursor now works on an initialized, unchanged message.
Its position is relative to that input. A section accepts at most 100
fields, 8,192 bytes per line before CRLF and 32,768 bytes overall including
CRLF. A successful read stops at an output or chunk boundary. It consumes
the next chunk delimiter on demand, validates trailers and preserves any
pipelined suffix. Zero-size output consumes nothing. Discard the cursor
after an error. This covers explicit length and chunked framing. Public
streaming, connection-close and request-specific response behavior remain
outside the cursor. The former reader stored temporary acquisitions in
fields, contrary to CORE-07. [Stage 112](112-http-streams.md) covers the
scoped stream reader, public request and response factories and the
compiler fixes for nested scoped results (STD-054 and STD-056).

Path reads bytes through the current str descriptor inside unchecked.
It validates the byte count before initializing the sequence, rejects
embedded NULs and writes a terminator. Only the returned prefix may be
passed to a platform operation. The Unix descriptor API and this path
helper have separate native clients.

[File](../../stdlib/src/io/file.crb) owns one platform File, which closes
its descriptor or Windows handle pair through ordinary cleanup. The wrapper
checks permissions, access flags and signed offset limits. Positioned I/O
leaves the sequential cursor intact. The helper open_descriptor inspects
a platform failure by temporarily matching the result, writes the negative
OS code if present, then returns the whole result. On failure a zero status
means InvalidPath. On success the fresh call's payload can be retained in
the wrapper. This preserves CORE-07 without error absorption (STD-031).
The public_file client verifies creation, reads and writes, seek, size,
truncate, sync, rename, reopening and deletion in an isolated directory.
It rejects a negative absolute seek, an overflowing positioned read,
oversized truncation and a positioned write on a read-only file. The
public_file_errors client checks invalid options, permissions, empty paths
and the OS error on a missing file. See STD-057 for the enum forwarding
limitation. Windows checks and Linux C++ emission are separate from native
execution on macOS.

## Argon2id and BLAKE2b

Each logical block occupies 128 initialized u64 cells of the workspace.
The caller supplies whole blocks. The pass count and lane count are explicit.
The initial digest uses the original memory cost. Four equal segments per
lane determine the working prefix. The final pass clears that prefix after
XORing the last block of each lane and deriving the tag. A workspace tail
outside complete segments remains untouched. Internal hash and addressing
buffers use bounded sequences whose cells are initialized before use.

The native client checks short workspace rejection, the full tag and the
used workspace. The same binary that timed out after 300 seconds finished
in 637.4 seconds with exit 42 on macOS. This makes the current implementation
impractical even for small workloads. The test parameters below are solely
for comparing the algorithm with the installed OpenSSL.

```sh
openssl kdf -keylen 16 -kdfopt pass:password -kdfopt salt:12345678 \
  -kdfopt iter:1 -kdfopt memcost:8 -kdfopt lanes:1 ARGON2ID
```

The expected output is `90f044360a5724acc7a095a54884f725`. Additional lanes
and passes need their own evidence. Clearing checks the observable workspace
bytes and provides no secure-erasure guarantee for internal temporaries.

## Key and certificate formats

RSA import validates the canonical integer sequence, including the version
for private keys and odd nontrivial first two components. Wrapped inputs
must have the rsaEncryption identifier with NULL parameters. PEM labels
select PKCS#1 or the matching wrapped type. Four native clients exercise
public and private DER and both PEM label families using synthetic integers.
These functions only translate containers.

P-256 limbs use eight initialized u64 cells with 32 significant bits per
cell. Multiplication has 17 cells of scratch. Square and doubling take a
single input and explicitly copy eight scalars for the second operand.
The point test checks the generator, a changed coordinate, and addition
with the identity. The public DER client reads a standard base point,
rewrites the entire SPKI into zeroed storage and rejects a modified point.
The PEM client writes the same key, reads it back and compares all 65 bytes
of the uncompressed SEC1 point via len and index. These tests cover public
keys. Signature checks, key agreement and signing remain unverified.

The shared P-256 SPKI parser checks identifiers and bit-string bounds.
The X.509 v3 reader imports that parser directly. It records
offsets for issuer, subject, signed bytes, key and signature. It enforces
serial, validity, distinguished name, extension and algorithm constraints.
Its synthetic fixture contains no usable signature. A successful parse
does not authenticate a peer.

## Platform target matrix

`python3 stdlib/tests/targets.py` selects four source clients, two architectures
and two targets. It runs check for Windows and emit-cpp for Linux. The Linux script also builds, links and runs both architectures. Windows C++ has not been compiled
or linked. Windows still needs platform library linkage and OS tests.

File owns one synchronous handle and one reopened OVERLAPPED companion.
Each positioned operation waits for its own event and closes it. Explicit
permissions construct a protected DACL from the effective token and compare
the opened file's owner, group and ordered entries. The descriptor uses a
640-byte initialized region. UTF-16 and OS structures remain in the native
call. Winsock uses a startup count per acquired socket, including accept.
PlatformSocket ends each handle and balances startup. Both platform ABIs
distinguish zero-capacity receive from a zero-length packet using a single
local byte. The macOS loopback test exercises both outcomes.


## Private client scope and installed clients

The `finished`, `hello`, X.509 and P-256 private tests place the entry
and unchanged module files in one source scope. This keeps local
datastack policy visible where scratch is allocated. The test runner
uses the normal build command with the installed std for dependencies.
The separate multi-file private package still fails in planning (STD-037).
Public clients use installed imports directly. Private tests cannot prove
public API availability or package behavior.

## P-256 keys and certificate inputs

SigningKey.from_bytes checks a 32-byte big-endian scalar before installing
eight words in owned storage. Key generation fills all 32 bytes from the
platform source and retries an out-of-range value. EphemeralKey.agree
consumes the ephemeral key. Its caller supplies 32 initialized output
bytes. Unencrypted SEC1 and PKCS#8 readers validate the envelope, version,
named curve, scalar and any embedded point. PEM decoding leaves private
bytes in the caller's scratch. No erasure or timing guarantee is claimed.

The `private_scalar`, `private_der` and `private_pem` tests cover sampling,
invalid scalars, both envelope and label families without embedded public
points, malformed input and undersized output. Successful exports with
derived points and agreement require full scalar multiplication.

Signing uses the fixed-width SHA-256 digest and deterministic HMAC nonce
sequence of RFC 6979. The `nonce` client compares all 32 bytes of the
P-256 sample independently of the point operations. The `sign` and
`ecdsa` clients use the same published vector for DER and verification.
`scalar` checks the full uncompressed point for scalar two and `agreement`
checks its x coordinate. Treat the full operations as experimental until
these end-to-end results have been verified.

X.509 Certificate owns its parsed fields, the encoded point and a SHA-256
fingerprint. Every operation using stored offsets first checks the original
length and digest. `cert_der` modifies the input after parsing and checks
that export leaves the destination intact. `cert_pem` reimports the PEM,
compares all 200 DER bytes and checks the absent SAN. The synthetic point
and signature confer no trust. `path_rules` checks nonempty, ordered range
pairs for at most eight certificates, contiguous DER envelope scanning,
path length, CA and key usage constraints. A full trust decision must
also verify the signatures, hostname and chain to the supplied anchor.

## TLS authentication messages

`finished` checks the 36-byte TLS 1.3 Finished framing, expected MAC,
tampering and length rejection. It compares the CertificateVerify input
including padding, server context, separator and transcript hash, checks
the negotiated scheme and nested signature length and verifies the byte
beyond the output. The tests use no transport. These checks alone cannot
authenticate an endpoint.

## Linux native execution

`sh stdlib/tests/linux.sh` selects amd64 and arm64 in turn. Docker may
need to fetch the Rust image before launching the isolated container.
The compiler build is offline. Source mounts are read-only and the build,
link and execution directories live on temporary storage. The container
has only loopback networking. Each target ran clock, random, files,
sockets and reactor, including TCP and UDP and one-shot epoll. The
x86_64 run used emulation on an ARM64 development machine. No Windows
execution or high-level socket wrapper is implied.

## Additional migration regressions

The package suite passed all 35 tests. The Linux runner passed five
clients on each of two architectures. The following 13 additional
native clients returned 42 on macOS, exercised incrementally. This list
records distinct client names, including private helpers.

| Clients | Evidence |
| --- | --- |
| http_limits, http_body, http_errors | Imported limits, bounded reads, framing and error paths |
| private_scalar, private_der, private_pem | Scalar validity, sampling, key envelopes and error handling |
| key_errors, nonce, multiply_step | Refusal of malformed input and short buffers, deterministic nonce and both bit choices |
| cert_der, cert_pem, path_rules | Input matching and export, interval and usage restrictions |
| finished | Finished bytes and message checks, CertificateVerify input framing |

Thirteen existing clients also passed with the revised imports. They were
`certificate`, `dns`, `extensions`, `hello`, `http`, `identity`, `limbs`, `p256`,
`p256_pem`, `point`, `signature_der`, `spki` and `x509`.

The current runner has 92 default cases and four additional full P-256
vectors. The 13 new passes and the previous 79 belong to separate runs.
The short multiply_step execution took 31.06 seconds for two transitions
under concurrent load. A full multiplication uses 256. The scalar test
exceeded the initial 1,200-second execution limit. The other three linked
and started but were stopped before completion (STD-043). Select an extended
vector explicitly, for example
`python3 stdlib/tests/run.py --run-timeout 28800 ecdsa`.
