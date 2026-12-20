# 46 — Unsized sequences and configured backing regions

## Language and syntax

`[T]` denotes a non-copy, variable-length sequence. Its type identity contains
only the element TypeId. Capacity is a compile-time allocation property supplied
by annotations. There is no `growing` qualifier and no `[T; N]` fixed-array syntax
in this change. Structs may contain multiple sequence fields; each field has its
own exclusive region. A containing struct's name has no storage significance.

```corbo
#(datastack: size=1M, region_size=4K)

struct Buffers {
    first: [u8];
    second: [u8];
    new() {}
}

fn run() {
    let global = Buffers::new();
    #(stack_region: max_size=8K) {
        let local = Buffers::new();
    }
}
```

Each field of global receives a separate 4 KiB region; each field of local
receives a separate 8 KiB region. Sequence descriptors remain part of the struct
representation. Element contents occupy the backing regions. Nested structs
preserve both relationships.

## Pipeline and saved information

[SEQUENCE_TYPE](../../src/corbo.ebnf) recognizes brackets around a TYPE.
[SequenceType](../../src/ast/types.rs) owns its element AST, originating CST,
span and existing node/scope IDs. Ordinary component traversal resolves names
and Self inside the element type. `types::Type::Sequence(element)` is interned
and validated by the existing TypeTable.

Generic validation, substitution, call-local unification, dependent-type walks,
feature compatibility and concrete-body discovery traverse the element type.
Capacity does not participate in substitution, equality, generic arguments or
TypeIds. Send propagates from potential stored elements, including through
unqualified outer structs. Sequences do not become scalar-copy values.

[ShapeTable](../../src/ownership/shapes.rs) saves the sequence/element relationship.
The finite owner mirror represents the descriptor and symbolic runtime contents;
it does not enumerate every possible element. Recursive element schemas stay
finite and retain their generated finalization contracts.

## Shared initialization and finalization

`Operation::InitializeSequence` initializes an accessible, uninitialized sequence
position as an empty descriptor. It records known initialized length zero and
emits InitializeSequence. Reinitializing an initialized/inaccessible position or
using a non-sequence target fails transactionally. BeginInitialization composes
this primitive for direct sequence fields before executing the constructor body.
Other fields keep their ordinary initialization requirements. No constructor-only
ownership validator is introduced.

Incoming sequence contents have unknown runtime extent, represented separately
from known empty contents. Initialized extent travels with ordinary owner-tree
moves/acquisitions/restoration and participates in flow equivalence. A separate
user-maintained length variable is not ownership evidence.

Generated FinalizationContract records the element TypeId. Its dependencies and
mutation facts include the element's saved finalizer, including recursive cycles.
For an ending definitive sequence, the shared finalizer emits FinalizeElements
before descriptor Destroy. This action executes the ordinary element finalizer
on initialized runtime contents with their actual possession/restitution links.
It neither treats the whole capacity as initialized nor discards contained loans.
Read restrictions still apply to element cleanup; known-empty initialization
executes no element cleanup. Temporary sequence acquisitions restore the whole
value without destroying its contents or releasing its backing storage.

The allocation layer tracks whole regions. It does not keep a per-element hole
index or add independent element allocations merely because ownership changes.

## Compile-time policy resolution

[AllocationPolicies](../../src/memory/regions.rs) is published in MemoryInfo and
retains annotation NodeIds. It reads active existing AST data once; no earlier
compiler pass is rerun. Policy selection is:

1. `datastack: region_size=...` supplies the global default in its scope.
2. The nearest active block `stack_region: max_size=...` overrides that default.
3. Saved execution frames carry an enclosing block policy into helper calls;
   a more local callee block wins. The selected setting stays with the created
   region after returns, ownership changes and configuration-scope exits.

K/M/G mean binary byte units (1024, 1024 squared, 1024 cubed). Conversion is
checked for overflow. `datastack: size=...` records the main datastack's runtime
capacity; the planner does not pretend cumulative runtime usage is a type size.
Duplicate properties or duplicate block policies produce source-linked errors.
No numeric default is invented: an actual independent sequence-region reservation
requires an applicable capacity annotation. Reusable result templates can inherit
capacity from their caller, with the global setting as fallback.

The legacy datastack region-stack/reclaim-threshold properties, stack_region
count, and async_pool still lack supported contracts and fail explicitly. This
change does not introduce a strategy for sharing or partitioning one region among
multiple growing fields.

## Physical representation and planning

[Stage 47](47-bounded-addresses.md) revises the ABI to two address-sized words:
backing address and initialized length (16 bytes, alignment 8). Region limits
belong to the compiler's bounded-address resource, without a descriptor capacity
word. An element uses the existing link/inline cell
convention, preserving external acquisitions without relocation. The cell's
aligned stride determines element capacity from the configured byte budget;
configuration bytes are not an element-count type parameter. This ABI is distinct
from a native C++ array layout.

BackingRegion is relationship metadata linking its descriptor position and
element schema to an ordinary ReservationId. Bounds, charged layout, lifetime,
placement and forbidden-tail requirements belong to ordinary Reservation and
AddressResource records. RegionPlacement, BackingRegionId, ReserveRegion and
ReleaseRegion have been removed; generic owned-reservation expansion uses the
normal reserve/release/reset operations. See Stage 47 for binding details.

Alternate saved return/prefix witnesses share a requirement when they designate
the same proved physical descriptor. Corresponding constructed child witnesses
follow already-proved parent-output aliases and require the same saved creation
origin. Independently co-live values remain distinct. Incompatible capacities
for a common output destination fail rather than silently resizing storage.

## Bounds reference model and limits

SequenceBounds is a numeric reference model carrying a bounded-address token
and initialized length. Capacity is derived from that address, and complete
cell accesses use the common cursor/address checks. It validates a next-cell
offset before construction, commits length only after
successful initialization, and commits removal after the last initialized value
was moved out/finalized. RegionOverflow occurs before writing beyond capacity.
Checking capacity alone never marks a value initialized. It does not execute
constructors, clean callbacks or std methods.

[Stage 60](60-byte-intervals.md) adds packed `[u8]` backing, empty descriptor
initialization and native byte-range emission over the Stage 52 runtime. Source-level array
literals, append/pop APIs and builtin sequence indexing/iteration contracts are
separate work; this change adds no speculative std API. New backing reservations stored by an async frame now use ordinary owner-attached
storage requirements and bounded bindings in Stage 47. Capturing/acquiring
existing sequences likewise preserves their existing regions. Unsupported physical escape/placement cases
retain explicit diagnostics. No fallback relocates stable live storage.

## Approved append contract and remaining implementation

`push(self, item: retain T)` is the approved source contract. It acquires the item
without restitution, while preserving any obligations contained within it.
The sequence receiver keeps its ordinary temporary acquisition. Existing backing
capacity bounds apply; this adds no resizing or payload-relocation permission.

Inserted-possession tracking and the shared ownership AppendSequence primitive
are implemented. Exact inserted values remain ordinary child trees; their
identities and contained restitution relationships survive temporary sequence
acquisition, definitive transfer and scope-boundary processing. See
[Stage 71](71-stored-sequence-items.md).

Source method selection, saved call typing and ownership lowering are implemented.
Finite link-cell append prefixes pass check through ownership, memory and constants; build
and emit-cpp explicitly stop at unsupported executable lowering. Native growing
bounds are integrated in [Stage 72](72-native-growing-bounds.md). Finite repeated
contents, incoming-prefix finalization and executable append remain pending.
Stable retained-item reservations, caller/input forwarding and frame dependencies
are now covered in [Stage 73](73-sequence-item-placement.md), including exact
inserted payload coverage. Scalar cell initialization uses the existing copy rule,
including raw-byte push; its checked destination is supplied at initialization.
This does not claim source-to-binary push. See STD-002 through STD-010 in
[the issue ledger](../ISSUES.md).

The proposed len/capacity query contracts and pop extraction contract remain
separate decisions. In particular, approving append does not authorize removal
and reuse of storage holding a still-live returned element.

## Tests

- [AST tests](../../src/ast/builder/tests.rs): nested sequence syntax, element CST
  and source spans.
- [Primitive tests](../../src/ownership/validation_tests/sequences.rs): empty versus
  unknown contents, transactional initialization, non-copy behavior, temporary
  restoration and content-finalization-before-destruction.
- [Integration tests](../../src/memory/tests.rs): generic substitution/inference,
  transitive send, independent same-type growing fields, nested descriptors,
  global/block/helper policies, returned capacities, caller result templates,
  lifetime-preserving transfers, invalidation/reruns, invalid configuration,
  missing capacity and overflow. A saved execution witness runs descriptor and
  backing reservations through CursorModel to verify distinct addresses and safe
  complete reclamation. Bounds tests verify failed operations preserve state.

The constant policy remains **provisional and to be challenged**.


Validation: **925 unit tests and 2 doctests pass**, including 59 memory and 191
ownership tests. Changed Rust modules pass targeted rustfmt checks; changed
Markdown links/fences and `git diff --check` pass.
