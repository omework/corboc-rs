# 97 — Normal mutation cutover: unchanged hex fixture

Status: successful normal-path hex build/run at an unfinished integration
checkpoint, not a full-regression or stage-completion claim. See
[Stage 90](../stages/90-normal-mutation-cutover.md).

```sh
cargo build
CORBO_TIMINGS=1 target/debug/corboc-rs build \
  /tmp/corbo-rhs-normal-profile/client.crb \
  --stdlib-dir /tmp/corbo-rhs-normal-profile/stdlib \
  -o /tmp/corbo-mutation-hex-native-97
/tmp/corbo-mutation-hex-native-97
```

The Rust compiler uses the dev profile, as in measurement 96. Native compilation
uses the ordinary release C++ configuration. No compiler build/test overlapped
this measured invocation. There is no count-only endpoint or stage bypass.
The complete client, hex module and Result source are unchanged. The
[manifest](97-mutation-cutover-inputs.json) records compiler binary/source,
runtime and three input hashes; no shorter client or new annotation was used.

| Stage | Elapsed seconds |
| --- | ---: |
| Source loading, including grammar/CST/AST | 20.535 |
| Symbol resolution | 0.004 |
| Type analysis | 0.058 |
| Ownership | **2.754** |
| Memory planning | 51.975 |
| Constant evaluation | 0.004 |
| Native generation/compilation/linking | 5.808 |
| Complete invocation | **81.177** |

The memory total includes 4.707 seconds of ownership-consumer preparation.
Ownership frontiers took 2.458, 0.209, 0.029 and 0.001 seconds respectively.
resolve uses the main-first mutation scheduler and one private evolving state
per local body; resolve_equations is test-only. Measurement 96's old normal
ownership duration was 23.446 seconds. The broader mapping/proof regression
boundary remains unfinished: this is not evidence that equivalent complete
feature support has been made faster.

Build exited 0; the generated binary exited **42**, with empty stdout/stderr.
The binary hash and exact spans are in [the result record](97-hex-result.json).
Raw [build stdout](97-hex-build.stdout.log), [timing/stderr](97-hex-build.stderr.log),
[native stdout](97-hex-run.stdout.log) and [native stderr](97-hex-run.stderr.log)
are retained.

Verification at this checkpoint:

- [Focused mutation integration](97-focused-tests.log): 15 passed.
- [Returned sequence native test](97-native-result-test.log) and
  [scalar constant native test](97-native-constant-test.log): passed.
- [Inherited external child restoration](97-external-restoration-test.log) and
  [live empty-loan rejection/rollback](97-external-empty-loan-test.log): passed.
- [Interim full library run](97-interim-full-library-tests.log): 1,547 passed,
  **62 failed**. Subsequent targeted fixes and fail-closed recursive publication
  checks were added after that run. It is not a final suite result. Rerun the
  complete library and normal evolving integration target when the remaining
  representation and proof-consumer integration is finished.

No test was ignored to manufacture a pass. Unsupported mappings still stop
explicitly. Hex success does not close general result-resource, recursive,
inferred-callable, poststate or physical-substitution integration.
