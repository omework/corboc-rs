# Level integration: proof composition and parallel workers

Status: representation approved by the user; implementation in progress.
Isolated identity arenas, bounded draft workers and saved per-call links are
implemented and tested. The production cutover is not complete.
The requested main-first level order and parallel body checking are approved.
This document identifies the additional shared proof/identity representation
needed to implement that order without discarding existing evidence.

## Confirmed boundary

The production driver still uses dependency-first body evaluation. The strict
LevelDraft has correct level barriers and deferred checks but only applies
SimpleStateFunction's restricted construction recipes. It does not have a general
signature-based call boundary connected to later physical body proofs.

Two source-driven regressions now make the boundary explicit:

- The actual four-push pattern from full hex has no candidate. Level 0 stops at
  main's call to four before any callee body is checked.
- A branching choose with the already-approved `#(return:a|b)` also has no
  applicable candidate. Parsed/resolved annotation metadata is present; its
  general boundary application and physical proof binding are missing.

Both regressions assert no successful Program ownership publication, no callee
body validation and no hidden graph fallback. Existing level tests still pass.
These are blocker regressions, not evidence that the requested integration works.

Changing only the driver loop would reject full hex. Running dependency-first
validation first, or replaying a callee CFG while main is checked, would defeat
the approved order. Returning a fresh arbitrary Bytes/Result would omit real
construction, stored-input and lifetime witnesses.

## Proposed shared representation

Keep the public contract and the implementation proof separate:

```rust
// Schema only: these types are not implemented.
struct BodyProof {
    body: BodyKey,
    identities: BodyIdentities,
    resources: GuardedBodyProof,
}

struct CallProofBinding {
    caller: BodyKey,
    invocation: InvocationPath,
    callee: BodyKey,
    inputs: Vec<FormalToActualBinding>,
    result: ResultBinding,
    // Deferred until the callee's complete local proof is checked.
    dependency: BodyKey,
}
```

A declared boundary uses the existing resolved parameter contracts, result type
and provisional return annotation. It may introduce fresh invocation-local result
entries, as already approved. A call records actual formal/input/result bindings
and all permitted return sources, without entering the callee CFG or inferring a
stronger public interface from its body. Existing bounds and predecessor links
are transported through shared operations; a placeholder prototype must never
replace actual input facts.

Body checking later supplies its exact construction/return alternatives, component
origins, control-flow and loop equations, cleanup/cancellation and lifetime proofs.
Discharge connects each call binding to those saved local witnesses. This is a
compiler proof connection, not physical allocation, relocation or a source reference.
A broad public contract remains broad for caller enforcement; the implementation
proof supplies exact physical provenance without strengthening that public contract.

For full hex:

```text
level 0: main
  call four -> result binding R1, pending dependency four
  call encode -> result binding R2, pending dependency encode
  call decode -> result binding R3, pending dependency decode
  retain every individual invocation, including repeated calls
barrier
level 1: check four / encode / decode and other collected bodies
  resolve R1/R2/R3 to their actual selected return/construction witnesses
  collect their callees for the next barrier
```

The caller's result denotes the selected existing storage. Distinct coexisting
callee constructions must remain distinct, including when one returned binding
can select between them. Later memory/backend consumers follow the saved
substitutions; they do not replay ownership or reconstruct missing facts.

This proposal does not silently define symbolic length/bounds arithmetic,
parameter-write relationships or new return selectors. Any required interface
fact that cannot be represented by the agreed declarations and shared primitives
remains a concrete blocker; it is not guessed from a prototype or erased.

## Parallel identity isolation

The current Engine takes mutable references to one compilation-wide
OwnershipIdentities and TypeTable. Ownership IDs are flat vector indices and
transactions can roll back those vectors. Sharing this allocator across worker
bodies is not safe; locking the complete validation would serialize it. Simply
cloning it would allow unrelated live values to reuse the same IDs.

The proposed workers own isolated body identity tables. A static proof identity
is qualified by its concrete BodyKey, so body A's local address 0 differs from
body B's local address 0. An invocation qualifies a local role again: two calls
to the same body cannot become one runtime instance. Existing activation,
component/selection and invocation provenance remains part of the relationships.
A call binding connects those namespaces explicitly rather than equating local
numbers. Program keeps the complete published identity tables for later stages.

Freeze completed semantic types, concrete schemas and boundary declarations
before a level's workers start. Workers consume those saved resources, plus a
private evolving ledger/guard domain/identity allocator and proof publisher.
They do not share a mutable ownership state or run earlier compiler passes.
Schema/type resources needed for a body must be established before scheduling;
late interning cannot silently create colliding TypeIds in different workers.

Use a bounded scoped worker set. Collect outcomes in stable BodyKey order and
publish the whole level only after every worker succeeds. A failure discards the
level's private results and prevents Program ownership success. Deduplicate body
work, never call occurrences. Recursion retains the existing proof-dependency,
fixed-point and finalizer discharge requirements; a drained work queue is not proof.

Thread-local timing stacks also need explicit level/worker parent relationships.
Parallel child spans overlap, so the existing sequential parser's subtraction
cannot define wall-clock self time for them. Preserve the root wall-clock timer,
record worker spans separately and test the parallel trace accounting rather
than summing worker CPU-like durations as elapsed time.

## Acceptance

- Main finishes before any collected body starts; each level has an actual barrier.
- Instrumented workers prove at least two independent bodies overlap in execution;
  one-worker and many-worker results have equivalent identities/relationships and
  deterministic diagnostics, not only similar final flags.
- Repeated calls and diamond/cyclic dependencies preserve every individual binding,
  selected result, construction path and recursive/finalizer certificate.
- Late invalid bodies or missing/foreign bindings prevent all publication.
- Existing primitive, source, memory and native regressions remain supported.
- The unchanged full hex package completes every normal stage and actually exits 42.
  Record stage/level/worker timings, fixture/compiler/source hashes and peak memory.
  Until that succeeds, no level-based full-client speedup or completion is claimed.

The user approved this proof/identity representation. The subsequent parameter
post-state annotation discussion is parked; no new clause is selected. The user
clarified that a retained value cannot be assigned to an element requiring
restitution and redirected work to profiling parallelized ownership validation.
For that measurement, parallelize independent bodies in the current production
dependency frontiers without changing its body/contract semantics. Do not label
that producer as the unfinished main-first contract-only implementation.

## Production parallelism reverted

After the dependency-frontier worker profile, the user explicitly requested
reverting parallelism in `OwnershipAnalyzer`. Its normal entry now runs the
sequential dependency-component checker directly, with no production worker
option or dispatch. The existing recursive fixed-point, finalizer discharge and
complete saved proof checks remain mandatory. This does not select or complete
the strict main-first draft described above; its approved identity/proof-link
representation and isolated draft workers remain separate implementation work.
The earlier production profile is historical evidence.
