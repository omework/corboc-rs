# 44 — Scope intervals and safe reclamation

## Invariant

After validated finalization, a cursor reset may reclaim an interval only if it
contains no live value or other required reservation. Ownership loss alone does
not establish that condition. Reserved-but-uninitialized storage, inline
components, external acquisitions, pending results and pinned execution frames
all participate in storage liveness.

[The planner](../../src/memory/planner.rs) uses committed binding changes
and flow locations. It computes physical lifetime coverage for each reservation,
including suspension and cancellation outcomes. Executable cleanup and
restitution remain the responsibility of the backend. A
component projection conservatively keeps its containing allocation required.

## Scope ranges and event order

`ScopeRange` records a lexical start mark, its activation, dynamic CurrentTop
and reached exits. Start/top are runtime cursor boundaries on an execution path;
there is no single compile-time byte address for a lexical scope. Enter records
the cursor before local allocation, including empty scopes.

Ending scopes are processed from inner to outer:

1. Complete the instruction and its validated cleanup in their original order.
2. Release storage that no remaining value or reservation relationship requires.
3. Verify that every independent reservation assigned to the ended interval is dead.
4. Emit one Reset for that scope's interval.

Suspension does not end a scope and emits no reset merely because execution
pauses. Live local storage must already have a proved state-frame destination.
Cancellation keeps one physical settlement per destruction outcome and
uses the same release/reset checks. Its events contain only the storage
changes permitted once destruction completes. Result and state-frame buffers are external
to the ending body's local cursor; their enclosing owners control their lifetime.

If a reservation must survive an ending child scope, it must actually be
reserved outside that interval before the child starts. Merely changing its
logical scope is insufficient. Unsupported escaping storage produces an explicit
planning diagnostic; no unsafe reset or hidden movement is emitted.

## Numeric cursor reference model

[CursorModel](../../src/memory/cursor.rs) checks the runtime primitive contract
without allocating user memory:

- reserve aligns the cursor, checks capacity and advances it by the charged size;
- each reserve/enter receives a fresh instance/mark identity;
- release marks a reservation dead and trims only a dead suffix;
- trimming retains alignment padding in the reservation's rewind boundary;
- a nested active mark prevents trimming below its start;
- reset requires the innermost matching mark and refuses a live interval;
- project validates alignment, overflow and containment in a live reservation.

[Stage 48](48-virtual-memory-model.md) separates these virtual slot operations
from sparse page commitment. Reserving or projecting storage does not back its
payload. `commit_address` prepares the pages needed for a bounded span;
`access_address` performs that preparation on demand. Release/reset retain backing
until `reclaim_pages` returns complete dead suffix pages. Neither operation
unmaps the datastack's virtual capacity or moves surviving storage. Partial pages
containing live storage stay backed; ordinary interior holes remain unindexed.

Ordinary interior holes are never indexed or reused. A later reserve uses the
current top even if an earlier reservation has died. When a dead suffix becomes
reclaimable, trimming or a scope reset recovers its bytes. Pool-hole management
is a separate future runtime facility.

Invalid layout, capacity exhaustion, overflow, unknown/dead instances, invalid
projections, out-of-order marks and live resets produce ModelError. The model
stores numeric records only; actual runtime failure and allocation APIs belong
to backend/runtime integration.

## Tests

[Memory tests](../../src/memory/tests.rs) execute nested interval/reset sequences,
check capacity and alignment, preserve live parents, verify padding restoration,
and show that repeated visits produce distinct live addresses. Planner tests
check finalization-before-release, normal exits, loops, persistent suspension
storage, pending result buffers and saved cancellation actions. See
[final placement](45-memory-placement.md) for the transformation that establishes
safe reset when local construction supplies a surviving value.


[Stage 46](46-sequence-regions.md) extends plans with backing relationships anchored to descriptor lifetimes.
[Stage 47](47-bounded-addresses.md) uses ordinary reservation events for these
regions, including charged forbidden tails and owner-attached async storage. Independent growing fields have
independent backing reservations. A numeric execution test includes those
reservations when checking scope resets; no per-element allocator is introduced.
