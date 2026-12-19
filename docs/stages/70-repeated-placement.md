# Repeated call-result placement

## Inputs and saved evidence

Memory planning consumes the successful OwnershipInfo, concrete layouts and
original callable CFGs. This extends the existing finite linked-reservation
fallback; it adds no Timer, Result or error-specific storage rule.

FlowStep::successor records the exact edge taken after its constraints and scope
unwind. Instruction, return and contract-only replay rows have no successor.
FlowResult::convergences retains incoming states discharged by canonical equality.
During that existing equality computation, canonical address ranks also publish
incoming-to-representative AddressId correspondences. No extra ownership run,
condition evaluation or AST reconstruction produces these facts.

Canonical equality preserves ownership graphs, bounds, aliases, input identities,
restrictions and restitution. It deliberately omits allocation origins. Therefore
observing one live object in a few iteration snapshots is not a storage proof:
a retained replacement can be renamed to an older object at a join.

## Shared proof

The current proof applies to CallResult sites with an explicit saved Invoke/output
binding. Other creation forms retain the conservative RepeatedEscape diagnostic.

For the site's exact BodyKey and source instruction coordinate:

1. Collect every fresh produced result and its fresh stored descendants from the
   saved invocation outcomes. Existing acquired input storage is not a fresh slot.
2. Propagate this storage-origin set through all saved canonical address
   correspondences until stable. Forward joins and loop convergence cannot erase
   a prior generation's origin.
3. Require the previous origin set to be absent before every recorded construction
   at the site. Live dependencies include bounds storage identities, suspended
   acquisitions and active enum payloads; ended/inactive payloads do not count.
4. Check every reachable cyclic entry into the construction block after edge
   finalization/unwind. No origin in the set may survive into that entry.
   Missing or invalid edge evidence declines the proof.

The successful ownership fixed point supplies the complete finite state graph;
the origin propagation extends its saved convergence links. This is not a fixed
iteration-count argument. The saved origin set is propagated through canonical address correspondences
before checking entries; a retained generation cannot disappear at a forward join.
An exiting error may keep its storage because that path cannot return to this invocation's construction site.

The planner caches the result by SiteKey. BodyMemoryPlan::repeat_reuse publishes
RepeatReuseProof with its exact source site, storage identities and construction,
entry and convergence witness indices. Foreign call histories use the original
body's proof; replay ordinals are never treated as that body's CFG coordinates.
Getters only read these saved resources.

## Placement and execution

A proven repeated result can use the existing caller-supplied bounded reservation
mechanism when a transported component keeps its original buffer alive. Reserve
before child construction, retain the buffer through the selected outgoing
possession, and preserve the original addresses. A successful iteration ends its
values and obligations before another construction uses the slot. An escaping
failure leaves the loop; it cannot be overwritten by a subsequent iteration.

Physical reservation can outlive an individual value. Reuse does not initialize
storage, move a payload, run a constructor early, skip clean, or drop restitution.
Construction/finalization remain the original saved semantic operations. Bounds,
alignment, forbidden tails and virtual reservation/page commitment are unchanged.
There is no ordinary interior-hole allocator or unpublished-result promotion.

## Verification

Primitive tests cover successful retry proofs, missing evidence, and a retained
replacement hidden by a forward canonical join. The existing unbounded-replacement
regression remains rejected transactionally.

Package tests compile actual Timer/Instant/sleep sources through check, memory,
backend IR, C++ and native execution. Tests exercise repeated waits and sleep,
and use an explicit failing test clock to trigger propagation inside wait while
preserving receiver restitution. A separate retry program checks several success
iterations followed by an owned failure, exactly-once cleanup and restoration of
captured caller inputs. Native address observations supplement storage stability
coverage under unchecked; they do not supply a compiler placement proof.

The constant policy remains provisional and to be challenged. Cumulative Error
absorption, implicit from conversion and unpublished-result promotion remain
deferred under ERROR_HANDLING.md.

A further placement refinement unifies compatible, non-co-live generations with
an already selected surviving caller slot. This requires the same source site,
call path and complete layout/size/alignment/guard contract. Placement witnesses
and descendant address maps are rewritten before construction. This prevents
mixed caller/local schedules for one repeated source operation while retaining
backend schedule checks. Only independent value reservations participate;
owner-attached dependencies keep their existing placement contracts. Every member
already using the candidate slot must be non-co-live with the new generation.
See MEM-003 in [the issue ledger](../ISSUES.md), which also records the test totals
and exact source-driven regressions.
The independent nested enum-payload ownership gap OWN-001 remains open there.
