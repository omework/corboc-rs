# Corbo — Ownership Validation

**Status:** Initial design specification — exclusivity and representation.

This document specifies the compiler-side ownership state representation and
the common validation mechanism. It complements the language's ownership
rules; it does not introduce new language rules or replace them.

## 1. Objective

Implement ownership validation once, independently of the syntax that causes
an ownership transition.

Assignments, function calls, field extraction, container access, closure
captures and other constructions must ultimately manipulate the same ownership
state. Their syntax-specific analysis may determine the requested operation,
but must not reimplement the ownership validator.

Prefer explicit, editable state over repeatedly deriving information from
the AST or resolving ownership relationships. Correctness, simplicity and
debuggability take precedence over compiler memory consumption and premature
optimization.

## 2. First invariant: exclusive active ownership

At any reachable execution state, a live initialized storage region has one
active owner. Temporarily suspended owners cannot independently access the
same region.

Independent active possessions must not overlap. Structural containment is
not itself a second independent possession: the owner of an intact aggregate
also owns its components.

An aggregate cannot be accessed as a whole while a component is unavailable.
An independent, statically distinguishable component remains accessible.

When the compiler cannot distinguish a component of a container, the entire
container becomes unavailable until the relevant restitution occurs.

## 3. Identity and indexes

Maintain two maps:

```rust
struct OwnershipState {
    labels: HashMap<LabelId, AddressId>,
    owners: HashMap<AddressId, OwnerStack>,
}
```

These types describe the representation, not a required Rust API.

### 3.1 LabelId

A compiler-resolved identity for a binding or ownership position, not its
textual name. Distinct bindings with the same spelling must not be confused.

A transferred label retains its association with its address while it is
suspended. Availability is determined by the ownership stack, not by whether
the label appears in the map.

Where a source-level name can have successive bindings, name resolution must
identify the appropriate binding instance. How successive associations are
managed for reassignment and shadowing is to be specified separately.

### 3.2 AddressId

An abstract storage identity known by the compiler, not a physical pointer,
machine address or current value.

The same storage identity can have successive owners and its content can
change without changing that identity. Restitution restores a valid value of
the required type, not necessarily its original content.

Statically identifiable components have canonical identities related to
their containing storage. Distinct paths to the same component must resolve
to the same identity.

Example:

```text
@person
@person.address
@person.address.city
```

The concrete encoding of these identities is an implementation detail.

### 3.3 OwnerStack

For each address participating in ownership tracking, maintain a stack of
successive owners. The top element is the current owner of that region,
subject to the availability of its components.

Each stack entry is a rich, editable Owner record; it is not merely a label.

```rust
struct OwnerStack {
    entries: Vec<Owner>,
}

struct Owner {
    id: OwnerId,
    label: LabelId,
    tree: OwnershipTree,
    restitution_to: Option<RestitutionTarget>,
}
```

The field names are illustrative. IDs and links must remain meaningful
through stack mutations; a raw vector index is not necessarily a stable
OwnerId.

## 4. Owner tree: structural mirror

### 4.1 Complete representation first

Each Owner contains a complete tree mirror of the statically identifiable
structure of its value. This tree represents ownership availability, not
runtime data. Its nodes can be inspected and updated directly.

For the initial implementation, materialize the complete statically known
structure, including available components. Do not start with a sparse
representation.

```text
person
├── name
├── age
└── address
    ├── street
    ├── city
    └── zip
```

A tree node can contain its abstract address, availability state, child nodes
and any applicable link to another ownership stack or restitution target.

```rust
enum Availability {
    Available,
    Partial,
    Transferred,
}

struct OwnershipNode {
    address: AddressId,
    availability: Availability,
    children: /* keyed child nodes */,
    transfer: Option</* restitution/child-stack link */>,
}
```

This is schematic pseudocode, not compilable Rust.

### 4.2 Node states

- **Available:** the region is available as a whole, including its components.
- **Partial:** at least one component is unavailable, but other distinguishable
  components may remain available.
- **Transferred:** the region itself is unavailable to this owner. Its
  descendants cannot be accessed through that owner.

An Owner tree describes availability relative to its stack entry.
A suspended stack entry is not made accessible by an Available tree node.

States are maintained when ownership changes. The validator must not
reconstruct them by rescanning the AST or enumerating all descendants for
each whole-value check.

### 4.3 Containers and boundaries

Mirror all statically known, distinguishable structure, including declared
fields and statically enumerable array components.

A runtime-sized container must not require the compiler to enumerate
runtime elements. Its opaque storage boundary is represented explicitly.
A component can be tracked separately only where the compiler can identify
it soundly as an independent region.

If a selected component is indistinguishable, mark its smallest identifiable
containing region unavailable as a whole. Preserve the actual restitution
destination separately from this conservative availability boundary.

Recursive and indirect runtime object graphs are not expanded indefinitely:
the mirror represents the value's statically identifiable structure, not
all objects reachable through it.

## 5. Common validation mechanism

### 5.1 Double lookup

For any requested access or transfer:

1. Resolve the label to its abstract address with the label map.
2. Resolve the address to its owner stack with the owner map.
3. Check that the requesting owner is the top stack entry.
4. Check the requested region in that owner's structural mirror.

For an entire value, the mirror root must be Available. For a component,
the path must be accessible and the selected node must be Available.
An ancestor in Partial state does not by itself reject access to an
Available sibling. An ancestor in Transferred state does.

No construction-specific ownership checks belong in this engine.

### 5.2 Complete transfer example

```corbo
let a = Vector::new();
let b = a;
let c = b;
```

```text
labels:
  a -> @1
  b -> @1
  c -> @1

owners:
  @1 -> [a, b, c]  // bottom to top
```

Only c can access or transfer the complete value.

A temporary whole transfer adds the new owner at the top. Ordinary
restitution removes the top owner and reactivates the previous one, when
the applicable lifetime and restitution requirements are satisfied.

### 5.3 Partial transfer example

```corbo
let person = Person::new();
let city = person.address.city;
let other = city;
```

```text
owners:
  @person -> [person]
  @person.address.city -> [person.address.city, city, other]

person's mirror:
  person: Partial
    name: Available
    age: Available
    address: Partial
      street: Available
      city: Transferred -> @person.address.city
      zip: Available
```

The component origin in the example denotes an ownership position; it need
not be a separately declared source-level variable.

The component stack and the parent tree are logically linked, while the
two original maps provide direct lookup. This is not a third index.

| Requested access | Result |
| --- | --- |
| person | Rejected |
| person.address | Rejected |
| person.address.city | Rejected |
| person.address.street | Accepted |
| person.address.zip | Accepted |
| person.age | Accepted |
| city | Rejected |
| other | Accepted |

Restitution from other reactivates city. The parent component remains
unavailable. The parent component becomes Available only when the value
is returned to its structural origin; then the parent marks are updated.

### 5.4 Indistinguishable components

```corbo
let item = data.items[i];
```

When the compiler cannot distinguish i statically, it marks data.items
as unavailable. The root data becomes Partial, while distinguishable
unrelated fields remain accessible.

Access through item is permitted according to its own ownership state.
Access through the suspended container is not. The exact origin needed for
restitution is not replaced by the conservative container mark.

## 6. State transitions and restitution links

The common engine manipulates ownership state through a small set of
elementary operations. Each operation checks its preconditions before
committing changes, leaving a consistent state after success or failure.

| Operation | Representation effect |
| --- | --- |
| Create | Establish a fresh storage identity and initial owner. |
| Access | Validate the active owner and requested region without transferring it. |
| Transfer whole | Add a new active owner and suspend the former owner. |
| Transfer part | Mark the transferred region and update its ancestors; create or extend the associated stack. |
| Restore | Follow the established restitution relationship and reactivate the destination when allowed. |

A partial transfer can establish a direct link between the new owner's stack
and the exact owner/tree position to restore. The link is established when
the transfer occurs rather than reconstructed later from names or types.

Links may connect different stacks. They should describe the logical target,
not rely on a raw machine address or an unstable stack offset.

Only the current top owner may initiate a whole or partial transfer from a
stack; a whole transfer requires an Available root and a partial transfer
requires the requested component to be available.

These transitions specify the initial exclusivity mechanism. General
restitution across returns, scope exits and permanent transfers will be
formalized in the next invariant. In particular, retain, destruction and
the removal of intermediate owners must not be implemented blindly as pop.

Implicit scalar copies on assignment establish independent ownership;
function argument transfer follows its contract instead. A copy must not
create two active owners of the same storage identity.

## 7. Consistency and complexity

The two maps and owner trees constitute the tracked ownership state.
A separate blacklist is not required as an independent source of truth.
If an availability index is introduced later, it must be derived from this
state.

Maintain consistency between:

- label-to-address associations and their owner records;
- a stack's active top and suspended entries;
- parent availability marks and outstanding component transfers;
- restitution links and their live targets.

Expected lookup costs, assuming hash maps and stable identities:

| Operation | Expected cost |
| --- | --- |
| Label resolution | O(1) average |
| Stack lookup | O(1) average |
| Top owner check | O(1) |
| Whole-value availability check | O(1) |
| Stack push/pop itself | O(1) amortized |
| Direct restitution target lookup | O(1) average |

Do not extrapolate these costs to every full transition. Building or
copying a complete mirror, resolving a nested component path, updating
ancestors and merging control-flow states can cost more. The initial
implementation must favor clear semantics over asymptotic claims.

## 8. Functional validation

Exercise the representation independently of syntax lowering first. For
each operation, assert both the verdict and the resulting ownership state.

Initial test matrix:

- Initial ownership and complete access.
- Successive whole transfers and access rejection through suspended owners.
- Restoration in order and reactivation of the previous owner.
- Transfer of one field, access to a sibling, rejection of the whole aggregate.
- Multiple sibling transfers and restoration in either permitted order.
- Deeply nested partial transfers and ancestor-state updates.
- Transfer of a component through successive owners.
- Rejection of access through an ancestor that is fully transferred.
- Distinguishable container components versus indistinguishable access.
- Retention of the actual restitution destination with a conservative
  container-level availability mark.
- Independent scalar copies versus temporary transfer of scalar arguments.
- Correct distinction of bindings with the same textual name.
- Failed operations leave ownership state unchanged.

Later, exercise the same engine through typed AST and control/data-flow
analysis. All program paths reaching an access must satisfy the invariants;
a join must not turn a possibly unavailable region into an available one.

## 9. Deferred decisions

This document deliberately stops short of specifying all ownership
invariants. The following must be developed against this representation:

- General restitution, including destruction of intermediate owners,
  scope exits, returned values and the preservation of external obligations.
- Permanent transfers (retain), cleanup and destination lifetime validity.
- Assignment shadowing and successive label associations.
- Function-contract lowering, closure captures and iterator ownership.
- Control-flow joins and loop analysis.
- Concrete Rust data structures, stable identity management and diagnostics.

These are not additional language rules. The objective remains to express
them through common transitions and a small set of invariants.

## 10. Deferred optimization: sparse structural mirrors

After the complete-tree implementation passes the functional tests and
profiling identifies a benefit, evaluate a sparse representation:

- Materialize only branches affected by ownership changes.
- Treat absent branches as available where their ancestors permit access.
- Preserve the exact same observable validation semantics.
- Reuse the same functional tests for both representations.

This is optional, not part of the initial implementation.

The validator should be deliberately simple: explicit states, direct lookups,
local transitions and existing links instead of repeated resolution.
