# 34 — Guarded ownership flow

Normal implementation: [evolving_flow.rs](../../src/ownership/evolving_flow.rs),
[flow_schedule.rs](../../src/ownership/flow_schedule.rs),
[evolving.rs](../../src/ownership/evolving.rs), and
[guarded_proof.rs](../../src/ownership/guarded_proof.rs).
[Stage 80](80-evolving-scope-state.md) records the replacement's integration status.
The subsequent main-first signature/mutation cutover is in progress in
[Stage 90](90-normal-mutation-cutover.md). Its normal driver is switched, but
general contract mappings and the full regression boundary are unfinished.
The former concrete worklist and canonical-world interpreter are compiled only
for finite test oracles. They are not a production fallback.

## Saved input and working state

AST lowering produces a typed `CallableEffects`/`FlowGraph` once. Instructions
retain NodeIds; places retain graph-local SlotIds and typed component/selection
paths. Saved graphs, shapes, symbols and types are the runner's inputs. Execution
does not inspect source syntax or invoke an earlier compiler pass.

One non-cloneable `EvolvingScopeState` holds current binding phases, position
facts, structural fields and conditional region-owner stacks. Availability and
masking are derived from stack membership and its selected top. Ended and consumed
bindings do not become vacant initialization destinations. Owned values and
immutable constant operands remain distinct.

Primitive transactions journal touched fields and identity edits, then discard
rollback data at commit. A lexical/call scope retains its own edits and suspended
parent continuation. Ending it settles initialized locals through the common
finalizer, exports permitted owners and inherited edits, and resumes its parent.
It does not restore an instruction checkpoint. Call scopes isolate SlotId
namespaces. A suspension preserves the actual live state and validates cancellation
with the shared finalizer; it is not a normal scope exit.

[CORE-07](92-definitive-fields.md) checks field contents with the same guarded
owner stacks used for finalization. A temporary whole-struct argument can have
a predecessor while each of its fields remains definitively owned.

## Scheduling and calls

`FlowAgenda` contains only activation, cursor/continuation and GuardId. SCC/RPO
ordering coalesces predecessor guards before common acyclic suffixes. Neither a
frontier item nor a join contains a copied ownership environment or a complete
execution case. Boolean copies retain value correlation; writes and unknown
native effects update/invalidate the corresponding value facts independently
of storage identity.

Instructions request calls, clean callbacks and suspension checks through the
same dispatcher. Arguments are evaluated/acquired before an isolated call scope
is entered. The normal mutation scheduler now applies saved declared interfaces
and collects callees for later main-first levels. It does not enter the callee
graph or use the preceding solver as a fallback. Missing general result and
poststate mappings stop the draft explicitly; Stage 90 tracks those regressions.
The dependency-first equation producer is now test-only. Ordered entry, return,
cleanup and completion witnesses
retain original source coordinates and lexical invocation paths. Recursive applications retain a parametric field/prefix fixed-point certificate
and their finite primitive witness dependencies; missing or unclosed contracts
still stop publication. See Stage 80 and OWN-041. No depth cutoff or harmless
effect assumption substitutes for a discharged contract.

A value-less return has no callee payload. Source-call adaptation can produce its
Unit expression binding in the resumed caller. Implicit cleanup does not request
such an expression result. Explicit Unit values retain ordinary value semantics.

## Cycles

A repeated cursor alone is not convergence. At real cyclic entries, the runner
compares independently versioned resource fields at saved entry/reentry points.
Exact equations preserve identities directly. Relational equations consistently
bind prior predicate variables and compare complete factored field relationships,
including bounds, initialization, read, owners, predecessors, scope memberships
and execution leases. Projection eliminates equation variables, never ownership
worlds. A proof role cannot conflate coexisting storage or owners and is not a
physical address alias.

Each closed frontier saves its equation and incoming CFG-edge points and emits
an indexed CycleClosed witness. Memory reuse consumes these certificates and
checks live storage, pins, bounds and restitution dependencies. Removing a
certificate cannot leave a valid sampled-edge reuse proof. Persistent unbounded
sequence insertion keeps its explicit finite-contents-summary diagnostic.

The existing 4096 work budget remains. Exhaustion rejects the draft; no returning
path, acquisition, construction or cancellation proof may be dropped to fit it.

## Saved outputs and consumers

`GuardedBodyProof` contains ordered operation/action witnesses and independently
versioned resource columns. A step keeps source coordinates, before/ending point
IDs, edges and resolved operands. It does not retain bindings, owner-stack roots,
structural trees or before/after ownership maps. Publication records changed
resource fields; later queries retain conjunctions of their original guards.

Saved construction paths distinguish sibling births within one primitive.
Invocation resources retain actual input/output identities and all construction
witnesses. Metadata recipes must agree across every static-point visit; conditional
recipes need a covering runtime witness. Cleanup recipes retain ordered variant
guards and the actual invocation coordinate. Native access requirements are checked
at the executed boundary, preserving inherited read restrictions without treating
a whole call as unconditionally writing.

Memory planning, coverage and backend lowering read these successful resources.
They do not reconstruct an ownership environment or replay validation. The
analyzer publishes the converged successful proof itself after discharging its
finalizer hypotheses; it does not rerun ownership merely to rebuild publication.

## Verification

`tests/evolving.rs` exercises the normal Program pipeline, including independent
conditional calls, real cycle equations, invalid second-iteration consumption,
changed-flag correlations, scoped dynamic selections, pending indexed assignments,
native read contracts and distinct nested partial descriptors. Direct primitive
and finite-oracle tests remain complementary. Native tests verify cleanup,
restitution, stable addresses, component access, calls, selection and suspension.
Full-suite status and the unchanged-fixture measurement belong to Stage 80.

EntryResources::initial_booleans captures existing input value predicates once
at body entry for proof composition across call boundaries. It does not retain
instruction state roots or create a second predicate domain in the kernel.
Return annotations no longer carry conditional `when` clauses; this shared
entry resource remains needed by call proof bindings. Stage 83 records the
unfinished public-contract caller-enforcement boundary.
