# Byte intervals and label-bound storage positions

Implementation: [bounds](../../src/ownership/bounds.rs),
[owner trees](../../src/ownership/tree.rs),
[scope maps](../../src/ownership/state.rs),
[shared transitions](../../src/ownership/engine.rs),
[byte member interfaces](../../src/types/byte_ops.rs),
[primitive lowering](../../src/ownership/lowering/protocols.rs),
[backing plans](../../src/memory/planner/backing.rs),
[numeric sequence bounds](../../src/memory/regions.rs) and
[generated access helpers](../../stdlib/native/compiler-support.hpp).
Normative model: [PARTIAL_RESOURCES.md](../../PARTIAL_RESOURCES.md).

## Representation and invariants

An identifier continues to resolve through the existing scope-local maps:

```text
label -> AddressId -> active Owner -> typed OwnershipTree
                                      -> PositionBounds {
                                           storage: AddressId,
                                           address_range: AddressExtent,
                                           bounds: AddressExtent,
                                           derived: bool,
                                         }
```

`ScopeOwnership::address_range` and `PathState::address_range` expose the active
label's saved position. Components expose the same data through
`OwnershipTree::bounds`. Labels and addresses identify instances, not spellings
or allocation sites. The storage ID is the original symbolic storage identity;
a selection gets its own descriptor position while preserving that storage ID.
Physical backing is resolved by the existing `BackingRegion`, reservation and
`MemoryAddressId` resources. No second name resolver or ownership map is built.

`ByteRange` is half-open. `AddressExtent::end == None` represents an extent
that must be supplied/checked at execution, never unlimited access permission.
For runtime-selected positions, exact bounds are in the saved selection's
bounded capability; static metadata is conservative. Source extents and offsets
come from the selection ancestry, not an assumed physical address of zero.

For resolved coordinates:

```text
address_start <= bound_start <= bound_end <= address_end
```

Storage identity and reserved usable capacity remain fixed. The original owner
can publish a growing initialized extent within capacity. A derived possession
may narrow its existing bounds but cannot widen them. There is no snapshot
freezing a growing original value's initial length. Forbidden tails never belong
to the usable address range.

No programmer-visible address, reference, view type, encoding mode or container
name convention is introduced. String, str and Vector are std APIs over typed
storage. A partial storage transfer keeps its type: `[u8]` to `[u8]`.

## Common transitions

| Operation | State effect |
| --- | --- |
| `BindAddressRange` | Bind checked capacity/initialized-extent evidence to an existing position; preserve identity and any already fixed capacity. |
| `UpdateBounds` | Checked permission/extent update; reject read writes, widening of a derived possession and invalidation of live restitution targets; record a mutation effect. |
| `SelectInterval` | Check a normalized byte interval against initialized bounds and unavailable siblings; create a same-type child identified by interval plus selection instance. |
| `SelectDynamicInterval` | Use the existing saved-selection primitive and conservative whole-container guard; preserve storage identity and runtime extent evidence. |
| ordinary `Transfer` / `Restore` / boundary settlement | Acquire, propagate read restrictions, preserve exact predecessor links and restitute through the existing engine. |

Bindings and bounds updates are bookkeeping primitives, not element
constructors. A growth implementation must perform checked storage access and
successful construction before publishing initialized extent, and finalization
before removal. This stage does not introduce an append operation.

Numeric bounds updates require checked extent evidence; an unresolved runtime
upper bound cannot authorize an arbitrary numeric growth update.

All operations use Engine's transactional publication. A failing interval,
update, transfer or finalization leaves the previous state intact. Parent
availability is partial while nonempty children are transferred. Statically
disjoint intervals can be acquired independently; overlap rejects. Nested
selections rebase offsets through their existing predecessor positions.

An empty interval owns no bytes and therefore does not mask source bytes.
Identical empty intervals still have distinct selection identities and exact
restitution links. They keep the destination live: source destruction or a
bounds change invalidating that destination rejects. Restoring one empty
selection does not remove another's obligation.

Known intervals are owner-tree components, never one owner per byte. Unknown
intervals retain the existing conservative guard: runtime disjointness or
emptiness alone does not grant additional static access. Input effect summaries
project selection instances to their containing input region, preventing fresh
selection IDs from making contract fixed-point analysis diverge. Exact selection
identity remains in the ownership/restitution resources.

## `[u8].range(start, end)`

Both `bytes[start..end]` and `bytes.range(start, end)` use a saved primitive member
interface. It is registered only for actual semantic `[u8]` storage, independently
of nominal type names. It returns `[u8]`, takes two integer endpoints, and reads
those endpoint operands. Endpoint types may differ; numeric defaults and range
validation use the existing typed numeric resources. There is no usize coercion.

The AST-built ordinary call and its wrapper retain their original identities.
`MemberTable::byte_range` and `CallTable::byte_range` save the interface evidence,
including concrete body contexts. Later stages consume that evidence, not the
method's spelling or regenerated syntax. A primitive interface has no fictional
user declaration body or SymbolId. Taking the primitive as a detached bound
method value is currently rejected explicitly; direct calls are supported.

Lowering evaluates the receiver and both endpoints once in source order. Pure,
validated nonnegative integer-literal endpoints permit an immediate static
selection and disjointness proof. Other endpoints use a saved runtime selection
and ordinary receiver acquisition before argument evaluation. Common Finish and
boundary operations settle argument intermediates while preserving the result's
source obligation. `=` preserves a returned obligation, `:=` requires an eligible
target, and retain cannot erase the partial's restitution.

Negative, reversed and out-of-initialized-extent bounds are fatal execution
failures if not rejected statically. An empty interval at the exclusive end is
valid. Unused capacity is not initialized data.

## Physical and generated representation

The compiler ABI sequence descriptor remains two address-sized words: exported
bounded data address and initialized length. The capability metadata stays in
the runtime; capacity and forbidden tails remain reservation resources.
`[u8]` backing is packed with stride one. Other stored element layouts retain
their existing cell ABI. General item stride includes the saved layout's padding;
no host `sizeof` is used.

`CreateInterval` supplies a descriptor allocation witness. Memory planning
recognizes its same-type selection ancestry and allocates no new backing region.
The original backing lifetime follows the ordinary owner/restitution trajectory.
Caller attachment matching distinguishes descriptors from their backing regions,
including when they share an allocation origin. Fixed-capacity reservations use
the saved capacity when resolving backend storage requirements.

Constructors initialize byte descriptors to an empty bounded span over the
reserved backing. C++ `byte_range` checks `start <= end <= initialized_length`,
derives the narrowed capability, and writes the result descriptor. It copies no
payload. Nested selections derive from the already narrowed source capability;
they cannot widen it. Native export/import preserves bounds and liveness even
for empty spans and same-pointer spans with different extents.

ABI 3 preserves original growth authority separately from the initialized view.
Range-derived descriptors receive only their narrowed view, including empty
same-start selections. Whole-value transport keeps the existing original binding.
See [Stage 72](72-native-growing-bounds.md) for native bounds and source-backed tests.

Virtual derivation and export/import do not commit payload pages. Descriptor
reads/writes commit only their own spans; actual payload access requests sparse
backing through the existing checked-address operation. Restrict/non-null access
guarantees remain independent of page commitment.

`SequenceBounds::range` is the numeric counterpart. It checks initialized extent,
uses checked stride multiplication, derives the same bounded storage instance,
and returns another SequenceBounds with narrowed capacity and length. It neither
acquires logical ownership nor commits pages; those remain separate operations.

## Verification and implementation boundary

- Primitive tests assert fixed storage identity, original growth within capacity,
  nested/disjoint intervals, overlap rejection, read propagation, overflow,
  failed-update rollback, retain rejection and exact restitution.
- Empty tests cover repeated identical intervals, source access, source lifetime
  and bounds-update constraints.
- Type/ownership integration tests cover explicit/bracket/chained ranges,
  same-type results, integer endpoints and shared primitive effects.
- Numeric tests cover initialized extent versus capacity, nested bounds, padded
  stride, empty spans, unchanged sparse commitment and stale storage.
- Native generated-code tests construct empty byte storage through Corbo and
  supply initialized nonempty bytes through the test boundary. They execute the
  compiled dynamic range function, check shared addresses and mutation, and
  reject negative/reversed/out-of-extent bounds, widening and stale access.

Source sequence literals, initialization/growth/element-access APIs for byte
storage, and std Vector/String implementations remain subsequent work. Their
operations must compose these shared storage, construction and ownership
primitives. No text-specific primitive or implicit backing copy is needed.
The existing constant ownership policy remains provisional and to be challenged.
