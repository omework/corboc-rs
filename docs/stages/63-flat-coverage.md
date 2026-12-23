# Flat physical coverage for typed positions

## Stage contract

Memory planning publishes `AddressTable::coverage()` through `Program::addresses()`.
It consumes saved per-resource access geometry and lifetime points, concrete
types, compiler ABI layouts and physical bindings. It performs no parsing, resolution or ownership
transition, and introduces no second restitution/initialization validator.

The representation is a flat list of allowed regions:

```rust
pub struct PositionCoverage {
    pub position: OwnershipPosition,
    pub ty: TypeId,
    pub regions: Vec<BoundedRegion>,
    // Private resolved reservation tokens protect runtime-instance identity.
}

pub struct BoundedRegion {
    pub path: Vec<Component>,
    pub address: MemoryAddressId,
    pub bounds: ByteRange,
}
```

Paths retain typed identity, including zero-sized components and enum selectors.
Byte bounds are relative to the bounded address record, not arbitrary numerical
pointers. Separate fields can share one physical reservation or designate separate
ones after replacement. The list does not compact payload or create references.
Absence from the list represents a hole; it is not allocator free space.

## Saved coverage and lookup

[Stage 100](100-direct-bindings.md) adds direct lookups by source occurrence
and component path. They return the same guarded region permissions as the
slot query below, restricted to the selected path.

`CoverageTable::at(&location, side, slot)` returns the saved
`PositionCoverageTemplate` for the active binding before or after a flow visit.
[Stage 98](98-callable-memory-flow.md) defines the body, block, instruction,
call path, cancellation and visit in a location. Root bindings, individual
geometry pieces and holes have separate memberships. The physical table interns
root and region memberships rather than complete per-step templates; a query
assembles only the requested physical permission from those saved facts. Suspended root labels have no
active coverage; ending or wholly transferred values have no accessible regions.
The original owner can retain coverage of available siblings during an acquisition.

Planning reads the initialized leaves and their guards from the shared
binding state at each flow location, then maps the pieces through ABI layouts.
[Stage 99](99-independent-memory-flow.md) describes that interface. Geometry excludes masked/ended
components and inactive enum variants, preserving
nested paths. Enum tags get only their actual tag span, not the inactive payload
or alignment padding. Unknown alternatives remain distinguished by their existing
Alternative selectors; their access retains a runtime presence requirement.
The backend keeps the already saved ordered variant guards.

Partial descriptor lowering requires this saved coverage for every selected
component. The emitted link-only descriptor contains those component bindings;
it does not receive a capability covering the holes. Existing native bounded
component accesses preserve the same individual storage identities and limits.
No runtime ownership tree or per-access ownership analysis is introduced.

## Runtime-sized intervals

`RegionTemplate { path, address, start, end: Option<u64> }` preserves unresolved
ends. `None` is a runtime extent, never zero or an unlimited grant.
`known()` materializes fixed bounds. `resolve()` requires actual bounded bindings
and publishes the same `PositionCoverage` for runtime extents.

`AddressLocation::SequenceData` identifies initialized backing through an existing
descriptor. Its reservation capacity is distinct from initialized length.
`AddressBindings::bind_sequence_data` binds the saved element-cell stride and
initialized count to a bounded view of the existing backing reservation. It checks
multiplication, alignment and the full extent. It constructs no elements, performs
no restitution and grants no permission to initialize unused capacity.

Sequence byte spans use the existing compiler ABI cell stride, including padding;
u8 uses one byte. String/str interpretation remains an API concern; str uses the
same initialized byte-backing recipe. Opaque sequence storage stays represented
by its bounded initialized cell extent rather than enumerating runtime elements.
Typed element operations and linked payload accesses continue to use their saved
component bindings and contracts.

Exact inserted items also publish coverage from their saved child trees. Their
linked payloads may occupy independent retained reservations, so cell-backing
coverage alone is insufficient. Typed insertion paths and actual payload
addresses remain separate from descriptor/backing bounds. This adds no runtime
ownership tree or element enumeration for an unrepresented incoming prefix.
See [Stage 73](73-sequence-item-placement.md).

Known acquired intervals are subtracted from source coverage. Multiple holes
remain separate spans. Empty selections mask no source bytes but retain distinct
ownership positions and restitution links. A returned interval resolves against
its own narrowed backing binding; it never recovers the source's spare capacity.
Known element selections use their saved coordinates and the compiler cell stride
including padding. Partial stored cells are excluded as whole cells while exact
available child payloads keep their own typed coverage. Interval endpoints are
relative to their own derived binding; do not subtract an absolute bound start a
second time. Unresolved selections publish no invented numeric complement.
See [Stage 74](74-array-partial-availability.md).

## Access, narrowing and instance safety

`PositionCoverage::permits` requires matching typed paths and address resources.
A complete requested span must be covered without crossing a hole. Adjacent spans
of the same path/resource can cover a contiguous access; sibling paths are never
merged. Empty spans still require their typed position identity.

`narrow` can select only existing coverage and preserves reservation tokens.
`check` combines coverage with the existing address size/alignment checks.
`bind`/template `resolve` freeze the current bounded reservation identities without
committing payload pages. Binding already resolved coverage to a different
instance fails, even if numerical addresses are reused.

`AddressBindings::access_coverage` checks coverage, frozen instance identity and
ordinary bounded access before page commitment. Missing bindings, reversed spans,
misalignment, crossing holes, widening, stale allocations and changed instances
are errors. These compiler/numeric-model errors remain distinct from fatal source
runtime failures. Physical release and cleanup retain their existing plans.

The public Rust coverage records are compiler resources. They are not an unsafe
source-address API or an independently validated ownership contract. Constants
remain owner-free; their entire policy remains provisional and to be challenged.

## Tests

`src/memory/coverage_tests.rs` checks partial struct receivers, donor holes and
restoration, nested fields, tuples, empty components, selected enum payloads,
source interval holes, dynamic extent binding, empty selections, narrowing,
checked accesses, no commitment during resolution, and stale/reused storage.

`tests/support/backend_partials.rs` drives source through the complete pipeline,
including separate acquisitions of omitted fields, nested partial access after
composite replacement, and native execution in debug/optimized configurations.
Existing byte interval and enum native regressions cover the same bounded access
and restitution machinery. No alternate source/AST emission path is used.


Full validation on macOS/arm64: **1,080 library tests, 95 backend tests, 8 package
CLI tests, 3 native runtime tests and 2 doctests pass**. Backend tests include
source-to-binary execution, debug/optimized partial selections and existing
sequence/enum/async regressions. The parser scheduling regression encountered
by the multi-parameter partial test is fixed and covered separately; see
[Stage 07](07-parser.md). No parse timeout or alternate frontend was introduced.
