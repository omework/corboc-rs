# Shared append-only proof histories

> Historical representation and measurements. Normal flow now uses the evolving
> state and saved field proofs in [Stage 80](80-evolving-scope-state.md). Concrete
> path/checkpoint helpers described here survive only as finite test oracles;
> their failed hex measurements are not the current compiler result.

Stage 77 records the first, history-only implementation and its original
measurement. [Stage 78](78-compact-ownership-evidence.md) subsequently separates
current facts, effects and lifetime evidence and shares current snapshots. The
historical deep-copy boundary below no longer describes the current code.

## Scope and stage contract

The approved first step shares event histories in the ownership representation.
It does not share PathState, scopes, owner stacks or ownership trees. Every saved
FlowStep still has a complete independently readable before/after state. The
common validator, contract equations, canonical equality, budgets and source CFGs
retain their meaning. No previous pass is called to rebuild or read a state.

EffectTrace::steps is ProofLog<TraceStep>; FlowState::history is ProofLog<Action>.
FlowResult::steps and FlowStep::actions remain indexed vectors. Memory-planning
witness indices, source coordinates, invocation paths and backend evidence retain
their existing representation. Grammar/CST/AST/types and source syntax are unchanged.

## Representation and operations

[ProofLog](../../src/ownership/history.rs) stores a length and an optional Arc tail.
Each immutable entry owns one event and an Arc to its preceding entry. Cloning
copies the tail/length without cloning event payloads. Append creates one new
entry and links the old tail; it never edits a shared prefix or merges histories.
Separate branches can append or clear independently.

Length, last and clone are constant-time; append allocates one entry. Iteration
preserves chronological order by collecting temporary references and walking them
in reverse. It does not copy payloads, execute events or reconstruct ownership
state. Forward traversal currently takes O(n) temporary references; repeated
scans can still cost time. Reverse/double-ended iteration, exact iterator length,
content equality and vector-style debug output preserve current consumers.
PartialEq uses payload equality, including non-reflexive payloads, not merely a
shared-pointer identity shortcut.

New actions supplied as a slice are cloned once into new entries. Invocation
publication explicitly copies the selected action history into the existing
output action vector; sharing histories does not silently change that output's
ownership or ordering. Existing prefixes are not copied on each snapshot clone.
TraceStep::Call retains its existing nested trace and body/source provenance.

Clear removes the tail and length before release. Entry destruction detaches
uniquely owned predecessors using Arc::into_inner in a loop; a shared predecessor
remains alive for its other readers. Linear history destruction does not recurse
through every previous link. Dropping compiler records does not execute Corbo
clean/destruction/restitution; those remain saved semantic actions. This does not
claim unbounded nested callable-trace depth is now supported.

## Verification

Four container tests cover shared payload identity without a Clone bound,
independent branch append/clear, equality/debug/iteration ordering (including
mixed forward/backward iteration), zero old-payload clones across 100 forks,
exactly-once record release, and 200,000 entries released on a 64 KiB stack.

A [source-driven test](../../src/ownership/history_tests.rs) builds actual nested
calls and verifies shared event prefixes, separate path snapshots, immutable
predecessors and retained nested invocation provenance. A nested-prefix test in
[recursive.rs](../../src/ownership/recursive.rs) preserves ordered exact-prefix
coverage, including the special final partial-call rule. No branch or witness is
discarded to obtain sharing. All 255 ownership tests passed after integration;
the broader suite is recorded below after completion.

## Full hex-client measurement

The exact retained [complete client](../reproducers/std-hex/client.crb) and candidate
were copied unchanged into a temporary ordinary std tree with Result. A freshly
built debug-profile compiler ran the normal build command in a fresh process.
Elapsed time used perf_counter; peak RSS and CPU time used RUSAGE_CHILDREN after
waiting for that compiler. No other child command contributed to that measurement.
Host/compiler identity, command, fixture/compiler/source hashes, raw diagnostics
and limits are in [the measurement record](../measurements/77-shared-histories-hex.json).

| Input | Elapsed | Peak RSS | Result |
| --- | ---: | ---: | --- |
| Complete client, build | 38.20 s | 5.98 GiB | Ownership state-convergence budget exceeded; no binary |
| Isolated module, check | 11.41 s | 192.28 MiB | Memory planning RepeatedEscape in decode |

The full run ended normally with an error; it was not manually stopped. The
worklist budget remains 4,096 entries of (block, instruction, canonical state).
That resource diagnostic is not proof of an infinite program or an accepted
iteration bound. No partial ownership proof was published. Shared snapshots
alone would not remove this resource guard.

The earlier scalar-prefix-only run was stopped around 5 GiB at 33 seconds. It is
not a completed paired baseline: no percentage improvement in total compilation
time or memory is established. The deterministic tests establish removal of
history-prefix payload copies. Overall compilation remains expensive, and the
complete hex client is still an explicitly ignored regression, not an installed
or executable std API. STD-012 and MEM-006 remain open in [the ledger](../ISSUES.md).
Snapshot sharing remains a separate unimplemented proposal under
[the design discussion](../design/shared-proof-snapshots.md).

The constant policy remains provisional and to be challenged. Native evidence
from the regression suite is macOS ARM64; no other-platform execution is claimed.

Validation: the full cargo suite passed 1,187 library, 115 backend, 25 package,
3 runtime and 2 documentation tests (1,332 total). The complete hex native
expectation remains explicitly ignored for STD-012/MEM-006. The six added history
regressions passed, as did all 255 ownership tests in the focused integration run.
Changed Rust files pass scoped formatting; changed local documentation links and
git diff --check pass. No snapshot-sharing or budget change was made.
