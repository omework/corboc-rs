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
owner and CORE-07. Run a future successful binary in a fresh directory
because it creates and deletes a relative path named `file`.

## Whole-library variants

For these patches copy the entire stdlib tree including tests. Each run
uses a new directory. Private clients compile the altered module through
ordinary package visibility. For example, from the repository root run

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
