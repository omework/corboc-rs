# 43 — Baseline storage planning

## Resource and API

```rust
use corboc_rs::memory::MemoryPlanner;

// Program already holds successful type and ownership validation, plus a target.
MemoryPlanner::new().plan(&mut program)?;
let memory = program.memory().unwrap();
let body = memory.body(&body_key).unwrap();
```

`new()` enables final-destination placement. `baseline()` disables that optional
placement and is useful for independent baseline checks. A baseline whose local
storage escapes its allocation interval fails explicitly; disabling optimization
does not authorize unsafe reclamation. Async persistent-frame placement is a
correctness requirement in either mode.

[MemoryInfo](../../src/memory/mod.rs) owns layouts and BodyMemoryPlans keyed by
the existing concrete BodyKey, retaining the exact immutable OwnershipInfo used
as evidence. A failed rerun preserves an earlier valid plan. Upstream invalidation
makes stale plans inaccessible; no previous stage is called to refresh them.

## Storage identities

The adapter consumes saved creation/reservation/copy/materialization actions,
AddressIds, owner origins, structural relationships and reachable proof states.
`OwnershipIdentities::owner_label` retains an owner's origin after finalization;
`PathState::next_activation_id` correlates saved invocation frames. These are
metadata accessors, not another ownership analysis.

| Record | Purpose |
| --- | --- |
| SiteKey / SiteId | Static body, source origin, CFG point, slot, type and allocation kind |
| ReservationId | One proof witness of required storage and its placement |
| AddressId | Existing abstract value-storage identity from ownership validation |
| InstanceId | Fresh runtime reservation identity in the cursor reference model |
| ScopeInstance | Existing lexical ScopeId plus activation identity |
| StoragePlace | Physical base plus checked offset |

Alternative return and partial-execution witnesses of the same invocation are
correlated by saved construction origin and activation and share one output
reservation. Their IDs remain available for proof auditing. This does not merge
separate invocation instances or permit overlapping initialized values.

A loop or recursive invocation revisits a static site; each runtime visit creates
a new instance. Proof witness IDs are not global physical addresses. CFG cycles
mark repeated sites and conservatively block single-slot hoisting that could
alias simultaneously live instances.

New owned call results use a caller-provided destination. A returned acquisition
keeps its existing input/projection storage and restitution obligation instead.
A pure acquisition, move, restitution or new owner label does not allocate bytes.
An unused uninitialized binding position is Vacant; explicit initialization
regions remain physically reserved before their payload is initialized.

## Places and events

Places distinguish independent datastack reservations, caller inputs, caller
results, external component projections, persistent state-frame offsets and
vacant ownership positions. Inline components share their containing allocation;
ending a component does not independently release the container.

Body plans retain entry events, step annotations, scope ranges, placement
explanations, result references, suspension-live places and cancellation plans.
Events distinguish reserve, saved ownership action, component binding, release,
pin/unpin and cursor reset. Clean/destroy order remains in the retained ownership
resource; memory events refer to the original action indices.

A consumed future descriptor stays pinned through its invocation, including
nested suspension. A pending result buffer stays required while the invocation
frame is active, even before construction. Alternative proof outcomes of one
invocation share that output destination; genuinely co-live values cannot.

## Consuming the plan

The ownership worklist is a collection of reachable proof witnesses, **not an
executable instruction list**. StepPlan and Reservation rows annotate those
witnesses for auditing and all-path lifetime checks. A backend traverses the
saved effect CFG, associates local sites with their CFG points and slots, and
instantiates the selected storage strategy on each runtime visit. It must not
emit all proof rows consecutively as independent allocations.

Foreign callee/cleanup observations retain provenance and help prove lifetime
coverage. They are not emitted again as caller-local source sites. Callees use
their own body plans and the caller's supplied output destination. Link bindings
must follow the corresponding primitive ownership transitions; final-state
component summaries are evidence, not permission to reorder those transitions.

There is no C++ emitter or physical allocator in this change. CursorModel is a
numeric reference executor for the storage primitives, documented in
[Stage 44](44-memory-reclamation.md). [Stage 46](46-sequence-regions.md) adds region policy selection and linked backing
plans. [Stage 47](47-bounded-addresses.md) integrates them as ordinary reservations
with shared bounded addresses and owner-dependency expansion. Physical runtime execution, pools and backend integration
remain explicitly separate.

## Validation

[Tests](../../src/memory/tests.rs) cover nested baseline scopes, allocation only
for new storage, temporary returns, dynamic input fields, loop sites, lazy future
creation, persistent async frames, cancellation, action ordering, invalidation,
clones and transactional reruns. A linear baseline plan is also executed through
the numeric cursor model, ending at its original cursor with no live reset.
