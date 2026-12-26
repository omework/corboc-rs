# Std migration failures with compiler b719982

From the repository root, run individual cases through the normal driver.

```sh
cargo build
d=$(mktemp -d)
cases=docs/reproducers/std-freeze
export CORBO_STDLIB_DIR="$PWD/stdlib/src"
target/debug/corboc-rs build "$cases/clients/condition.crb" -o "$d/condition"
"$d/condition"
echo $?
target/debug/corboc-rs build "$cases/clients/placement.crb" -o "$d/placement"
```

The condition client should exit 42. On macOS arm64 it exited 1.
The placement client stops before emission. It has no sockets, OS calls or
native blocks. The actual TCP and UDP wrappers are preserved separately so a
failed experiment cannot invalidate imports of the installed library.

```sh
cp -R stdlib/src "$d/std"
cp -R "$cases/candidates/net/tcp" "$cases/candidates/net/udp" "$d/std/net/"
for client in tcp udp; do
    target/debug/corboc-rs build "$cases/clients/$client.crb" --stdlib-dir "$d/std" -o "$d/$client"
done
```

Use the same build command as for placement with `index`, `repeat`, `pop`,
`sha_combined` or `text`. The clients `cast` and `fixed` document retired
syntax. Their rejection is expected. See STD-013 onward in
[the issue ledger](../../ISSUES.md) for positive controls and affected stages.

## Previous std implementations

The variants preserve earlier failing combinations as patches against the
installed std. Apply **one** to a fresh temporary copy, never to the checkout.
The PBKDF2 carry loop and the PEM footer probe can run for minutes. Limit the
build time when investigating these.

```sh
d=$(mktemp -d)
cp -R stdlib/src "$d/std"
patch -d "$d/std" -p0 < docs/reproducers/std-freeze/variants/pbkdf2-early.patch
CORBO_TIMINGS=1 target/debug/corboc-rs build stdlib/tests/pbkdf2.crb --stdlib-dir "$d/std" -o "$d/probe"
```

| Variant | Client | Observation |
| --- | --- | --- |
| third-pem | pem | Footer scan spends over 110 seconds in ownership |
| pbkdf2-first | pbkdf2 | Counter carry loop exceeded 210 seconds in ownership |
| pbkdf2-escape | pbkdf2 | UnresolvedEscape during memory planning |
| pbkdf2-early | pbkdf2 | Conditional finalization fails during backend lowering |
| hmac384early | hkdf384 | Conditional finalization fails in pad |
| hmac384byte | hkdf384 | Per-byte updates took longer than 55 seconds at runtime |
| gzip-loop | gzip | Propagation inside the block loop fails with UnresolvedEscape |
| gzip-run | dynamic | The local run cursor gives inconsistent reservation order at a shared execution point |
| extensions-loop | extensions | The extended key usage loop fails shared reservation order |
| label-loop | label | Propagating the digest in the expansion loop gives RepeatedEscape |

## Installing a file returned by a fallible call

```sh
d=$(mktemp -d)
cases=docs/reproducers/std-freeze
cp -R stdlib/src "$d/std"
cp "$cases/candidates/io/file.crb" "$d/std/io/"
target/debug/corboc-rs check "$cases/clients/file.crb" --stdlib-dir "$d/std"
```

The `Ok(file)` match arm acquires a temporary payload. Passing that value
to the retaining constructor fails ownership validation with
`ExistingObligation`. The two APIs declare different error types, so
plain `?` cannot perform the translation. Preserve the single descriptor
owner and CORE-07. The installed wrapper returns the entire platform
result from its private helper, extracting the owner from the fresh call.
The candidate above retains the original failure for comparison. Run
`public_file` and `public_file_errors` through the isolated std test runner.

## Whole-library variants

For these patches copy the entire stdlib tree including tests. Each run
uses a new directory. Private clients compile the altered module through
ordinary package or single-file visibility (STD-037). For example, from the repository root run

```sh
d=$(mktemp -d)
cp -R stdlib "$d/stdlib"
patch -d "$d/stdlib" -p0 < docs/reproducers/std-freeze/variants/certificate-result.patch
python3 "$d/stdlib/tests/run.py" --compiler "$PWD/target/debug/corboc-rs" x509
```

| Variant | Client | Observation |
| --- | --- | --- |
| gzip512 | dynamic_encode | Original round trip exceeded 300 seconds after linking |
| argon-loop | argon2id | Reservation order conflict in fill |
| certificate-result | x509 | Backend panic at the saved resource root lookup |
| inverse-loop | point | Inconsistent reservation order in the inversion loop |
| zero-datagram | sockets | An empty destination could hide truncation on macOS |
| certificate-capacity | x509 | Importing all key operations gave RegionCapacityRequired |
| body-fail | http_body | Section loop reservation order conflict |
| body-escape | http_body | Escaping result from a section step |
| cert-escape | cert_der | Escaping certificate metadata |
| sign-fail | sign | Conditional finalization in the signing retry loop |

## Multi-file private test capacity

Keep this as a package test when investigating STD-037. Compare the result
with `python3 stdlib/tests/run.py finished`, which uses the same declarations in
one source scope. To reproduce the two HTTP variants, pass `http_body`
to the whole-library runner shown above after applying the selected patch.

```sh
d=$(mktemp -d)
mkdir -p "$d/checks/src"
printf '[package]\nname = "checks"\n' > "$d/checks/package.toml"
cp stdlib/src/net/tls/*.crb "$d/checks/src/"
cp stdlib/tests/internal/finished.crb "$d/checks/src/main.crb"
target/debug/corboc-rs build "$d/checks" --stdlib-dir "$PWD/stdlib/src" -o "$d/probe"
```

## Installing a public key from a variant payload

```sh
d=$(mktemp -d)
cases=docs/reproducers/std-freeze
cp -R stdlib/src "$d/std"
cp "$cases/candidates/crypto/x509/key.crb" "$d/std/crypto/x509/"
target/debug/corboc-rs check "$cases/clients/cert_key.crb" --stdlib-dir "$d/std"
```

The client uses a P-256 generator and a modified point. The wrapper fails
before execution because the selected Ok payload is a temporary possession.
The installed implementation applies `?.return(...)` directly to a fresh
result. The historical candidate above still reproduces STD-042. Test the
installed version with `python3 stdlib/tests/run.py cert_key cert_point`.

## STD-046 — Async-local buffered stream

Use the scoped-handle compiler at 1431ae0 with the installed buffered adapters.

```sh
d=$(mktemp -d)
target/debug/corboc-rs emit-cpp docs/reproducers/std-freeze/clients/buffered_local.crb --stdlib-dir stdlib/src -o "$d/local.cpp"
```

Creating the reader in the async body reaches a missing linked requirement
in backend lowering. The positive control `python3 stdlib/tests/run.py async_buffered`
creates the adapters in the caller and exercises them across suspension.
See [Stage 109](../../stages/109-buffered-streams.md).

## Scoped iterator and issuer checks

These cases use the installed sources.

```sh
for client in iter_capture iter_closure issuer_ranges; do
    target/debug/corboc-rs check "docs/reproducers/std-freeze/clients/$client.crb" --stdlib-dir stdlib/src
done
```

All three currently stop in ownership. See [STD-047](../../ISSUES.md#std-047--iteration-over-a-scoped-source)
and [STD-049](../../ISSUES.md#std-049--dynamic-disjoint-ranges-for-issuer-verification).

## Nested optional handle holder

```sh
target/release/corboc-rs check docs/reproducers/std-freeze/clients/nested_handle.crb --stdlib-dir stdlib/src
```

On 1431ae0 ownership rejects Result::Ok with DanglingTarget. This
reproduces STD-054 with one scalar and a scoped handle, without HTTP.
The source stays live across the match. The current compiler builds this
case and its native binary exits 42. The scoped_handles package tests cover the three exits and reject
access while masked. See [Stage 112](../../stages/112-http-streams.md).
