# 45 — Final-destination construction

## Shared placement principle

The optimization consumes the same ownership trajectories as the baseline. It
operates on newly created storage and structural containment, independently of
which AST construct produced them. Functions, constructors, captures and
assignments do not receive separate ownership rules.

[The planner](../../src/memory/planner.rs) starts with independent reservations,
then resolves compatible external result buffers, persistent frame cells,
inline component buffers and enclosing-scope reservations. It iterates structural
placement to a fixed point so nested values can share one containing allocation.
Placement records retain the original place, selected place and reason.

## Eligibility checks

| Condition | Implemented check |
| --- | --- |
| Common destination | Unique structural parent/component or compatible body-result destination |
| Early availability | Caller supplies result storage; a containing reservation precedes the earliest local component construction |
| Lifetime coverage | All saved live states and required relationships fit the chosen allocation lifetime |
| Exclusive storage | No overlapping co-live unrelated values, including an initialized previous component |
| Layout compatibility | Exact saved component TypeId/layout and aligned bounded inline offset |
| Semantic preservation | Logical construction, acquisition, restitution and cleanup action order is retained |

Mutually exclusive return constructions may share the result buffer. Two
potential returns that are simultaneously alive may not. Already existing
inputs are not reconstructed in a result buffer; their original storage and
obligations remain intact. Placement never repairs a recursive type by inserting
indirection: stored types without finite compile-time layouts are rejected by
[Stage 42](42-memory-layouts.md).

An aggregate reservation may move before a component's construction in the same
allocation scope. The component remains logically owned by its original position
until the saved transfer occurs; early reservation does not initialize the
aggregate or grant access to it. When a containing reservation must move outside
a nested scope, the current conservative CFG proof requires reaching its
construction through scope-entry operations without preceding observable
instructions, exits or avoiding cycles. If this cannot be established, the
planner declines that hoist. A local value created before a later aggregate
keeps its independent baseline reservation when inlining it would require such
an unproved hoist. The check uses the actual containing reservation, not an
intermediate structural alias. Its existing backing capacity is preserved.

Repeated allocation sites cannot be collapsed into one escaping scope slot.
Source sites with incompatible witness placement strategies fail rather than
receiving an arbitrary strategy. Output aliases across saved call outcomes and
partial-execution witnesses follow the same destination; their parent constraints
are combined. Structural iteration has a convergence bound and fails explicitly
on cyclic or conflicting destinations. External dynamic projections remain links and
are never presumed to occupy a known inline offset.

## Fallback and diagnostics

When direct placement is ineligible, the planner retains independent baseline
storage if its lifetime is safe. A component link can reference that independent
storage without moving the value. If that storage escapes a reclaimed interval
then [Stage 49](49-linked-placement.md) can supply an ordinary linked dependency
of a containing reservation, or publish an external caller requirement for
results, inputs and saved frames. Its identity is separate from the component's
mutable link. The all-path lifetime check and saved action order still apply.
When no valid enclosing/result/frame/linked destination exists, planning fails with
UnresolvedEscape, RepeatedEscape or IncompatiblePlacement. ConflictingDestination
reports incompatible simultaneous destination requirements. Errors retain the
body/source location and relevant abstract address where available.

This explicit failure implements the specification's unresolved-fallback rule.
It does not reject the ownership proof or silently relax stable-address
requirements. General lifetime packing, relocation of initialized fields,
pool internals and C++ destination-passing emission remain subsequent work.
[Stage 47](47-bounded-addresses.md) covers bounded owner-attached async reservations. [Stage 46](46-sequence-regions.md)
adds sequence backing destinations and capacity configuration. There is no arbitrary-hole allocator or name-based special case
for a std container.

## Tests and evidence

[Tests](../../src/memory/tests.rs) compare baseline and optimized planning for
owned returns, direct constructor fields and nested retained components. They
verify early containing reservations, preserve original action indices and order,
reject live destination overlap, place composite replacements in separate stable
linked storage, preserve ordinary scalar in-place mutation and temporary input storage,
and distinguish repeated instances.
Async tests retain frame storage through nested await and cancellation.

The implementation covers the four initial memory layers: layouts, baseline
reservations/lifetimes, scope reclamation, and final-destination placement.
It is a compiler storage plan with a numeric reference model, not an implemented
runtime or C++ backend. The constant operand policy remains **provisional and
to be challenged**; memory planning neither introduces constant ownership
positions nor changes that policy.
