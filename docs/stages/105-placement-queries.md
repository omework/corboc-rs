# Stage 105 — Placement queries and lifetime intersections

These queries run inside [memory planning](99-independent-memory-flow.md).
The flow walk, observation producer, public memory plan and release schedule
are unchanged. The planner uses the existing per-body physical memberships.

## Find unresolved addresses

Previously the [planner](../../src/memory/planner.rs) scanned lifetime points
before looking up the address. It now removes bound IDs first, then collects
the remaining IDs in deterministic order. An ID can occur in the resource,
birth and hold indexes. Only one liveness query is needed for an unbound ID.
Children in the parent index always remain candidates when unbound, since
their storage can come from the parent. Source placement still checks parent
cycles, field layout and sequence projections. Component resolution still
runs after the search.

## Reuse a reservation's scope

The [fallback walk](../../src/memory/planner/fallback.rs) and final placement
used to compute the common enclosing scope independently. The walk now
keeps one entry per dense reservation ID. An active entry still detects
cycles. For a safe independent reservation without a suspension hold, the
completed entry records the scope and the ordered member IDs used to prove
it. Other completed entries carry no reusable answer.

The reservation witness, birth frames, physical memberships and activation
holds are fixed during these two queries. Fallback, external slot reuse and
projection resolution can redirect addresses. Final placement resolves the
members again through the final address map, including indirect projections.
Adding, removing or substituting even one member forces a fresh scope check.
Equal counts alone imply nothing. A missing answer also uses the full check,
including when placement optimizations are disabled. Repeated escape, scope
hoisting and lifetime checks continue to apply. No entry survives the body
plan.

## Check simultaneous presence

Each address already has sorted, disjoint half-open intervals in
[physical storage](../../src/memory/storage_evidence.rs). The shared
[membership primitive](../../src/ownership/storage_evidence.rs) advances
whichever interval ends first, or both on equal ends. Touching endpoints
produce no overlap. It visits individual points only inside intersections
and stops when the caller finds a conflict. For interval counts A and B
and K visited overlap points, the walk takes O(A + B + K) time and constant
iterator space.

Physical ordinals follow graph visitation order. A body-local reverse index
maps each physical ordinal to its exact runtime flow point, leaving entries
empty for bookkeeping-only boundaries. The index stores no variable state.
Late caller holds extend the same membership sets before placement.

An overlap only identifies a candidate. At that point the existing checks
still distinguish aliases, mutually exclusive exits of one invocation, and
values held by other active invocations. Two results may share a destination
only when the complete placement rules permit it.

## Verification

- [Planner tests](../../src/memory/planner/lifetime_query_tests.rs) compare
  missing-address selection and simultaneous points against exhaustive
  searches, including suspension and cancellation. Scope reuse tests change
  the membership while keeping its count constant.
- [Physical storage tests](../../src/memory/storage_evidence.rs) compare
  all 4,096 pairs of six-point lifetimes, including gaps and touching ranges,
  and exercise a late hold that joins two intervals.
- The [native regression](../../tests/backend.rs) combines an early result
  with two simultaneously live alternatives and keeps three calls' results
  alive through the final calculation.
- [Full hex profile](../measurements/109-placement-queries.md)
