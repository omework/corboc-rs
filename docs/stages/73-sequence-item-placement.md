# Stable placement of retained sequence items

## Stage contract and implemented boundary

Memory planning consumes saved successful ownership proofs, concrete layouts,
creation origins and invocation paths. It now plans finite `push` insertions for
sequence elements using the existing cell ABI and scalar initialization copies. No syntax, retain semantics,
source reference, allocator or payload relocation is introduced.

The source reproducer is
[sequence-push-retained.crb](../reproducers/sequence-push-retained.crb).
It constructs an Item whose counter temporarily acquires a caller's value,
inserts that Item, returns the containing Store and ends the Store in its caller.
It now passes the ordinary driver check through memory and constants. Executable
append lowering remains unsupported, so build/emit-cpp still stop explicitly.

Raw `[u8]` scalar initialization is supported by the same copy rule. Incoming-prefix
finalization and arbitrary repeated insertion remain the Stage 71 boundaries.
This is not completion of executable push or the std migration.

## Shared reservation retention

A retained composite item is the existing ownership subtree recorded by AppendSequence.
Its AddressId and contained restitution targets remain authoritative. Its new
logical containment does not prove that its payload occupies a cell's inline
buffer. The existing sequence cell has a link and optional inline storage; a link
can select the item's original reservation without moving its payload.

Previously the linked fallback expected a static descriptor field layout for
every common structural parent. Index/Element children of a sequence have no such
field: their cells belong to separate backing. A returned container therefore
failed with UnresolvedEscape even when a finite reservation could cover the item.

The planner now feeds that relationship to its existing reservation-retention
proof. The same proof used for transported interior components establishes:

- The chosen holder covers all relevant surviving paths.
- Original item storage remains stable through construction, insertion, transfer
  and finalization; insertion changes only its binding.
- Local storage follows a proved enclosing reservation lifetime. Its ordinary
  dependencies are reserved before construction and survive child-scope resets.
- An outgoing item requirement is caller-supplied Attached storage. Source site
  and lexical invocation path select its exact existing requirement instance.
- Supplied input and persistent-frame holders reuse that same retention proof
  when the saved holder is live throughout every use of its dependent storage.
  Input forwarding supplies the existing caller slot; frame instantiation reserves
  its ordinary attached dependency before lazy future creation.
- Separate co-live insertions keep separate reservations. A repeated source site
  is not substituted for its runtime instances.

The holder/retainer records describe physical lifetime. They do not duplicate an
element's possession, add a restitution origin or replace its actual cell selector.
No arbitrary interior hole is reclaimed or reused. A retained reservation can
conservatively remain reserved until its holder ends after the item's own cleanup.

Nested sequence fields keep their independent backing, creation-time capacity
and forbidden tail. Owner-attached expansion and caller forwarding use the
ordinary reservation mechanisms, including inherited capacity at the boundary.
Missing or ambiguous holders and unproved repeated escapes retain the common
planning diagnostics; no alternative allocator or unsafe reset is selected.

## Saved append placement witnesses

BodyMemoryPlan::sequence_insertions stores one SequenceInsertion per saved append
transition. Each record contains:

| Fact | Meaning |
| --- | --- |
| proof_step | Immutable ownership witness row, not an executable ordinal. |
| context, calls, node, point | Concrete source body, lexical invocation path and original CFG coordinate. |
| sequence, source, item | Sequence, acquired input and initialized child identities; source equals item for retained composites and differs for scalar copies. |
| copy | Saved Copy action creates the scalar child's independent identity. |
| component | Saved exact Index or runtime Element selector. |
| cell, field | Compiler ABI stride/alignment and optional link/inline field layout; raw byte cells have no field wrapper. |

The builder reads the precise before/after positions of the saved primitive.
It checks identity correspondence and requires existing non-vacant physical
bindings. It does not evaluate source, rerun type/ownership analysis or retain a
second ownership tree. Caller observations can have exact indices while the
callee's reusable witness retains its runtime Element selector. Two helper calls
keep their distinct saved invocation paths and item storage.

Later executable lowering must consume these facts alongside the saved address,
reservation and native current/growth-limit resources. The witness is not an
instruction to initialize an item twice. A saved scalar copy must execute once
from its acquired input; retained composites must not be copied. Construction, cell binding
and initialized-count publication remain separate operations.

## Flat coverage and restitution

Initialized cell backing alone does not include independently stored payloads.
Coverage now descends through the saved inserted child trees and publishes their
actual bounded addresses and typed paths alongside cell backing. Available linked
items are not replaced with the enclosing backing span. Ordinary transferred
children remain holes. [Stage 74](74-array-partial-availability.md) preserves
known selected-element holes; unresolved coordinates still have no invented
numeric complement.

The planner retains the successful immutable ownership resource. It neither
edits debts nor repeats cleanup validation. Source tests verify a contained
temporary's exact original target before/after insertion, cleanup once per Item,
and restoration after the container ends. Numeric tests exercise caller/result
forwarding and child reset while checking the same physical address and token.

Reservation, forwarding and metadata resolution commit no payload pages. Actual
checked accesses still use ordinary size/alignment/bounds checks. Release follows
the saved ownership effects and existing dependency schedule.

## Scalar initialization and raw bytes

`[u8]` uses contiguous raw bytes, with no element link cell. Consider:

```corbo
fn append(bytes:[u8], item:retain u8) {
    bytes.push(item);
}
```

The incoming item keeps its normal retain argument contract. Initializing a
scalar cell then copies its value, just as a scalar field assignment does.
AppendSequence composes ordinary Transfer, Copy and Finalize operations before
attaching the new child. The acquired input ends after the copy; the fresh stored
value lives until its own finalization. A named argument consumed by retain does
not become available again. Ordinary arguments/returns do not gain automatic copy
semantics, and structs/enums/tuples are not implicitly cloned.

The planner saves the fresh child's destination as the existing bounded component
projection. SitePlacement::Component identifies the original initialization CFG
point, not one static allocation instance. The eventual executor supplies the
checked prepared payload view at that point: offset zero for `[u8]`, or the saved
inline offset for other scalar cell layouts. The target has its own bounds and
requires runtime binding; missing bindings remain explicit errors. No capacity
is recovered by widening an initialized source view, and no separate scalar
reservation is emitted for the stored copy. This preserves the raw-byte ABI.

The earlier raw-byte design blocker was incorrect: it treated scalar cell
initialization as retaining the input's storage. It is removed. Source check now
passes memory and constants; executable append remains the explicit boundary.

## Verification

[Memory tests](../../src/memory/sequence_tests.rs) cover returned items, two
distinct restitution origins and slots, incoming retained items, finite helper
calls, runtime selectors, child scopes, input/frame-held items, unchanged ownership publication, linked
payload coverage, nested growing fields and raw-byte scalar-copy placement.
The numeric caller/result test checks address/token equality before and after a
child reset, zero commitment during forwarding, access bounds and reclamation.

[Driver tests](../../tests/packages.rs) run normal check on the retained-container
reproducer and preserve explicit unsupported backend diagnostics with no
binary/C++ output. A simple append stops at AppendSequence lowering; cleanup of
the retained-item example first encounters unsupported sequence item access.
It now reports that boundary instead of an inconsistent component-layout error.
The raw-byte regression now passes check and verifies the pending backend boundary.
No native append execution or additional platform execution is claimed.

See STD-007 through STD-010 in [the issue ledger](../ISSUES.md). The constant
policy remains provisional and to be challenged.

Validation: the full cargo suite passed 1,292 tests: 1,158 library tests (including
10 placement regressions), 107 backend tests, 22 package/driver tests, 3 runtime
tests and 2 documentation tests. The 14 sequence primitive tests pass; the final
strengthened scalar-kind/branch placement test also passed a focused rerun.
Native regressions ran on macOS ARM64. Targeted
Rust formatting, local Markdown links and git diff --check pass.
