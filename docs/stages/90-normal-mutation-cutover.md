# 90 — Normal pipeline mutation cutover

Status: integration in progress, not full feature/regression completion.

The normal driver calls OwnershipAnalyzer::resolve in
[analysis/mutations.rs](../../src/ownership/analysis/mutations.rs). The former
equation-producer orchestration is named resolve_equations and is test-only.
The normal producer does not run it first or fall back to it.

## Execution and publication

Saved concrete typing prepares the existing flow, shapes and RHS mutation
batches once. Main-first frontiers check local bodies through declared callee
signatures, collect every invocation, and check those callee bodies in later
frontiers. Each body has a private identity namespace and one evolving state.
Execution is sequential. A completed level is a barrier before its proofs and
identities enter the draft's closure.

The resource subscriber records the same run's committed semantic witnesses.
It does not run another validator or save instruction-state snapshots. Local
loop closure reuses the saved field-equation checks, including relational
identity correspondence; an exact-state-only comparison is insufficient for
repeated construction. Scope cleanup uses the same resumable finalizer.

CallProofBinding connects each invocation's actual inputs and logical output
to the callee's later successful local proof. CallResult origins distinguish a
dependency on another invocation from a physical construction. Materialized
constant origins are indexed when their primitive is recorded, not recovered
by scanning histories. Return annotations are checked against the local proof.
Missing mappings reject the draft transactionally.

## Physical consumer connection

Memory planning reads saved successful output. Structural projections are
derived from existing parent identities/layouts before insertion placement.
A declared call's explicit caller result destination is preserved: it must
not be replaced by a callee-local reservation merely because the logical
signature coordinate differs from the original construction coordinate.
Additional co-live requirements still need their own reservations.

The returned byte-sequence regression exercises construction, four retained
insertions, return, caller reads and cleanup through native execution. It exits
42. The unchanged full hex fixture also builds and exits 42 through the normal
CLI. The saved checkpoint's ownership duration is 2.754 seconds, compared with
23.446 seconds for measurement 96. Raw logs and compiler/input hashes are in
[measurement 97](../measurements/97-normal-mutation-cutover.md).
This is not a full-regression success claim.

## Current limits

The earlier checkpoint of 1,573 passing library tests and 50 failures
predates [Stage 91](91-recursion-and-call-state.md). The updated coverage
and remaining boundaries are recorded there.

The approved [result-resource memberships](../design/result-resource-memberships.md)
are implemented in the evolving kernel and signature adapter. A result can carry
multiple resources without selecting a field by spelling or type. Conditional
members use the existing decision domain and stack predecessors. Whole movement,
loan pins and finalization reuse the shared primitives. Saved member edges are
kept distinct from physical component paths; later call bindings retain both.
The same-typed Pair native regression mutates the selected value, restitutes it,
and preserves cleanup of the independently owned field (exit 42).

Metadata for a signature-produced entry is transported from the executed callee;
the caller does not overwrite component dispositions with a definitive guess.
The shared typed runtime finalizer consumes those actual dispositions. The normal
backend includes every finalizer referenced by prepared callbacks.

Input access requirements now preserve their guards through invocation-specific
Boolean/disposition/tag substitution. A finite work queue closes only the saved
requirement formulas; it does not revisit callable bodies or mutate owner stacks.
Each contract retains the resulting guard proof and original predicate bindings.
The existing access unions remain summaries for generated finalizers; they do not
justify conditional caller access. Native-write tests distinguish false, true,
unknown and repeated invocations, including a transitive wrapper.

Scalar-prefix/state-function certificates are derived from the one successful
local proof, preserving the original candidate/proof link and complete callee
return witnesses through explicit call bindings. This does not restore the old
equation producer or inline a callee in its caller.

[Stage 91](91-recursion-and-call-state.md) connects the existing recursive
equations and guarded proof publication to the mutation producer. It also
covers mutable enum and descriptor contents, explicit insertions alongside
unknown incoming sequence contents, and finalizer effect propagation.
[Stage 92](92-definitive-fields.md) enforces CORE-07 on this path and
records the current ownership test boundary. The default empty constructor
preserves the initialized count of zero. Inferred non-unit callable interfaces,
precise extents after arbitrary user constructors, and complete physical
substitution across calls remain open.

Until these boundaries close and the ordinary source/native suite passes, do
not mark the normal cutover or ownership stage complete. Preserve explicit
unsupported diagnostics, every original proof and the existing guards; do not
rescue unsupported calls by executing their callee graph.

## Scalar constants

The user clarified that returning a scalar constant produces a new owned
scalar. The existing Materialize/Copy primitive supplies its storage and origin.
Returning an ordinary owned scalar parameter still preserves its acquisition
and restitution obligation; this is not automatic copying of every return.
Direct constant mutation/retention and temporary initialization remain subject
to their existing checks. The broader constant model is provisional and to be
challenged. No general non-scalar constant duplication was selected.
