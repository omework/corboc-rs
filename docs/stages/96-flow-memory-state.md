# 96 — Memory planning from execution flow

The driver calls `MemoryPlanner::plan` after ownership validation succeeds.
A single walk of each concrete control-flow graph builds its symbolic plan.
It replaces both the up-front preparation of executable ownership views
and the subsequent whole-body lifetime projection described in
[Stage 84](84-semantic-ownership-boundary.md) and [Stage 95](95-memory-planning.md).
Those measurements remain historical baselines.

## What changes at an instruction

Consider two possible uses of a local value.

```corbo
fn example(flag: read bool) i64 {
    let n=41;
    if flag {
        let t:=n;
        t+=1;
    }
    return n;
}
```

The scalar initializer needs its own storage. On the true edge the new
scope gets a cursor mark. The temporary binding uses the existing address
of `n`. The update through `t` changes the content in place. The closing
edge restores the original binding. Reclaiming the inner scope cannot
release the outer value. The false edge skips the inner scope entirely.

[The graph walker](../../src/memory/planner/flow.rs) indexes occurrences
by body, block and instruction or terminator. It visits reachable blocks
from the entry and resolves the AST mutation once per witnessed instruction.
All visits of a loop site share this instruction. Each visit keeps its
original guards, activation, outcomes and invocation path.
Nested construction and cancellation witnesses keep their own coordinates.
They cannot become additional executions of the caller's instruction.

[FlowState](../../src/memory/planner/state.rs) applies ordered mutations
to symbolic storage. The existing allocation site, typed address, owner
origin and construction path identify each reservation. Scope entry records
the activation's mark. Initialization records an occupied destination even
when its storage was reserved earlier. Rebinding resolves any acquired
destination through the saved predecessor. Compiler temporaries, unwind
and call results use the same primitives. There is no source-level address
or implicit payload move.

[Stage 98](98-callable-memory-flow.md) extends the walk to enter a newly
reached callee before resuming the caller. [Stage 99](99-independent-memory-flow.md)
replaces this stage's proof-backed input with flow visits and shared binding
edits. The backend now owns cleanup recipes and executable metadata.

## Applying physical mutations

[Stage 106](106-storage-mutations.md) replaces the former owner-wide
observation cursor. Each flow visit supplies concrete binding edits.
Changes to a parent also update the links to its children. The state
counts holders and pins and writes an interval when the last contributor
leaves. A guarded change selects only jointly reachable links. Physical
IDs index these intervals. Actual control-flow endpoints still determine
release, attachment and scope exit.

## Resolving storage after the walk

A caller can be visited before its callee. All symbolic plans therefore
exist before resolving cross-body placement. Each selected result and
descriptor hold extends the relevant activation's membership, including
optional frames. Late links coalesce adjacent ranges while preserving gaps.
Layout lookup uses the shared compiler ABI table keyed by concrete type.
The layout stage still needs saved shape and suspension data.

Placement retains guarded interference checks, finite loop reuse proofs,
address bounds, sequence capacities, forbidden tails and delayed reclamation.
Finalization and restitution precede release. A reset requires every
reservation charged to that scope to be dead. The planner links forwarded
and deferred results, checks suspension storage, then binds the schedules
and bounded address coverage. Publication is atomic.

## How to verify

- `cargo test --lib -- memory::planner::lifetime_query_tests` compares the
  walk with exhaustive saved queries at actual observations, including
  non-linear seeks, guarded children, cancellation and nested invocations.
- `cargo test --lib -- late_holds_merge` verifies late reservation membership.
- `cargo test --test packages -- ownership_checks_each pipeline_timings`
  verifies stage order, a single memory walk and the absence of both old spans.
- `cargo test --test backend` exercises the generated native programs.

The [full hex profile](../measurements/100-flow-memory.md) reports
inclusive time for the walk, placement, linking and bounded addresses.

## Verification results

The library suite passed 1,674 tests. The native backend passed 145,
the evolving-state suite 27, the runtime suite 3 and the documentation
suite 2. All 35 distinct package tests passed across the full run
and a focused rerun. The full run still had one ignored codec test.
The focused run enabled it and repeated the retained sequence cleanup
test with separate checks for caller state and the cleanup byte.

The [regression notes](../ISSUES.md#mem-029--transporting-a-constructor-result-obscured-its-field-source)
describe why a later wrapper cannot provide a second construction origin
and why a mutable helper must invalidate the initialized byte end.
The native hex executable matched the baseline byte for byte.
