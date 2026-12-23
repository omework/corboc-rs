# 86 — Field, predicate and return-origin call bindings

Status: implemented in the strict level draft. This is proof-connection work,
not production cutover or a contract-only full-hex performance claim. The ordinary
analyzer remains sequential and dependency-first. No ownership rule, analysis
budget, source fixture or native execution path changes.

## Inputs and outputs

CallProofBinding consumes the caller's saved call entry/return observations, the
callee's successful local GuardedBodyProof, its concrete CallableEffects interface
and immutable identity metadata. Discharge never runs a body, parses source,
reconstructs an ownership environment or scans action histories.

ResolvedCallProofBinding now saves:

- InputRegionBinding: each formal region's creation-time schema address and its
  exact conditional actual position/storage or immutable constant.
- InputPredicateBinding: original entry Boolean equations and definitive/temporary
  disposition predicates, connected to the caller's saved value equations,
  constant origins or predecessor relationships.
- OutputRegionBinding: every locally returned stored region, its relative result
  path, original input/construction origin, and its actual caller counterparts.

BoundValue is shared for input and output operands:

```rust
enum BoundValue {
    Owned { position: OwnershipPosition, storage: AddressId },
    Constant(ConstantValue),
}
```

Conditions retain the original proof domains. Fields are not crossed into whole
states. Entry bindings exist only at call boundaries; ordinary instructions save
no ownership snapshots. A Boolean copy can keep its equation while its independent
storage changes; a later write cannot rewrite its saved earlier binding.

## Input integrity

Formal region paths must agree with immutable creation-time parent/component
metadata. Swapping same-typed sibling origins is rejected. Actual storage must
have the expected semantic type and the caller's identity namespace. Roots need
covering storage on every argument path. Absent enum payloads retain empty actual
bindings, rather than receiving invented storage.

Boolean and ownership-disposition substitutions are separate. A constant stays
an immutable operand; it does not receive an ownership address or a restitution
origin. An outstanding predecessor remains its exact position/input relationship,
not an independent union of possible destinations. Missing predicate fields and
foreign guard domains reject discharge.

## Output integrity

Every entry and return coordinate must belong to its own invocation. Checking a
BodyKey alone cannot distinguish repeated calls to the same body. Return events
from another call are rejected even if types match.

Input-derived results match the original formal region's actual storage/constant.
Their conditions conjoin entry membership with actual returned storage. Independent
constructed regions match the original saved birth coordinate, component path
and qualified lexical invocation path. Original scope activations stay saved;
numeric local IDs are not equated across bodies.

One local construction role may have fresh instances at separate calls. Every
actual identity/event remains distinct; no physical result merge or payload move
is introduced. Unselected local enum fields retain their local witness with an
empty actual binding when the corresponding input field has no actual storage.
Keeping that witness does not create an initialized value on that invocation.

The saved birth-coordinate reader retrieves responsible-stage provenance directly.
Later readers do not recover it by replaying ownership or searching histories.

## Access requirements and completion boundary

For existing exact finite recipes, discharge checks saved callee access requirements
at the actual call entry. Constants cannot supply writable storage; inherited read
restrictions, availability and initialization remain mandatory. This checker
explicitly refuses a general contract without a verified finite recipe. General
conditional requirements need predicate substitution and ordered guarded evidence;
unguarded read/write sets are not their substitute.

These records do not yet apply arbitrary signature-only result relations, close
recursive interface assumptions, or establish complete guard/physical substitution
for general calls. A drained level queue still cannot publish OwnershipInfo.
The existing no-callee-walk failure tests remain active. Four, encode and decode
still need general boundary application before a new full-hex cutover profile
would be meaningful.

## Verification

Source-driven tests in level_tests.rs cover conditional actual fields, absent
payloads, corrupt same-typed field origins, Boolean copy/write independence,
constant origins, exact contained predecessors and foreign predicate domains.
They also check fresh result identities across calls, original sibling construction
paths, foreign return events, preserved unselected enum witnesses, and rejection
of writes through read or constant actuals.

The complete level suite passes 29 tests. The broader ownership suite passes
587 tests; its log is docs/measurements/94-contract-proof-ownership-tests.log.
All 26 normal evolving-pipeline integration tests pass; their log is
docs/measurements/94-contract-proof-evolving-tests.log.
Native execution and new contract-only ownership timings are not claimed from
these draft tests.
