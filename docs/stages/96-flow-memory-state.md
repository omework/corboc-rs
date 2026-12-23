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
original guards, action indices, activation, outcomes and invocation path.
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

The saved proof supplies the facts that syntax alone cannot express.
The semantic events and resource columns stay shared with ownership.
The memory view owns executable operands, guarded metadata and cleanup
recipes. The walker combines visits of the same coordinate before
choosing a runtime recipe. A path-dependent source must work on every
relevant visit. Entry, exit and cancellation resources keep the original
source points. No step runs an ownership operation or enters a callee CFG.

## Moving between observations

[The storage cursor](../../src/memory/planner/observations.rs) keeps
only the current contributions of owners. The saved field journal gives
invalidation keys. Moving between two coordinates, in either direction,
invalidates owners affected by position or structural edits, scope
settlement, frame ancestry and changes to any participating owner stack.
The cursor reads the affected fields at the destination. An ancestor
edit invalidates its owner's descendants. Changing only reach reselects
the guarded contributions without reading unchanged fields again.

An address may be present through multiple positions and descriptor pins.
The cursor counts these contributions. Only crossing zero changes physical
membership. A parent link needs one compatible conjunction of the reach,
parent guard and child guard. Separate possible endpoints cannot prove
that link. The same selected links supply indexed children.

Each distinct physical observation writes directly to the final compressed
membership columns. No instruction stores a state snapshot. The order of
physical IDs is an indexing choice. The actual CFG endpoints decide
whether an address died, an attachment appeared or a scope ended.
A proof-only settlement does not justify a runtime reset.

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
