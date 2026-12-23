# Full hex — local state without instruction-proof recording

## Paired measurement

Both runs used the same debug Rust executable, unchanged full client and hex
sources, the ordinary Result module and the same frontend prerequisites. Runs
were sequential, with no concurrent compiler/test jobs. Fixture and executable
hashes were checked before and after both runs. No production workers or analysis
budget increases were introduced.

| Stage | Existing proof-producing endpoint | State-only endpoint |
| --- | ---: | ---: |
| Source loading / CST / AST | 20.864 s | 20.700 s |
| Symbol resolution | 0.004 s | 0.004 s |
| Type analysis | 0.059 s | 0.058 s |
| Ownership, including input/shape/lowering preparation | **23.753 s** | **2.445 s** |

Both processes exited successfully. The measured ownership ratio is **9.71×**.
This compares different output contracts: the state-only endpoint does not record
instruction proofs, publish OwnershipInfo or check write authorization. It is
not a claim that the complete existing validator, memory planner or native
pipeline became 9.71× faster. No memory/backend/native execution was measured.
These are paired observations, not a statistical performance guarantee.

The earlier successful diagnostic state run took 2.350 s; its baseline endpoint
took 22.316 s. The table above is the final same-executable pair, not a mixture
of those observations.

## State-only breakdown

| Work | Time |
| --- | ---: |
| Input / shape / lowering preparation | 0.007 s |
| Level 0: main | **2.236 s** |
| Level 1: constructor, four, encode, decode | 0.178 s |
| Level 2: Result constructors, digit, nibble | 0.019 s |
| Level 3: Error variants | 0.001 s |

The endpoint checked **12 bodies, 4 levels, 1,077 instructions and 31 generated
finalizers**. Main accounts for about **91%** of ownership time. Its individual
state operations were not timed by this experiment. Nested spans in this table
are included in the ownership total; do not add them twice.

## What ran and what did not

`OwnershipAnalyzer::check_mutations` uses the ordinary package/parser/CST/AST,
symbol/type resources, shared ownership preparation, primitive dispatcher and
evolving kernel. It applies signatures in the current body and checks collected
callees at subsequent levels. It never falls back to walking a user callee body
at a call site. The state has no committed instruction-resource journal or proof
publisher. It retains current facts, exact conditional owner stacks and touched
transaction edits. Parent entry conditions are saved only at cyclic child-scope
spawns; ordinary instructions save no whole-state snapshots.

Write authorization is assigned to the separate Permission pass. That pass is
not implemented here. Ownership still checks active possession, initialization,
availability, restitution and finalization. The existing normal driver retains
its current analyzer and permission checks.

The direct AST batch consumer is source-tested, but the complete controller still
uses the existing prepared FlowInstruction adapter. Complete AST marker resolution
and driver cutover remain unfinished. The count-only result cannot be supplied
to memory/backend as if it were the old construction/lifetime proof. Unsupported
interfaces stop explicitly. See [Stage 88](../stages/88-state-only-ownership.md)
and [parked integration questions](../design/ast-scope-mutations.md).

## Issues found and fixed

1. The first run failed after 17 ms of ownership: unknown incoming byte contents
   plus newly inserted cells required a physical prefix-finalization range. A
   state-only scalar prefix has no contained ownership/debt/clean effects. Its
   unknown count adds no ownership transition; inserted cells still finalize
   through the shared machinery. The ordinary proof-producing mode and
   non-scalar contents retain their range requirement. See OWN-072.
2. The next run failed after 2.195 s: current-state traversal followed an inactive
   Result payload's schema Child flag. The return/loop readers now use the
   existing child-presence AND selected-Alternative equation. Missing live
   payloads are still errors. See OWN-073.

Neither failed run is a speedup result. No input files were shortened, no body
fallback was added and no ownership combination was dropped to obtain success.

## Reproduction

Prepare the fixture without changing its bytes:

```bash
mkdir -p /tmp/corbo-state-hex-profile/stdlib/encoding/hex
cp docs/reproducers/std-hex/client.crb /tmp/corbo-state-hex-profile/client.crb
cp docs/reproducers/std-hex/hex.crb /tmp/corbo-state-hex-profile/stdlib/encoding/hex/hex.crb
cp stdlib/src/result.crb /tmp/corbo-state-hex-profile/stdlib/result.crb
cargo build --example profile_ownership_state
```

Run the endpoints sequentially, with no concurrent compiler/test jobs:

```bash
CORBO_TIMINGS=1 target/debug/examples/profile_ownership_state /tmp/corbo-state-hex-profile/client.crb /tmp/corbo-state-hex-profile/stdlib legacy
CORBO_TIMINGS=1 target/debug/examples/profile_ownership_state /tmp/corbo-state-hex-profile/client.crb /tmp/corbo-state-hex-profile/stdlib state
```

The example's JSON reports external stage durations including failed work.
It stops at ownership. A successful state endpoint does not publish an executable
or pretend to satisfy the downstream proof boundary.

## Verification records

- [Same-executable/fixture verification](95-state-only-verification.json).
- [Machine-readable timings and nested spans](95-state-only-timings.json).
- [Existing endpoint timing log](95-state-only-legacy.stderr.log) and [JSON result](95-state-only-legacy.stdout.log).
- [State endpoint timing log](95-state-only-state.stderr.log) and [JSON result](95-state-only-state.stdout.log).
- [First failed run](95-state-only-failed-prefix.stderr.log) and [second failed run](95-state-only-failed-enum.stderr.log).
- [Full regression run](95-tests-library-and-evolving.log): 1,588 library tests and 26 evolving integration tests passed.
- [Final targeted run](95-tests-state-stage.log): all 15 state-stage tests passed after adding the explicit await mapping boundary. The last change is confined to this endpoint.
- [Native regression](95-tests-native.log): the existing with-self pipeline builds/runs successfully and exits 42.

The tests cover conservative return sources, later body conformance, recursion
without body reentry, loop reentry/repeated consumption, unused invalid bodies,
selected/inactive enum payloads, scalar versus non-scalar prefix finalization,
atomic batches and the ownership/Permission boundary. General unsupported
constant/joint/contained/future/loop mappings remain explicit in Stage 88.
