# Corbo — Constructors

**Status:** Dedicated constructors and transitive type-level read implemented; physical placement remains backend work.

This document introduces a first-class constructor into Corbo and
describes the motivation behind it. It complements the existing
ownership, qualifier and memory allocation specifications.

## 1. Ambition

A value being constructed is fundamentally different from an existing,
usable value.

Construction is the process of establishing the initial state of a
value, initializing its components and establishing its invariants.
The rest of the value's lifetime is the exploitation of that established
state, under its ordinary ownership and type restrictions.

Corbo must represent this distinction explicitly instead of relying
on a naming convention for an ordinary function.

The objective is to let the developer describe how an object comes into
existence, while the compiler controls the lifetime, storage and
validation of that object.

In particular, a type should be able to restrict modification throughout
its ordinary lifetime without making it difficult to initialize.

## 2. Dedicated constructor: new

Reserve the keyword `new` for the constructor declaration.

A constructor is a distinct language construct, not an ordinary method
named new.

```corbo
struct Config {
    port: u16;

    new(port: u16) {
        self.port = port;
    }
}
```

Construction is invoked using the type:

```corbo
let config = Config::new(8080);
```

The proposed declaration has the following characteristics:

- No fn keyword.
- No explicit return type: the constructed type is already known.
- An implicit self representing the value under construction.
- The constructor body establishes the initial state of self.
- Successful completion produces the fully constructed value.

The actual parser and AST should represent the constructor explicitly.
Do not identify a constructor by searching for functions whose name
happens to be new.

Detailed grammar rules for visibility, generic constructors, overloads,
multiple named constructors and implicit default constructors are not
established by this document.

## 3. Construction lifecycle

```text
Reserve storage
    -> Begin construction
    -> Initialize components and establish invariants
    -> Complete construction
    -> Ordinary exploitation under type and ownership contracts
    -> Clean
    -> Destroy and release storage
```

The constructor is the developer-controlled initialization phase of
this lifecycle. The compiler and runtime remain responsible for
reservation, ownership validation, finalization and storage release.

At entry, self designates reserved storage, not a fully initialized
value. Its components are initialized by the constructor in accordance
with the ordinary assignment and ownership rules.

At successful completion, self becomes a fully constructed value
available to its receiving ownership position. The constructor does
not need to manufacture and return a second instance.

Reservation, initialization and ownership are distinct concepts:
the existence of reserved bytes does not make an uninitialized value
available for ordinary access.

## 4. Construction and type qualifiers

One of the principal motivations for a dedicated constructor is the
ability to qualify a type after its construction has completed.

Consider a type that must be read-only during ordinary exploitation:

```corbo
struct Config: read {
    port: u16;

    new(port: u16) {
        self.port = port;
    }
}
```

The constructor is permitted to establish the value's initial state,
even though an instance of Config is read-only once constructed.

```corbo
let config = Config::new(8080);

config.port = 9090; // Rejected: the constructed value is read-only.
```

The read qualifier restricts ordinary exploitation of the constructed
instance. It does not prevent the construction process from writing
the storage it is responsible for initializing.

This distinction is independent of the language's treatment of
ordinary temporaries and of whether a particular function parameter
has a read contract.

Other qualifier rules remain applicable where relevant. Construction
does not bypass !send restrictions, external ownership contracts, or
the rules governing already constructed values merely because they
are being used inside a constructor.

The type read restriction propagates down through all stored components and
nested calls after completion. `clean` has no additional mutation privilege.
Construction privilege applies only to its reserved self storage; external read
inputs and already constructed read values remain restricted. The shared phase
ends at completion, and an unpublished self cannot escape as an ordinary value.
Independent scalar copies remain writable. Whole-value transport, restitution
and destruction retain their established ownership rules. See
[the technical contract](docs/stages/41-type-read.md).

## 5. Constructor validation

Reuse the existing type/contract validation and ownership validation
passes. Construction must not introduce a separate ownership system.

### 5.1 Initial state

The compiler knows the complete resolved layout of the constructed
type and can establish an initial ownership mirror for self.

Required fields start uninitialized, unless an independently
specified initialization mechanism establishes their values.

Distinguish:

- Uninitialized storage.
- Initialized and available components.
- Initialized but temporarily unavailable components.
- Fully constructed self.

An unavailable or suspended initialized field is not an uninitialized
field.

### 5.2 During construction

The constructor may initialize and modify its own storage before the
type's ordinary read restriction becomes effective.

The existing rules still apply:

- A field must be initialized before its value can be read.
- An ownership transfer must originate from an available region.
- The ordinary assignment operators retain their established effects.
- Temporary transfer requires an eligible uninitialized destination.
- A temporary acquisition carries its restitution obligation.
- External read and retain contracts cannot be bypassed.

The constructor may operate on initialized components in accordance
with these rules. An incomplete self must not be used as if it were
a fully constructed value, nor escape into a context that expects a
fully valid instance.

### 5.3 Successful construction invariant

> Every reachable successful constructor exit must produce a valid,
> fully initialized value of the declared type and satisfy or validly
> propagate every relevant ownership and restitution obligation.

This is the same universal exit-state validation principle already
used by the ownership analysis.

The compiler checks all reachable successful exits. It must not
accept a constructor that initializes a field on one execution path
but leaves it uninitialized on another reachable successful path.

Completion ends the construction privilege. Ordinary type qualifiers
apply to the value from that point onward.

Failed or incomplete construction must not be published as a fully
constructed instance. The existing finalization machinery should
account for any initialized values and outstanding ownership
obligations; exact user-facing fallible-constructor semantics and
partial-construction cleanup conventions remain to be specified.

## 6. Ownership during construction

Construction changes the initialization state, not the fundamental
ownership model.

A constructor can construct new component values, retain eligible
whole values through an appropriate contract, or initialize components
with temporarily acquired values when the existing restitution rules
allow the obligation to survive.

A temporary acquisition contained inside the constructed instance is
not converted into a permanent acquisition merely because the instance
has completed construction.

This is important for objects such as iterators that encapsulate a
temporarily acquired container. Their construction is a valid means
of establishing the structural ownership relationships already
supported by Corbo.

The assignment convention remains:

| Operator | Effect |
| --- | --- |
| = | Definitive transfer or implicit scalar copy. |
| := | Temporary transfer into an eligible uninitialized destination. |

Construction does not grant permission to retain a prohibited partial
source or overwrite a live field temporarily.

## 7. Memory allocation and direct construction

The compiler can use the constructor as the explicit initialization
point in the memory plan.

A constructor does not have to reserve its own independent storage.
The memory planner provides the destination storage, which may have
been reserved in an enclosing allocation scope or directly inside a
containing value.

```corbo
fn make_config() Config {
    return Config::new(8080);
}

let config = make_config();
```

When the final-destination placement invariant is satisfied:

1. Reserve config's storage in its final destination.
2. Pass that destination to the construction process.
3. Initialize the instance directly in its reserved storage.
4. Complete construction and expose the resulting ownership position.

No intermediary instance is necessary solely to return or transfer the
constructed value.

The same principle applies to components of a containing structure.
This is not a constructor-specific allocation optimization: it is
the existing final-destination allocation strategy applied to an
explicit construction operation.

The constructor's writes and side effects must occur in the original
logical execution order. Reserving storage earlier does not permit
initializing it or exposing it to the final owner prematurely.

## 8. Symmetry with clean

The constructor and the existing clean mechanism express opposite
ends of the value's lifecycle.

| Phase | Developer responsibility | Compiler/runtime responsibility |
| --- | --- | --- |
| new | Establish initial state and invariants. | Provide storage and validate successful initialization. |
| Ordinary lifetime | Exploit the value under its contracts. | Enforce ownership and qualifiers. |
| clean | Perform the type's cleanup behavior. | Trigger finalization, resolve contained ownership and release storage safely. |

The constructor establishes a value; clean prepares an ending value
for destruction. Neither replaces the allocator.

The existing rule that cleanup restitutes its receiver before compiler
destruction remains unchanged. This document does not establish a new
mutation privilege for clean.

## 9. Compiler integration and acceptance

- Introduce the new keyword and a dedicated constructor production.
- Represent constructors explicitly in the AST and semantic model.
- Resolve their parameters, type and contracts using existing machinery.
- Establish self's initial uninitialized state and process its body
  using ordinary ownership transitions.
- Validate every reachable successful construction exit.
- Apply the completed type's qualifiers after construction.
- Emit construction and finalization information for memory planning.
- Use the existing allocation optimization when eligible.

Minimum acceptance tests:

| Scenario | Expected |
| --- | --- |
| Constructor initializes every required field | Accept. |
| Constructor leaves a required field uninitialized on a reachable successful path | Reject. |
| Read an uninitialized field | Reject. |
| Expose incomplete self as a fully constructed instance | Reject. |
| Initialize and modify fields of a read-qualified type during construction | Accept. |
| Modify the constructed read-qualified instance | Reject. |
| Constructor attempts to violate an external read or ownership contract | Reject. |
| Constructor creates a valid contained temporary acquisition | Preserve restitution obligation. |
| Constructor attempts temporary overwrite of an initialized field | Reject using the common initialization precondition. |
| Direct construction into proven final storage | Accept; no redundant instance solely for transfer. |
| Non-eligible direct placement | Do not apply optimization; use a valid baseline memory plan. |

## 10. Design principle

The constructor introduces a lifecycle boundary, not a new collection
of exceptions to ownership.

**The developer defines the construction and cleanup of a value. The
compiler governs the value's lifecycle, validates its ownership, and
plans its storage.**

A dedicated construction phase lets Corbo express strong properties of
completed values without imposing those properties prematurely on the
process responsible for creating them.


## 11. Current implementation

The compiler implements `new(...) { ... }` as an explicit struct constructor,
invoked through `Type::new(...)`. `new` is reserved; `fn new` is rejected.
There is no explicit receiver or return annotation. The body completes self
implicitly; `return;` is an early successful exit checked against the same
initialization invariant. Constructor parameters use ordinary acquisition contracts.
Struct generic parameters are supported; overloads, independent constructor
generics, implicit defaults and fallible constructors remain unspecified.
Visibility follows ordinary module rules, with optional `pub`.

Implementation consumes existing typed layouts and lowers to shared reservation,
assignment, completion and boundary primitives. It preserves contained restitution
obligations and emits logical construction actions for memory planning. Physical
placement/code generation remains separate. Type-level `read` in section 4 is
now implemented for structs and enums using shared initialization phases and
transitive effective-read checks; it combines with `!send` as `: read !send`.
Parameter contracts remain independent. Clean has no extra mutation privilege.

See [the technical contract](docs/stages/40-constructors.md) for representation,
validation, publication, supported syntax and tests.
