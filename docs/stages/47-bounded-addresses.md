# 47 — Compiler-owned bounded addresses and ordinary region reservations

## Resource and stage contract

`Program::addresses()` reads the AddressResource published atomically with
MemoryInfo. It does not execute name resolution, typing, ownership analysis or
memory planning. The resource is keyed by the existing concrete BodyKey, and
its body tables use MemoryAddressId. These physical-plan identities are separate
from ownership AddressId, which remains a symbolic value-storage identity before
sizes and locations have been resolved.

A BoundedAddress records its storage location, byte size/bound expression,
alignment, originating ordinary reservation when applicable, and any required
runtime check/protected tail. `bounds()` exposes a known relative interval;
unknown caller-sized bounds remain explicit until a valid reservation binding
supplies them. Metadata is compiler-owned and is not a programmer-visible fat
pointer or an extra capacity member in a sequence descriptor.

The programmer writes a name or projection. The compiler follows existing
resolution and current ownership facts:

```text
name -> SymbolId -> active ownership position -> AddressId
     -> MemoryAddressId -> bounded storage location
     -> runtime reservation base + checked offset
```

`AddressTable::resolve_symbol` reads saved FlowState bindings and owner origins.
It rejects transferred/masked bindings instead of falling back to an older owner.
Metadata lookup does not replace ownership/initialization validation: the earlier
proof still determines which reads, mutations and constructions are permitted.
Immutable constants do not acquire fictitious ownership addresses. The existing
constant policy remains **provisional and to be challenged**.

## Derivation and access

`AddressTable::check` proves an access when its entire width fits known bounds
and alignment is established. Unknown bounds or insufficient alignment evidence
require a runtime check; statically impossible bounds, arithmetic overflow and
provable misalignment are errors. Address construction/binding must establish
its root ABI obligations before a consumer uses a relative access proof.

`derive` creates a narrowed field/element/slice view. It checks offset plus full
width, preserves runtime requirements inherited from a parent, and cannot widen
that parent's accessible interval. Size and checked location determine bounds;
there is no independently mutable upper-limit copy.

A structural pointer to another owned allocation is different from a byte view
within one allocation. StorageBase::Attached(ReservationId) names a body-local
linked reservation requirement supplied by a caller. Its holder is separate
Reservation metadata, so replacements using the same link keep distinct storage
identities. Projection names an already resolved indirect component.
These targets have their own bounded addresses. Deriving an inline subaddress
always stays inside its parent; following a stored link requires a valid target
binding, never treating unrelated bytes as a wider parent view.

AddressBindings supplies virtual bases from actual reservation tokens. Resolution
narrows them to the compiled record and validates size/alignment. Reads/writes
must use `access`, which returns a virtual address only after the complete access
span is checked. Unbound locations, dead reservations, overflow, misalignment and
out-of-bounds accesses fail explicitly. A virtual token's fields are private;
a caller cannot forge a larger view or reactivate one after its allocation dies.
Repeated executions use fresh InstanceIds even when numerical addresses are reused.
Independent datastacks and allocations after divergent model snapshots also use
distinct identities, so their tokens cannot accidentally authorize each other.
Runtime binding environments belong to the relevant activation/instances, rather
than one global binding for all visits to a source site.

In [Stage 48](48-virtual-memory-model.md), `access` takes a mutable CursorModel:
successful accesses demand backing for only the pages touched by their span.
Resolution, narrowing and forwarding remain read-only and commit no payload.
Static bounds proofs and runtime page commitment are separate resources.

## One reservation representation

Regions now use the same Reservation records, ReservationIds, reserve/release
instructions, scope marks and CursorModel as other storage. ReservationKind
retains descriptive provenance; it does not select another allocator.

A reservation records its bounded-address identity, payload extent, alignment,
charged layout when fixed, forbidden-tail requirement, enclosing lifetime and
optional owning reservation/holder relationship. A caller-sized requirement has
an explicit inherited extent, not a fabricated zero-byte allocation.

BackingRegion is relationship metadata only: it links a sequence's descriptor
position to an ordinary reservation and its element-cell schema. RegionPlacement,
BackingRegionId, ReserveRegion and ReleaseRegion have been removed. The ordinary
owner-dependency expansion reserves linked storage before construction and
releases it after saved finalization in dependency-compatible order. Scope-reset
metadata includes those same ordinary reservations; no region-only reset path
or interior-hole allocator exists.

The sequence descriptor now contains two words: backing address and initialized
length (16 bytes, alignment 8 on the compiler ABI). Its capacity is derived from
its backing address bounds and the element stride, without a third descriptor
word. Annotation settings and inherited allocation requirements stay in compiler
resources. Initialized length continues to identify constructed elements and is
not interchangeable with reserved byte capacity.

## Forbidden tail and runtime binding model

A guarded reservation charges the following interval on the ordinary datastack:

```text
[ usable payload bytes ][ forbidden tail ][ alignment padding ]
```

Only payload bytes belong to its bounded address. The reserved tail is at least
one full aligned element-cell stride for sequence regions. Growth checks the
entire next contiguous cell span, including padding, before construction. Indexed
access separately requires a valid initialized element and an in-bounds address.
An access cannot skip the guard and gain permission to touch a later allocation.

CursorModel models charged intervals, payload bounds and liveness numerically;
it allocates no user bytes. `reserve_record` handles ordinary and guarded requests
through the same reserve path. A protected address binding must match a complete
payload root with the required forbidden tail; an unguarded or incorrectly sized
buffer cannot silently satisfy it. Releasing reclaims the whole charged interval
when its suffix/scope is safe, including the tail and padding.

Page commitment is now modeled separately. A whole guard page stays uncommitted;
subpage tail bytes remain inaccessible even when sharing backing with a payload.
Release/reset reclaim virtual slots; explicit `reclaim_pages` can then return
whole dead suffix pages without unmapping capacity. See Stage 48 for the APIs,
retained-page reuse contract and page-granularity boundaries.

The backend must make these invalid accesses fatal and enforce forbidden tails.
There is no physical runtime allocator, OS page-protection implementation or C++
emitter in this change. Structured AddressError/ModelError results make compiler
and reference-model failures testable; they are not a new source-level Result API
for recovering from a region overflow.

SequenceBounds now carries an existing bounded-address token, initialized length
and cell layout. Its capacity is derived from that address. It validates complete
cell access through CursorModel, then commits initialization/removal separately
from construction/finalization. Checking or reserving bytes alone does not create
a value or mark unused capacity initialized.

Recording a newly initialized element now also requires its full cell span to
have page backing. This is checked with the common committed-address primitive;
page commitment itself remains distinct from successful element construction.

## Stored activations and result destinations

Owner-attached requirements use the same bounded reservation mechanism for
results and saved activation frames. StateFrame is an address space supplied by
the frame owner, not a reason to reject a region or choose another allocator.
The saved frame schema identifies the holder positions of linked reservations.

The planner instantiates those requirements at owner entry. Caller-owned ordinary
reservations are established alongside the future's storage, before body execution
or an ending driving scope can reclaim them. The future body stays lazy; reserving
a region does not initialize its sequence descriptor/elements or run callbacks.
An unstarted future releases unused reserved storage through ordinary owner exit.

A reusable requirement inherits the owner's creation-time allocation context;
an explicit body-local capacity overrides that inherited setting. Once a backing
reservation is established, moving the future or driving it from a different
scope does not resize it. Capacity remains allocation data, outside TypeIds.
The same principle holds when an existing sequence moves into a later aggregate:
its original allocation context wins. Unsafe inline placement is declined in
favor of an already valid independent reservation.

OwnedReservationBinding records the correspondence between a caller reservation
and a saved activation requirement. `forward_owned` installs bounded aliases for
that frame. `forward_result` supplies ordinary result buffers and their linked
reservations. Both validate bindings transactionally and reuse existing bytes.
Nested stored-future requirements propagate to a fixed point over saved schemas;
non-finite or resource-limit-exceeding schemas fail explicitly. They never publish
a truncated dependency expansion. The current planning resource limit is 16384
instantiated owned requirements.

[Stage 49](49-linked-placement.md) generalizes these dependencies to independent
value buffers, including replacements and nested backing regions. Result/frame
forwarding and `forward_external` share dependency translation and transactional
size, alignment, guard and nonoverlap checks. Source sites and saved call paths
select the appropriate buffer when one helper is invoked more than once.

Completion, await and cancellation keep their saved ownership action order.
Linked reservations remain live with their owner, survive nested driving-scope
resets, and release after the owner's validated finalization. There is no separate
async-region ownership rule and no reanalysis of an async body at each use.

## Tests and publication

[Address tests](../../src/memory/address_tests.rs) cover static proofs, unknown
bounds, nested narrowing, alignment evidence, overflow, dead/reused addresses,
forbidden-tail exclusion and bypass attempts, symbol lookup/masking, ordinary
region dependencies, constructor/result forwarding, transactional invalid bindings,
async lifetime stability, nested futures, capacity contexts and invalidation.
[Existing memory tests](../../src/memory/tests.rs) execute guarded regions through
the ordinary reservation stream and cover scope reset and whole-region release.

AddressResource and MemoryInfo publish together only after dependency expansion
and bounded-location validation succeed. Failed reruns preserve a prior valid
resource; clones retain their own valid immutable generation. Upstream
name/type/target/ownership changes hide stale addresses through the existing
Program::memory() generation check. No address getter performs missing work.


Validation: **947 unit tests and 2 doctests pass**, including 81 memory tests
and 191 ownership tests. Changed Rust modules pass targeted rustfmt checks;
changed Markdown links/fences and `git diff --check` pass.

## Physical component recipes across stored invocations

`StorageBase::Component` retains a physical parent place, its saved TypeId and
component. Remapping translates the parent ABI root recursively, preserving its
offsets and the component recipe; it never imports another body's ownership
AddressId. Native lowering uses the ordinary bounded component-cell operation.
The holder recipe and its common reservation lifetime remain separate. Numeric
forwarding consumes an explicitly selected binding when proof alternatives have
different actual places, and checks it against those alternatives. A captured
input may be a saved subregion of its own frame; independent output slots must
remain disjoint. See [Stage 62](62-backend-execution-gaps.md) for tests and limits.


## Flat typed coverage

[Stage 63](63-flat-coverage.md) extends this resource with saved flat coverage of
active typed positions. Struct holes, tuple/enum paths and initialized sequence
intervals share the same bounded-address checks and reservation identities.
Resolving coverage commits no payload pages; denied accesses cannot reach holes
or a newly allocated instance that reuses old numerical addresses.
