# Corbo — Assignment Operators Revision

**Status:** Ownership specification amendment. [CORE-07](RULES_REVISION.md)
supersedes the former permission to store temporary acquisitions in struct fields.
The shared ownership primitives enforce it before installation and on restitution.
See [Stage 92](docs/stages/92-definitive-fields.md).

This revision supersedes the earlier convention under which ordinary
assignment temporarily transferred ownership by default. It introduces
an explicit operator for temporary transfer, while preserving the
existing ownership rules and function contracts.

## 1. Operators

| Operator | Meaning |
| --- | --- |
| `=` | Definitive assignment: permanent transfer for non-copy values; implicit copy for scalars. |
| `:=` | Temporary acquisition with an obligation of restitution. |

The rationale is to preserve familiar assignment semantics and introduce
new syntax specifically for Corbo's new concept of temporary ownership.

```corbo
let a = Vector::new();
let b = a;
let c := b;
```

- The assignment to b permanently transfers a's possession.
- a becomes definitively unavailable.
- The assignment to c temporarily transfers b's possession.
- b remains unavailable until c restitutes the value.
- At c's end of life, a valid value is restored to b.
- a is not reactivated by this restitution.

Neither operator creates a second active owner of the same value.

## 2. Definitive assignment: `=`

For a non-copy value, ordinary assignment has the ownership effect of
retain: the source ownership position does not receive restitution.

```corbo
let source = String::new("Jabar");
let destination = source;
```

After the assignment, destination owns the value and source is no
longer available.

For scalars, retain the already established convention of implicit copy
on ordinary assignment:

```corbo
let a = 10;
let b = a;
```

Both a and b are available, with independent storage identities.

The same = operator can initialize a destination from a newly created
value or a function result. This does not erase any independent
restitution obligations carried inside that result. A returned value may
also itself carry an existing restitution obligation. Initializing a binding
from that produced result transports its existing contract; it does not
cancel the obligation or convert the result into an unrestricted definitive
possession. This differs from retaining an already acquired named source.

### Deferred improvement — automatic copying of enums

Revisit this after the std migration. The current implicit copy rule for
`=` remains limited to primitive scalars. No enum qualifies today.

The proposal starts with payload-free enums such as `enum Fault { Broken }`.
For enums with payloads, consider requiring every payload in every variant
to qualify recursively. For example, `enum FileError { InvalidPath, Os(i64) }`
would be a candidate. An enum containing a `Handle<T>` must never duplicate
its exclusive acquisition. Eligibility for structs remains undecided.

The motivating operation is `let copied = e;` inside a `Result::Err(e)`
match arm. A qualifying copy would create an independent value and leave
the original payload's restitution intact. This proposal changes neither
argument nor return contracts. Generic buffered streams still need to
preserve errors of arbitrary type. See [Stage 109](docs/stages/109-buffered-streams.md).

Before adoption, verify that copying preserves cleanup and ownership
guarantees and measure generated code for representative layouts.

## 3. Temporary assignment: `:=`

The new operator explicitly establishes a temporary acquisition.

```corbo
let data = Vector::new();

{
    let temporary := data;
    temporary.clear();
}

// data is available again, with its updated content.
```

The original value's content need not be preserved. Restitution must
restore a valid value of the appropriate type to its original ownership
position.

The existing rules for temporary ownership, exclusive availability,
valid restitution destinations, and scope exit continue to apply.

For scalars, := also requests an explicit temporary transfer rather than
a copy. The source remains suspended until restitution. Ordinary scalar
assignment with = continues to copy.

### 3.1 A restitution origin is required

`:=` rejects a fresh owned expression result without an existing restitution
origin, including a literal or a factory result. The compiler must not invent
a hidden owner to make that expression eligible. A user can first initialize
a named owned binding with = and then temporarily acquire it with :=.

A produced result that already acquires an existing position may be used:
its recorded relationships must lead to a valid source position. The same
requirement applies through fields and returned acquisitions. Introducing an
anonymous receipt alone must not manufacture an origin.

## 4. General destination precondition for temporary transfer

A temporary assignment may target only an accessible, uninitialized
ownership position that is eligible for initialization.

```text
Temporary assignment is permitted only if:
  source is available for temporary transfer
  AND destination is accessible and uninitialized
  AND the existing type and restitution requirements are satisfied
```

Accessibility and initialization are necessary for every destination.
CORE-07 rules out a struct field as a temporary destination even when empty.

An initialized destination must not be temporarily overwritten.
The purpose of this restriction is to avoid having to maintain and
subsequently restore an additional previous value at the receiver.

### 4.1 Independent binding

```corbo
let a = Vector::new();
let b := a;              // Allowed: b is being initialized.

let c = Vector::new();
c := b;                  // Rejected: c already holds a value.
```

A suspended or otherwise inaccessible destination is not an
uninitialized destination. Removing a binding from the active ownership
state must not cause it to be treated as an eligible empty slot.
A previously ended or consumed position can only be initialized again
if the existing language rules permit its reinitialization.

### 4.2 Partial source restriction

The existing prohibition on permanently retaining a non-copy partial
source remains unchanged.

```corbo
let name := person.name; // Allowed, subject to availability.
let name = person.name;  // Rejected for a non-copy field.
```

The temporary acquisition suspends person.name and prevents use of
person as a complete value until the field is restored. Distinguishable
available siblings remain accessible.

Reading a scalar field through = remains a copy and is not prohibited
by the partial-transfer restriction.

### 4.3 Structural and indexed destinations

An initialized field can receive a definitive assignment, subject to
ordinary replacement and ownership requirements:

```corbo
person.name = name;
```

A struct field must be definitively owned on initialization and replacement.
`self.name := name` is therefore invalid even during construction. A scalar
copy or an eligible definitive transfer with `=` satisfies this requirement.
An initialized indexed element still rejects temporary replacement under
the general initialization precondition.

The following table covers destinations eligible for temporary acquisition.

| Non-copy source | Eligible uninitialized destination | Initialized destination |
| --- | --- | --- |
| Whole, definitively owned value with no conflicting obligation | = or := | = only, subject to replacement rules |
| Partial source available for temporary transfer | := only | Neither operator for a direct non-copy transfer |

The existing restriction on permanent transfer from partial sources
also applies to array/vector elements. All operations remain subject
to the existing restrictions on dynamically selected components.

In particular, = cannot silently consume an outstanding restitution
obligation from a prior temporary acquisition.

## 5. Constructors and returned acquisitions

A local binding can preserve the obligation of a returned acquisition.
A struct field cannot carry an obligation to an external owner. Check the
ownership of the value being installed, including obligations carried
through a call. Neither `=`, `retain` nor a return annotation cancels a debt.

A temporary acquisition **from** a field remains valid under section 4.2.
The receiving label owes restitution to the field.

## 6. Function contracts are unchanged

This revision only changes assignment syntax and its ownership effects.

```corbo
fn modify(data: Vector) {
    // Temporary acquisition by default; restitution is due.
}

fn consume(data: retain Vector) {
    // Definitive acquisition; no restitution to the caller.
}
```

Function arguments are still temporarily acquired by default, including
scalars; retain explicitly specifies a definitive acquisition. A read
contract remains independent of the assignment operators.

The existing rules covering return values, scope exits, cleanup and
destruction remain in force.

## 7. Compiler integration

Extend the grammar, lexer recognition as needed, and AST assignment
representation to distinguish = from :=. Do not prescribe a separate
lexer token when the existing grammar can recognize the sequence.

The type/contract validation pass checks the assignment form and type
compatibility. The ownership pass applies the existing elementary
transitions and checks the destination's initialization and accessibility
state. It must not infer that a destination is uninitialized from its
syntactic category.

Use an explicit distinction between initialized, uninitialized,
suspended and ended/inaccessible ownership positions as required by the
existing representation. The same initialization precondition applies
to every temporary assignment.

| Assignment kind | Ownership transition |
| --- | --- |
| = with a scalar copy source | Copy |
| = with a definitively transferable non-copy source | Permanent transfer / retain effect |
| := with an available source and an eligible uninitialized destination | Temporary transfer |
| = attempting to retain a partial non-copy source | Reject |
| := into any initialized destination | Reject |
| := into a suspended or inaccessible destination | Reject |

Reuse scope-local ownership maps, OwnerStacks, complete structural
mirrors, and the common scope finalization resolver.

For a definitive transfer, ensure that the former source cannot be
reactivated as a temporary predecessor. For a temporary transfer,
record the restitution link and suspend the source.

Only definitive assignment or copying can replace an initialized
destination, where permitted by the existing rules. Such replacement
must account for its previous possession using the common ownership
finalization mechanism. Do not overwrite or lose an outstanding
obligation, or destroy a previously consumed value a second time.

A temporary assignment does not need to preserve an older destination
value: its initialization precondition guarantees that none exists.

This revision establishes ownership effects, not their physical memory
implementation. Replacement of an inline field, address stability,
placement construction, and storage reuse must be addressed by memory
planning and code generation. Do not assume that changing an ownership
label is sufficient to physically replace a structure field.

## 8. Acceptance tests

Assume compatible types, available values, and valid scope relationships
unless the test deliberately challenges one of those conditions.

| Test | Expected |
| --- | --- |
| `let b = a` for a definitively owned vector | b active; a definitively unavailable. |
| `let b := a` for a vector | b active; a suspended. |
| End b after temporary transfer | Restore a without cleaning the transferred value. |
| `let c := b` after `let b = a` | Restore b when c ends, never reactivate a. |
| `let b = a` for scalars | Independent copied values. |
| `let b := a` for scalars | Explicit temporary transfer; suspend a until restitution. |
| `person.name = name` with an eligible whole source | Permanent transfer to field. |
| `person.name := name` with initialized field | Reject initialized destination. |
| Temporary assignment to an initialized independent binding | Reject using the same precondition. |
| Temporary assignment to an initialized array/vector element | Reject using the same precondition. |
| Temporary acquisition into an uninitialized struct field during construction | Reject under CORE-07. |
| Temporary assignment to a suspended destination | Reject; suspended is not uninitialized. |
| Temporary assignment to an ended/inaccessible destination | Reject unless eligible reinitialization is established. |
| `let name := person.name` for non-copy field | Allow temporary extraction; maintain partial availability. |
| `let name = person.name` for non-copy field | Reject permanent partial transfer. |
| `let age = person.age` when age is scalar | Copy; field remains available. |
| Permanent assignment of a value with an incompatible outstanding obligation | Reject; do not discard obligation. |
| Returned non-copy acquisition assigned to a struct field with `=` | Reject if the field would owe restitution to an external owner. |
| Rejected assignment | No partial state mutation. |
| Ordinary scalar function argument | Continue using the existing temporary acquisition contract. |

## 9. Scope of the amendment

The two assignment effects and the general initialization precondition
remain in force alongside CORE-07.

Any older example or specification relying on = as a temporary transfer
must be migrated to := when that is the intended effect.

Fresh expressions without a restitution origin are rejected by :=; returned
acquisitions retain their existing obligations when transported by =. The exact
constructor initialization syntax remains governed by the existing language
rules; this revision introduces no new construction syntax. Temporary
reassignment of initialized bindings and indexed destinations is rejected
by the generic initialization precondition.

## 10. Integration status

Implemented across the staged grammar/CST parser, AST, saved type metadata and
shared ownership transitions. Technical details and coverage are documented in
[Stage 36](docs/stages/36-assignment-operators.md). The implementation preserves
returned acquisitions through =, rejects fresh := sources without a valid origin,
and applies the initialization precondition uniformly to all destination positions.
