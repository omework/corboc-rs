# 101 — Direct resolution across the compiler

The stage that owns a relationship indexes it when the relationship is
established. Later consumers use the exact identity, including its body,
activation and path when applicable. A unique identity maps to one entry.
When several answers can be valid, the index keeps the candidates and the
consumer checks the original selection conditions.

## Component storage

Consider two fields of a tuple. A conditional replacement changes the
storage of field 0 on one branch. Field 1 keeps its address on both branches.
The tuple's root still has the same identity. A root lookup alone cannot
answer which address field 0 has at the next instruction.

[LocalEvolution](../../src/ownership/evolving/local_evolution.rs) applies
each committed `ResourceChange::Structural(position, Storage)` directly to
a dedicated storage column. The following diagram shows the keys and the
values retained by that column.

```text
body's binding state
  position (scope, owner, logical address, component path)
    → ordered changes to the conditional storage value
        field 0    visit 3   A
                   visit 7   flag → B, !flag → A
        field 1    visit 3   C

lookup at visit 8
  field 0 → storage change at 7 → intersect with field presence and caller reach
  field 1 → storage change at 3 → intersect with field presence and caller reach
```

The position map owns the storage changes. Other structural fields use the
same versioned primitive with their field key. Repeated identical writes
require no new row. The most recent applicable value is a direct read for
the latest version. Earlier observations binary-search the changes of that
key only. A position has no row before its first change. Explicit changes
to absence are retained. The field readers validate the observation and
predicate domain even on a hit.

### When a condition can be reused

A live address alone grants no permission. For example, temporarily
acquiring field 1 can mask it without changing C. The
[shared change index](../../src/ownership/evolving/local_evolution/query.rs)
is derived once on demand from the committed deltas. Both the
[binding cursor](../../src/ownership/evolving/local_evolution/columns.rs)
and the [field readers](../../src/ownership/evolving/local_evolution/fields.rs)
use it.

1. Position, storage and other structural changes mark their owners. A
   stack edit marks all associated owners, including masked positions.
2. Follow resource membership back to every containing owner, transitively.
   All possible guarded relationships participate in invalidation. A
   visited set handles cycles. This step grants no additional access.
3. For each query, use the latest relevant owner edit or scope/activation
   change at or before the visit, whichever is later. This revision
   supports forward jumps, reverse visits and repeated queries.
4. Key presence and other conditions by revision, full position and
   question within this body. Keep scratch predicate IDs separate from
   exported IDs. Apply the caller's guard on every lookup, keeping all
   compatible addresses, initialization checks, bounds and holes.

[Predicate comparisons](../../src/ownership/guard_proof.rs) use a separate
map per immutable graph. A key retains the two ordered operands and whether
the second is negated. This distinguishes overlap from implication. Domain
checks precede shortcuts. The query caches clear at 65,536 entries. Clearing
can only cause recomputation from the saved data. No instruction saves a
copy of its environment. Memory still uses the [execution flow and binding
state](99-independent-memory-flow.md) independently of ownership certificates.

## Resolution by stage

| Stage | Indexed relationship and remaining work |
| --- | --- |
| Grammar, parser and CST | Existing compiled transitions, token indexes and chart identities remain authoritative. Ambiguous alternatives still need grammar matching. |
| AST and [Program](../../src/program.rs) | A module path selects a module. A node ID selects its child path, preorder interval and enclosing callable. Descendant tests use interval endpoints. Retrieving the nested component follows the indexed path once per level. |
| [Symbols](../../src/symbol/mod.rs) | A declaration and symbol kind select the first registered declaration of that kind. A scope and spelling select an inherited symbol with its binding origin or a known miss. A declaration or alias expires inherited answers for that spelling. Module boundaries, local shadowing and duplicate checks still apply. A cloned table starts with empty inherited answers. |
| [Types](../../src/body_typer.rs) | Resolution saves formal positions for return contracts and concrete typing boundaries. Each syntax node and declaration indexes its applicable concrete body keys. Check substitutions within those candidates. Inherited template membership is computed in preorder once. A shared node may have different types in different bodies. |
| [Ownership and execution flow](../../src/ownership/analysis.rs) | A declaration indexes the concrete callable keys registered with the flow. Position changes and stack conditions use the shared revision mechanism above. |
| [Memory](../../src/memory/planner.rs) | A parent-first scope table supplies lexical block and global policies. Active frame overrides still take priority. Reservation candidates share a call path, body, node, origin, type, allocation kind and component path. Search the earlier candidates in original order and check invocation, site, lifetimes, copies and parent aliases as before. |
| [Constant evaluation](../../src/constant_eval.rs) | A concrete constant key points to its active stack offset. A cycle retains its complete ordered diagnostic path. Numeric checks and constant evaluation use the indexed subtree for each concrete context. |
| [Backend IR](../../src/backend/lower.rs) | Concrete callable keys map to first-discovery function numbers. Lowering indexes reservations, regions by descriptor, deferred results, resources and requirements. A local block and instruction select **all** matching local proof rows. Finalizers and callbacks use the same function identities. |
| [C++ emission](../../src/backend/cpp.rs) | A function indexes its resource IDs, parameter slots, suspension coordinates, snapshot flags and kinds. Existing instruction order determines resume numbering. Native compilation and linking use the same toolchain and flags. |

Indexes reduce the scope of searches. Traversing the selected control flow,
testing competing candidates, checking liveness and emitting each instruction
still require work. A hash lookup does not make these operations constant time.

## Verification

- [Publication tests](../../src/ownership/evolving/publication_tests.rs)
  compare saved columns against the independent test oracle with reuse
  enabled. A guarded replacement test visits both directions, checks an
  unchanged sibling, clears cached answers and rejects a foreign guard.
- [Guard tests](../../src/ownership/guard_query.rs) compare repeated ordered
  pairs with the live predicate arena, including negation and foreign IDs.
- [Program](../../src/program/tests.rs), [symbol](../../src/symbol/tests.rs)
  and [body tests](../../src/body_typer/tests.rs) check ancestry across modules,
  cached misses, shadowing, aliases, clone isolation and multiple concrete
  types for one expression.
- In unit test builds the planner compares indexed policy answers with
  lexical walks and both reservation selections with full ordered scans.
  The [direct lookup tests](104-exact-bindings.md) check masks,
  sibling availability and restitution. The detached-proof test checks the memory boundary.
- [Measurement 106](../measurements/106-direct-resolution.md) compares the
  full unchanged hex program through native execution with measurement 105.
