# Native growing bounds

## Stage contract and representation

This implements the [validated design](../design/native-growing-bounds.md).
The saved memory plan supplies an existing usable reservation. Executable
InitializeBytes carries its full bounded extent; the native bridge initializes
the descriptor with an empty current view and preserves original growth authority.
No grammar, CST, AST or type representation is rebuilt or changed.

Native runtime ABI 3 adds the C-compatible compiler resource:

```c
typedef struct {
  CorboBinding current, growth_limit;
} CorboPositionBinding;
```

An all-zero growth_limit is absent. Each present binding carries the actual
storage context and existing stack/slot/view identity. Current stays in the
ordinary component binding table; only the limit is additional metadata, keyed
by the same live holder slot and absolute component offset. No second mutable
copy of current bounds exists. This POD is native metadata, not language payload.
The sequence ABI remains its address word and initialized item count; SIZE/ALIGN
continue to come from the compiler layout table.

## Shared native operations

The functions are exported in
[runtime.h](../../stdlib/native/runtime/include/corbo/runtime.h), implemented in
[memory.cpp](../../stdlib/native/runtime/src/memory.cpp), and use ordinary bounded
reservations and views. They do not recognize container names or allocate payload.

| Operation | Contract |
| --- | --- |
| corbo_position_binding_set | Install previously validated original/derived initialization or replacement facts. Normalize source contexts and validate liveness. Current and its optional limit must have the same storage instance and start, with current within the limit. Static storage cannot grant mutable growth. |
| corbo_position_binding | Read the saved current and optional limit; validate actual live bindings. No binding yields an empty native record. |
| corbo_position_prepare | Require explicit growth authority, checked positive span size and alignment. Derive the adjacent span at current's exclusive end within the usable limit, without changing current. |
| corbo_position_commit | Require caller-proved completed construction. Check exact adjacency, storage identity, positive extent and capacity. Publish the enlarged prefix after comparing saved current/limit against intervening replacement. |

Set is a trusted compiler/native installation boundary. It does not infer a
Corbo owner, initialization or restitution origin from a native record. Checked
source cannot call it to promote a derived value. Native unchecked authors remain
responsible for false semantic assertions; these APIs validate physical bounds,
not language ownership again.

Prepare/commit do not construct/finalize elements or update language item counts.
A duplicate prepared span is no longer adjacent after its first commit. A span
from another slot/context or beyond an explicit smaller limit is rejected even
when a wider capability for that same allocation exists elsewhere. Empty growth,
overflow, invalid alignment, missing/revoked authority and stale bindings fail
fatally. No operation discovers capacity from an initialized subview/raw address.

## Derivation, transport and lifetime

Immutable address views never widen. Publishing current creates a new prefix
view; old views retain their bounds. A range result receives only its narrowed
current through the ordinary component-binding setter, which clears any old limit.
This applies to empty and same-start ranges too. Export/import of current conveys
no growth authority. Whole-value transfer keeps the existing descriptor binding.

Read restrictions and acquisitions still belong to the shared ownership proof;
the native record creates no independent possession. Cross-workspace bindings
retain their actual context. They do not pin storage, extend lifetimes or replace
generated release/restitution plans. Source storage must outlive validated use.

Ordinary component/constant replacement, clear and holder release remove growth
metadata. Numerical address reuse cannot revive it: slot/view tokens remain
distinct and source liveness is checked.

## Backend bridge

Lowering previously passed a zero-sized location to InitializeBytes. It now reads
the reservation's saved usable AddressSize: fixed capacity becomes a fixed extent;
caller-sized capacity consumes the supplied already-bounded reservation extent.
It does not use a surrounding allocation to widen that extent. Alignment and
forbidden-tail charging remain saved planner facts.

In [compiler-support.hpp](../../stdlib/native/compiler-support.hpp),
initialize_bytes installs the empty view and full original limit. The current
pointer word still describes initialized bounds. bind_backing for selections
installs only the narrowed view, preserving the existing two-word ABI.

commit_backing is ABI publication after construction: it checks item-count/stride
arithmetic, checks that old count matches current bytes and new count matches the
prepared extension, invokes native commit, then updates exported current and
count. It performs no retain, item construction, payload copy, relocation or
cleanup. It remains separate from item construction and its saved append effects.

## Commitment, guards and ABI

Binding, inspection, prepare and commit allocate only native view/metadata
records. They do not advance the datastack cursor, commit payload pages, access
unused capacity or reclaim anything. Only actual checked payload access commits
the sparse pages touched. Publishing a large prefix does not commit untouched
pages. Usable growth limits exclude forbidden tails, including subpage tails.

The native ABI version is 3 in Rust and C headers. Existing task-result and source
value layouts are unchanged. New generated initialization requires the matching
runtime; an old runtime configuration version is rejected explicitly. The runtime
remains non-throwing across its C ABI.

## Verification and implementation boundary

Native kernel tests cover cross-workspace transport, preparation/publication,
stable addresses, immutable prior views, narrowing, metadata clearing, numerical
reuse and sparse commitment. Isolated fatal cases cover missing/imported/revoked
authority, explicit-limit and arithmetic overflow, alignment, invalid starts and
extents, foreign storage, duplicate/nonadjacent spans, stale source/holder tokens,
static growth and ABI mismatch. The standalone C test uses the new record/API.

The access-helper harness checks descriptor count/bounds publication and rejects
inconsistent counts and derived growth. A source-driven backend test uses normal
parsing through executable IR and runs the generated constructor, temporary relay
and two empty ranges. Native instrumentation observes one original full-capacity
binding and two derived bindings without authority, including equal first
addresses. It also checks the unchanged 16-byte layout and complete reclamation.

These native-kernel tests establish bounds transport and initialization/range
integration. Subsequent [Stage 75](75-sequence-execution.md) adds executable finite
source push and indexing. Finite linked-item placement is covered in
[Stage 73](73-sequence-item-placement.md), alongside scalar-copy initialization
destinations for raw bytes and other scalars. Prefix finalization and repeated contents summaries remain tracked in
[Stage 71](71-stored-sequence-items.md) and [the issue ledger](../ISSUES.md).
The constant policy remains provisional and to be challenged. Native execution
evidence is macOS ARM64; no additional platform execution is claimed.

Historical native-bounds validation: the full cargo suite passed 1,281 tests (1,148 library, 107 backend,
21 package, 3 runtime and 2 documentation tests). The final source regression and
expanded isolated runtime failure cases also passed focused reruns. The standalone
CMake/CTest runtime build passed both its C++ and C ABI tests (2/2).
