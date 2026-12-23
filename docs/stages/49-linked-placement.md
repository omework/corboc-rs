# 49 — Stable linked reservation fallback

## Input and publication

This extends MemoryPlanner's optimized placement selection over the current
successful ownership resource, resolved layouts and saved source graphs. It
publishes through the existing `Program::memory()` and `Program::addresses()`
resources. It never invokes a parser, resolver, type analyzer or ownership runner
to reconstruct missing work. Failed planning remains transactional; stale resources
remain hidden after upstream invalidation.

The implementation is in [fallback selection](../../src/memory/planner/fallback.rs),
[ordinary dependency instantiation](../../src/memory/planner/owned.rs), and
[bounded ABI forwarding](../../src/memory/address.rs). It does not add a language
operation or a constructor/assignment-specific ownership validator.

## Storage problem

```corbo
struct Leaf { new() {} }
struct Holder {
    leaf: Leaf;
    new() {
        self.leaf = Leaf::new();
        self.leaf = Leaf::new();
    }
}
```

The second value cannot occupy storage still containing the first during
construction. Its original independent buffer may also need to survive the
constructor's local scope. The compiler ABI already has a typed link for each
component, separately from its optional inline payload. The fallback reserves a
separate stable buffer and updates that link at the saved transition. It does
not overwrite occupied bytes or relocate an initialized object.

If an independent baseline buffer already covers the entire lifetime, it remains
valid without a linked requirement. For example, an intermediate replacement
destroyed before a constructor returns can stay local to that constructor. A
replacement still carried by the returned object needs caller-provided storage.

## Shared records and selection

| Record | Contract |
| --- | --- |
| ReservationKind::Value | Existing source value storage, including a selected linked fallback |
| Reservation.owner | An ordinary reservation on which this storage depends |
| Reservation.holder | Resolved location of the component link, separate from allocation identity |
| StorageBase::Attached(ReservationId) | Body-local identity of a caller-supplied reservation requirement |
| ReservationKind::Linked | An instantiated value requirement, retaining its original SiteKey |
| Reservation.calls | Saved lexical invocation path for the allocation origin |
| PlacementReason::LinkedComponent | Audit record of the selected structural relationship |
| SitePlacement::Attached | External requirement associated with that static allocation site |

Two replacements can have the same holder link and different Attached IDs.
Using the mutable holder location as the allocation identity would incorrectly
alias their construction buffers. Alternative witnesses of one invocation remain
correlated; separate invocations and source paths retain distinct identities.
Static sites and lexical call paths are still not runtime allocation instances.

The selector walks saved parent/component relationships and physical views. It:

1. Retains an already safe independent lifetime where possible.
2. Finds an unambiguous typed component link and resolves its containing storage.
3. For local storage, proves that the containing reservation is available before
   construction and remains required wherever the component remains live.
4. Attaches the ordinary reservation to that owner, or publishes an external
   requirement rooted in a result, input, frame or supplied projection.
5. Propagates external placement to inline descendant views while preserving
   their offsets and validates their bounds in the same address resource.

An actual suspension also requires persistent storage, even if a lexical scope
has not ended. An ordinary local buffer cannot pass that requirement merely
because its scope ID remains live. Frame-linked requirements use the same path.

Local dependencies inherit the final scope and reservation point of their owner.
The existing dependency expansion reserves each buffer once, before construction,
and releases dependencies before their owner's storage after saved finalization.
Dependent values are excluded from standalone reserve/release expansion, preventing
duplicate instructions. Scope-reset metadata includes those same ordinary IDs.

Storage can remain reserved conservatively until its owner's storage ends even
when its contained value was finalized earlier. Reserve/release do not initialize
the value or execute clean. No ordinary interior-hole allocator is introduced.

## Source identity and saved proof contract

FlowStep now records its lexical invocation path as resolved NodeIds. Contract
replay saves the same explicit invocation outcome rows as ordinary traversal:
resolved input/output/descriptor identities, resource lifetime points, ordered
actions and source context. These additions
are metadata observations, not extra engine executions or altered ownership rules.

Memory planning normalizes source coordinates by matching the saved located
instruction against its already built callable graph. Replay ordinals identify
witness positions, not static CFG locations. A hoist proof never compares a
foreign body's coordinates against the current body's graph.

SiteKey plus the saved call path distinguish two calls to the same helper that
construct the same type for the same field. They also correlate tuple/composed
creation and constructor results across standalone and replayed proofs. The
planner preserves the first creation's capacity policy; duplicated call-history
observations cannot apply a later scope's override to an existing region.

## Caller and stored-frame bindings

`forward_result` supplies fresh result storage and its linked requirements.
`forward_external` supplies requirements rooted in an existing input or other
resolved external value; it takes the actual invocation NodeId to select that
call's buffers. `forward_owned` supplies persistent-frame requirements from a
future's saved instantiation. They share one dependency translation mechanism.

Forwarding matches the resolved holder, source site and relative invocation path.
For nested calls, forward at each actual boundary; an outer caller does not skip
a wrapper and impersonate its invocation context. Nested attachments map through
their parent requirements, without assuming the linked bytes are inline.

All forwarding is transactional and validates bounds, alignment, required guards
and nonoverlap between independent supplied views. Missing or ambiguous evidence
fails explicitly. Reusing an overlapping buffer for distinct requirements returns
AddressError::ConflictingBinding. A failed operation preserves the target bindings
and page backing. No forwarding operation allocates bytes or commits pages.

Stored future schemas instantiate value and backing requirements through the same
finite dependency expansion. Ordinary value requirements retain their source as
ReservationKind::Linked; sequence relationships keep their element/cell metadata.
The existing fixed-point and 16384-requirement limits still apply. Incomplete
expansion is never published as a successful plan.

## Construction, cleanup and pages

Every saved ownership action remains in its original order, referenced by its
original proof-step/action indices. BindComponent follows the corresponding saved
state transition. The planner does not decide when to restitute, clean or destroy.
Releasing linked bytes does not cause a second finalization of an ended value.

Virtual reservations and ABI forwarding commit no payload pages. Actual access
uses [Stage 48](48-virtual-memory-model.md) to demand backing. Nested growing fields
keep their independent region, creation capacity and forbidden tail; forwarding
cannot narrow an oversized buffer to fake a differently located guard. Surviving
owners and dependencies remain stable across child-scope reset/page reclamation.

## Diagnostics and remaining boundaries

The fallback requires a finite, identifiable storage relationship. A repeated
site cannot become one pre-reserved owner buffer without a finite multiplicity
proof: such escaping sites retain RepeatedEscape. A value outliving its chosen
owner, an unavailable early reservation, or ambiguous/cyclic provenance retains
an explicit planning diagnostic when no other valid baseline exists.

The baseline planner still disables optional placement strategies; it does not
authorize unsafe escapes. General dynamic escape allocation, pool internals and
further inline reuse/packing are separate work. There is no physical allocator or
C++ emitter here. The constant policy remains **provisional and to be challenged**.

## Tests

[Fallback tests](../../src/memory/fallback_tests.rs) cover successive and branching
replacement, generic result wrappers, composed tuples, repeated helper calls,
input forwarding, nested scopes and results, persistent async frames, nested
sequence regions with caller/body capacity overrides, guard preservation,
transactional undersized/overlapping bindings and unbounded-repeat rejection.
Numeric executions exercise ordinary reserve/release, bounded accesses and page
reclamation; event assertions preserve saved action and link-update order.

The original rejected-replacement regression in
[memory tests](../../src/memory/tests.rs) now requires a successful linked plan
while retaining the exact immutable ownership resource.


Validation: **947 unit tests and 2 doctests pass**, including 81 memory tests
and 191 ownership tests. Changed Rust modules pass targeted rustfmt checks;
changed Markdown links/fences and `git diff --check` pass.

## Transported interior storage

A component can be transported into a different wrapper after its original
wrapper ends. Its physical bytes may still lie inside the original reservation.
RetainedReservation records that the new holder retains that whole reservation;
the holder link is separate from the source value's type and byte offset. There
is no relocation and no reuse of interior holes. Return-held storage becomes an
ordinary caller-supplied Attached requirement. Local holders retain dependent
reservations through the same owner/lifetime records.

Selection consumes saved structural parents and physical trajectories. Missing
historical parent placements do not hide another represented current holder.
A result holder must cover every escaping exit; a local reservation must remain
held whenever its dependent is live after creation. Repeated sites still need a
finite proof. If those conditions cannot be proved, planning rejects the escape.

The new holder may be an inline descendant of the returned root, not just the
root at offset zero. Retention follows saved structural containment to the actual
outgoing root and verifies coverage on every escaping exit. A nonzero result
offset is not itself a reason to discard the lifetime proof. The nested from
conversion regression covers this path while preserving ordinary cleanup order.

OwnedReservationBinding now publishes exact requirement instances for ordinary
caller-supplied result holders as well as stored future owners. Backend call
attachments consume these saved bindings. Equal source sites/invocation paths
alone do not select between distinct reservation instances. The native propagation
regression in tests/support/backend_enums.rs exercises cleanup and restitution
through a transported non-copy error, plus empty and multiple payload variants.

When several historical wrappers carried one component, the original invocation
ancestor selected for inline placement must also exist in the current body's
reservation set. An ended inner wrapper cannot hide an available enclosing call
result. Selection still checks source invocation provenance, concrete component
layout, occupation and co-liveness before choosing an existing destination.
This changes planning before construction; it does not promote or relocate bytes.

Repeated call-result escape is now accepted when the shared construction/entry
proof preserves allocation origins across canonical convergence. Retained
replacements remain rejected. Timer/wait/sleep use the normal caller reservation
ABI; no storage is moved or allocated by an error-specific path. See
[Stage 70](70-repeated-placement.md) for proof publication and native coverage.

Finite stored sequence items now use this same retention proof. Their cells live
in separate backing, so Index/Element containment is not resolved as a static
descriptor field. Existing item reservations remain independent and follow a
proved local or caller-supplied holder lifetime. Supplied input and persistent
frame holders can retain a finite dependency when the saved holder remains live
throughout all uses of that storage; forwarding preserves the exact original
reservation. No payload relocation or new ownership check follows. Scalar
initialization instead creates a copied value in its checked component destination;
this includes raw bytes. Executable append remains a separate boundary. See
[Stage 73](73-sequence-item-placement.md).

## Direct lifetime evidence queries

Placement searches consume per-address live/initialized/pin memberships, saved
parent relationships and shared scope contexts. They query the relevant
reservation members directly; they do not rebuild complete physical observation
maps for every candidate. PhysicalLifetimes stores memberships in the completed
plan, and StepPlan before/after fields identify points in that index. Deferred
routing uses the same saved relationships. Empty scope intersections are
absorbing; no later observation can authorize a narrower common lifetime again.
These query changes preserve every earlier reuse, retention and escape condition.
