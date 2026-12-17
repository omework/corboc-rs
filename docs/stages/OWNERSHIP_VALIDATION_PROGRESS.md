# Ownership-validation implementation ledger

The objective is to complete the remaining layers of
[OWNERSHIP_VALIDATION_PROCESS.md](../../OWNERSHIP_VALIDATION_PROCESS.md).
Checked entries describe implemented, tested layers, not a claim that later
integration or the entire ownership stage is complete.

- [x] Stage A: scope-local state representation and stable identities.
- [x] Stage B: shared transactional access, copy, acquisition, retain,
  composition, selection, restoration and recursive finalization primitives.
- [x] Stage C: shared boundary settlement, outgoing relationship rebasing,
  scope effects, cleanup/destruction and explicit possession lifetimes.
- [x] Stage D: reachable-path graph execution, all-exit checking, joins and
  sound loop convergence.
- [x] Stage E: complete semantic shapes, typed AST lowering, reusable callable
  ownership effects, concrete generic contexts and Program publication/invalidation.

The transition and boundary unit tests are independent of source parsing.
Integration must reuse the primitive engine; additional behavior must extend
the common representation rather than add syntax-specific validation.

The four requested implementation layers (B–E) are present. Stage E validates
supported active concrete bodies and publishes immutable resources in Program.
See [Stage 35](35-ownership-analysis.md) for supported lowering. Assignment
operators and indexed replacement are covered by [Stage 36](36-assignment-operators.md).
The next three points are implemented in [Stage 37](37-constants-recursive-contracts.md):

- [x] Constants: immutable read operands without ownership addresses; explicit
  independent materialization; origin forwarding through parameters/results;
  rejection of direct static-string assignment and constant mutation/retain.
  **This policy is provisional and to be challenged**, including scalar `=`
  materialization. Constant execution/dependency analysis remains separate.
- [x] Recursive calls: resolved dependency cycles, saved primitive equations,
  fixed-point return origins and prefix requirements, checked continuations and
  shared-engine instantiation of actual caller metadata. No expansion-depth proof.
- [x] Recursive finalization: generated type equations, proved clean dependencies,
  inherited mutation restrictions, runtime recursive contract actions and exact
  settlement of concrete mirrored obligations. No implicit empty opaque regions.

Branch/join annotations are removed from the grammar, AST and builders. All
three former spellings are rejected on callable headers and blocks; no payload
or planning hint remains. Thread creation belongs to std: its model requires
`send` captures initialized with `retain` and takes the descriptor with `retain`.
[Stage 38](38-parameter-qualifiers-send.md) implements post-colon qualifiers and
send marker checks. The std runtime API remains future work; a dedicated
concurrency/join proof is outside the ownership validator's scope.

Async lifecycle validation is implemented in [Stage 39](39-async-validation.md):
lazy acquired inputs, consuming await, saved suspension/destruction proofs,
named generated future types and send propagation over stored components.

Dedicated constructors are implemented in [Stage 40](40-constructors.md), using
reserved storage, ordinary assignments and a shared completion primitive at every
reachable successful exit. [Stage 41](41-type-read.md) implements transitive
type-level read, explicit initialization phases and ordinary clean restrictions.

Remaining unsupported ownership effects concern runtime lock/smart-pointer
and trusted intrinsic contracts. Explicit resource convergence
limits fail validation; an incomplete proof is never published. Backend runtime
execution and constant evaluation are separate work.

The synchronization support check runs before draft shape/effect construction.
It rejects every active `LockAnnotation`/`LockOnAnnotation` component, including
struct declarations, method headers and unused generic declaration annotations.
This closes the previous bypass where only block metadata was checked. Errors
retain the annotation's own NodeId/span and enclosing declaration. Saved target
exclusion is respected. This does not define locking semantics; its runtime
effect contract remains unavailable. Async validation is described separately
in Stage 39.

Validation: **947 unit tests and 2 doctests pass**, including 191 ownership
tests and 81 memory tests. Changed Rust modules pass targeted rustfmt checks; tracked changes pass
`git diff --check`.

Non-send definitions are implemented as `struct Local: !send {}` and
`enum Local: !send { Value }`. The old annotation is rejected. AST definitions
retain a `NonSendQualifier` component, and automatic transitive propagation
blocks unmarked containing structs, payloads and captures while preserving the
inner qualifier's source identity. See [Stage 38](38-parameter-qualifiers-send.md).

Assignment revision integration now spans grammar, AST, saved type metadata and
shared ownership transitions. It includes explicit destination initialization,
= versus := effects for scalars/composites, fresh-source rejection, produced
return obligations, partial construction and indexed replacement. The generated
operator nodes preserve CST/spans and use ordinary Program indexing.


## Physical memory planning consumer

[Stages 42–45](42-memory-layouts.md) now consume saved successful ownership
validation for layouts, baseline storage/lifetime planning, release/reset proofs
and direct final-destination placement. The planner retains the exact proof
resource and action order; it does not rerun ownership or alter its semantics.
Runtime execution and C++ emission remain separate.
The constant policy remains provisional and to be challenged.


[Stage 46](46-sequence-regions.md) adds unsized sequence fields with shared empty
initialization, symbolic initialized extent and element finalization contracts.
Global/block capacities are compile-time allocation data. Multiple growing fields
receive independent regions; transfers/restitution preserve their storage and
selected capacity. Runtime sequence APIs and code generation retain the explicit boundaries documented there.

[Stage 47](47-bounded-addresses.md) publishes compiler-owned bounded addresses
from saved ownership/storage resources. Regions and future-attached backing use
ordinary reservations and the same release/reset machinery. The numeric model
checks full access spans, alignment, liveness and protected-tail bindings; actual
physical protection and fatal trap emission remain backend work.


[Stage 48](48-virtual-memory-model.md) separates virtual reservation from sparse
on-demand page commitment in the numeric model. Bounds-only operations and
frame/result forwarding commit no payload. Whole guard pages stay uncommitted,
subpage tails retain exact bounded exclusion, and explicit dead-suffix page
reclamation preserves virtual capacity and live boundary pages. Sequence
initialization requires backing before recording a constructed cell. No new
ownership analysis or source rule is introduced; physical OS integration remains
backend work.


[Stage 49](49-linked-placement.md) supplies finite linked reservation fallbacks
for occupied inline destinations and surviving components. Result, input and
frame requirements use ordinary owner dependencies and bounded forwarding.
Saved invocation paths and replay call-boundary rows retain source provenance;
no earlier analysis is rerun. Cleanup/restitution order and creation capacities
are preserved. Unbounded repeated sites without a finite storage proof retain
explicit planning diagnostics. Constant policy remains provisional and to be
challenged.
