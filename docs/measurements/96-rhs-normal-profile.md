# RHS mutation completion — normal full hex pipeline

Status: the normal full build completed successfully and its executable exited
42. Fixture, Rust-source and compiler hashes remained unchanged during the run.

## Measured boundary

The compiler was invoked through its normal CLI, not the experimental state-only
endpoint:

```bash
CORBO_TIMINGS=1 target/debug/corboc-rs build /tmp/corbo-rhs-normal-profile/client.crb --stdlib-dir /tmp/corbo-rhs-normal-profile/stdlib -o /tmp/corbo-rhs-normal-profile/hex
```

The input is the unchanged full client and hex module in
`docs/reproducers/std-hex`, with the ordinary `stdlib/src/result.crb`. Rust uses
the debug build profile; native options use the CLI's default optimized profile.
No compiler/test jobs run concurrently with this measurement. No analysis guard,
fixture or ownership check was reduced.

The ordinary ownership stage completed in **23.446177458 s**. Its typed lowering,
including RHS request completion, took **6.913292 ms**. Lowering is included in
ownership; these durations must not be added together. The RHS factory alone was
not separately timed.

This verifies the RHS type/disposition connection in the current production
stage. It is not a measurement of Stage 88's count-only endpoint or a completed
main-first ownership-stage replacement. The production stage retains its current
sequential dependency-first scheduling, conformance and saved proof outputs.
No hot-path investigation or performance-improvement claim is made here.

## Full-build result

| Normal pipeline measurement | Duration |
| --- | ---: |
| Ownership | 23.446 s |
| Memory planning | 771.361 s |
| Native compilation/linking | 6.054 s |
| Complete compilation span | 821.360 s |

The saved native executable exited **42**, with no stdout/stderr. Its SHA-256 is
`5a08fde2e391ad51d16c5bfe8476367f73e2090003dfe850b2061ac0594a39a8`, matching
measurement 93's unchanged-fixture binary. The normal stage retained 18,098
recorded ownership observations, the same total as that prior run. A matching
count alone is not proof equivalence; the source, primitive, native regressions
and actual successful full build provide the verification here.

All timing spans are balanced. Memory consumer preparation (89.296 s) is included
in memory, just as lowering is included in ownership. No nested duration should
be added a second time. These are single-run observations, not a statistical
speedup claim or an attribution of time to individual hot paths.

See the [hash/build verification](96-rhs-normal-verification.json),
[machine-readable timings](96-rhs-normal-timings.json),
[normal compiler timing log](96-rhs-normal.stderr.log) and
[stdout log](96-rhs-normal.stdout.log).

## Verified implementation and tests

The source AST's explicit RHS request carries exact operand IDs. Typed lowering
completes it once using saved concrete facts. The normal assignment continuation
requires the saved batch and applies its direct updates through the shared
mutation consumer. Source/destination ordering, cleanup, installation and
restitution stay in the shared machinery. See [Stage 89](../stages/89-rhs-mutation-completion.md).

- [Full regression run](96-tests-library-and-evolving.log): 1,598 library tests
  and 26 evolving integration tests passed.
- [Final primitive run](96-tests-mutation-consumer.log): all 12 tests passed,
  including the subsequently added copied-source/occupied-receiver test.
- [Final RHS source run](96-tests-rhs-source.log): all 9 tests passed, including
  missing/poisoned **named-RHS** batches and AST operand mismatch rejection.
- [Native regression](96-tests-native-rhs.log): named/field copies, constructor
  initialization, returned obligations and tuple destinations build/run through
  the normal pipeline and exit 42.

These are completion claims for the RHS connection. Other AST request families
and the broader stage replacement remain separately documented.
