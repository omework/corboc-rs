# 100 — Direct binding and component lookups

A source occurrence identifies a place. Its storage and permitted bytes
depend on the execution point. For example, during `let loan := pair.b`,
`pair` still names the same slot. A lookup of `pair.a` can succeed while
the original owner's coverage of `pair.b` is empty. Restitution makes the
field accessible again at its original address.

## Stable identities

[Typed lowering](../../src/ownership/lowering.rs) records the place it has
already selected for a declaration, expression or assignment target.
This includes parameters, implicit constructor self, captures and the
intermediate projections of an assignment target. The concrete body key
separates generic specializations. Repeated lowering retains all distinct
places for a node. The [execution flow](../../src/ownership/execution.rs)
shares the resulting map with the address table.

```text
BodyKey + NodeId ─► Place { slot, path }
                           │       └─► static component or frozen selection
                           ▼
             activation + slot
                           │
                           ▼
           guarded root position ─► exact root storage
                           │
                           └─► typed component path ─► storage + guards
                                                             │
                                                             ▼
                                      bounded physical regions and holes
```

A position carries its owner and logical address. Storage selection uses
the saved physical binding, which can differ from that logical address.
No new identity allocator is needed. A slot number alone has meaning only
inside its activation. A numerical address alone cannot distinguish
reused reservations.

## Applying committed changes

The [binding cursor](../../src/memory/coverage/bindings.rs) holds one
current set of answers for the body being planned. It indexes immediate
children by parent position and saved selections by namespace. The
[shared columns](../../src/ownership/evolving/local_evolution/columns.rs)
derive reverse dependencies from committed mutations once per body.

| Mutation | Entries to discard |
| --- | --- |
| Slot or label rebind | The affected slot and all slots linked to the changed label |
| Position or structural field change | Slots observing the owner, including descendant storage and initialized bounds |
| Owner stack change | Observers of every position associated with the region, including masked positions |
| Change to a contained resource | Observers of its carriers, transitively |
| Visibility, ancestry, reach or execution context change | The entire current working set at that boundary |

Reverse edges include every possible target of a conditional binding. This
can cause extra refreshes. Only a guarded lookup can grant access. A visited
set terminates traversal of shared or cyclic carrier dependencies. When the
cursor jumps between observations it processes every crossed edit in either
direction. Edits are sets of affected keys. There is no saved copy of the
working set at each instruction.

For each eligible slot a miss reads the full guarded root set once.
[Descendant expansion](../../src/ownership/evolving/publication_queries.rs)
uses that same set, including each root as its own zero-depth descendant.
The exact root's guarded storage rows also serve symbol resolution.
[Geometry](../../src/ownership/guarded_coverage.rs) keeps the checks on
presence, active possession, initialization, sequence length, availability
and holes. A hit can reuse empty or masked answers. Both paths publish
the same independent location memberships. Only memory geometry is reused.
No ownership validation, construction, finalization or release is skipped.

## Querying a planned body

Use `program.addresses()?.body(key)?.coverage()` in a caller returning
`Option`. Obtain the location from that table's `locations()`. The location
distinguishes the body, block, instruction or exit, call path, cancellation
and visit. Choose `CoverageSide::Before` or `After` explicitly.

- `node_places(location, node)` returns the lowered operands. This lookup
  alone confers no permission.
- `at_node(location, side, node)` resolves one unambiguous place. Saved
  index projections use frozen selection facts at this visit. A missing,
  conflicting or insufficiently guarded selection returns `None`.
- `component_at(location, side, slot, path)` selects a typed subtree via
  a path index into the existing region column. An empty path selects
  the whole slot. Paths in the answer remain relative to its original
  root. Empty regions authorize no bytes.
- `at` and `conditional_regions` retain the existing common-coverage and
  guarded alternatives interfaces. Distinct possible roots cannot become
  a single unconditional address. `AddressTable::resolve_symbol` still
  rejects unavailable whole values.

A direct lookup still checks the conditions and memberships of the selected
rows. Resolving runtime extents requires the original binding and reservation
token. The index never fills a gap between regions, widens bounds, commits
pages or changes allocation strategy.

## Verification

Test builds compare every reused binding with fresh resolution, including
the symbol's availability and every guarded piece and hole. They also
compare root storage with the original independent storage query. The
[focused tests](../../src/memory/coverage_tests.rs) exercise a masked field,
its accessible sibling, restoration, an unknown visit and frozen indices.
The cursor test traverses branching sequence accesses forward, backward and
with skipped points. The existing [detached proof test](../../src/program/tests.rs)
plans with semantic ownership results removed. The [package tests](../../tests/packages.rs)
check the counters and generated C++ with timing on and off.

[Measurement 105](../measurements/105-direct-bindings.md) records normal
full hex builds and the separate query counts.

[Stage 101](101-direct-resolution.md) extends this index to the storage
of each component. It shares the reverse dependency index with the
binding cursor and reuses conditions between relevant edits.
