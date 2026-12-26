# Stage 111 — Stream records, certificate verification and target instructions

The standard library uses the ordinary package driver and the compiler and
runtime from 1431ae0. The execution cost described in STD-048 is deferred.
The modules below make no changes to native runtime state.

## Signed data in a single buffer

[Certificate.verify_issued_by](../../stdlib/src/crypto/x509/encoded.crb)
first checks the stored length and SHA-256 fingerprint of both original DER
inputs. Replacing the input after parsing yields InvalidCertificate. A name
mismatch, invalid issuer point, malformed signature or failed signature
check returns false. This method checks one link. It makes no decision about
whether the issuer is trusted.

[P-256](../../stdlib/src/crypto/p256/signature.crb) shares signature decoding,
scalar validation and the group operation between separate-buffer and
single-buffer verification. For a common backing, verify_sha256_ranges
requires ordered, half-open message and signature intervals within the
initialized bytes. It decodes the canonical DER pair before hashing so an
invalid signature still fails first. Only the two decoded scalars survive
that read. The second acquisition hashes the signed interval alone, including
the original TBS tag and length and excluding the algorithm and signature
envelopes. No two dynamic intervals of one input are acquired together.

[Server path validation](../../stdlib/src/crypto/x509/path.crb) accepts one to
eight leaf-first certificates. validate_server_chain discovers the envelopes
in concatenated DER. validate_server_path accepts ordered offset pairs with
gaps for TLS extensions. Each entry must be nonempty and fit the input. The
leaf must satisfy the server profile and DNS subject alternative name. The
checker walks issuer names, time and usage checks, path-length limits and
signatures up to the supplied anchor. A matching anchor inside the chain
must be the final entry. An external anchor is supplied separately in both
forms. Offsets from a parsed subrange are relative to that subrange. The
chain walker adds its start exactly once for accesses to the full input.

[TLS Certificate.server_key](../../stdlib/src/net/tls/certificate.crb)
checks the framing of the supplied message and its saved bounds before
using them. It rejects nonempty request contexts and unsupported entry
extensions. Authentication failures stay explicit. This implements the
limited P-256 profile of the source library. The native tests cover rejection
and input binding. Successful signed-chain execution, general PKI support
and an authenticated end-to-end TLS session remain unverified. Do not rely
on these experimental APIs to establish production trust.

## Blocking records

[Transport](../../stdlib/src/net/tls/record/transport.crb) uses the same
typed read and write requirements as the buffered stream adapters. The
generic arguments are the stream error and the stream type. Each call
acquires the stream temporarily. No descriptor escapes the call.

- read_exact accepts an initialized half-open destination. Empty reads
  require no stream call. A zero count before completion means Truncated.
- read_record reads five bytes and checks the declared body limit before
  reading the body. A small header destination consumes nothing. A small
  body destination can leave the stream after the header.
- write_record validates the complete frame before writing any prefix.
  Both directions retry short progress. Excess counts, zero write progress
  and underlying errors become Transport.
- [RecordCipher](../../stdlib/src/net/tls/record/cipher.crb) checks direction
  and status before consuming input. Once a seal succeeds, a failed write
  leaves the sender failed. After a receive starts consuming a header,
  transport or opening errors leave the receiver failed. Reusing the
  direction cannot retry a consumed sequence number. close_notify sends a
  protected alert and closes the write direction on success.

The test streams deliberately fragment writes and reads. protected_io
also corrupts a tag and checks authentication failure, unchanged output
and a rejected second read. They run through
the ordinary generated binary without network access. The separate TCP
Connection wrapper still has a placement blocker.

## Handshake transport

[Flight and MessageCursor](../../stdlib/src/net/tls/transport.crb) keep
separate offsets for a decrypted fragment and the current handshake
message. A four-byte header determines the expected size. Check its type
and the initialized output length before accepting the body. A hello may
span multiple records. Reject extra bytes in the last cleartext record.
Protected messages can share a record. Retain the unused suffix for the
next message and acquire another record only when the flight is empty.
A flight may consume one compatibility ChangeCipherSpec. The transcript
accepts complete handshake bytes without record headers.

The [flight client](../../stdlib/tests/internal/flight.crb) splits the header,
exercises a type mismatch and a short output, rejects repeated compatibility
records and retrieves two messages from a single protected record. This
tests transport. The end-to-end TLS handshake still needs the two roles,
peer authentication and traffic-key transitions.

## CPU selection

[SHA-256](../../stdlib/src/crypto/sha256/hardware.crb) and
[AES](../../stdlib/src/crypto/aes/hardware.crb) select the architecture with
Corbo target conditions. Within that architecture, C++ feature macros
describe the instructions enabled by the deployment build. A baseline
binary retains the portable path. There is no host feature probe during
cross compilation. Use --cpu native only on the intended machine.

SHA-256 uses the same rolling schedule, constants and input padding for
both paths. A group of four hardware rounds updates the eight state words.
The final addition combines that state with the original chaining words.
Sha256::portable disables dispatch even in an enabled build. A snapshot
preserves the chosen mode.

AES encryption reuses the expanded Corbo schedule. The item spacing
comes from the first two initialized words. The native boundary reads four
bytes per word in each round key and accounts for network byte order.
Decryption uses the portable inverse rounds. GHASH independently selects
carry-less multiplication. The shared Corbo code reverses the coefficient
ordering and folds the product using the original field reduction. Masked
low-word shifts and explicit carries preserve checked arithmetic.

## Reproduction

Run from the root of the checkout.

```sh
cargo build --offline --release
python3 stdlib/tests/run.py --compiler target/release/corboc-rs cert_chain cert_issuer cert_policy tls_path key_errors cert_point certificate path_rules
python3 stdlib/tests/run.py --compiler target/release/corboc-rs record record_io protected protected_io flight
python3 stdlib/tests/run.py --compiler target/release/corboc-rs sha256 stream aes ghash gcm gcm256 cbc
python3 stdlib/tests/run.py --compiler target/release/corboc-rs --cpu native sha256 stream hmac hkdf aes ghash gcm gcm256 cbc
```

The macOS arm64 host ran the selected instructions. The macOS x86_64
GCM and SHA-256 clients passed C++ emission and Clang syntax checking
with AES, SSSE3, PCLMUL and SHA enabled. Execution on x86_64 remains open.
The GCM and SHA-256 clients also passed check for Windows and C++
emission for Linux on both architectures.

The [fixture](../../stdlib/tests/fixtures/x509) contains only public P-256
certificates. The runner decodes the PEM envelopes and stages two local
files. The Corbo client reads them through std File and supplies the fixed
instant 1800000000. cert_policy checks the date, DNS name and a damaged
signature in that order. The independent OpenSSL control accepts the
unaltered path at that instant. cert_trust builds the Corbo positive case
and belongs to the extended suite because it executes two full P-256
scalar multiplications. Its native run is deferred.

```sh
openssl verify -attime 1800000000 -CAfile stdlib/tests/fixtures/x509/root.pem -purpose sslserver -verify_hostname localhost stdlib/tests/fixtures/x509/leaf.pem
python3 stdlib/tests/run.py --compiler target/release/corboc-rs cert_trust
```

See [STD-049 through STD-053](../ISSUES.md#std-049--dynamic-disjoint-ranges-for-issuer-verification).
