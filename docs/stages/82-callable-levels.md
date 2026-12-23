# 82 — Level-by-level ownership analysis

**Status: isolated bounded parallel draft workers, saved per-call proof links,
level barriers and fresh construction entries implemented and tested;
production cutover still blocked on general boundary contracts and complete
physical proof composition.** The default analyzer
still uses the interim Stage 81 scheduler. Its timings must not be presented as
measurements of the new level-based approach.

## Approved order

Levels, not individual callable/dependency pairs, are the unit of scheduling:

```text
level 0: check main using contracts; collect its eight callees
barrier: finish level 0 before checking any collected body
level 1: check those eight bodies using contracts; collect the next frontier
barrier
level 2: repeat
```

A call checks actual arguments and applies the callee's ownership mapping without
entering its CFG. The body is deferred. Contracts used before local verification
are explicit proof assumptions. Completing a level does not make the entire
program valid: every assumption, recursive equation and finalization obligation
must discharge before Program publication. This order supersedes Stage 81's
earlier dependency-first explanation.

Bodies of one ready frontier are independent work units. The draft now runs a
bounded scoped worker set; its one-worker form uses the same executor and checks.
The production worker experiment was subsequently reverted at the user's request.
The ordinary analyzer runs sequential dependency components as described in
Stage 81; it does not dispatch these draft workers or select this main-first
contract-only producer.
Main is selected from the saved entry-module symbol scope.
Library/check-only inputs without main retain their concrete declaration checks.
After main's reachable work, unreached concrete declarations form another root
frontier, preserving rejection of unused invalid bodies.

## Worklist and saved evidence

CallableLevels retains known/scheduled/checked BodyKeys, current/next frontiers,
level numbers and dependencies. It retains no ownership environments, instruction
snapshots, owner-stack roots or result-state combinations. A concrete BodyKey is
scheduled once, while every call dependency remains. Diamonds share body work.
Cycles do not create an endless series of levels; they still require the existing
complete recursive interface certificate. A drained queue alone is not discharge.

The next frontier is exposed only when every current body has a matching
contract-frontier proof. Expanded/interim proofs and foreign BodyKeys cannot
satisfy that barrier.

LevelDraft uses the existing EvolvingFlowRunner and shared primitives. Its strict
call handling applies SimpleStateFunction candidates before their local proofs
exist. Missing candidates report the callee and call NodeId. There is no callee
graph fallback, assumed harmless effect or fabricated result.

The candidate's restricted construction recipe preserves original boundary
observations without executing the callee CFG worklist. Argument read, ownership,
initialization, bounds, carry, cleanup and restitution checks remain common
primitives. Actual scope state is not copied into a provisional output snapshot.

GuardedCallResource keeps the assumed candidate, original entry/return coordinates,
activation and invocation path. GuardedBodyProof keeps collected dependencies and
the producer mode. Each dependency separates the checking caller from the original
effect body, preserving an implicit cleanup's source context.

After all levels, discharge_calls resolves each assumption to its actual saved
local proof. Conformance verifies original local primitive witnesses, returned
input storage and input exit dispositions; matching types or similar final flags
are insufficient. Missing, foreign or mismatched proofs stop discharge.
OwnershipInfo resolves deferred references through saved tables; getters never
check a callee body or rerun an earlier stage.

Finalizer and recursive fixed-point discharge remain separate mandatory steps.
LevelDraft cannot publish OwnershipInfo by itself, even after its queue and
simple call dependencies complete.

## Approved isolated workers and proof links

[Stage 86](86-call-boundary-proof-bindings.md) extends the saved links to exact
input fields, entry value/disposition predicates and original result origins,
with source-driven integrity tests. General result application still needs the
scope-state extension proposed in
[deferred call results](../design/deferred-call-result-state.md); it is not
implemented or a production cutover claim.

The user approved [this proof/identity representation](../design/level-proof-composition-and-workers.md).
Each worker receives immutable symbols, types, schemas and boundary declarations;
schema preparation finishes before dispatch. Workers execute the common engine
with private identity arenas, evolving ledgers, guard domains and proof publishers.
Namespaces are reserved in stable frontier order. Local address/owner/label/
selection indices are namespace-qualified, so unrelated body-local zero indices
cannot alias. Completed arenas publish through an immutable lookup registry
without rebasing their IDs or mutating a sibling's table.

All jobs join before any successful level results are imported. Errors are
selected in stable BodyKey order; a failing worker cannot expose a partial level
as successful ownership. The executor has overlap and panic-join tests. Source
tests compare one/four-worker actions and call occurrences, parameter identity
metadata, deferred discharge and deterministic failure without partial imports.

CallProofBinding saves a separate record for every invocation: caller/callee,
namespace, activation, original source, entry point, formal-slot/actual-value
bindings and all original return-event references. Owned inputs and constants
remain distinct. Resolution checks the saved caller invocation and callee body
identity, retains every callee return witness and rejects missing, duplicate or
modified links. A resolved body link is not yet a complete guard/physical
substitution certificate; the latter remains required before production cutover.
These records do not execute a callee or introduce synthetic construction proofs.

Worker diagnostics inherit their actual level timing parent. Parallel child
intervals overlap: the measurement parser subtracts their interval union for
parent wall self-time and records overlap separately. Worker elapsed durations
must not be summed as total compiler wall time. Tests preserve all prior serial
timings and reject detached, unfinished or wrongly nested worker records.

## New invocation-local entries

The user approved extending contracts beyond existing input positions. Candidate
construction now reads saved typed primitives to declare `StateEntry` bindings:

```rust
struct StateEntry {
    slot: SlotId,
    origin: LabelOrigin,
    value: StateEntryValue,
}
enum StateEntryValue {
    Vacant(ValueShape),
    Initialized(ValueInit),
}
```

A reserved entry is not yet initialized. The shared Reserve,
BeginInitialization, Assign and CompleteInitialization operations establish it.
Ordinary Bind operations can create independent scalar/aggregate entries or carry
existing input possessions. Tuple and variant payloads may carry obligations.
[CORE-07](92-definitive-fields.md) requires definitive struct fields.

SimpleStateFunction saves entries, `created_result`, returned input index when
applicable, and exact original construction coordinates. Its recipe is restricted
to finite construction, scope and temporary-settlement transitions. It cannot
contain an arbitrary body instruction, Invoke, control-flow branch, loop, native
operation or suspension. It does not contain a FlowGraph. Constructor/variant
syntax is not checked here: those constructs already lowered to the same shared
Reserve/Bind/Assign/Expand/initialization primitives as other values.

Applying a candidate creates fresh binding identities through those primitives
for each invocation. Fresh storage gets its own identity; transported inputs keep
their existing storage and predecessor links. It never imports a prototype state,
reuses a different invocation's constructed storage, allocates hidden storage or changes physical placement. Exact source,
activation, component and call provenance reaches the normal proof resources.
Return settlement, cleanup and restoration use the existing shared operations.
No per-instruction state snapshot or additional validator was introduced.

Local conformance checks all original local operations, coordinates and terminal
exit, the declaration list, input dispositions and result storage. Newly rooted
results cannot alias a formal input root, while their components may still carry
input loans. A CarriedByResult claim additionally needs a live initialized output
component containing that input under jointly compatible return/storage/liveness
guards. An inactive retained input could instead have been destroyed and is not
proof of carrying. Incorrect candidates remain undischarged and cannot publish.

Covered forms include empty/scalar-field constructors, new scalar/tuple results,
empty growing sequence fields, and enum variant construction with temporary
payloads. Candidates are structural hypotheses, not a way to bypass checking an
incomplete constructor or an invalid assignment.

## Remaining general-contract/proof boundary

The retain-policy detour recorded in OWN-069 is withdrawn as a work blocker.
The user directed resuming ownership implementation under the existing rules;
no blanket prohibition on contained obligations or new parameter annotation is
selected. Preserve the existing shared acquisition and restitution checks.

The fresh-entry scope is approved and implemented; it is no longer a pending
scope question. The unchanged full hex client's Bytes::new now has a candidate.
Its general `four`, encode and decode bodies still do not: nested calls, guarded
return choices, loop effects and their detailed proofs are not represented by the
flat construction recipe.

The strict worker therefore cannot replace the production analyzer yet. Calling
an unsupported candidate still stops before entering the callee body. Copying its
CFG into the contract or first running the legacy analyzer to obtain a proof
would violate the required separation. A bare fresh Result would also discard
actual constructor origins and output relationships.

The earlier [guarded output-role proposal](../design/callable-output-roles.md)
is historical for public contracts: the user selected signature/annotation-based
interfaces instead. [Stage 83](83-return-annotations.md) implements their saved
representation and local return conformance. The isolated tables and saved call
links above are approved and implemented in the draft; general boundary application
and complete guard/physical proof substitution remain unimplemented.
Symbolic input-dependent length/bounds expressions
remain deferred; no unknown prototype may overwrite actual facts to bypass it.

The full hex client has not been profiled under the new worker. Earlier successful
Stage 80 measurements and the interim dependency-first path cannot establish a
successful level-based cutover. Fixtures and analysis guards remain unchanged.

The user subsequently parked the modified-parameter annotation discussion and
clarified that a retained value cannot be assigned to an element requiring
restitution. No new clause or conservative default is selected. For the requested
profiling, production independent-body workers were measured separately from
this unfinished main-first contract-only producer. The user then requested
reverting those production workers; normal analysis is sequential again.
The parked discussion introduced no new syntax or contract default.

## Verification

Three scheduler tests cover the eight-callee barrier, diamond/cycle deduplication
with complete dependencies, unknown callees, late collection and additional roots.
Source-driven draft regressions consume normal completed type resources and
the common primitive runner. They cover provisional eight-callee references,
later invalid bodies, false mappings, foreign proofs, unused declarations and
recursive assumptions that cannot fabricate a return. Fresh-entry coverage adds
independent repeated construction identities, scalar/tuple/empty-sequence results,
retained constructor fields and variant payload restitution, incomplete
initialization rejection, and fail-closed unsupported contracts.

Historical verification before CORE-07 ran tuple results and temporary-field
constructor cleanup through native execution and produced exit 42. That
constructor is now invalid. The historical measurement
verifies construction-mapping integration in the current production interpreter;
it does not claim that the level worker is the default producer. The complete
cutover and requested full-client measurement remain pending as described above.

Verification record for the fresh-entry extension: the complete library run
passed 1,472 tests and the complete native backend run passed 123. After adding
creation-metadata corruption coverage and strengthening carried-input conformance,
the affected ownership suite passed 538 tests (including all 17 level tests),
the evolving-flow integration suite passed 26, and the three native state-function
tests passed again. `git diff --check` passes. These are construction/proof
regressions; no full-hex level-cutover timing has been produced.

## Approved conservative caller policy

Definition-level return clauses may overapproximate actual body paths. With a
public a | b contract, both sources remain potentially masked while the result
lives; unconditional access must hold for every permitted possibility. Conditional
`when` clauses have been removed from return annotations; a known flag alone
cannot refine the declared source set. The current syntax and local source-set
conformance are in Stage 83. The interim
producer's expanded body facts can still expose more than a broad interface;
that behavior is not contract-only enforcement. The broad-caller reproducer and
OWN-063 preserve this cutover obligation, alongside all original physical proof
and finalizer dependencies. Do not patch caller syntax with another validator.
