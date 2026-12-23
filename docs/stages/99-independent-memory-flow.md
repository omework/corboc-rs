# 99 — Memory planning from execution flow, state and mutations

[MemoryPlanner::plan](../../src/memory/planner.rs) requires the execution flow
published after successful validation. It can plan a complete program with
the semantic proof objects dropped. The normal pipeline keeps those objects
because executable lowering still uses the checked cleanup, capture and
restitution operations.

## The boundary in Program

```text
typed callable graphs + live mutations
    ├── execution flow ──────► memory plan ───► constants ────┐
    └── semantic proofs ──────────────────────────────────────┴──► backend IR
```

The two outputs are published together after conformance, recursion and
finalizer checks succeed. [Program](../../src/program.rs) checks the type
generation on the flow independently. Memory holds the exact flow generation
it planned. Replacing the flow invalidates memory, constants and executable
consumers. A missing flow stops planning. There is no public operation to
install one from unvalidated code.

[Dispatch](../../src/ownership/execution.rs) receives the live transitions at
their original source coordinates before the semantic observer. Each
concrete body has its typed graph, evaluated input identities, visits and
binding state. A visit records its entry, outgoing edges, actual call
activation, creations and any sequence insertion. A scalar read creates no
storage operation. Returns carry guarded positions. A suspension has its own
cancellation endpoints. A back edge identifies the entry, reentry and
incoming boundaries. Rechecking a recursive body replaces its private flow
alongside its local validation result.

[BindingState](../../src/ownership/evolving/publication.rs) exposes the
committed field changes. The flow and validation share identities, slots,
structural links, bounds, guards and the underlying conditional owner stacks.
The predicate graph, named `GuardProof` in the shared guard library, answers
Boolean compatibility queries. It carries no semantic actions, contracts or
body certificates. Keeping the original predicates prevents an address on
one path from being paired with a parent on another. No pass replays
ownership or copies a complete environment for each instruction.

## Example

```corbo
fn choose(flag: bool) i64 {
    if flag { return 11; }
    return 22;
}

fn run(flag: bool) i64 {
    return choose(flag);
}
```

When the [walker](../../src/memory/planner/flow.rs) reaches the call in
`run`, it suspends its cursor and enters `choose`. Opening that frame
selects no return storage. The first reached return binds the storage of
11 at that exit. Visiting the other return records the alternative for 22.
The two constructions can share a result slot if their live intervals do
not overlap. If two values are simultaneously live, the planner keeps
separate storage and the exit selects the surviving binding. The declared
result type supplies the layout. The body determines which values exist.

## Applying a visit

1. Index visits by the concrete graph location. Start at the entry point
   and cover every remaining concrete body, including library roots.
   Repeated invocations instantiate the callee requirements at the new
   site. A recursive edge links to the active body without unrolling it.
2. Complete the AST mutation with the typed instruction's actual operands.
   [FlowState](../../src/memory/planner/state.rs) immediately applies the
   batch in order. A scalar initialization can reserve storage. A transfer
   installs the existing address. An inline destination keeps its slot.
   The [operand reader](../../src/memory/planner/operands.rs) resolves
   component paths and insertion identities under their joint guards.
3. At each return, select the live result and its current components. At
   each suspension, pin the live roots through continuation or cancellation.
   The [cursor](../../src/memory/planner/observations.rs) updates physical
   memberships for touched identities. It excludes nonphysical settlement
   from runtime releases. A masked value still occupies storage.
4. Placement uses the completed local state and links caller requirements
   before construction. Release follows the instruction's cleanup, including
   destruction on cancellation. A loop slot is reusable only when storage
   and its dependencies are dead across all relevant reentries and back
   edges. Missing edges or incomplete boundaries prevent reuse.
5. [Coverage](../../src/memory/coverage.rs) maps each location's available
   initialized components through the ABI layout and bounded reservations.
   It preserves holes, variant guards, narrowed views and activation identity.
   Construction, reentry and back-edge results use the same `MemoryLocation`
   keys as address queries. See [Stage 98](98-callable-memory-flow.md).

[Backend operands](../../src/backend/operands.rs) are prepared during IR
lowering. This is where executable dispositions, partial descriptors,
callback operands and cleanup recipes belong. The memory stage neither
retains a prepared ownership view nor assigns action numbers. Profiling
must include backend IR and total compilation to account for this change.

## Verification

- `memory_needs_only_the_published_flow_after_validation` drops the semantic
  result and checks weak handles to the body proofs and resource views.
  Replanning must reproduce all body plans and before/after coverage for
  every location and slot. The fixtures cover branching, repeated calls,
  cleanup, suspension, sequence insertion and a retry loop. Dropping the
  flow itself must make planning fail.
- `assignment_updates_the_open_frame_before_the_next_instruction` and
  `return_storage_is_selected_at_the_reached_terminator` stop the walk
  inside a live frame. Each checks state before the next instruction.
- The reuse tests remove incoming edges and construction bindings. The
  guarded coverage, evolving-state and native suites check disjoint partial
  descriptors, result selection, restitution, cancellation and cleanup.
- [Measurement 103](../measurements/103-independent-memory-flow.md) reports
  the unchanged full hex client through native execution.

## Address construction cost

[Measurement 104](../measurements/104-address-coverage.md) separates
reservation setup and bounds checks from the guarded state queries used
to build coverage. The [driver timing options](54-package-driver.md#address-construction-detail)
enable these counters without changing which addresses are published.

[Stage 100](100-direct-bindings.md) explains how the memory cursor reuses
bindings across visits and how flow mutations invalidate dependent lookups.
[Measurement 105](../measurements/105-direct-bindings.md) compares the
result with the same full client.
