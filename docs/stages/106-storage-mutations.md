# Stage 106 — Direct physical storage mutations

The [flow walker](../../src/memory/planner/flow.rs) now applies binding edits
to one [storage state](../../src/memory/planner/storage_mutations.rs) per
active body. This replaces the storage observation cursor. Previously a
change to one owner could reread all of its positions and record every
live address and component relation at the next physical point.

## What changes during a temporary acquisition

```corbo
let a = Item::new();
{
    let b := a;
}
```

Suppose the item occupies address A. Its first binding starts A's lifetime.
The acquisition and restitution change which identifier can use A. While
at least one holder or pin keeps A live, its interval stays open. The
planner records one continuous interval through the handoff. A final drop
can close it after cleanup, subject to outstanding holds. A subsequent
datastack reset still requires a dead suffix.

## From execution flow to a concrete update

1. The AST supplies the symbolic request. The resolved instruction supplies
   the operation, operands, creation sites and possible endings. The same
   source expression can run in multiple calls or loop visits, so its node
   ID alone cannot identify a physical binding.
2. The [binding column](../../src/ownership/evolving/local_evolution/columns.rs)
   supplies the committed edit coordinates for an exact position. They
   include changes to storage, presence, its region and participating
   owner stacks. Ancestor presence, active stacks, child membership and
   the selected variant can also change the binding. Unrelated sibling
   writes and read or bounds changes alone do not require a storage update.
3. The walker indexes these coordinates with scope entry, settlement and
   descriptor changes. This index stores identifiers of committed inputs.
   The binding values remain in the shared execution flow. Crossing multiple
   writes to a position selects the destination write in the direction of
   travel. Creation and termination wholly inside a skipped branch cancel.
4. A definite end clears the binding. A conditional input is resolved with
   the existing guarded column query at its write coordinate. The flow
   guard applies separately. Scope chains and descriptor pins are supplied
   only when their inputs can change. A change of reach alone can reselect
   a conditional value.
5. The walker immediately applies this group to the current state. At a
   physical boundary the state commits only actual changes in membership.
   Nonphysical settlement cannot trigger a release or a cursor reset.

## Updating intervals

The working state keeps the current guarded addresses per position,
immediate parent and child indices, and counts of live contributors.
Replacing either endpoint removes the old links before installing the new
ones. A parent link requires the child, parent and current path guards to
hold together. A descriptor pin contributes even after its original holder
ends. Changes which cancel before the next physical boundary produce no
new interval.

The first contributor opens a half-open interval. Removing the last
contributor appends the completed interval to the shared
[membership primitive](../../src/ownership/storage_evidence.rs). Finishing
the walk closes any remaining intervals at the end of the index. This
only bounds the recorded data and never emits a runtime destruction.
Late caller holds still extend the exact activation's intervals before
placement, preserving gaps and updating affected edge candidates.

The [lifetime index](../../src/memory/planner/lifetimes.rs) retains distinct
physical coordinates for branch endpoints, including those with no storage
change. It reuses the scope context until its inputs change. The planner
keeps only changed address and link keys for edge queries. The actual
endpoints determine release and attachment. The [placement checks](105-placement-queries.md)
continue to use the same physical lifetimes, aliases and guarded coexistence.

## Verification

- The interval tests cover both handoff orders, overlapping pins, gaps
  and nonphysical changes after the last published location.
- [Source-driven lifetime tests](../../src/memory/planner/lifetime_query_tests.rs)
  compare scope chains, pins, live addresses and component links with
  exhaustive queries at every physical boundary. Fixtures include branch
  replacement, variant switching, suspension, cancellation and loop edges.
- The [native cleanup regression](../../tests/support/backend_composites.rs)
  exercises both branches, returns a field, replaces it and checks the
  cleanup trace. The expected values are 3, 9, 5 and 9 in that order.
- [Full hex profile and equivalence check](../measurements/110-storage-mutations.md)
