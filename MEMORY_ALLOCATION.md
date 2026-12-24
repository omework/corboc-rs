# Corbo — Memory Allocation Strategy

**Status:** Design for unified datastack, fixed-capacity regions and pools.
The four initial compiler layers are implemented: physical layouts, baseline
reservations/lifetimes, scope reclamation, and first final-destination placement.
See [Stages 42–45](docs/stages/42-memory-layouts.md).
[Stage 52](docs/stages/52-native-runtime.md) implements the standalone native
memory/async kernel. Compiler-emitted runtime calls, std pool internals and
unbounded escape fallbacks remain subsequent work. [Stage 46](docs/stages/46-sequence-regions.md) implements unsized
sequence types and compile-time backing-region plans. [Stage 47](docs/stages/47-bounded-addresses.md)
adds bounded compiler addresses and unified ordinary region reservations.
[Stage 49](docs/stages/49-linked-placement.md) adds finite linked-reservation
fallbacks for occupied inline destinations and surviving components.
Unsupported resource policies fail planning explicitly.

This specification follows the ownership validation process and the revised
assignment operators. It defines a deliberately simple allocation baseline
and a first placement optimization based on the ownership trajectory of
a value. Its primary purpose is to make scope-local storage reclaimable
by resetting a cursor.

It does not introduce new ownership rules. The validated ownership model
is the source of truth for lifetime, transfer, restitution and destruction.

## 1. Design principles

1. Allocate as execution progresses.
2. Finalize local possessions when their scope ends.
3. Preserve the storage of a value for its entire lifetime.
4. Use one datastack allocation model for ordinary fixed-size values,
   fixed-capacity container regions and sized pool reservations.
5. Favor sequential reservations and cursor-based reclamation. Maintain
   an index of individual allocation holes only inside pools.
6. Resolve the final storage destination of a value so that an ending
   scope contains no surviving storage that prevents resetting its cursor.

Correctness precedes optimization. The baseline uses simple bump
allocation and scope reclamation wherever proven safe. Final-destination
placement also establishes the preconditions for that reclamation when
values survive the scope in which they are constructed.

The memory planning pass is not another ownership validator. It consumes
validated ownership information and produces a storage plan.

The compiler determines allocation placement, configuration and
finalization actions and generates the required instructions. The
runtime performs actual memory reservation, cursor operations, reclamation and
capacity enforcement. Pool/A allocation policy belongs to ordinary std code. No explicit
allocation management is required from user code when constructing
an ordinary container.

## 2. Separate storage from ownership

A value's ownership trajectory can be represented as:

```text
Construction
    -> Transfer
    -> Restitution or definitive transfer
    -> ...
    -> Destruction
```

Ownership may change while the underlying storage remains the same.

Keep the following operations distinct:

| Operation | Meaning |
| --- | --- |
| Reserve | Claim stable virtual storage with adequate size and alignment. |
| Commit pages | Make backing available on demand for a validated byte span. |
| Construct | Initialize a value in reserved storage. |
| Transfer | Change the active possession of the value. |
| Restitute | Restore the correct ownership position and a valid value. |
| Clean | Run the value's existing cleanup contract. |
| Destroy | End the value's lifetime and finalize its contents. |
| Release | Mark a reservation no longer required. Ordinary stack space becomes reusable only when the cursor can rewind across it. |
| Reclaim pages | Return backing for whole dead pages while retaining the virtual address range. |

A temporary transfer does not require a second allocation or physical
movement of the value. Restitution likewise does not reconstruct the
original content.

A definitive transfer ends the previous ownership position, not
necessarily the lifetime of the underlying value. Do not release storage
merely because its original owner disappears.

The compiler's AddressId is an abstract storage identity, not a physical
address. Memory planning maps these identities and their structural
relationships onto actual storage.

### Direct access to compound positions

The memory planner applies mutations to the current storage bindings. It
does not publish the complement of the fields or bytes acquired by a holder.
Consumers ask for the exact typed position at the execution location. A
missing or masked binding grants no access. A field can still be available
while the whole enclosing value is unavailable. Use the actual physical
identity of the component, including after replacement or restitution.
A masked component still occupies storage.

For sequences, check just the requested interval against initialized bounds
and conflicting selections. Preserve padded item strides, empty intervals,
derived bounds, guards and reservation identity across numerical reuse.
See [Stage 104](docs/stages/104-exact-bindings.md).

### 2.1 Bounded addresses are a compiler resource

Programmers use names, fields and indices. The compiler resolves these through
saved symbols and current ownership positions to a bounded storage record.
That record carries the storage location, size/bounds and alignment. Address IDs
are compiler identities; numerical virtual addresses become known when actual
reservations are bound. All generated memory access must use these bounded
addresses. Field, element and slice derivation cannot widen a parent byte range.
Arithmetic overflow and invalid access cause a fatal memory failure at runtime
when they cannot be rejected/proven during compilation. Bounds do not replace
ownership, read or initialization validation.

Regions use this same address resource and ordinary datastack reservations.
Their descriptor-to-backing relationship is metadata, not another storage
identity system or allocator. The sequence descriptor contains its backing
address and initialized length; its limit is authoritative in the address bounds.
See [Stage 47](docs/stages/47-bounded-addresses.md).

Native runtime ABI 3 carries the same distinction using CorboPositionBinding:
an initialized current binding and optional original growth-limit binding.
Only validated original initialization installs growth authority; deriving a
range does not carry it. Prepare validates a next span within the explicit usable
limit without commitment, and commit publishes initialized bounds only after
caller-proved construction. Both bindings preserve reservation identity and
liveness; they do not allocate, relocate values or extend storage lifetime.
The native record is compiler metadata, not language descriptor payload.
See [Stage 72](docs/stages/72-native-growing-bounds.md).

## 3. Baseline allocation invariant

Every concrete stored value must have a finite size and alignment computable at
compile time. A recursive field cycle with no finite representation is rejected;
the compiler must never repair it by inserting indirection or omitting the
declared field's inline storage. This includes recursive future-state storage.
Indirection must be explicit in the source storage form or in a type's declared
finite representation. Unsized sequences retain their specified descriptor and
separate fixed-capacity backing region; unused generic arguments are not stored
fields. A nominal type's spelling supplies no pointer or allocator contract.
Ordinary acquisition and placement links preserve existing storage; they do not
authorize accepting an infinitely sized type. See
[Stage 42](docs/stages/42-memory-layouts.md).

> Storage acquired for a value must remain valid, correctly sized and
> correctly aligned for the whole interval in which the value is alive.

In particular, no allocation containing a live value may be reclaimed
or overwritten by an unrelated value. A value's storage address must
remain stable during its lifetime wherever Corbo guarantees address
stability.

Reservation may precede construction. Release follows destruction.
Reservation and initialization are distinct states: reserving storage does
not create a value or confer an additional active ownership position.

## 4. Physical allocation architecture and baseline

The main datastack is the common memory space for ordinary fixed-size
values, fixed-size regions containing growing payloads, and sized
pools. It must not be confused with the native call stack.

A region is a regular reservation on the main datastack, not a
separate physical regional datastack or a separate region allocator.

```text
Main datastack
    ordinary fixed-size reservation
    container descriptor
    region reserved for that container
    ordinary fixed-size reservation
    sized pool reservation
    ...
```

All these reservations use the same ordinary datastack cursor and the
same scope-local reclamation principle. A pool also manages its own
internal cursor and holes.

The descriptor and region need not be adjacent; physical placement
follows the same ownership-derived allocation plan. Their storage
must remain live for as long as their respective values require it.

One allocation model does not prescribe that all threads share a
single global memory instance. Thread-local and shared runtime
memory arrangements are outside this revision.

Thread creation belongs to std. Its contract requires `send`
captured values initialized with `retain`, and takes the closure descriptor
with `retain`. Capture initialization establishes definitive possession
without restitution to the captured source. Memory planning consumes the
validated ownership effects of this contract through the ordinary interfaces.

Branch/join annotations are removed from the language and AST. Memory planning
uses validated ownership effects and ordinary std call contracts to choose
storage and reclamation strategies while preserving every validated lifetime
and the cursor-reset invariant.

### 4.1 Main datastack

Allocate on demand using a cursor. For an ordinary value, reserve its
required size and alignment at the top and advance the cursor. Construct
the value in its reserved region when the execution reaches the
construction point.

```text
reserve(size, alignment):
    position = align_up(cursor, alignment)
    ensure reservation fits
    cursor = position + size
    return position
```

This is schematic pseudocode, not a required API. Alignment padding is
part of the reserved interval and must be considered when rewinding.

The ordinary allocator favors sequential reservations. Its baseline
reclamation strategy is cursor movement, not an index of arbitrary
individual holes.

#### 4.1.1 Virtual reservation and on-demand page commitment

The datastack's capacity is initially a reservation of virtual addresses, not
an immediate allocation of that much RAM. Its base and logical capacity remain
stable. Claiming a value or region slot advances the virtual cursor but does
not materialize the slot's entire payload. Address lookup, derivation and
caller/frame binding likewise do not commit payload pages.

Before a memory access or construction writes a byte span, validate its bounded
address, liveness, complete width, alignment and checked arithmetic. Make only
the pages intersecting that span available. Do not commit the entire prefix up
to the cursor: it can contain another reservation's unused payload or forbidden
tail. Page commitment does not construct a value, change ownership or mark
unused capacity initialized. Acquisitions and transfers preserve the existing
virtual reservation and its backing.

The numeric model records sparse, coalesced whole-page spans separately from
virtual slots. Its default page size is a configurable numeric 4096 bytes, not
a claim about the target OS. Counters describe modeled backing, not measured
resident RAM. A rounded boundary page can extend past a logical capacity; this
never enlarges a bounded address. Unrepresentable page rounding fails before
any state change. See [Stage 48](docs/stages/48-virtual-memory-model.md).

Release and cursor reset do not inherently return backing to the OS. An explicit
reclamation operation can subsequently return complete dead suffix pages while
keeping the virtual range reserved. Retain any boundary page containing live
storage; do not reclaim or index ordinary interior holes. Later use can recommit
the same virtual locations without relocating surviving values. This numeric
operation does not introduce a reclaim-threshold or source annotation policy.

### 4.2 Lifetime-aware reservation order

When destruction order is statically clear, favor placing the values
destroyed first at the top of the stack: the reservation order is the
reverse of the destruction order.

```text
Bottom                                  Top
[ destroyed last ][ destroyed next ][ destroyed first ] <- cursor
```

The compiler may reserve slots earlier or in a different order when
safe. This does not reorder construction, execution, or observable
cleanup. Every slot must still be reserved in time for its construction.

When the top reservation ends and nothing live occupies the interval
being reclaimed, the cursor can move down. The logical destruction of
a non-top value does not justify moving the cursor across live storage.

This ordering is a planning preference, not a requirement that every
scope exhibit a predictable individual destruction order.

### 4.3 Scope ranges and bulk reclamation

Each scope has two allocation boundaries in the main datastack:

```text
ScopeMemory
    start: cursor position immediately before the scope's first allocation
    top: current upper boundary of its reservations
```

A scope with no ordinary reservations has an empty interval. Nested
scope allocation and reclamation update the effective cursor/top
consistently. These are storage intervals on an execution path, not
global addresses attached to lexical scopes.

When a safe individual allocation/destruction pattern is not clear,
do not introduce an arbitrary-hole allocator for ordinary scope
storage. Retain the scope-local reservations until the scope ends,
then reclaim the whole interval by resetting the cursor to start.

```text
Parent storage             Ending scope
[ ... live parent ... ][ A ][ B ][ C ] <- top
                        ^
                        start

Finalize ending scope:
    clean/destroy ending definitive possessions
    restitute ending temporary possessions
    preserve surviving possessions and obligations

Reclaim ending scope:
    cursor = start
```

**Cursor-reset invariant:** after finalization, no still-live value,
region, pool, or other required reservation may occupy storage in
the interval that will be reclaimed.

A scope may finalize many values and execute multiple cleanup actions.
The physical reclamation of its ordinary allocation range is still
one cursor movement. Destruction complexity and storage reclamation
complexity are separate.

Apply this invariant on every reachable scope exit, using the existing
validated ownership finalization effects.

The purpose of final-destination allocation (Section 6) is to establish
this invariant: reserve surviving values in their final storage
destinations outside the ending scope's reclaimed interval, rather than
leaving them inside that interval.

Failure to identify an individual LIFO pattern does not prevent bulk
scope reclamation when the entire interval is dead. Failure to establish
that the interval is dead is different: do not reset the cursor in that
case. Section 6.5 covers delayed storage reclamation for conditional
returns. If the surviving storage has no proven placement, report the
unresolved lifetime instead of advancing or rewinding past its bounds.

### 4.4 Fixed-capacity regions for growing values

A region is a fixed-size reservation directly on the main datastack.
It provides the backing storage for a single growing container
(e.g. Vector or HashMap).

**Region invariant: each growing field owns one exclusive backing region.**
A struct may have several growing fields; each receives its own region. No
additional sharing or partitioning strategy is imposed for multiple fields.

There is no region sharing and no extension into multiple regions in
the current design. The reservation does not grow; its content may
grow within its configured capacity.

#### 4.4.1 Descriptor and backing storage

Creating a value with growing fields entails ordinary reservations on the
same datastack:

- Its fixed-size descriptor.
- One exclusive fixed-capacity backing region for each growing field.

The compiler generates the corresponding allocation and initialization
operations. The runtime executes them. The developer constructs the
container normally and does not manually acquire a region.

The descriptor and region follow the container's ownership and lifetime
constraints. Transferring its possession does not allocate another
region and does not relocate its backing storage.

##### Unsized sequence fields: implicit growing storage

**Implemented for sequence types and backing-region planning.** See
[Stage 46](docs/stages/46-sequence-regions.md) for runtime/backend boundaries. An unsized sequence
type `[T]` implies growing storage within a fixed-capacity backing region.
No explicit `growing` qualifier or container annotation is required.

```corbo
struct Bytes {
    data: [u8];
}

#(type:T)
struct Vector {
    elements: [T];
}
```

The sequence is a logical field of its struct. Its descriptor belongs to
the struct's fixed-size representation; its elements reside in a separate,
exclusive backing region. The descriptor retains the link and necessary
metadata. The initialized length may grow within the established capacity;
this does not grow, replace or relocate the region itself.

The compiler derives this storage requirement from the `[T]` type form,
independently of the enclosing struct's name. It must not recognize names
such as Vector or Bytes specially to select the allocation strategy.

Composition preserves the same relationship:

```corbo
struct Packet {
    sequence: u64;
    payload: Bytes;
}
```

Packet contains the Bytes descriptor. The sequence backing region remains
separate and follows its validated lifetime. Final placement and scope
reclamation must account for both descriptor and backing storage, using the
shared ownership and storage representations.

The grammar, AST, semantic sequence types, symbolic initialized-element extent
and backing-region plans implement this contract. Ordinary initialization,
transfer, restitution and finalization use the shared ownership primitives.
The allocator reclaims whole regions; element bounds/finalization belong to the
sequence implementation and its shared runtime contract. Finite tracked append
and element access now execute through saved placement witnesses; arbitrary
repeated contents and incoming-prefix finalization remain unfinished.

Finite retained composite insertions using link cells preserve the item's original storage
through the shared reservation-retention and caller-requirement proof. The cell
binds that storage; it does not relocate or copy a live payload. Direct requests
resolve inserted items independently from initialized backing. Scalar
cell initialization uses the existing Copy primitive and creates a fresh stored
identity. Its bounded destination is supplied at the append initialization point,
inside the prepared cell (directly for raw `[u8]`, inside the existing inline
buffer for other scalar cells). No independent scratch reservation or relocation
is needed for that copy. The input retain contract remains unchanged.
LayoutTable publishes SequenceCellLayout for each concrete sequence element
after building finite value layouts. The saved stride/alignment and optional
link/inline field layout are shared by binding lookup, placement, finalization and
backend lowering; later consumers do not recalculate the ABI.
See [Stage 73](docs/stages/73-sequence-item-placement.md) and
[Stage 75](docs/stages/75-sequence-execution.md).

#### 4.4.2 Configuration

Region capacity is configured at compile time. The developer chooses
a capacity appropriate to the business workload.

A block annotation can introduce a local region-size configuration,
used for container creation subject to that configuration during
execution of the block. The grammar already provides a stack_region
annotation. Illustrative Corbo syntax:

```corbo
#(stack_region: max_size=16M)
{
    let values = Vector<u32>::new();
    let index = HashMap::new();
}
```

The example illustrates a local capacity policy, not a requirement
that the annotation reserve all its regions on block entry.

The compiler resolves the applicable configuration and generates
reservations of the configured size. Each container retains the
capacity established at its creation; leaving the annotated block
does not resize an already created region. If the container legitimately
survives that block, its region must also survive.

The global `#(datastack:region_size=...)` annotation supplies the default.
The nearest active block's `#(stack_region:max_size=...)` overrides it, including
for creations in called helpers unless a more local block overrides it there.
Capacity is chosen at compile time in bytes. K/M/G are binary units. Each growing
field gets its own reservation with the applicable capacity. That capacity is
not a type parameter: `[u8]` is an unsized sequence, not `[u8;16]`.

Leaving the configuration block or transferring ownership does not change the
region's established capacity. A creation with no applicable capacity annotation
requires a diagnostic; no numeric default is invented. A reusable result plan can
inherit its caller's capacity. Region counts, async-pool configuration and legacy
region-stack/reclaim-threshold policies remain outside this implementation.

#### 4.4.3 Growth and overflow

The container may grow inside its reserved region without growing or
relocating the region itself.

The runtime enforces the region capacity before performing an operation
that needs additional space. An attempt to exceed the region's capacity
raises **RegionOverflow**, a runtime failure, not an ordinary Result
that every container operation must expose.

In the event of RegionOverflow:

- Do not silently allocate a replacement or a second region.
- Do not relocate the existing backing region.
- Do not write beyond the allocated region.

The language's normal runtime failure behavior applies.

Container implementations must honor applicable address-stability
guarantees within the region. This specification does not yet prescribe
the internal layout of Vector, HashMap or other growing containers;
in particular a stable backing region alone is not proof that an
internal layout operation preserves every element's address.

#### 4.4.3.1 Forbidden tail

Reserve a forbidden tail immediately after the region's usable bytes. The tail
belongs exclusively to that reservation, cannot hold value data, and cannot be
included in a derived usable address. Overflow must cause a fatal memory failure.
The compiler controls contiguous growth and validates the whole next item span,
including alignment/padding, before construction. All other accesses also go
through bounded addresses; indexed access additionally respects initialized
length. An access may not bypass the tail to reach a later allocation.

The ordinary reservation includes usable bytes, its forbidden tail and charged
padding. The compiler/runtime knows this interval; no separate capacity field
is required in the sequence descriptor. The numeric reference executor enforces
these bounds today; physical protection and fatal trap emission belong to the
runtime/backend implementation.

On-demand commitment must preserve that exclusion. Whole pages lying entirely
within a forbidden tail remain uncommitted, including when a new guarded slot
reuses addresses with retained backing from an older allocation. A page shared
by payload and a subpage tail may require backing for its payload bytes; the
tail bytes still fail every bounded access. Page backing is never permission to
access those bytes. Exact byte protection uses the bounded checks; an OS-only
guard requires page-aligned layout and cannot be inferred from byte-size tails.

#### 4.4.4 Region reclamation

Regions use ordinary scope-based datastack reclamation, exactly like
fixed-size values. They have no independent free-region stack, no
region-hole index, and no separate allocator.

When the container is finalized, its contents are finalized according
to the existing ownership rules. Its backing reservation can then be
reclaimed as part of the ordinary datastack allocation interval.

If the dead region is at the top and the cursor can safely be moved,
early reclamation is possible. Otherwise retain the dead reservation
until the corresponding scope is reclaimed. Do not index or reuse
this interior gap as an independent region hole.

Apply final-destination allocation to both the container descriptor and
its region, subject to their own layout and lifetime constraints, so
that a surviving container does not prevent reclamation of its
construction scope. Do not assume that merely moving the descriptor
makes the backing region survive a cursor reset.

#### Compile-time type layout properties

Every concrete type provides compiler-computed `T::SIZE` and `T::ALIGN`, both
`usize` constants in bytes. SIZE is its fixed representation including links,
inline cells and padding; separately reserved sequence backing, configured
capacity and forbidden tails are excluded. ALIGN is a nonzero power of two.
Unit/empty types may have SIZE zero; minimum address reservation charges remain
separate. Generic queries resolve per concrete instantiation.

These properties use the compiler ABI and saved type/ownership resources.
Frontend passes retain typed symbolic references; the physical layout pass
publishes their numeric values before code generation, without invoking earlier
stages. They let std code reason about ordinary `[u8]` backing for `A<T>`/pools;
they do not grant initialization or address-access permission and do not infer
allocation semantics from any nominal type name. See
[Stage 50](docs/stages/50-type-layout-constants.md).

### 4.5 Sized pools

A pool is a sized reservation on the main datastack. Its backing
reservation follows ordinary datastack placement and reclamation.
Internally it operates like a datastack with its own cursor, plus an
index of free holes created by released allocations.

This is the only allocation mode in the current design that maintains
an index of individually released interior holes. Ordinary values and
container regions do not maintain a hole index.

Pool allocation policy:

1. Prefer allocating sequentially above the pool cursor while suitable
   space remains at the top.
2. When the remaining top space cannot satisfy the allocation, consult
   the index of holes.
3. Reuse an indexed hole that can satisfy the requested size and
   alignment, maintaining the hole index consistently.

An interior release makes the allocation's region available for future
reuse and updates the hole index. Allocation continues at the cursor
in preference to a hole until top space is insufficient.

```text
Pool reservation
[ live ][ hole ][ live ][ hole ][ live ] | unused capacity |
                                        ^
                                      cursor
```

Holes are not permission to move or overwrite live allocations. Reusing
them does not change other allocations' addresses.

The pool reservation itself obeys the enclosing datastack's lifetime
and cursor-reset constraints: do not reclaim it while it contains
storage that must survive.

The representation of the hole index, hole selection and coalescing,
top trimming, exhaustion policy and metadata placement are deferred.
The existing meaning of A<T> and other explicit allocation facilities
is unchanged.

### 4.6 Scope finalization and storage release

Use the finalization effects already produced by ownership validation.

```text
For each reachable scope exit:
    preserve storage of surviving possessions
    restitute ending temporary possessions
    clean and destroy ending definitive possessions
    verify that the scope's reclaimed interval contains no live reservation
    reset the cursor to the scope's start when valid
```

The allocator must not re-decide which values are owned, which must be
restituted, or which must be destroyed.

Record release actions separately from clean/destruction actions. The
storage of a component can belong to a larger allocation; destroying
the component does not imply separately freeing its interior address.

A temporary owner ending does not imply a release of its acquired
value's storage. A returned possession must not be destroyed and its
storage must not be reclaimed at the ending scope.

Execute cleanup and releases in the valid order already established by
scope finalization. Do not move cleanup earlier merely to optimize
reservation.

## 5. Ownership trajectory as the optimization input

The first optimization pass is defined exclusively in terms of values,
their ownership trajectories and their final storage destinations.

It is not a collection of separate optimizations for functions,
structures, assignments, arrays, or other AST constructs.

Its principal purpose is to separate storage that survives a scope
from storage that ends with that scope, so that ordinary scope-local
storage can be reclaimed as a contiguous interval by a cursor reset.

For every value storage reservation, the planner should be able to
identify, directly or through existing analysis resources:

- The abstract storage identity.
- Construction point and resolved layout requirements.
- Binding changes along reachable paths of the validated execution flow.
- Structural storage relationships and any required destination.
- Potential final destinations and destruction points.
- Existing restitution obligations and lifetime constraints.

Use the execution flow and binding changes published in Program after
validation. Read the actual exits of each callable. Do not consume semantic
proofs, reconstruct ownership from syntax or infer physical choices from
permitted return sources.

A final storage destination is an abstract place where the value can
ultimately reside for the required lifetime. It is not necessarily the
name of its last owner, nor merely the scope in which destruction occurs.

Successive owner names do not automatically imply different physical
destinations. Conversely, an actual structural placement imposes
storage constraints beyond a change of owner name.

## 6. First optimization: final-destination allocation

### 6.1 Optimization invariant

> A value may be constructed directly in its final storage destination
> when that destination is statically determinable, can be reserved
> before construction, and remains valid and exclusively usable for
> the value throughout its lifetime.

The destination's storage must be available for the entire required
interval, not merely at the moment of definitive transfer.

This is the sole placement principle of the first optimization pass.
Its primary benefit is establishing the scope cursor-reset invariant.

A destination outside the reclaimed interval must actually be reserved
outside that interval, not merely associated with an enclosing logical
owner. In particular, reservations on behalf of an enclosing scope
must be arranged early enough that resetting an ending child scope
does not reclaim them.

### 6.2 Eligibility conditions

For a candidate value, prove all of the following:

1. **Destination resolution.** All reachable relevant ownership
   trajectories resolve to a common compatible final storage destination.
   Different final owner labels are allowed when they designate the same
   storage destination.
2. **Early reservation.** The destination region, including any containing
   allocation, can be reserved before the value is constructed.
3. **Lifetime coverage.** The destination storage remains valid along
   every reachable path from construction to destruction or legitimate
   continuation of the value's lifetime.
4. **No overlap conflict.** The destination region does not contain another
   live value or conflict with another reservation required during that
   interval.
5. **Layout compatibility.** The destination has the required size,
   alignment, type-layout compatibility and storage stability.
6. **Semantic preservation.** Early reservation does not change ownership
   effects, restitution obligations, initialization visibility, construction
   order, observable cleanup order, or other observable program behavior.

If any necessary property cannot be established, do not apply this
optimization. Keep a correct baseline plan where one exists. If
surviving storage prevents a safe cursor reset and no valid fallback
has been defined, report the unresolved allocation-planning case
rather than emit an unsafe rewind.

A physical destination already reserved for another value must not be
treated as free merely because that value will eventually be destroyed.

### 6.3 Transformation

Original plan:

```text
Reserve source storage
    -> Construct value
    -> Ownership trajectory
    -> Resolve final storage placement
    -> Destroy and release
```

Optimized plan:

```text
Resolve final destination at compile time
    -> Reserve final storage before construction
    -> Construct directly in final storage
    -> Execute the same ownership trajectory
    -> Destroy and release
```

Move the reservation point and select the final storage region.
Do not change the point at which the value is logically constructed.

Associate the relevant owner labels with the same planned region.
At intermediate transitions, update possession without introducing
physical movement or additional storage solely for those labels.

Reservation of a containing aggregate may be brought forward where
necessary. Its individual fields retain their existing logical
initialization order.

A destination region may physically hold the value before the final
destination label becomes its owner. This does not make that label
logically initialized or available earlier. It is a storage-placement
decision, not an ownership transition.

### 6.4 Generic resolution process

Illustrative pseudocode:

```text
for each newly constructed value V:
    plan = baseline_plan(V)
    destination = resolve_common_final_destination(V.ownership_trajectory)

    if destination is proven
       and can_reserve_before_construction(destination, V)
       and covers_lifetime(destination, V)
       and has_no_storage_conflict(destination, V)
       and layout_is_compatible(destination, V)
       and semantics_are_preserved(destination, V):
        plan = construct_in_final_destination(V, destination)

    record(plan)
```

The resolution may follow a sequence of ownership effects across scope
boundaries and structural containment. The same algorithm applies to
both. Use already resolved callable contracts to connect interprocedural
destination effects; do not require reanalysis of an entire callee at
every invocation.

Where a value already exists in suitable storage, do not allocate another
region just because its possession changes. Temporary acquisitions and
restitutions retain their existing storage.

The placement analysis is conservative. Failure to resolve an
optimization opportunity is not, by itself, an ownership-validation
error. It can, however, prevent a planned scope reset if the original
reservation survives that scope. A valid memory plan is required
before generating code.

### 6.5 Illustrations of the same invariant

These examples are explanatory, not different algorithmic cases.

**A final destination in an enclosing allocation scope:**

```corbo
fn create() -> Person {
    return Person::new();
}

let person = create();
```

If the final destination is known, the caller reserves the result's
storage before the construction. The callee constructs directly there.

**A final destination inside a larger value:**

```corbo
let name = String::new("Jabar");
let person = Person::new(name);
```

Assuming the resolved constructor contract permanently transfers name
into a known field, the containing Person reservation can be established
before the String construction when the invariant permits it.

The String's fixed-size representation is constructed directly at the
field offset. Its fixed-capacity backing region is an ordinary
reservation on the same datastack and must survive for the required
lifetime. Its original label remains the active owner until the
definitive transfer.

No special return-value optimization or field-assignment optimization
is required: both are final-destination placement.

#### Caller-reserved result storage

The caller reserves result storage on the datastack before the call. For an async
call, this happens before future creation, independently of when the body is
first polled. The future carries an internal compiler binding to that separate
output reservation. Its state does not contain the output as a source value
field: completion must not extract it through a partial definitive move.

Source ownership and physical reservation are separate. The callee owns its
constructed values until the validated transfer, even when their storage was
reserved in the caller's destination. There is one returned binding. Selecting
an existing value changes that binding without copying its bytes. Placement must
cover every simultaneously live construction and the selected value's complete
lifetime, including escape to a longer-lived destination.

Reserve the finite concrete layouts through the same bounded reservation
primitives as other values. Reservation is virtual; it neither executes a body,
initializes a value nor commits its payload pages. Fresh results construct in
their planned storage. An existing acquisition keeps its original storage and
obligations; an unused output reservation does not become an initialized value.
An executor must not supply a replacement destination at poll/take/await or
relocate a completed value.

A single returned binding does not imply a single construction slot. Saved
liveness must keep coexisting constructions in disjoint reservations, supplied
before the call through the same bounded requirement mechanism. Mutually
exclusive construction witnesses may share a compatible slot. Preserve original
creation provenance when forwarding these requirements through another function.
The supplied default destination and the selected returned binding are separate
planning facts. An unused default slot is uninitialized compiler storage, not a
fabricated ownership value.

#### Conditional returns and delayed storage reclamation

**Agreed strategy.** One planner handles a concrete callable and all its
lexical scopes. Every return has the same declared result layout for that
specialization. The executed path selects one result binding. Its storage
can differ between paths.

Derive candidates from the callable's execution flow. Its signature
describes permitted sources and the output type. Only the body tells the
planner which values are constructed together and which one each exit
selects. Track the identity of the value reaching each exit, including through
renaming and forwarding. Counting return statements or collecting identifier
spellings is insufficient. Several exits can return the same value, and one
exit can select among several values.

1. For a definitively owned result without outstanding restitution obligations,
   place its candidate storage in a scope that covers the complete result
   lifetime. Supply the required bounded slots before entering the callee.
   Existing acquisitions keep their original bindings and restitution links.
2. Share a compatible slot only when the construction lifetimes are proved
   mutually exclusive. Mutually exclusive **returns** alone do not prove this.
   Candidates alive together need distinct slots. Use those slots directly
   for construction, without allocating duplicate local payloads.
3. Reserve at the datastack top. Charge alignment, capacity and any forbidden
   tail even for an unused slot. Commit pages on checked access as in Section
   4.1.1. A slot never constructed needs no destruction. Reserving it alone
   requires no payload page commitment.
4. On the executed exit, preserve the selected binding and its live storage
   dependencies. Run cleanup, destruction and restitution at the points and
   in the order established by ownership validation. Selecting the result
   neither copies the payload nor creates another owner.
5. After the callee's local scope has unwound, the caller can rewind across
   the contiguous suffix proved dead or no longer required on that path.
   Stop at the first live or still-required reservation. An interior dead
   slot remains unavailable until a later safe rewind includes it. Never
   repeat its cleanup. Page reclamation remains a separate operation.

For example, suppose both `a` and `b` are constructed before a condition
compares their contents. They occupy two caller reservations in that order.
The diagrams omit alignment and assume no other surviving dependencies.

```text
Before selection    [ older ][ a    ][ b ] <- cursor
Return a            [ older ][ a    ]      <- cursor after destroying b
Return b            [ older ][ dead ][ b ] <- cursor after destroying a
```

In the last row, the cost is delayed storage reclamation. Destruction of
`a` has already occurred. When `b` also ends and nothing above it remains
live, one rewind can reclaim both slots. If the caller forwards `b`, the
reservation must continue to cover its lifetime.

Physical copying is a last resort. It requires a separate proof that the
operation preserves address guarantees, bounded storage, all ownership and
restitution relationships, and exactly-once finalization. A missing proof
cannot authorize a byte copy. This strategy does not change scalar assignment
semantics or permit relocating a live address-stable value.

Where physical release witnesses differ at one source CFG point and the
executed path cannot distinguish them safely, retain the finite local
reservation until its proved common lexical scope exits. Reserve it
at that scope's entry and release before reset. Keep construction, cleanup and
restitution at their validated points. This is the ordinary scope baseline from
Section 4.3; it neither indexes holes nor moves payloads.

Keep creation links separate from later lifetime holders. Publish these bindings
and reservation trajectories before emission. Forwarded futures keep their
existing supplied reservations. Bind frame and output roots together before
activation, without allocating, committing or moving payload. Native take
transfers the actual bounded result binding. See
[Stage 61](docs/stages/61-backend-completion.md) for verified integration and
remaining placement work.

### 6.6 Linked reservation fallback

When a value cannot be constructed in an occupied inline destination, keep its
original independent storage if that storage already covers its lifetime.
Otherwise, a statically identifiable containing reservation can supply separate
linked storage, reserved before construction and retained for the required
lifetime. This is the same ordinary reservation/address model used by backing
regions; no relocation of an initialized value or hidden allocator is introduced.

Use saved structural parent/component relationships, typed link offsets,
allocation origins and live storage at each flow location. A local dependency requires an already
available containing reservation whose physical lifetime covers the component
on every saved path. Reserve the dependency with its owner; release it after
the owner's validated finalization. The dependency may remain physically
reserved after its value has already been finalized. This does not initialize,
retain or destroy that value again.

For externally provided result, input or persistent-frame storage, publish a
bounded reservation requirement for the caller. The requirement has its own
body-local identity. Its holder is a separate link location; successive values
using one mutable field link do not thereby share storage. Caller bindings must
provide correctly sized/aligned, nonoverlapping views and preserve guard tails.
Nested requirements use the same dependency mechanism.

Keep the saved construction, restitution and cleanup action order. Install the
component link at its existing validated transition. Reserve bytes without
committing pages or exposing uninitialized values. Preserve each sequence's
creation-time capacity; duplicated call-history observations cannot replace it
with the policy of a later scope.

Allocation provenance includes the resolved source instruction and saved lexical
invocation path. Distinguish two uses of one helper by their actual flow
locations and correlate alternative exits with the appropriate invocation.
The flow dispatcher supplies call boundaries and binding mutations. A missing
binding stops planning without invoking a previous pass.

A repeated site cannot be collapsed into one pre-reserved owner cell without a
finite storage proof. Cyclic/ambiguous requirements, a value that outlives the
chosen owner, or a destination not reserved early enough remain explicit
diagnostics when no independent valid plan exists. See Stage 49 for the contract.

## 7. Memory planning representation

The planner is a separate analysis resource in Program, after successful
type/contract and ownership validation.

A conceptual record might contain:

```text
AllocationPlan
    abstract_storage_identity
    required_layout
    reservation_point
    storage_region
    placement_within_region
    construction_point
    validated_finalization/release_effects
```

The representation is illustrative, not a mandate for additional
compiler structures where equivalent data already exists.

Keep ownership identities, allocation identities and physical layout
separate. An aggregate allocation can provide multiple nonoverlapping
component regions, and multiple successive owner labels can designate
the same region.

For values produced repeatedly at the same allocation site, distinguish
runtime instances where required. One static allocation site does not
imply that two simultaneously live values can share one physical slot.

The [AST memory mutation interface](docs/stages/93-ast-memory-mutations.md)
describes the direct storage updates of each occurrence. Inputs that depend on
validated ownership, selected flow edges or concrete types stay explicit.
The [flow planner](docs/stages/94-memory-flow-planning.md) indexes storage
actions by body, block and instruction or terminator. It visits child scopes
in the same graph. Each exit identifies its surviving storage in the
current memory state. A release can end a reservation below the cursor. Only a
proven dead suffix can move the cursor back.

Keep the common prefix of a conditional once. Associate the path-specific
storage actions with the existing flow instructions and exits. Enter child
scopes as encountered within the same planner. The backend emits the actions
inside the corresponding execution paths, so the program evaluates the
condition once. A shared continuation uses the actual cursor and selected
bindings. No runtime plan selector or reconstruction of ownership proofs is
required.

The current implementation records one `ReturnCandidate` per returned
identity and preserves every exit witness. For independent synchronous
results with distinct whole caller slots and no surviving dependencies,
the caller releases the unselected reservations after callee cleanup.
The selected stack and slot identify the survivor even for zero-sized
objects. Forwarded storage, inputs, projections, deferred results and
dependent reservations keep their established lifetime schedules.

### 7.1 Physical lifetime changes and call bindings

The [callable traversal](docs/stages/98-callable-memory-flow.md) starts at
the entry point and follows invocations as it encounters them. Suspend the
caller cursor, plan the concrete callee and resume with its storage
requirements. A repeated call instantiates those requirements at its own
site. Keep recursive edges finite by linking back to the active body.
Validate the resulting storage dependencies before publishing the plan.

Ownership success gates publication of the typed execution flow. The planner
consumes that flow, committed binding changes and memory mutations. It shares
the identity space, predicate graph and state fields directly with the flow
dispatcher. It must remain possible to discard the semantic proof objects
after validation and compute the same physical plan. The executable backend
still requires its own saved semantic operands.
The declaration can admit unused alternatives or an independent result.
Neither fact identifies a physical slot. Resolve component bindings at the
actual return, excluding earlier occupants of the same field. Preserve
dynamic selection when the available exits disagree.

A temporary masker names existing storage. Resolve a used masker directly
to its original local position, retaining the actual component, bounds and
branch condition. For a chain from a to b to c, the planner can map c to a
while ownership still restitutes c to b and b to a. Keep a pre-sized lookup
in the current planning frame. Introducing a masker alone requires neither
a reservation nor a lookup entry. See [Stage 103](docs/stages/103-mask-origins.md).

Look up storage by concrete body, block, instruction or terminator, call
path and visit. Keep cancellation separate from ordinary execution.
Apply a resolved storage mutation at its instruction, including the ordered
members of a batch. A completed body supplies the placement constraints
for its caller. Finalize cross-body bindings when the plans are linked.

Memory events record only changes to storage. Preserve the order of
construction, restitution and cleanup in their owning stage. The memory
plan must keep storage live through the instruction and its cleanup,
including cancellation, without copying ownership action numbers into
the event stream. A step can have no storage events at all.
[Stage 99](docs/stages/99-independent-memory-flow.md) defines the current
resource boundary. Return selections, suspension roots and loop boundaries
are evaluated at their own flow locations. A loop can reuse a slot only if
its dependencies are dead at every relevant boundary and incoming edge.

The [physical lifetime index](docs/stages/106-storage-mutations.md) follows
resolved binding mutations during the flow walk. A physical location keeps
its scope context. An address or component link opens an interval on its
first live contribution and closes it on removal of the last. Apply all
changes at one location together. A change of holder that preserves the
address does not end its lifetime. Keep descriptor pins, exact activation
holds and jointly reachable parent and child bindings. A change of path
can select different bindings without a write to the value.

On an edge, changed addresses and new reservations identify
the candidates for release. Check all their members at the actual endpoints.
Branch order, location numbers and a repeated site alone cannot establish
a lifetime or justify reuse. A reset still checks its complete exiting scope.

During placement, check for an existing address binding before searching
for a missing one. A component can require a projection even when it has no
independent live interval. Within one body plan, the same reservation can
reuse its checked scope while its birth frames, lifetime data and exact set
of member addresses remain unchanged. After a redirection, compare the
resolved members again. Intersect physical live intervals to locate possible
conflicts, then check simultaneous reach at the corresponding runtime points
with the existing invocation guards and holds. See
[Stage 105](docs/stages/105-placement-queries.md).

A call uses its own binding to the other body's saved plan. A concrete
component with one proven input source keeps that storage. Competing sources
require runtime selection. A membership with no physical path cannot select
an inline field. Only a definitively retained input may propose a new inline
component destination, subject to all ordinary placement checks.

When a helper leaves a value in an input, that input's holder supplies the
surviving storage. A formal input can forward this requirement through its
physical component path. Keep each invocation distinct. When a factory
returns a future, preserve the original producer path and all supplied result
slots. A single logical await result may select any of the proved bindings.

## 8. Pipeline

```text
Type and contract validation
    -> Ownership validation
    -> Flow mutations and validated scope effects
    -> Symbolic storage plans and physical placement
    -> Final-destination allocation optimization
    -> C++ generation (or another backend)
```

The baseline and the optimization operate on the same validated input.
Memory planning also records the start/top boundaries and the proven
reclamation action for each scope exit.

Code generation consumes the resulting reservation, construction,
cleanup and release actions and emits the corresponding runtime
operations. It must not infer ownership transitions again or implement
a second independent allocation strategy.

The runtime enforces reservation and region capacity limits and
performs cursor movements and pool-hole management. RegionOverflow
is a runtime failure, not an ownership transition or a type error.

## 9. Implementation acceptance tests

Test baseline allocation on scopes whose reservations are safely
reclaimable without final-destination placement. Then test the
optimization and verify that observable program behavior and ownership
effects remain unchanged, while more scope ranges become reclaimable
by a single cursor reset.

| Scenario | Expected property |
| --- | --- |
| Local creation and scope exit | Storage reserved on demand; all ending values finalized; one safe cursor reset. |
| Large virtual datastack or region reservation | No payload pages committed solely for its capacity or address binding. |
| Access after an unused region or forbidden tail | Commit only pages touched by the valid span; never the intervening prefix. |
| Tail shares a page with payload | Payload backing does not authorize access to forbidden bytes. |
| New guard reuses retained backing | Decommit complete guard pages before exposing the new slot. |
| Page reclamation after cleanup and rewind | Return complete dead suffix pages; preserve live boundary pages, virtual capacity and addresses. |
| Known destruction order | Reservation order favors placing earliest-destroyed values at the top without reordering construction or cleanup. |
| Unclear individual destruction pattern | Reclaim the whole dead scope range at exit rather than indexing ordinary holes. |
| Nested scope with a surviving returned value placed in parent storage | Child cursor reset does not reclaim the returned value. |
| Two live candidates, return the lower slot | Finalize the upper candidate once and reclaim the dead suffix without moving the result. |
| Two live candidates, return the upper slot | Finalize the lower candidate once, keep its hole unavailable and reclaim both after the last survivor ends. |
| Several exits return the same value | Preserve each exit witness and reuse the same storage identity. |
| Only one candidate constructed | No cleanup for an uninitialized slot and no page commitment caused solely by reservation. |
| Return an existing temporary acquisition | Preserve its exact origin, storage bounds and restitution obligations. |
| Unresolved surviving reservation in a proposed reset interval | Do not reset across live storage. |
| Pool with free holes and adequate top space | Allocate above cursor, not in holes. |
| Pool top space insufficient, suitable hole available | Reuse indexed hole; preserve other allocation addresses. |
| Pool or region needed beyond proposed scope reset | Keep its backing reservation outside the reclaimed interval. |
| Temporary transfer and restitution | Same existing storage; no new allocation solely for ownership change. |
| Definitive transfer to a surviving owner | Original scope exit does not destroy or reclaim the live value. |
| Growing payload | One exclusive fixed-capacity region directly on the same datastack as the descriptor. |
| Two independently created growing containers | Two exclusive backing reservations; no sharing of a region. |
| Default or block-local region configuration | Generated reservation uses the applicable configured size. |
| Container survives the configuration block | Established region size and storage survive; no implicit resize or release. |
| Growth within region capacity | Keep the same backing reservation and enforce applicable address stability. |
| Growth beyond region capacity | RegionOverflow before any out-of-bounds write; no replacement or secondary region. |
| Transfer of container possession | Preserve both descriptor and backing storage relationships without new allocation solely for transfer. |
| Region becomes dead below live reservations | Defer space reclamation to a safe cursor rewind; no region-hole index. |
| Region at reclaimable top | Cursor can move back when the interval is dead. |
| Returned container with region placed outside the ending scope | Both descriptor and backing storage survive the child scope reset. |
| Statically resolved final destination | One direct placement, no intermediate reservation solely for transfer. |
| Final destination inside a containing allocation | Direct construction at the appropriate component offset when eligible. |
| Multiple paths with a common compatible final region | Optimization allowed if every eligibility condition is proven. |
| No common provable destination | Keep a valid baseline plan; do not emit an unsafe reset if no fallback exists. |
| Destination initially overlaps a live value | Do not construct there early unless non-overlap is proven. |
| Destination cannot outlive required lifetime | Reject this placement; choose valid baseline storage. |
| Returned temporary possession | Preserve original storage and restitution obligation. |
| Construction and cleanup with observable effects | Preserve ordering; early reservation does not imply early initialization or cleanup. |
| Repeated execution of one allocation site | Distinct simultaneously live instances do not overlap. |
| Finalization of an inline component | Do not independently free its containing allocation. |
| Conditional exits or partial initialization | Release only storage no longer needed; finalize only constructed ending values. |

Track reserve, construct, ownership transfer, clean, destroy and release
events where useful. Test physical storage identity/address behavior as
well as functional output.

## 10. Deferred work

The bounded planner supports finite insertions, caller-supplied result
slots, ordinary frame attachments and conditional reclamation. Native tests
exercise these through the shared backend. See [Stage 95](docs/stages/95-memory-planning.md)
for coverage and known limits.

The following work remains outside this strategy.

- General container APIs in std and proofs for repeated growth where the
  ownership stage cannot yet summarize the surviving contents.
- Dynamic or non-finite escaping storage that cannot use the bounded linked
  requirements of Stage 49 or an already valid scope/result/frame destination.
- Further inline storage reuse/packing optimizations; replacement now uses
  independent stable linked storage when direct placement is unavailable.
- Pool hole-index implementation, selection, coalescing, top trimming
  and exhaustion behavior; Mow backing storage and concurrency allocation
  policies.
- Later optimizations such as allocation batching, reuse and lifetime
  packing.

The baseline, direct placement and linked fallback do not solve every physical
storage problem. Unbounded repeated allocations and relationships that outlive
every proved destination still require a valid storage strategy. Do not silently
relax the fixed-address guarantee or substitute a heap/pool allocation.

These are subsequent memory planning questions, not reasons to extend
the ownership model with syntax-specific rules.

**Final principle:** Allocate sequentially on the main datastack as a
baseline. Use validated ownership trajectories to place surviving values
at their final storage destinations, leaving only ending reservations
inside a scope's reclaimable interval. Reclaim that interval by moving
the cursor back to its start.

### Retaining reservations across wrapper changes

When an interior value outlives its original wrapper, its new holder can retain
the original whole reservation through the existing linked-reservation model.
Do not relocate the payload, reuse holes or pretend the old descriptor still owns
it. Save the retainer separately from typed component links. Prove coverage on
every relevant path and preserve repeated-site restrictions. Caller-supplied
requirements publish their exact instance mapping for later backend consumption.
See docs/stages/49-linked-placement.md and docs/stages/66-unit-and-propagation.md.

### Finite reuse at repeated call-result sites

A repeated allocation site does not by itself require unbounded storage. For an
ordinary call result, the planner may use its existing finite caller-supplied
reservation when the saved ownership/CFG evidence proves that no previous value
or storage-dependent possession remains at the next construction. Propagate
allocation origins through saved canonical address correspondences before checking
construction states and cyclic entry edges. A forward join must not hide a
retained prior generation. An exiting result can retain its original storage
without authorizing another construction over it.

This extends the finite proof required by section 6.6; it adds no hole allocator,
relocation or new source operation. Release, cleanup, restitution and initialized
state remain distinct. Missing evidence retains RepeatedEscape. Witnesses are
saved in BodyMemoryPlan::repeat_reuse. See
[Stage 70](docs/stages/70-repeated-placement.md).
