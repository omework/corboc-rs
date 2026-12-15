# Corbo — Memory Allocation Strategy

**Status:** Initial allocation strategy and first optimization pass.

This specification follows the ownership validation process and the revised
assignment operators. It defines a deliberately simple allocation baseline
and an optional optimization based on the ownership trajectory of a value.

It does not introduce new ownership rules. The validated ownership model
is the source of truth for lifetime, transfer, restitution and destruction.

## 1. Design principles

1. Allocate as execution progresses.
2. Finalize local possessions when their scope ends.
3. Preserve the storage of a value for its entire lifetime.
4. Store growing data on a dedicated datastack.
5. Optimize allocation by resolving the final storage destination of a
   value, rather than by recognizing particular syntax constructions.

Correctness precedes optimization. Implement and test the baseline before
enabling the first optimization pass.

The allocator is not another ownership validator. It consumes validated
ownership information and produces a storage plan.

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
| Reserve | Obtain storage with adequate size and alignment. |
| Construct | Initialize a value in reserved storage. |
| Transfer | Change the active possession of the value. |
| Restitute | Restore the correct ownership position and a valid value. |
| Clean | Run the value's existing cleanup contract. |
| Destroy | End the value's lifetime and finalize its contents. |
| Release | Make its storage reusable once no live value or required storage relationship remains. |

A temporary transfer does not require a second allocation or physical
movement of the value. Restitution likewise does not reconstruct the
original content.

A definitive transfer ends the previous ownership position, not
necessarily the lifetime of the underlying value. Do not release storage
merely because its original owner disappears.

The compiler's AddressId is an abstract storage identity, not a physical
address. Memory planning maps these identities and their structural
relationships onto actual storage.

## 3. Baseline allocation invariant

> Storage acquired for a value must remain valid, correctly sized and
> correctly aligned for the whole interval in which the value is alive.

In particular, no allocation containing a live value may be reclaimed
or overwritten by an unrelated value. A value's storage address must
remain stable during its lifetime wherever Corbo guarantees address
stability.

Reservation may precede construction. Release follows destruction.
Reservation and initialization are distinct states: reserving storage does
not create a value or confer an additional active ownership position.

## 4. Initial allocation strategy

### 4.1 Allocate on demand

The initial strategy allocates as the program executes.

When a new value needs storage:

1. Determine its resolved storage requirements.
2. Reserve an appropriate region.
3. Construct the value in that region.
4. Associate the resulting storage with its ownership identity.

Do not attempt to precompute and reserve every allocation at the start
of a program or scope. The first implementation does not require
cross-scope allocation anticipation, lifetime packing, or elaborate
free-slot reuse.

A compiler may generate stack slots or allocation operations appropriate
to this baseline. The invariant is about their runtime lifetime, not a
requirement that every reservation invoke a runtime allocator.

### 4.2 Fixed-size values

A statically sized value can use scope-local stack storage wherever
the lifetime of that storage covers the lifetime of the value.

A scope-local range is reclaimable when its live storage obligations
are finished. If a value survives its allocating scope, its region must
also survive.

A strict call-stack frame cannot be reclaimed while a surviving value
still depends on its storage. The baseline must provide storage whose
lifetime can be extended independently of the ending frame, or select
longer-lived storage at reservation time.

Do not silently relocate a live value in order to reclaim a frame if
that would violate its address-stability guarantee.

The exact mechanism for independently retained scope ranges or fallback
storage is not yet fixed by this specification.

### 4.3 Growing values

Growing data resides on a dedicated datastack.

A growing value may have two separate storage requirements:

- A fixed-size representation or descriptor.
- A backing storage region whose required capacity can grow.

The fixed-size representation follows ordinary allocation planning.
Growing backing storage follows the datastack strategy.

This specification does not yet decide:

- The organization of datastack regions.
- Growth and capacity reservation policies.
- How growing regions coexist and are reclaimed.
- Whether backing regions are contiguous, segmented, or otherwise managed.
- How address-stability guarantees apply to growing backing storage and
  its elements during expansion.

These decisions belong to the next datastack design stage. Do not
implicitly assume that an ordinary reallocating vector preserves the
addresses of its existing elements.

Explicit pool allocations (A<T> and related facilities) retain their
existing semantics; this document does not redefine pool management.

### 4.4 Scope exit

Use the finalization effects already produced by ownership validation.

```text
For each reachable scope exit:
    preserve storage of surviving possessions
    restitute ending temporary possessions
    clean and destroy ending definitive possessions
    release storage that is no longer required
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

For every value storage reservation, the planner should be able to
identify, directly or through existing analysis resources:

- The abstract storage identity.
- Construction point and resolved layout requirements.
- Validated ownership transitions along reachable paths.
- Structural storage relationships and any required destination.
- Potential final destinations and destruction points.
- Existing restitution obligations and lifetime constraints.

Use the ownership analysis and resolved contracts already available in
Program. Add planning metadata only where required. Do not reconstruct
the ownership proof from syntax.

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

This is the sole principle of the first optimization pass.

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
optimization. Keep the correct baseline plan.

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

The pass is optional and conservative. Failure to resolve an optimization
opportunity is not, by itself, an ownership-validation error.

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
field offset. Its growing backing data still follows the datastack
strategy. Its original label remains the active owner until the
definitive transfer.

No special return-value optimization or field-assignment optimization
is required: both are final-destination placement.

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

## 8. Pipeline

```text
Type and contract validation
    -> Ownership validation
    -> Validated trajectories and scope finalization effects
    -> Baseline memory allocation planning
    -> Final-destination allocation optimization
    -> C++ generation (or another backend)
```

The baseline and the optimization operate on the same validated input.

Code generation consumes the resulting reservation, construction,
cleanup and release actions. It must not infer ownership transitions
again or implement a second independent allocation strategy.

## 9. Implementation acceptance tests

Test baseline allocation with optimization disabled first. Then enable
the optimization and verify that the observable program behavior and
ownership effects remain unchanged.

| Scenario | Expected property |
| --- | --- |
| Local creation and scope exit | Storage reserved on demand; finalized and released once. |
| Temporary transfer and restitution | Same existing storage; no new allocation solely for ownership change. |
| Definitive transfer to a surviving owner | Original scope exit does not destroy or reclaim the live value. |
| Growing payload | Backing storage uses the datastack; fixed layout planned separately. |
| Statically resolved final destination | One direct placement, no intermediate reservation solely for transfer. |
| Final destination inside a containing allocation | Direct construction at the appropriate component offset when eligible. |
| Multiple paths with a common compatible final region | Optimization allowed if every eligibility condition is proven. |
| No common provable destination | Keep baseline plan. |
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

The following are intentionally not specified yet:

- Concrete datastack allocator, growth, region management and reclamation.
- Physical implementation of baseline storage that survives a scope.
- General replacement of already initialized inline storage under address
  stability constraints when direct final placement cannot be proven.
- Layout and calling convention details for destination-passing
  construction.
- Pool internals, Mow backing storage, concurrency allocation policies.
- Later optimizations such as allocation batching, reuse and lifetime
  packing.

The baseline and first placement optimization do not solve every
physical storage problem. In particular, if a definitive transfer must
replace an initialized inline location and early placement is impossible,
a valid physical representation or movement policy still has to be
designed. Do not silently relax the fixed-address guarantee as a fallback.

These are subsequent memory planning questions, not reasons to extend
the ownership model with syntax-specific rules.

**Final principle:** Allocate on demand as a baseline. Exploit the
validated trajectory of a value to place its storage directly at its
final destination whenever the placement invariant can be proven.
