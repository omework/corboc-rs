# 48 — Virtual reservation and on-demand page commitment

## Scope and representation

This extends the numeric memory reference model, not the language grammar or
an additional compiler analysis pass. It consumes the same bounded addresses
and ordinary reservations as [Stage 47](47-bounded-addresses.md). No earlier
stage is invoked, no type/ownership rule is reconstructed, and no new Program
resource needs publishing. [Stage 52](52-native-runtime.md) now implements actual
OS mappings in a standalone native runtime. Generated runtime calls remain
backend work; this numeric model remains the reference executor.

Four facts remain distinct:

| Fact | Representation |
| --- | --- |
| Virtual datastack capacity | CursorModel.capacity, with a stable numeric base of zero |
| Claimed virtual slots | Existing live InstanceIds, charged extents, bounds and cursor/marks |
| Materialized page backing | Private Pages resource with an explicit page size and sparse coalesced spans |
| Constructed values | Existing ownership initialization/finalization evidence and sequence initialized extent |

`CursorModel::new(capacity)` models the initial virtual reservation with zero
payload pages committed. Its numeric default page size is 4096 bytes;
`with_page_size(capacity, page_size)` accepts any nonzero power of two and rejects
invalid configurations with ModelError::InvalidPageSize. It does not query the
host OS. Runtime metadata pages and real resident-memory measurements are not
included in these counters.

The [Pages implementation](../../src/memory/pages.rs) stores intervals, not a
bitmap of the virtual capacity. A large reservation or contiguous commitment
does not allocate one model record per page. `committed_ranges()` returns sorted,
disjoint page-aligned byte spans, coalescing adjacent spans. `committed_bytes()`
counts each backed page once. There is no single committed-prefix cursor: gaps
can contain unused payload or protected tails.

## Primitive transitions

| Operation | Virtual state | Page backing | Initialized values |
| --- | --- | --- | --- |
| reserve / reserve_guarded / reserve_record | Claim an aligned slot and advance cursor | Commit none; remove retained complete guard pages if needed | Unchanged |
| bounded_address / check_address / derive_address / project | Validate or narrow existing storage metadata | Unchanged | Unchanged |
| AddressBindings resolve / forward_owned / forward_result | Validate bounded aliases | Unchanged | Unchanged |
| commit_address | Preserve cursor, slot and bounds | Back only pages touching the validated span; return newly committed byte count | Unchanged |
| access_address / AddressBindings::access | Preserve cursor, slot and bounds | Demand backing for the validated span | Actual construction/read/write remains the caller's operation |
| require_committed_address | Check bounds and liveness | Require existing backing; never create it | Unchanged |
| release / reset | End/reclaim eligible slots through existing lifetime checks | Retain backing for possible reuse | Earlier finalization must already have run |
| reclaim_pages | Preserve capacity, cursor and surviving slots | Return only complete dead suffix pages | Unchanged |

Every commitment first validates the entire requested byte span through
`check_address`: live allocation identity, narrowed view bounds, checked offset
and width, and alignment. Only then does it round the span to page boundaries.
It commits those pages, not everything below the cursor or between independent
accesses. Repeated accesses are idempotent for backing already present. Failed
checks or overflowing page rounding leave both cursor and commitment unchanged.

`AddressBindings::access` consequently requires `&mut CursorModel`. Address
resolution, derivation and frame/result forwarding still take an immutable model;
simply passing a future, result destination or large region does not materialize
its payload. Read access also needs backing, but page commitment grants no right
to read uninitialized bytes. Earlier ownership/initialization checks still apply.

An empty byte span commits no pages, including at the end of a valid view.
Zero-size slots retain their existing identity charge without implicitly
materializing a page. For a final partial capacity page, backing can extend to
the rounded page boundary. Neither the logical capacity nor any address bound
expands. If that boundary cannot be represented in u64, commitment fails with
AddressError::Overflow before changing state. The numeric virtual capacity is
not a promise that an OS could map every possible u64-sized request.

## Forbidden tails

The existing byte layout is preserved:

```text
[ usable payload ][ forbidden tail ][ charged padding ][ next slot ]
```

Only usable payload belongs to a bounded address. Commitment never widens that
address, permits a tail access, or authorizes jumping past it to another slot.
Whole pages contained in a live forbidden tail remain uncommitted. If the slot
reuses addresses backed by an older dead value, reservation removes those whole
guard pages from retained backing before exposing the new slot. Nonoverlapping
live payload cannot occupy a page wholly inside that guard.

A tail can start or end inside a page. Payload and forbidden bytes can then
share backing, but the forbidden bytes still fail every checked access and
commit request. A committed page is not a byte permission. The numeric model
enforces exact byte exclusion with bounds; it does not pretend an OS can protect
part of a page. A backend using physical no-access guard pages must choose a
compatible page-aligned layout or supplement it with fatal bounded checks.

Commitment after a large unused region uses sparse spans. It must not walk a
prefix across that region or accidentally make a complete guard page available.
The same rule applies to ordinary values and owner-attached backing; regions
have no separate commitment machinery.

## Reclamation and reuse

Logical release and page reclamation are independent. `release` and `reset`
retain previously committed backing unless a reused guard requires its removal.
`reclaim_pages()` returns the byte count removed from the complete dead suffix.
It starts at the page boundary at or above the virtual cursor and every live
reservation's charged end. It preserves any partial boundary page and does not
index or reclaim ordinary interior holes. No reclaim threshold, source-level
annotation or automatic OS policy is introduced by this model API.

The datastack remains virtually reserved. Later allocations can reuse safe
cursor positions and recommit their pages with fresh InstanceIds. Old tokens
stay dead, even at the same numeric address. Derived views, caller aliases and
surviving frame bindings retain their addresses and bounds. Nested scope reset
and reclamation cannot return pages still required by a surviving owner.
Cloned numeric models retain independent backing state for their respective
execution snapshots.

## Construction and sequence integration

```rust
let mut stack = CursorModel::with_page_size(16 * 1024 * 1024, 4096).unwrap();
let slot = stack.reserve_guarded(8 * 1024 * 1024, 8, 4096).unwrap();
let data = stack.bounded_address(slot).unwrap();
assert_eq!(stack.committed_bytes(), 0);

assert_eq!(stack.commit_address(data, 0, 16, 8), Ok(4096));
// Construct the first cell here, then record its successful initialization.
assert_eq!(stack.access_address(data, 16, 16, 8), Ok(16));
assert_eq!(stack.committed_bytes(), 4096);
```

`SequenceBounds::next_offset` only checks capacity and the complete next cell;
it commits no pages. The caller prepares the cell with `commit_address` or an
actual modeled access, constructs it, and then calls `commit_initialization`.
That bookkeeping operation requires backing for the complete cell through
`require_committed_address`. Missing backing returns AddressError::Uncommitted
and preserves initialized length. Backing alone does not establish successful
construction or initialize the remainder of the page. Finalization bookkeeping
and virtual release retain their prior order and contracts.

## Evidence and boundaries

[Primitive tests](../../src/memory/page_tests.rs) cover zero-cost virtual
reservation/derivation/binding, custom page sizes, sparse access past unused
regions, overlapping and boundary-crossing commitments, exact tail rejection,
reused guards with retained backing, dead-suffix reclamation, live partial pages,
interior holes, recommitment/stale tokens, zero-size views, rounding overflow,
sequence initialization and snapshot independence.
[Address integration tests](../../src/memory/address_tests.rs) exercise ordinary
constructor/result and async-frame bindings: forwarding commits nothing, actual
access demands backing, and surviving owners retain their pages across a child
scope's reset/reclamation. Failed binding validation does not alter backing.

The model allocates no user memory, performs no mmap/VirtualAlloc/mprotect calls,
and measures no actual resident pages. Its errors are inspectable failures of
the compiler/reference-model contract, not recoverable source-level overflow
results. The backend must enforce memory failures as fatal and preserve both
bounded permissions and page protection when implementing these operations.


Validation: **937 unit tests and 2 doctests pass**, including 71 memory tests
and 191 ownership tests. Changed Rust modules pass targeted rustfmt checks;
changed Markdown links/fences and `git diff --check` pass.
