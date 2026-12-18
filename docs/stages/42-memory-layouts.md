# 42 — Physical type layouts

## Input and publication

[MemoryPlanner](../../src/memory/planner.rs) requires an explicitly targeted
Program with successful, current ownership validation. It reads canonical
semantic TypeIds, saved ownership shapes, concrete BodyKeys and saved future
state fields. It does not rerun inference, ownership validation or an AST builder.

The planner builds [LayoutTable](../../src/memory/layout.rs) as part of a draft
MemoryInfo. All four memory layers publish together through `Program::memory()`;
a layout, placement or reclamation failure publishes no partial resource.
The saved ownership resource is retained by Arc. Replacing ownership, types,
name resolution or the target invalidates access to dependent memory information.
Cloned Programs retain their own valid immutable resources.

## Compiler ABI

These layouts define a compiler-owned representation. They are independent of
Rust's host layouts and of native C++ aggregate layout. The currently supported
ABI uses 8-byte addresses aligned to 8 bytes on the existing 64-bit targets.
Other Abi settings fail explicitly. A backend must implement this representation
or introduce an explicit ABI revision; it cannot substitute `sizeof(CppType)`.

| Value | Size / alignment in bytes |
| --- | --- |
| bool, u8, i8 | 1 / 1 |
| u16, i16 | 2 / 2 |
| char, u32, i32, f32 | 4 / 4 |
| u64, i64, f64, usize, isize | 8 / 8 |
| str | 16 / 8, address and length descriptor |
| unit | 0 / 1 |

Standalone zero-size reservations charge one byte, preserving distinct storage
instances. Inline zero-size buffers also occupy one byte so their storage does
not coincide with the following field's link. Alignment padding and every size
addition use checked arithmetic. Invalid alignment and overflow are diagnostics.
Literal backing bytes are static data; the str layout does not invent an owned
growing String or a backing-container contract.

## Component cells

Enum layouts additionally save `TypeLayout::enumeration`: tag offset, four-byte
size/alignment, and declaration-order u32 discriminants for all variant symbols,
including empty variants. This makes the existing tag header executable without
using native C++ enum layout. See [Stage 57](57-enum-backend.md).

A composite may contain either a freshly constructed component or an acquisition
of existing storage. Each `FieldLayout` therefore records:

```rust
pub struct FieldLayout {
    pub ty: TypeId,
    pub link_offset: u64,
    pub inline_offset: Option<u64>,
    pub inline_layout: Option<Layout>,
}
```

A cell contains an address-sized link and, when representable, an aligned inline
buffer. The runtime convention is a zero link for inline storage and an external
address otherwise. Choosing a link never copies or relocates an acquired value.
This preserves the distinction between structural ownership and physical storage.
An input's field uses `StorageBase::Projection(parent, component)`; the planner
must not assume that an externally supplied field occupies the inline buffer.

Structs and tuples lay out cells in the saved component order. Enums use a
32-bit discriminant followed by a union of variant cells, with sufficient
alignment and padding for every variant. Partial descriptors contain links only.
Every concrete stored type must have a finite compile-time size. Revisiting an
active type during layout expansion produces `RecursiveLayout(TypeId)`, including
direct recursion, mutual struct/enum cycles, tuples and concrete generic stored
fields. The compiler never converts such a field into a link-only cell. For
example, `struct Node{next:Node;}` is rejected even when the field is temporarily
acquired or only SIZE is queried. Ordinary acquisition/placement links do not
change this validity requirement.

Explicit descriptor forms can break a storage cycle: `children:[Node]` keeps the
declared sequence descriptor in Node and its elements in the specified backing
region. A generic wrapper with an explicitly finite stored representation can
also remain sized when its type argument is not itself stored. No nominal name
is recognized as a smart pointer. Partial views keep their explicit link-only
representation. Invalid layouts publish no memory, addresses or layout constants;
failed expansion also clears its DFS state for later independent builds.

Callable descriptors contain a code address and captured-value cells. Future
descriptors contain state and output-destination words, captured-input cells,
and saved suspension-state cells. Pending async invocation outputs receive
reserved frame cells even before a logical return value exists. Recursive
future-state cycles are rejected by the same finite-size check. A required persistent placement without
a compatible inline cell fails rather than falling back to movable local bytes.

An async body without an instantiated Future TypeId still receives a memory-stage
FrameLayout from its saved parameter types, suspension owners and invocation
outputs. No new semantic type is manufactured by memory planning.

## Unsized sequence fields

The [memory specification](../../MEMORY_ALLOCATION.md#unsized-sequence-fields-implicit-growing-storage)
now defines `[T]` as implicitly growing storage within a fixed-capacity backing
region. A struct field such as `data: [u8]` stores its sequence descriptor in the
struct representation and its elements in a separate exclusive region. No
`growing` qualifier, annotation or special recognition of container names is
needed. Nested structs preserve the descriptor/backing-storage relationship.

[Stage 46](46-sequence-regions.md) implements SequenceType, Type::Sequence,
LayoutKind::Sequence, shared initialization/finalization and backing-region plans.
[Stage 47](47-bounded-addresses.md) places the region limit in the bounded-address
resource; the descriptor occupies two words (16 bytes, alignment 8). Backing capacity is
separate allocation data; each field has its own exclusive region.

## Errors and tests

Open generic parameters, absent saved layouts, invalid ABI/layouts and arithmetic
overflow fail planning. Global datastack size/region_size and block stack_region
max_size are supported by Stage 46. Unspecified legacy properties, region count
and async_pool produce source-linked UnsupportedResource diagnostics. Their
policies are never silently ignored. Runtime region execution and pool internals
remain separate work; ordinary nominal names do not identify either.

[Memory tests](../../src/memory/tests.rs) verify scalar and aggregate sizes,
field padding, enum union offsets, recursive-layout rejection in either build order, closures,
futures, concrete generic contexts, invalid layouts and transactional publication.
See [baseline storage](43-memory-storage.md), [reclamation](44-memory-reclamation.md)
and [final destinations](45-memory-placement.md) for consumers of these layouts.

## Compile-time type properties

[Stage 50](50-type-layout-constants.md) exposes the same fixed layouts as
`T::SIZE` and `T::ALIGN`, both usize constants. `LayoutTable::size_of` and
`align_of` read these values for any saved concrete type. `MemoryInfo::constants`
resolves existing expression queries globally or by exact concrete BodyKey;
`Program::layout_constants()` reads the current resource. No native host layout,
region capacity or forbidden tail contributes to these type constants.
