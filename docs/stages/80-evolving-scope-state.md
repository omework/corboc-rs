# 80 — Evolving scope state and conditional owner stacks

**Status: integrated in normal flow, callable equations and saved proof consumers.**
The normal full hex build produces an executable returning 42. Final broad
verification and the paired measurement are recorded below. The
previous resource-only migration and its failed timings remain historical data.

The subsequent [Stage 84](84-semantic-ownership-boundary.md) moves physical
consumer preparation to memory planning. The semantic evolution and complete
validation described here remain ownership responsibilities; earlier references
to ownership preparing executable metadata/callback recipes are superseded.

## Approved architecture

One scope-local working state evolves by flag/field changes and stack operations.
It covers declarations encountered so far and distinguishes vacant, initialized,
ended and consumed bindings. Conditional owner-stack tops derive masking; a
second masked-by status is not stored. Ending a temporary exposes its exact valid
predecessor. Ending a definitive owner cannot revive consumed storage.

Independent conditions share one Boolean decision domain. Each conditional fact
belongs to one resource field; each stack retains conditional predecessor tails.
No global selector identifies complete environments and no product of unrelated
field alternatives is materialized. Parent continuations/ledgers are retained at
actual scope boundaries. Ordinary instructions retain no ownership snapshot,
shared fact-map root, canonical-world string or cleanup-choice replay tape.
Primitive rollback journals touched resources only.

The normal compiler uses `EvolvingFlowRunner` and the common primitive cursors.
`legacy_flow.rs`, canonicalization, old checkpoints and concrete trace/worklist
helpers are test-only finite oracles. Source tests and driver compilation cannot
select that interpreter. No feature uses a second compiler pipeline.

## Current representation

| Resource | Current representation | Saved evidence |
| --- | --- | --- |
| Binding | encountered phase and current position/constant/vacancy | declaration and slot columns |
| Position | initialization, initialization phase, read, bounded extent | independent changed-field columns |
| Possession | conditional region-owner stack | guarded active/predecessor relationships |
| Structure | typed children, alternatives, storage, lengths, insertion memberships | guarded memberships and typed paths |
| Value condition | storage/value predicate with source identity | immutable predicate graph and origins |
| Scope | local edits, entry/resume guards, parent continuation | guarded ancestry and settlement points |
| Execution descriptor | creator/storage identity and live guard | open/release memberships, independent of observer |
| Effect | validated primitive transition | ordered source/guard/position/action witness |
| Control frontier | activation, cursor and guard | actual edges and cycle equations |

Resource points identify successful responsible-stage observations. A point has
no environment from which to restore execution. A resource column records only
changes to that field. Empty membership explicitly ends it. Queries combine the
actual field/context guards; separate may-facts do not prove joint coexistence.

## Common execution

Instruction/operation cursors request shared assignment, construction, finalization,
restitution and scope transitions. They also request actual saved callable graphs
and cancellation validation. The runner must drive those requests before resuming
a cursor. No clean request can be acknowledged without executing its effects.

Call entry preserves evaluated arguments and isolates callable SlotIds. Pending
caller selections survive RHS/helper calls. Ending an operand only retires its own
selection; explicit Finish and lexical settlement prune eligible free projections.
Child-only coordinates do not leak into the parent, while edits to inherited pending
coordinates do survive. The common projection-creation primitive registers literal
intervals as well as dynamic selections for lexical cleanup. Only free projections
are pruned after exact restitution; live empty debts and paused caller selections
remain intact. Empty acquisitions keep live restitution links until their
ordinary restitution transition.

Return/unwind rows preserve one original operation even while several lexical
scopes settle. Intermediate action/settlement points remain lifetime witnesses.
Nonreturn proof settlement emits no runtime destruction/restitution/release.
Resource points explicitly classify this bookkeeping separately from runtime-state
observations. Physical consumers keep the last live frontier and its certificate;
they do not treat a popped proof context as a real scope exit. Normal return,
unwind, cancellation actions and construction observations remain physical. An
omitted Unit return has no callee payload; only a source expression call requests
a Unit binding in the resumed caller, not an implicit finalization callback.

## Induction and budgets

Normal SCC scheduling saves actual cyclic boundary points and incoming edges.
Exact equations compare every current resource relationship under reentry reach.
Relational equations compare complete factored field relationships with consistently
bound equation variables. Variable-bucket Boolean projection avoids enumerating
independent assignments. Input/previous-value correlation is retained; an old flag
cannot justify access after a later write changes its value.

Fresh address/owner generations can share a proof role only where distinct actual
identities cannot coexist. The actual ledger and physical addresses are never
rewritten to those roles. Scopes, input identities, restrictions, bounds, debts,
structural availability and descriptor leases participate. Current relational
closure conservatively declines live descriptor renaming, scope-activation
renaming and coexisting same-site generations lacking a correspondence proof.
The exact clause remains available. Dynamic persistent sequence contents retain
their existing explicit representation limit.

CycleClosed events name their saved equation. Repeated-call placement must consume
that certificate and check storage/pin/bounds/restitution dependencies at entry,
reentry and incoming edges. Missing/corrupted certificates and retained generations
have negative regressions. All original analysis/resource guards remain unchanged.

## Proof consumers

The normal ownership stage publishes all resolved resources before later stages:

- Each regional action retains its own saved observation coordinate and guard.
  A folded instruction's first point cannot mask actions from another visit.
  Birth scopes come from the actual creation observation, not an earlier opcode
  boundary. Conditional lifetime containment proves live(value) implies the exact
  target activation, retaining call/execution pins; optional siblings never form
  an unconditional frame chain.
- Construction paths distinguish nested sibling descriptor births; distinct live
  siblings cannot collapse into one backend static resource.
- Calls preserve original input/output identities, invocation provenance and
  universal callee construction witnesses, including unused caller-supplied slots.
- Sequence insertions retain saved selection membership and the receiver/item
  conjunction for fixed and dynamic components. Physical consumers preserve it.
- Lifetime/interference queries use joint guards. Physical frame chains contain
  guaranteed ancestry, not a union of optional sibling scopes. Conditional scope
  memberships remain available for joint dependency queries.
- Coverage preserves guarded pieces, holes, original storage and reservation
  tokens; conditional roots cannot become an enclosing accessible byte span.
- Metadata candidates intersect all static-point visits. Known modes need no
  runtime-source search. Conditional modes search saved operands with covering
  guards. Initialized masked handles can supply their existing compiler metadata;
  this does not permit a source read through an inactive possession.
- Cleanup/cancellation recipes preserve original operation order, variant guards,
  actual invocation coordinates and future-root destruction conditions.
- At an executed native boundary, saved callable access requirements are checked
  on the actual possessions. Inherited read cannot become a mutable native pointer.
- Planning refinement updates one existing linked requirement connection; it does
  not allocate two bindings for one saved callee requirement identity.

Physical numeric publication now streams memberships from those saved resources.
A source-point-to-numeric-point table contains coordinates only and reuses an
existing observation ID instead of recording the same point several times.
Placement/release/reset queries ask only for the relevant reservations, parents,
pins or frames; production no longer reconstructs complete `Snapshot` inventories.
The numeric projection survives only as a finite test oracle. Placement fallback
uses actual saved birth-boundary coordinates, not `step * 2` list-index arithmetic.
Direct memory and source regressions cover the same resources through the normal
pipeline; final verification results are recorded below.

Memory lifetime collection deduplicates immutable `StoragePointId` references
before querying their guarded parent/component relationships. Before/after
instruction boundaries, intermediate action/settlement points, actual exits and
suspension/destruction points all contribute to the same retained point set.
Only repeated references to the identical observation are removed; observations
are never merged by equal contents, source site, scope or storage identity.
The existing runtime-observation filter and exact guard-compatible parent query
are unchanged. Parent queries run once per unique retained point during this
collection, without caching an ownership snapshot or changing later point-specific
lifetime queries. The accumulated parent set is available before its first use.
The finite test oracle compares every resulting point and parent relationship
with the original repeated-query union, including conditional aggregates,
zero-sized components, nested calls and async cancellation observations.
All 149 memory tests and two native cleanup/restitution/cancellation regressions
pass. The unchanged full hex client still exits 42 with an identical binary hash.
The [single diagnostic comparison](../measurements/85-parent-query-profile.md)
records memory planning at 203.614 -> 198.519 seconds and complete compilation at
333.559 -> 331.413 seconds. This modest difference is not a repeatability claim;
the remaining sampled placement-query cost is recorded separately in that report.

Boolean owner queries compute guards directly on the immutable stack DAG,
memoized by root/owner. Region-field queries combine those guards without
constructing an intermediate ConditionalFact<bool>. General Boolean selection
cofactors its three operands directly; its independent AND/OR oracle verifies
that it preserves every condition. These caches retain no ownership maps or
instruction contexts. See OWN-055.

The analyzer reuses the successful converged proof for Program publication after
finalizer discharge. No later getter or consumer invokes an earlier compiler pass.
Original graphs and actual witness identities remain available for correctness,
placement and executable lowering.

During primitive evaluation, `EvolvingResourcePublisher` records changed resource
columns. This ongoing proof recording is distinct from the final lightweight
publication of the completed ownership resource into Program. CPU samples must
not attribute its cost to that final publication timer.

`ConditionalFact::guarded_values` checks the fact domain and reachable-guard
validity before handling terminal queries directly: a false query returns no
values; a known fact under a non-false guard returns that original value with
the exact query guard. These cases do not allocate DAG traversal tables. Other
facts retain the existing shared-node traversal and incoming-guard combination.
No value copy, weakened guard, cache, changed contract or dropped observation
is introduced. Tests cover original value identity, exact guards, foreign facts,
foreign true/false guards and invalid node IDs, alongside the finite Boolean
oracles and normal source-driven ownership tests.
The [terminal-query measurement](../measurements/86-ownership-terminal-query-profile.md)
records all 1,512 library tests and two native regressions passing, then an unchanged
full hex build with actual native exit 42 and an identical binary hash. Ownership
validation changes from 106.235 to 92.856 seconds in that single diagnostic pair.
The remaining sampled recording/query cost is explicit; this is not the unfinished
main-first contract-only cutover or a claim that ownership latency is resolved.

## Parametric recursive contracts

The same runner solves callable equations over already lowered graphs. Entry
resources save immutable input/shadow identities. Each existing contained input
tail has a formal definitive/temporary predicate; the default parameter's new
temporary acquisition remains an ordinary stack link. These predicates describe
individual fields, not complete execution cases. Runtime input-mode metadata
preserves those fields through returns and component finalization. A retained
incoming root must be definitive, as required by the ordinary acquisition
precondition; it is not generalized to an illegal temporary root. Contained
existing obligations remain parametric.

A model version holds its complete guarded proof and an immutable shared map of
prior equation hypotheses. Recursive application binds actual operands and drives
the saved primitive witness graph in the same evolving ledger. Every acquisition,
read restriction, constant and finalization check still uses the shared engine.
A bottom hypothesis explicitly emits ContractBottom: it has no returning successor
and invents neither Unit nor cleanup/restitution. Prefix operations before it
remain checked. No recursion-depth count is an acceptance condition.

Convergence compares returning fields and guarded prefix requirements. Fields
include input/output storage relationships, typed component membership, current
bounds, initialization, read/availability, owner regions, predecessor links,
insertions, lengths, Boolean contents and enum tags. Fresh storage is assigned
conditional interface roles; input storage keeps its original identity. Distinct
coexisting positions cannot share a role. Evaluated known sequence coordinates
use their saved index; raw selection-instance numbers cannot prevent convergence.
Actual storage IDs, creation events and physical bindings are never rewritten.

For each direction, require the target relation to imply a source relation with
all field equalities under one consistent binding of source equation variables.
Quantify internal predicates jointly using the shared factor/bucket projection;
keep input Boolean and disposition predicates formal. This preserves correlations
between fields without constructing a Cartesian output relation. Direct tests
close forty independent fields with fewer than 1,024 guard nodes and reject a
correlated-pair/independent-pair substitution.

ContractFixedPoint saves both simulation certificates, field keys, prefix
requirements and the immutable predicate evidence. ContractApplied names its model
dependency. Publication requires all recursive interfaces and finalizers to close;
OwnershipInfo::is_complete checks those certificates before memory planning can
consume the proof. Original construction, call, cleanup and cancellation witnesses
remain in the shared proof DAG, including generations used by the induction.
A missing contract, incompatible role or exhausted convergence budget rejects
publication; there is no legacy worklist fallback.

## Saved representation and physical observations

```rust
struct GuardedResourcePoint {
    id: StoragePointId,
    namespace: ActivationId,
    source: EvolvingFlowPoint,
    runtime: bool,
}
struct RegionalAction<'a> {
    point: StoragePointId,
    when: ResourceCondition,
    position: &'a OwnershipPosition,
    region: AddressId,
    // kind, type and original variant guards
}
```

A false runtime flag identifies nonreturn context settlement only. Its fields
and events remain in the ownership proof, but there is no physical allocation
state after that fictitious pop. The last true observation already preserves
the live owners, bounds, pins and scope ancestry at the cutoff. Closed cycles
and recursive contracts retain their induction certificates there. Normal
returns and actual cleanup, cancellation, destruction and restitution remain
true observations; the flag does not authorize skipping those effects.

Numeric lifetime publication and memory steps consume only physical observations.
They do not hoist a scoped descriptor because a later proof-only pop exposed its
parent mirror. The complete byte-comparison regression exercises this distinction
with scoped nonempty and empty ranges, without modifying its source.

## Verification

The normal source suite covers independent conditional calls, cycle certificates,
changed-value correlations, nested partial descriptors, native read contracts,
recursive return origins, stored temporary fields and nonreturning mutual calls.
Native regressions include the original factorial/index-return cases and a new
recursive component whose temporary scalar field is modified and restituted to
its original owner. The final commands are:

```sh
cargo test --lib --tests
cargo test --doc
cargo build --bin corboc-rs
cargo test --test evolving
cargo test --test packages conditional_acquisitions_preserve_all_four_native_source_choices_and_restitution -- --exact
```

| Suite | Passed | Failed | Ignored | Reported duration |
| --- | ---: | ---: | ---: | ---: |
| Library / shared primitives | 1,454 | 0 | 0 | 55.23 s |
| Native backend | 120 | 0 | 0 | 195.41 s |
| Normal evolving-flow source integration | 20 | 0 | 0 | 10.43 s |
| Package driver / std source-to-binary | 28 | 0 | 1 | 1,357.58 s |
| Native runtime | 3 | 0 | 0 | 5.44 s |
| Documentation | 2 | 0 | 0 | 0.64 s |

That is 1,627 distinct successful tests and the existing OWN-011 ignore. After
the broad run, only test coverage changed: the original expanded numeric-guard
fixture was added to the source suite and existing four-choice package test.
The source suite and affected package test were rerun; the other broad-suite
results remain unchanged. The extended four-choice package regression passes in
38.93 s; the package-table duration above is the original broad run. The original full
hex client and isolated candidate both build and execute. The unchanged byte
comparison test completes `check`, `emit-cpp`, `build` and its actual binary
(exit 42). This regression remains slow in the debug compiler; passing it is a
correctness result, not a latency claim. No source combination was removed or
shortened. All original fixtures and analysis guards remain in place.
The larger OWN-013 source retains every numeric verification branch and runs
with all four runtime flag pairs, returning 42 each. The older weighted-result
test remains alongside it rather than replacing that original reproducer.

## Preserved unsupported boundaries

The existing binary-codec numeric-predicate gap (OWN-011) remains explicitly
ignored in the package suite. OWN-001's original nested-error reproducer now
passes ownership, but still stops at memory UnresolvedEscape with no C++/binary
artifact. This advancement is recorded and tested; it is not a native support
claim. Dynamic/unbounded stored sequence families retain their existing limits.
These are not alternative compiler paths or authorization to weaken a proof.

## Measurement

The full client and isolated module use the byte-identical files in
`docs/reproducers/std-hex/`. Run the preserved compiler and final compiler serially,
with no concurrent test run. Record compiler/source/fixture hashes, profile,
toolchain/host, elapsed time, peak RSS, exit stage/error and artifact presence.
Execute successful binaries and record their actual status (full client: 42).
No native replacement for hex or shortened fixture is an equivalent measurement.

Final serial pair, 2026-12-21 UTC, macOS arm64, rustc 1.100.1, Apple clang 17.
Both compiler executables use the debug Rust profile; native builds use the
ordinary CLI profile. There were no concurrent tests or builds. The preserved
baseline executable is identified by SHA-256 in the record, as are the final
compiler, source files and all four unchanged fixture files.

| Workload | Compiler | Wall time | Peak RSS | Result |
| --- | --- | ---: | ---: | --- |
| Isolated `check` | Preserved baseline | 11.38 s | 104.03 MiB | Rejected: memory `RepeatedEscape` |
| Isolated `check` | Evolving state | 14.34 s | 111.42 MiB | Successful check |
| Complete client `build` | Preserved baseline | 28.41 s | 357.56 MiB | Rejected: ownership convergence limit; no binary |
| Complete client `build` | Evolving state | 441.19 s | 304.88 MiB | Build succeeds; actual native exit **42** |

These are different completion outcomes, not an equal-work speed comparison.
The new compiler now finishes the unchanged workload with its proofs intact;
the old compiler stops before memory/backend work. A single serial pair does
not establish a general memory or speed improvement. Debug compilation of the
complete client still takes over seven minutes. That latency is an open
performance issue (PERF-001), not a solved optimization or permission to weaken
validation. This run measures the whole command, not individual stage costs.

[Raw commands, hashes, diagnostics, time/RSS statistics and native result](../measurements/80-evolving-flow-hex.json)
and [reproduction method](../measurements/80-evolving-flow-method.md).

### Stage-timing follow-up

Optional diagnostic timers now cover the existing pipeline; no semantic or
optimization change was made. A subsequent serial run of the same original full
client takes **433.66 s**, with **206.51 s in ownership validation** and
**200.99 s in memory planning**. Those two stages account for **93.97%** of the
external command. Source/frontend work takes 19.84 s; native compilation/linking
takes 5.92 s. Symbols, types, constants, IR construction and C++ emission each
take less than 0.06 s. Peak RSS is 297.86 MiB.

The actual native program exits 42 and is byte-identical to the previous native
binary. The earlier 441.19-second measurement remains unchanged; no speedup is
inferred from the difference. Timers identify stage costs, not the internal
hotspot within ownership or memory. PERF-001 remains open.

[Full breakdown and method](../measurements/80-hex-stage-profile.md) ·
[Raw timing data](../measurements/80-hex-stage-times.json).

Ownership phase timing subsequently identifies two contract rounds of 100.73 s
and 102.49 s. Evaluating `main` in those rounds, including nested called graphs,
takes 200.56 s out of 203.24 s ownership time. Finalizer verification is 0.012 s;
final publication is below 0.001 s. No optimization is applied. Stage inspection
files are now available through `--dump-stages`; user-requested reload/resume is
deferred. All 19 outputs and their native copy are verified, with native exit 42
and unchanged binary hash. See [the ownership phase report](../measurements/80-ownership-phase-profile.md).
