# Result bindings and contained acquisitions

Status: validated by the user; implementation in progress. This does not
propose a language rule or a new annotation.

## The concrete missing connection

The declared relationship already permits this result to hold `item`:

```corbo
struct Item { new() {} }
struct Pair {
    left: Item;
    right: Item;
    new(item: Item)
    #(return: item) {
        self.left := item;
        self.right = Item::new();
    }
}
```

At a call to `Pair::new(item)`, the caller knows from the signature that the
result may hold item. It does not know which field holds it. Both result fields
have type Item. Reading the constructor body to choose left would defeat
signature-only, main-first checking; choosing left by type/name would be wrong.
The former adapter stopped when a type match had multiple locations. The live
mutation adapter now records resource memberships instead.

This is an implementation representation gap in an already expressible
contract. It is not a request to change the meaning of `#(return: item)`.

## Validated state representation

Allow one result binding to hold several resource memberships. Keep every
resource's conditional owner stack as the only source of restitution links:

```text
result binding
  root value identity: new Pair storage
  resource memberships:
    Pair storage -> owner stack top is result
    item storage -> owner stack top is result, predecessor is item
```

The second membership does not assert that Pair and Item have the same type,
the same storage or overlapping bytes. It says that ending result must also
settle the acquisition it contains. The current representation instead needs
a typed structural holder position before it can record this relationship.

The binding-to-resource index contains identities and guards only; it
would not be a second mutable obligation table. Availability stays derived
from the selected top of each resource's stack. The resource identity remains
the value mapped from the source expression's NodeId.

For `a | b`, memberships use the same mutually exclusive decision domain;
neither input is unconditionally accessible while result lives. For `(a,b)`,
both memberships share the selected group guard. Independent results remain
permitted. No combinations of complete scope states are enumerated.

## Exact components and later proofs

The callee's later successful local proof supplies the actual typed component
paths and original constructions. Each invocation retains its own existing
input/result proof bindings. These discharge the abstract memberships before
Program publication; no earlier type pass or ownership interpreter is rerun.

An unresolved membership is not permission to move, release or reuse storage.
Component acquisitions must preserve the containing binding's lifetime pins.
A component escape requiring an exact relationship must be proved through the
saved call bindings, never assigned an arbitrary field. Finalization must settle
every live membership through the shared finalizer, including conditional and
empty acquisitions.

The same representation must serve structs, tuples, enum payloads, captures,
future results and sequence contents. Native addresses, layouts and reservations
remain later-stage resources. This adds compiler metadata, no payload field,
source reference, implicit copy, relocation or allocation.

## Acceptance

- Multiple same-typed fields do not force a guessed source-to-field mapping.
- Caller application uses only the saved signature and direct stack updates.
- All concrete callee return/component/construction witnesses remain linked.
- Whole and component cleanup, scope exits and failed transactions preserve
  the original predecessor, including mixed guarded sources and empty loans.
- The normal pipeline's source/native regressions pass; a working hex fixture
  alone is insufficient to claim the full cutover complete.

## Implemented primitives and saved evidence

`StructuralField::Resource(StackRegion)` indexes a guarded logical holder in
`EvolvingScopeState`. `hold_resource_evolving` consumes an evaluated receipt,
relabels its existing stack holder and attaches it to the result owner. It
preserves the original resource, bounds and predecessor. The carrier and member
share a logical owner but have distinct storage identities. The index contains
no copied payload or independent restitution obligation.

Ordinary structural transfer retargets these memberships together with physical
children. Destination memberships are cleared only on the copied guard before
new members are installed. Finalization settles every member with the ordinary
position-based restore/cleanup engine. Availability also visits member stacks:
a live loan from a member pins its carrier, including through movement.

Saved-resource queries expose membership edges separately from physical child
coverage. `CallProofBinding` retains the actual callee component paths, logical
caller components, invocation-local input bindings and every concrete return.
An abstract membership does not create a physical child or fill an address hole.
Read restrictions propagate conservatively to compatible logical components;
type compatibility restricts possible access, never chooses a storage location.

Signature-produced entries use `MetadataMode::Produced`: their actual metadata
is transported from the executed callee rather than overwritten with a guessed
definitive disposition. The existing typed runtime finalizer settles that actual
metadata. Required finalizer and cleanup code is included in executable lowering.

Tests cover same-typed fields, swapped tuple sources, guarded membership choices,
movement/restitution, a pinned member loan, failed transactions, contained read
restrictions and native cleanup/restoration (exit 42). See [Stage 91](../stages/91-recursion-and-call-state.md) for subsequent
recursive and post-call ownership work and the remaining physical-planning
regressions.
