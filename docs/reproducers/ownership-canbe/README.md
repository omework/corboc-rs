# Conditional acquisition with expanded result verification

The historical `expanded-guards.crb` is preserved unchanged. It records the
Stage 79 performance reproducer, before declared return annotations.

For current syntax run:

```sh
cargo run -- check docs/reproducers/ownership-canbe/expanded-guards-return-contracts.crb
```

This version adds only `#(return: a | b)` on choose. Its body, callers, guards and
assertions are identical. Tests consume the file directly through the normal
pipeline, without source rewriting in helpers. The evolving proof test checks
its expanded numeric branches; the package regression builds and runs all four
native choices, including the expanded assertions.

The main-first signature-only producer additionally needs an approved guarded
source contract to justify flag-correlated caller accesses (OWN-063). Success
under the current body-based producer does not establish that cutover.
