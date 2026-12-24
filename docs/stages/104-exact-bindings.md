# Stage 104 — Exact binding queries

## Memory planning

The planner applies the [flow mutations](99-independent-memory-flow.md) as
it visits each instruction. It retains a mapping from each full
`MemoryLocation` to the corresponding execution visit. This includes visits
in a child activation, cancellation and repeated execution of the same
instruction. The index is populated during the existing placement walk.

[Address construction](../../src/memory/address.rs) registers reservations,
value addresses, dependencies and bounds. A sequence descriptor has a
separate initialized-data address with the saved cell layout. A zero-sized
position keeps its own identity. A vacant nonempty destination supplies no
address. Building the table requires no execution visits, slot enumeration,
list of available components or conditional hole calculation.

## Reading one binding

[Program::bindings](../../src/memory/bindings.rs) borrows the concrete
body's saved execution flow and its address table. The caller supplies the
location and side. For example, a consumer with a resolved `Place` can write

```rust,ignore
let bindings = program.bindings(key).ok_or(AddressError::UnknownAddress)?;
let field = place.component(Component::Field(field_id));
let address = bindings.resolve(location, BindingSide::After, &field)?;
```

A symbol identifies its declaration. A node selects its lowered place in
the concrete body. Missing or ambiguous places supply no address. A place
uses its activation, slot and exact path, including any frozen index. Each
reachable ending must supply the requested binding under the same conditions
that established its availability. A single-address request rejects conflicting
storage. Earlier visits remain queryable. No previous stage runs again.

For `let x := data.a`, the holder-to-origin route selects the storage of
`data.a`. The masked position is `data.a`. A request for `data.b` queries
that sibling alone. A request for the entire aggregate requires whole-value
availability. With `let y := x`, ending `y` restores `x` first. The route
to original storage does not determine the immediate restitution recipient.
The [holder map](103-mask-origins.md) is populated on use. A miss cannot
authorize access. The existing per-position availability predicate supplies
the membership check, including its branch guard.

[Partial descriptor lowering](../../src/backend/lower/views.rs) requests the
selected target fields after the view instruction. It uses their actual
storage and the existing descriptor layout. Missing fields stop lowering.
No enclosing span can confer access to a sibling.

## Sequence intervals

`BindingLookup::range` checks a requested half-open byte interval against
the descriptor's initialized extent and any overlapping selections. It
consults only the requested sequence's saved positions. Known item indices
use the ABI cell stride including padding. Unknown coordinates cannot prove
disjointness. An empty interval masks no bytes. Bounds are relative to the
current descriptor, including for a nested interval.

The returned `BoundedRegion` can narrow. Binding it to runtime storage checks
the actual initialized size and freezes the reservation identity and start
address. Rebinding after numerical address reuse fails. Access repeats the
instance and alignment checks before commitment. No list of remaining spans
is materialized. An inserted payload uses its own typed path and storage
identity even when the sequence cells hold links.

## Verification

[Binding tests](../../src/memory/binding_tests.rs) cover partial fields, tuples,
zero-sized components, guarded variants, nested holders, reverse visits,
indices, empty ranges, overlap, relative bounds, padded stride, dead storage
and reused addresses. [Program tests](../../src/program/tests.rs) compare
plans, physical addresses and input lookups after dropping ownership proofs.
[Backend tests](../../tests/support/backend_partials.rs) inspect the selected
descriptor fields and run disjoint acquisitions through native execution.
The [driver test](../../tests/packages.rs) requires the four address timing
rows and identical C++ with timing on or off.

[Measurement 108](../measurements/108-exact-bindings.md) compares the
full hex client in alternating build order, including backend IR and
native compilation. It also records the four address counters separately.
