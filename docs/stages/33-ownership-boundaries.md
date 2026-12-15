# 33 — Ownership boundaries and restitution

Implementation: [ownership/boundary.rs](../../src/ownership/boundary.rs).
The boundary resolver is shared by lexical scope exits and explicit possession
lifetimes such as call arguments. It operates on the common state and transition
engine; it contains no return/break/closure-specific validation rules.

## Public boundaries

`Engine::exit_scope(path, survivors)` ends the current semantic scope. Each
`Survivor { source, destination }` moves a complete outgoing possession into a
fresh receiving position in the existing parent scope. The resolver then settles
all ending owners, merges validated local overlays into the parent and removes
the frame. The root frame cannot be popped through this API.

`Engine::finish_positions(path, ending_owner_ids, survivors)` ends an explicit
set of ownership positions without introducing another lexical scope. This is
the same resolver used by scope exits. Surviving regions already have distinct
receiving positions and must not also be in the ending set. This boundary lets
call acquisitions end without inventing scope IDs or an independent call-side
restitution implementation.

Both APIs are transactional over path state, identities and ordered actions.
They publish no mutations or finalization actions when an exit fails.

## Rebase primitive

A surviving possession can still refer to an intermediate owner that ends at
this boundary. `Rebase` bypasses that recorded position:

- If it was temporary, redirect incoming restitution edges to its predecessor.
  Preserve the selected component suffix, restrictions and exact dynamic
  selection. Move its effective mirror back onto that predecessor.
- If a whole definitive local value is carried onward, responsibility becomes
  definitive in the receiver under the established return rule.
- A partial acquisition cannot erase its obligation to a definitive local
  container. Reject such an escape rather than inventing partial retain.

Rebasing can move a Partial mirror onto the surviving predecessor: available
siblings become accessible there while outstanding regions remain unavailable
and attached to their outgoing holders. This is a relationship/availability
handoff, not a claim that the missing components have been fully restituted.
Dynamic coarse guards remain unavailable until their selected subregions are
restored. Every rebase removes one intermediate owner, so collapsing the chain
terminates; malformed cycles or missing links fail validation.

## Ending possessions

The resolver selects active ending owners in reverse creation order and applies
the common Finalize operation. Successful restoration can unblock an aggregate
or suspended predecessor. If a candidate is blocked, its failed transactional
attempt emits nothing; the resolver tries other ending owners. No progress with
remaining work is an error, not an infinite retry or permission to destroy an
incomplete value.

Consumed definitive positions are removed without another cleanup. Remaining
temporary obligations must be restored or explicitly carried forward. After
settlement, no surviving obligation can target an ending owner. Lexical exit
then merges complete authoritative stack views, including unavailable views,
into the parent; it does not discard the child's ownership effects.

`BoundaryEffect` retains the exiting and parent scope IDs, outgoing positions and
ordered actions. The finalizer schedules cleanup/destruction exactly once and
does not clean temporary or surviving values. Source IDs remain available in
the action metadata for diagnostics and later lowering.

## Tests

[validation_tests.rs](../../src/ownership/validation_tests.rs) covers dependency
restoration, definitive and temporary survivors, mixed outgoing aggregates,
dead intermediate owners, partial rebasing onto external origins, rejected local
partial escapes, dynamic destination preservation, failed-exit rollback,
explicit early finalization, and possession boundaries within one lexical scope.

Run `cargo test ownership::validation_tests`.

## Acquisition groups and cleanup effects

Independent stored positions in closure descriptors and partial views may be
bypassed individually when their metadata group ends. Their predecessor relations
are preserved; a permitted outgoing whole stored definitive value can carry its
responsibility forward. A subfield inside an actual user value still cannot be
implicitly retained. Intermediate group edits occur only inside the atomic
boundary settlement and are never published as a usable half-ended descriptor.

With compiled effects, the common finalizer interprets custom clean and rereads
its resulting mirror before ending components. Cleanup alternatives replay the
entire boundary transaction through a choice tape. Surviving owners are relocated
once in each complete transaction; no partial cleanup state commits between
replays. See [Stage 35](35-ownership-analysis.md).

Assignment can cause restoration of an enclosing aggregate to expose a surviving
component loan whose intermediate destination is also ending. Settlement repeats
its common outgoing-relation rebasing after every successful finalization step.
This preserves the loan when a temporary enclosing aggregate is restituted;
no temporary destination may survive its actual lifetime. See Stage 36 tests.
