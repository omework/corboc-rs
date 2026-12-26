# Corbo — Ownership Validation Process

**Status:** Implementation specification for the compiler ownership analysis.

**Scope:** Exclusive ownership, scope-local ownership state, restitution,
cleanup and destruction, and validation of all reachable exits.

**Supersedes:** The earlier `OWNERSHIP_VALIDATION.md` architecture wherever
it describes a global ownership map. The two maps and their associated
OwnerStacks are now local to each scope.

**Relationship to language specifications:** The current repository's
ownership rules and implications remain normative. This document describes
how to implement their validation; it does not add rules to Corbo.
Examples are schematic Corbo code; use the actual grammar and existing
type-resolution APIs when implementing them.

Assignment syntax/effects are governed by
[ASSIGNMENT_OPERATORS_REVISION.md](ASSIGNMENT_OPERATORS_REVISION.md), which
supersedes earlier assignment conventions.

## 1. Objective and non-goals

Implement one ownership validation mechanism, driven by elementary state
transitions, instead of implementing ownership checks separately for
assignments, function calls, returns, closures, iterators, fields, loops,
or other syntax.

The compiler must maintain explicit ownership information and check
invariants on that information. It must not repeatedly rediscover
ownership relationships from the AST.

Priorities, in order:

1. Correct and comprehensible state transitions.
2. A single implementation of each invariant.
3. Explicit, inspectable state and straightforward tests.
4. Integration with the existing Program, AST, scope hierarchy, and
   type-resolution results.
5. Optimization only after correctness and measurement.

Do not redesign the language, regenerate the AST, introduce borrowing or
lifetimes into Corbo, or build an additional global ownership system.
Do not optimize the representation into a sparse tree in the first
implementation.

## 2. The two central invariants

### 2.1 Exclusivity — validated at transitions

A live, initialized storage region has one active owner. A suspended owner
cannot independently access or transfer that region.

Independent active possessions must not overlap. Structural containment
is not itself a second independent possession: an owner of a whole
available aggregate also owns its components.

An aggregate cannot be used as a whole if any contained region is
unavailable. An independently distinguishable available component may
still be used.

If the compiler cannot distinguish a selected component of a container,
the container becomes unavailable as a whole for the duration of the
transfer. The actual component to restore must still be identifiable
by the restitution mechanism.

### 2.2 Restitution — validated at scope boundaries

For each scope, construct its reachable exit states.

**Every possible reachable exit state must satisfy the restitution
contract of that scope.**

A scope can have one exit state, several possible exit states, or no
reachable exit state. It does not need a different restitution validator
for each kind of exit.

Restitution means restoring a valid value of the required type to the
appropriate ownership position. It does not require restoring the
original content of the value. A temporary owner may modify the value
unless its contract prohibits modification.

A contract is satisfied if the required restitution is performed at the
boundary, or if the existing language rules permit the obligation to
survive that boundary and the obligation is carried forward to a valid
destination. Merely returning an owned object is not proof of restitution.

### 2.3 Scope finalization: restitution or destruction

At the end of a possession's lifetime, there are two terminal outcomes:
restitute the value if restitution is due; otherwise clean and destroy it
if it is definitively owned. A possession that legitimately survives
the boundary is not ending and must be carried forward instead.

Failure to satisfy or validly propagate an outstanding restitution
obligation is a validation error. Destruction is not a fallback.

Cleanup and destruction are integral to scope exit resolution, not a
separate ownership analysis or an additional invariant. The same
representation determines the outcome for each ending ownership position.

These invariants are not additional user-facing language rules.

## 3. Integration with Program

Reuse the existing semantic scope hierarchy in Program. Each semantic
scope already has a relationship to its parent.

Conceptually:

```text
Program
  AST
  Symbols
  Type resolutions
  Existing scope hierarchy
  Ownership analysis resources
```

Ownership analysis resources are separate from the AST. Do not copy
semantic definitions into unrelated new systems.

The existing scope relationship is a lexical identity; ownership state is
an analysis-time state associated with a scope on a particular execution
path. The same lexical scope can be analyzed with multiple possible
incoming states, including repeated loop iterations.

Do not store one mutable, path-independent ownership snapshot on the
lexical scope and use it for all branches.

### 3.1 Responsibilities

| Component | Responsibility |
| --- | --- |
| Symbol/type resolution | Resolve the identity of bindings, types, field paths and callable contracts. |
| Control flow | Determine reachable paths, instructions, scope entries/exits and successors. |
| Ownership transition engine | Maintain ownership metadata as operations are performed. |
| Exclusivity validator | Check that the operation has an active, available owner. |
| Scope boundary resolver | Resolve restitution, cleanup and destruction for exiting scopes and prepare outgoing effects. |
| Restitution validator | Check every reachable exit against the same contract. |

Syntax-specific code may lower a construction to operations. It must not
contain independent ownership rule implementations.

### AST ownership-delta interface amendment

The user selected inherent `scope_mutation(&self) ->
Option<OwnershipScopeMutation>` methods on AST components and enums, without a
context object or an ownership method on the structural Component trait. They
describe direct binding/value/owner-stack record updates. OwnershipState must
not interpret an Assign instruction or decide its source-language semantics.

Value-targeted stack updates include the source expression's NodeId. The active
scope maps that key to the actual value and exact selected position; keep
invocations/evaluations, bounds, holes and predecessor links distinct. Apply a
whole prepared batch atomically, retaining ordinary validation and proof duties.
No per-instruction ownership snapshot is introduced.

Copy versus transfer is determined by the resolved RHS type. When a concrete
saved fact is absent from the source AST, mark that input explicitly for the
upper stage rather than invent a runtime scalar condition, blindly defer a known
AST effect, or treat missing information as None. The upper stage consumes saved
successful resources without repeating resolution or entering a callee body.

Write authorization is assigned to a separate Permission pass. Do not add a
RequireWritable ownership mutation for scalar content writes that leave owners
and restitution links unchanged. Ownership still checks active possession,
availability, initialization and restitution. Qualifier metadata remains saved;
the permission pass is separate work and is not implemented by this amendment.

The producer interface and checked primitive batch applier exist; complete
upper-stage resolution and flow integration remain unimplemented. The specific
RHS type/disposition connection is now implemented in the normal assignment
dispatcher: typed lowering consumes the AST request's exact operand IDs and
stores concrete batches per BodyKey/instruction. Applying them uses the shared
primitive consumer and preserves destination/finalization/source-ending order.
Missing batches are errors rather than an unprepared RHS fallback. See
[Stage 89](docs/stages/89-rhs-mutation-completion.md). An explicit
state-only endpoint reuses the shared prepared flow and evolving kernel, checks
callee signatures main-first and validates their bodies at later levels. It
returns validation counts, not physical proof, and stops on missing interface or
loop mappings. It has no callee-body/legacy-validator fallback. This endpoint is
not complete AST-batch integration or normal-driver cutover; see
[Stage 88](docs/stages/88-state-only-ownership.md). Preserve the current
normal validator and its complete proofs until that boundary is verified. See
[Stage 87](docs/stages/87-ast-ownership-mutations.md).

### 3.2 Semantic evolution and physical consumers

The user requested that ownership maintain its state and validated evolution,
without gathering memory-planning information. Preserve guarded state changes,
original operation/invocation coordinates and every return, convergence, cleanup
and cancellation certificate needed for ownership correctness. The final state
alone does not describe temporary acquisitions that have already ended.

Executable operand recipes, entry/update metadata, callback recipes and physical
exit/suspension/capture inventories are derived in the memory stage from that
successful immutable semantic output. Memory owns the consumer views; it neither
mutates the original semantic proof nor reruns ownership transitions. Physical
consumers read those prepared views explicitly. This supersedes earlier
implementation notes assigning these consumer-only calculations to ownership.
See [Stage 84](docs/stages/84-semantic-ownership-boundary.md).

The derived-column recording described historically is superseded by local field
tracking (Stage 85). Current facts and conditional owner stacks remain the sole
state representation. Save committed individual field changes and original
semantic witnesses. Saved typed columns derive requested facts using the same
read equations; they neither replay validation nor rebuild environments. Do not
record a second per-instruction history of active/available/read/predecessor
answers. Preserve exact conditional links, scope exports, ended/consumed bindings,
loop/recursive certificates, native requirements and cleanup/cancellation proofs.
See [Stage 85](docs/stages/85-local-ownership-tracking.md).

## 4. Representation: every scope owns its ownership state

### 4.1 The two maps

The original ownership representation is retained, but is local to each
scope:

```rust
struct ScopeOwnership {
    labels: HashMap<LabelId, AddressId>,
    owners: HashMap<AddressId, OwnerStack>,
}
```

The following is an illustrative analysis frame, not a mandated Rust API:

```rust
struct ScopeFrame {
    scope: ScopeId,
    ownership: ScopeOwnership,
    contract: RestitutionContract,
}

struct PathState {
    scopes: Vec<ScopeFrame>,
}
```

Use the existing parent-scope relationship in Program to identify the
enclosing scope. A stack of active analysis frames can represent the
currently active path through this hierarchy. Do not introduce a second
lexical scope tree.

Each frame owns its maps. There is no global map from addresses to
owner stacks with a separate per-scope inventory.

An empty newly entered scope does not need to copy the entire parent's
state. It may read inherited ownership information through its parent.
A local change creates or updates the authoritative local view for the
affected identity. This local view must include all information needed
to check availability, including inherited partial restrictions.

The original implementation permitted independent clones when forking paths.
That allowance is superseded by the evolving-state amendment in section 9:
ordinary instructions now require one evolving scope ledger, guarded resource
facts and conditional owner stacks. Do not retain complete branch environments
or per-instruction ownership snapshots, including immutable map-root copies.

### 4.2 LabelId

A LabelId identifies a resolved ownership position or binding instance,
not a string name.

- Two bindings named x in distinct scopes are not the same label.
- A temporarily suspended label remains associated with its address.
- A retained/destroyed binding must not become usable because its
  association happens to be visible in an enclosing scope.
- Rebinding must distinguish successive ownership positions where
  required by the existing assignment/shadowing rules.

Use the symbols and resolution information already available in Program.

### 4.3 AddressId

An AddressId is an identity of abstract storage known by the compiler.
It is not a physical pointer, a numerical runtime address, a content
hash, or an identity based on the spelling of a label.

A temporary transfer preserves the tracked region identity across
successive owners. Independent scalar copies and independently created
values establish independent ownership identities.

Canonicalize distinguishable field and index identities. If two
resolved expressions designate the same component, they must refer to
the same logical region.

The address of an outer aggregate and the address of a contained region
are distinct but structurally related.

For allocation sites reached repeatedly, especially in loops, avoid
incorrectly identifying distinct simultaneously live instances. The
concrete abstract identity scheme must be compatible with the existing
control-flow analysis.

### 4.4 OwnerStack

For each address present in a scope's ownership view:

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

These structures are illustrative. Owner records are editable and
contain rich state, not just label names.

A stack is ordered from the oldest suspended owner to the current
owner. The top may perform a complete transfer when its entire region
is available, or a partial transfer of an available component.

The stack is local to the scope. A transfer crossing a scope boundary
can link to a predecessor in an ancestor scope rather than copying all
ancestor owners into the local stack.

### 4.5 Owner-tree: complete structural mirror

Each Owner has a complete tree mirror of its statically identifiable
value structure. The tree tracks availability, not actual runtime data.

```rust
enum Availability {
    Available,
    Partial,
    Transferred,
}

struct OwnershipNode {
    address: AddressId,
    state: Availability,
    children: /* keyed child tree nodes */,
    transfer: /* optional direct ownership/restitution link */,
}
```

The initial implementation must represent all statically known
distinguishable components, even when they are available.

- Available: the entire region is usable, subject to the owner being
  active and all traversed ancestors being accessible.
- Partial: the whole region is not usable, but distinguishable
  available children can be accessed.
- Transferred: no access to the region through this owner is allowed;
  descendants are also unavailable through this owner.

Parent states are updated when a component is transferred or restored.
The validator reads those states instead of recomputing all descendant
availability on every access.

For a runtime-sized or opaque container, the full tree represents its
statically knowable structure, not an enumeration of every runtime
element. Model distinguishable selected elements only where the language
and compiler's evidence allow it. Do not infinitely expand indirect or
recursive object graphs.

#### Declared result resource memberships

A signature may permit an input resource in a result without locating it in a
particular component. The result binding therefore also indexes guarded resource
memberships. Each membership names the existing resource and its logical holder;
its conditional owner stack remains the only source of restitution links. This
index is compiler metadata, not a payload field, physical child, address span or
second obligation record. The source expression's saved identity still resolves
to the original value.

Move memberships with the binding through the common structural operations.
Derive availability from both physical children and member stack tops; a live
member loan pins the carrier. Finalization settles each live member using the
ordinary position finalizer. Preserve guards, bounds, zero-sized identities and
transaction rollback. Alternatives share their decision domain; joint sources
share their group guard, without enumerating scope-state combinations.

The later successful callee proof supplies exact component and construction
paths through its saved invocation bindings. Do not select one same-typed field
or interpret an abstract member as physical coverage. An unresolved link cannot
justify storage reuse, release, relocation or a component escape. Preserve
transported runtime dispositions; a signature-created logical entry is not
evidence that a concrete field is definitively owned. See
[the validated design](docs/design/result-resource-memberships.md).

### 4.6 Stable restitution links

A restitution target identifies the exact predecessor ownership
position, with its scope, owner identity and component identity when
applicable.

It can cross:

- Ownership stack boundaries.
- Structural containment boundaries.
- Scope boundaries.

Use stable identifiers or an equivalent stable representation. Do not
store unprotected indices into a Vec that may subsequently be compacted.

The target must distinguish the actual destination from a conservative
container-level availability mark. For a runtime index, the exact
destination must be preserved through whatever runtime representation
is used; re-evaluating a changed index on restoration is not equivalent.

The compiler records a relationship at the moment it is established.
It must not rediscover it later by scanning names, types or the AST.

## 5. Effective state within nested scopes

### 5.1 Lookup

To validate an access in scope S:

1. Resolve the label to its abstract address using S, then its
   ancestors if needed.
2. Resolve the authoritative ownership stack for that address using
   S, then its ancestors if needed.
3. Check that the requesting owner is the active top of that stack.
4. Check its structural mirror and applicable access restrictions.

The two map lookups are the fundamental resolution mechanism. No
additional global blacklist is necessary.

The closest ownership entry for the address takes precedence over an
ancestor entry. An explicitly unavailable or consumed identity must not
be mistaken for a missing entry and trigger fallback to the ancestor.

If a child scope modifies a component of an inherited aggregate, also
maintain the effective mirror of its ancestor region in the child
scope. Otherwise a lookup of the aggregate could incorrectly fall back
to an unchanged Available state in the parent.

An inherited owner represented in a local view is the same logical
owner, not an extra active owner.

### 5.2 Complete transfer across a boundary

```corbo
let a = Vector::new();

{
    let b := a;
    let c := b;
}
```

At the deepest point:

```text
Scope A
  labels: a -> @1
  owners: @1 -> [a]

Scope B
  labels: b -> @1, c -> @1
  owners: @1 -> [b, c]
  b.restitution_to -> Scope A / a
  c.restitution_to -> Scope B / b
```

The parent representation remains the incoming state while Scope B is
being analyzed. In the effective state of this path, Scope B's local
stack prevails. a and b are unavailable; c is available.

At Scope B exit, restore c to b and b to a, unless an allowed outgoing
transfer changes the path of the obligation. Apply the validated effect
to the parent and remove the child frame.

```text
Scope A
  labels: a -> @1
  owners: @1 -> [a]
  effective state: a available
```

The same process applies to arbitrary scope nesting.

### 5.3 Partial transfer across a boundary

```corbo
let person = Person::new();

{
    let city := person.address.city;
}
```

The child scope's effective ownership view must represent:

```text
person: Partial
  name: Available
  age: Available
  address: Partial
    street: Available
    city: Transferred -> city stack
    zip: Available

@person.address.city -> [city]
city.restitution_to -> exact person.address.city ownership position
```

The current scope cannot access person as a whole or address as a
whole. It can access age and address.street. On restitution, update
the affected node and ancestors. On scope exit, the outgoing effect
restores the appropriate parent state.

Do not create a syntax-specific field validator.

## 6. Common ownership operations

An internal operation vocabulary allows all syntax to use the same
engine. The enum and function names below are illustrative and can be
adapted to existing code.

```text
Create
Access / Mutate
Copy
Transfer
Restore
Retain
Destroy
EnterScope
ExitScope
```

A whole transfer is a Transfer whose selected region is the root.
A partial transfer is a Transfer with a component selector. Both share
the same availability check and transfer machinery.

A scope-boundary resolver may need to relocate owner records or
reconnect restitution links internally. Such bookkeeping is not a
new language operation or rule.

### 6.1 Validation before mutation

Each elementary transition validates its preconditions before committing
its effects:

- Resolve the source and verify active ownership.
- Check availability of the requested region.
- Check any applicable contract restrictions (e.g. read).
- Determine the destination and obligations.
- Apply the update to the local path state.

A failed operation must not leave the analysis state partly updated.

### 6.2 Complete transfer

For a complete transfer, validate that the source is the active owner
and the mirror root is Available.

Establish the new owner at the top of the local stack and preserve the
source as a restitution target for a temporary transfer. Across a scope
boundary, establish a direct link to the predecessor in the enclosing
state if necessary.

### 6.3 Partial transfer

For a partial transfer:

1. Resolve the source owner and the requested structural path.
2. Verify active ownership and availability of that exact region.
3. Mark the source region Transferred.
4. Update its ancestor marks to Partial as appropriate.
5. Establish the recipient owner and a link to the exact source position.

A Partial ancestor does not itself block an available sibling; a
Transferred ancestor blocks access through it.

Element selection saves its evaluated coordinates independently of its source
expression. A distinguishable element or interval marks only that region as
transferred; available disjoint siblings remain usable. A scalar `=` read copies
through the ordinary Copy primitive and creates no continuing source acquisition.
Whole-value operations still require the complete position to be available.

When disjointness cannot be established, reject a competing access/acquisition
until an executable checked-region proof exists. Different selection IDs alone
are never a proof of different runtime indices. Preserve the exact captured
restitution destination; do not reevaluate a mutable index when restoring it.
Capture the selected value identity as well as the root owner/path: replacing a
containing field during operand evaluation cannot silently change the receiver.
Known extents check known coordinates statically; dynamic coordinates require
the saved checked-address operation, including on an abstract empty path.
An enclosing runtime guard may skip the operation; executing an invalid access
must fail before touching payload.

This does not authorize dynamic partial transfers that the current
language specification otherwise prohibits. Apply those restrictions
before performing the operation.

### 6.4 Restore

Restoration is a transition with a known destination, not a search.

- Validate that the restoring owner has the value available in full
  for the region that must be returned.
- Validate the destination, type and outstanding contract.
- Satisfy the obligation and remove/deactivate the restoring owner.
- Reactivate the predecessor or clear the relevant component mark.
- Update parent mirror states and any cross-scope effects.

Restoring one component must not mark the entire aggregate Available
if another component is still outstanding.

Read restitution prunes only new free projection metadata, preserving earlier
receipts and all stored children. Free means every descendant is available and
definitive with no outgoing transfer, including empty intervals. Rebase outgoing
restitution destinations before replacing an ending owner, using the shared
boundary transition; an empty descendant still needs a live target. Scalar
lvalue projection metadata ends after all assignment intermediates finish, not
during the write. Preserve any receipt owned by an enclosing predecessor.
Writes invalidate cached facts for potentially overlapping sibling regions.

When a temporary owner ends, restitution replaces destruction of the
transferred value. Do not call its cleanup merely because the temporary
ownership position disappears.

### 6.5 Retain, destruction and copies

Retain is an explicit contract that the acquired value will not be
restituted to its previous owner. It must not silently erase an existing
obligation that remains due to another owner. In particular, keep the
existing restriction on retain of partial transfers.

A definitively owned value that reaches its end of life must be cleaned
and destroyed. This is the default finalization outcome when there is
no restitution obligation and the possession does not survive the
boundary. Validate that required regions are available before cleanup.

Under the existing Corbo clean contract:

1. Invoke the type's clean implementation (the compiler supplies a
   default no-op implementation when none is provided).
2. The clean invocation temporarily acquires and restitutes its receiver;
   it does not retain or destroy it itself.
3. The compiler then finalizes the contained possessions using their
   ownership relationships: restitute those with an obligation and
   clean/destroy those definitively owned.
4. Release the ending value's storage when its required finalization is
   complete. The storage release strategy belongs to later memory planning.

A temporary acquisition is restituted without calling clean on that
acquired value. A returned or otherwise surviving value must not be
cleaned at this boundary. A consumed or already finalized ownership
position must not trigger a second cleanup.

Use the same ownership finalization machinery for an implicit scope
exit or an explicitly permitted early drop. The resolver prepares
ordered cleanup/restitution actions for code generation; it does not
execute user-defined clean code at compile time.

For implicit scalar copies on assignment or initialization, create an
independent value identity. This includes scalar capture initialization
in a closure descriptor (see section 10.3). Do not treat scalar function
arguments or returns as implicit copies: they obey the same
transfer/restitution contracts as other arguments and returned values.

Explicit clone and smart-pointer operations obey their existing
language specifications. Do not model multiple handles as independent
active owners of the same access-controlled underlying value. Runtime
smart-pointer acquisition checks are a separate mechanism where required.

### 6.5.1 Initialization completion

Dedicated constructors reserve an implicit self position using the complete saved
semantic shape, then use ordinary assignments and acquisitions to initialize its
components. `CompleteInitialization` is a shared structural operation: it verifies
all required components and availability, completes known empty aggregates, rejects
uninitialized primitive leaves, ended positions and uninitialized opaque storage, and preserves every
existing ownership identity and restitution link. Its state/identity changes are
transactional. Successful constructor exits carry the completed self through the
ordinary boundary resolver. The validator does not maintain constructor-specific
ownership rules. `BeginInitialization` starts an explicit phase on active,
uninitialized, definitively owned whole storage. Whole-value publication is
forbidden until completion; field initialization does not itself close the phase.
The phase cannot reopen completed storage or clear an input read restriction.
Completion closes it transactionally, and flow convergence includes it.
Existing parameter and send contracts remain applicable. See
[Stage 40](docs/stages/40-constructors.md).

### 6.5.2 Intrinsic type read

Completed `struct`/`enum` instances declared `: read` are transitively read through
stored components, nested calls and cleanup. `: read !send` combines independent
properties. The type table saves each qualifier's declaration/source identity.
The engine combines that property with existing inherited/value read at every
ancestor; only an active initialization phase postpones its own region's intrinsic
restriction. It does not override completed child values or external read inputs.
Acquisition and wrapper extraction preserve effective read. Scalar copies remain
independent; ordinary transport, restitution and binding replacement preserve
the established ownership semantics. Clean has no extra mutation privilege.
Unfinished storage finalizes initialized components without invoking clean on an
unpublished enclosing value. See [Stage 41](docs/stages/41-type-read.md).

### 6.6 Constants: immutable values and explicit materialization

**Implemented policy — provisional, to be challenged.** The decisions in this
section remain open to revision. A constant is an immutable value, not
a runtime variable or an ownership position. Its saved origin identifies that
value: a declaration symbol (with its concrete generic owner when specialized),
or a compiler type-layout query for SIZE/ALIGN.
Neither establishes a LabelId, AddressId or OwnerStack.
Physical placement of constant data belongs to backend storage planning.

A constant is permanently read-only. Direct read access does not acquire it,
mask it, create a receiver owner or establish a restitution obligation. Multiple
reads can coexist without creating multiple owners. This is a distinct source
mode; ordinary `read` acquisitions keep their existing exclusive ownership and
restitution behavior.

The representation must preserve the difference between a constant value and
an owned runtime region, including across calls and returns. Conceptually:

```rust
enum Operand {
    Constant(ConstantValue), // { origin: Symbol | SpecializedSymbol | TypeLayout, ty }
    Owned(Region),
}
```

Use the common primitive model:

- `Read(operand)` reads a constant value or an accessible owned region. A
  constant source is never writable, retained, restituted or destroyed by a
  consumer. Its read-only origin must survive parameter/result forwarding.
- `Materialize(constant, destination)` constructs an independent owned value
  from constant data. Only its destination receives a fresh ownership identity;
  there is no ownership address to copy from on the constant side. Supported
  materialization must actually create an independent value and must not
  duplicate owning resource handles blindly.
- Initialization and assignment of owned values continue through the existing
  ownership primitives. A raw static `str` constant cannot directly initialize
  or replace a variable. An explicit string constructor can read the constant,
  materialize an independent string, and return an ordinary owned result.

For example, `text.contains(TEXT)` can read the constant; `let x = TEXT` and
`existing = TEXT` are forbidden for static `str`. `String::from(TEXT)` is an
illustrative explicit materialization API, not an already supplied library API.
If `identity(TEXT)` returns the same constant operand, assigning that result
directly remains forbidden. A call must not erase the origin to bypass this rule.

This does not make ordinary runtime `str` variables copyable, generate clone
implementations, or change scalar argument/return acquisition contracts. It does
not expand the grammar's allowed constant types or settle extra materialization
syntax for scalar constants. The implementation uses existing scalar `=` copying
to materialize scalar constants; `:=` still rejects them because they have no
restitution origin. This policy is included in the decisions to be challenged.
Constant evaluation, dependency validity and cycles remain separate from
ownership access semantics. They are implemented after numeric layout publication
in [Stage 51](docs/stages/51-constant-evaluation.md); evaluation does not change
this provisional ownership policy. Returning a scalar constant produces a new
owned scalar value using the existing Materialize operation. The constant has
no ownership address or restitution target; only the result obtains fresh
storage. Ordinary owned scalar parameters still retain their temporary return
obligations: this clarification is not an implicit copy of every returned scalar.
Non-scalar constant duplication is not selected by this rule. The broader
constant policy remains provisional and to be challenged.
Specialized immutable origins retain their
concrete owner through the same shared forwarding/materialization operations.

### 6.7 Assignment effects and position initialization

The assignment amendment distinguishes = (scalar copy or definitive transfer)
from := (temporary acquisition). Function/capture/constructor contracts retain
their established behavior. Explicit := applies to scalars as well as composites.

An assignment destination has explicit lifetime/initialization state. Initialized,
uninitialized, partially initialized, suspended and ended/inaccessible positions
are distinct. Only accessible, eligible, wholly uninitialized positions accept
:=. Unknown, consumed, suspended or partially constructed positions cannot be
inferred to be empty. This check is common to bindings, fields and indexed slots.

[CORE-07](RULES_REVISION.md) requires definitive ownership at every struct
field installation, including initialization and replacement. Validate the
effective destination and the incoming value's obligations with the shared
ownership primitives. Reject a field that would owe restitution to an external
owner, including through a returned acquisition. A temporary acquisition
from a field leaves the receiver responsible for restoring it to that field.
Check the selected owner stack of the incoming position, its present children
and any resources carried by a call result under the same guards. Reject any
outstanding predecessor before starting replacement cleanup. On restitution
to a field, check the contents being restored. Popping the receiving label
settles its own obligation to that field. See [Stage 92](docs/stages/92-definitive-fields.md).

Reserve the destination position explicitly before initialization. An initialized
destination can receive = subject to replacement requirements: restitute or
clean/destroy its previous possession through the common finalizer, then install
the new value. When replacing a partially constructed aggregate, settle its
already initialized components before releasing its uninitialized outer position.
Never lose component obligations by treating an incomplete aggregate as empty.

Temporary assignment requires a valid existing restitution origin. Fresh owned
expression results are rejected, without inventing a hidden source owner. A
produced acquisition can be followed through its recorded links to an existing
position. A = binding initialized from a returned acquisition preserves that
result's existing obligation. An owned returned object also preserves all
contained loans. Neither case authorizes erasing a debt by retaining a named
already acquired position or a non-copy partial source.

An acquired indexing result designates its recorded predecessor position. Use
that exact saved position for replacement; an index is never reevaluated. A
fresh computed result supplies no assignment position. Retain the selected view
through the atomic replacement transaction, then prune it only when its
relationships permit.

This amendment is integrated by the shared assignment operations documented in
[Stage 36](docs/stages/36-assignment-operators.md).

### 6.8 Unsized sequence storage

`[T]` is a non-copy sequence with runtime initialized extent, separate from its
fixed-capacity backing reservation. ShapeTable saves the element type without
enumerating runtime contents. InitializeSequence is a shared transactional
operation on eligible uninitialized storage and records known empty extent.
BeginInitialization composes it for direct sequence fields; other fields keep
their ordinary requirements. Unknown incoming contents are not inferred empty.
Initialized extent travels with the existing ownership mirror and participates
in canonical state comparison.

Generated finalizers depend on the element's saved finalization contract.
FinalizeElements applies the ordinary possession/restitution and clean/destruction
rules to initialized runtime contents before descriptor destruction; unused
capacity contains no values to finalize. Element cleanup read restrictions and
mutation effects remain part of the shared contract. Ending a temporary sequence
acquisition restores it without finalizing its contents. No AST-specific array
ownership validator or per-element allocator is introduced. Capacity selection
and whole-region reservation/release belong to memory planning. See
[Stage 46](docs/stages/46-sequence-regions.md) for supported operations and limits.

The approved read-only queries are `len(self: read) usize` and
`capacity(self: read) usize`. Length is the initialized element count; capacity
is the authorized backing extent divided by the saved cell stride. Original
owners use their creation-time growth grant. Derived ranges expose only their
narrowed initialized extent, including zero for empty ranges. These calls use
ordinary read acquisition/restitution and create independent scalar results;
there is no metadata privilege to acquire a partially unavailable whole value.
They do not construct items, grow storage or grant access to spare capacity.

The source contract for append is validated as `push(self, item: retain T)`.
The receiver is temporarily acquired; the item is definitively acquired without
restitution to its former owner. This does not erase restitution obligations
stored inside the item. Append must preserve those relationships until the
stored item is finalized or transferred under an independently supported
operation. The existing fixed-capacity, checked-initialization and stable-address
requirements still apply. This approves the append contract, not element
extraction or an implicit relocation.

Cell initialization follows the existing scalar initialization rule: after
ordinary retain acquisition of the argument, a scalar is copied with the shared
Copy primitive into a fresh stored identity and the retained input is finalized.
This does not make ordinary arguments or returns implicit copies; a named
argument consumed by retain remains unavailable. No user type receives an
automatic clone. A composite keeps its existing tree and contained obligations.

The shared AppendSequence primitive attaches the initialized item tree as an
ordinary sequence child. SequenceContents records insertion
order and the preceding incoming extent; StoredElement records an insertion
instance and its child selector, without duplicating the child's possessions.
Known element indices use Component::Index; unknown indices use a distinct
Component::Element selection that cannot be pruned as a temporary view. Ordinary
transfers, scope overlays, boundary rebasing and obligation walks preserve these
children. Canonical state comparison includes the insertion records.

Source append selection and typed lowering now use saved primitive call records
and FlowInstruction::AppendSequence through the normal pipeline. Parametric
incoming-prefix finalization and finite repeated-insertion summaries remain
pending. Finite tracked append/index execution consumes saved placement and
cell-layout witnesses; see [Stage 75](docs/stages/75-sequence-execution.md). A known-empty sequence whose
contents are all tracked finalizes its children with the common finalizer and
does not run a second whole-sequence callback. An unrepresented incoming prefix
must fail explicitly rather than double-finalize or discard its contents.
See [Stage 71](docs/stages/71-stored-sequence-items.md) and STD-002 through STD-005 in
[the issue ledger](docs/ISSUES.md).

### 6.9 Saved scalar computation

`FlowInstruction::Compute` retains a typed scalar operator, prepared operands,
operand types and a result shape. Operands are existing places or compiler-known
bits. It validates reads through the common Access operation and creates one
independent result through Create. It never acquires or mutates an operand,
inherits its read restriction, or copies its restitution links. Reject non-scalar
shapes and mismatched operand types. Actual arithmetic and checked overflow are
executed by the backend from this saved instruction; ownership exploration does
not presume a numeric result to prune paths.

Syntax lowering composes this with existing Copy, Write, Finalize and scope
operations. Integer range loops snapshot their lower and upper bounds in source
order, compare the cursor with the copied bound and advance the cursor. Each
iteration receives an independent scalar copy. An inclusive range exits before
incrementing its final item, including at the integer maximum. Hidden cursor and
bound locals spanning suspension are recorded in the existing future inventory.
There is no range-specific ownership validator.

Scope-unwind witnesses retain their original CFG block in TraceStep::Unwind.
Contract replay preserves that coordinate; memory planning must not reinterpret a
witness ordinal or manufacture an AST instruction for an implicit scope exit.

### 6.10 Unchecked native access boundaries

Native blocks and addrof/valueof operations occur only under unchecked.
`addrof(value)` acquires the position temporarily and masks its original
owner immediately. `Address<T>` is intrinsically scoped, immutable and
transferred by ownership. A second acquisition of an overlapping position
fails until restitution. A directly initialized address field keeps the
constructor parameter's acquisition. The binding itself is definitive
under CORE-07. The target stays in its original storage. See [HANDLE.md](HANDLE.md)
for whole-receiver masking and nested restitution.
C++ exposes addresses as constant pointer inputs. The target retains its
own access restrictions.

Opaque content effects use the shared access operations, invalidate stale scalar
facts and conservatively publish mutable input effects. They do not reconstruct
initialization, transfers or restitution by interpreting native text. The author
of unchecked code is responsible for preserving those contracts; native code can
cause undefined behavior. valueof uses the actual address at execution and must
not assume that a native-modified address still has its former target.

Std/runtime implementations remain in visible std sources. Automatically generated
state machines, finalization and ABI glue remain compiler work. See
[Stage 65](docs/stages/65-native-blocks.md) for APIs, implementation boundaries and
primitive/source-driven tests. The constant policy remains provisional.

## 7. Restitution contracts

### 7.1 Build the contract at the point of acquisition

A temporary acquisition establishes an obligation. The information
required for its resolution is known when the transfer occurs.

Record the source ownership position, recipient, affected region, and
required valid destination. A contract also identifies any restrictions
already imposed by language semantics, such as read or retain.

Illustrative representation:

```rust
struct RestitutionObligation {
    id: ObligationId,
    source: OwnershipPosition,
    holder: OwnerId,
    region: AddressId,
    target: RestitutionTarget,
}

struct RestitutionContract {
    obligations: /* keyed obligations and applicable contract effects */,
}
```

Use one authoritative representation for each obligation. An owner
link may reference the obligation or the target directly; do not
maintain multiple independent versions that can disagree.

The contract belongs to the scope/path state. An obligation inherited
from an enclosing scope may be identified locally without being
duplicated as a new independent debt.

When ownership is transferred again, the original underlying
obligation must remain accounted for, even if intermediate restitution
links are introduced.

### 7.2 Local versus external ownership

At scope exit classify possessions by their actual ownership relation,
not by the spelling of the variable, whether the variable is a
parameter, or the syntax of its initializer.

Use a single finalization decision for each live possession:

```text
Does the possession legitimately survive the boundary?
  yes -> carry it forward with all required obligations
  no  -> does it owe restitution?
           yes -> restore; reject if this cannot be satisfied
           no  -> clean and destroy the definitively owned value
```

Already consumed/suspended ownership records are not additional
independently owned values. Resolve their links/effects without
duplicating destruction. Apply the decision recursively to contained
possessions when their owning aggregate is finalized.

| Relation | Required treatment |
| --- | --- |
| Local definitive possession, not carried out | Clean and destroy. |
| Temporary possession ending here | Restore to its valid destination. |
| Local definitive possession carried in a return | Transfer definitively according to the existing return rule. |
| Temporary possession carried in a return | Preserve the obligation when this is permitted by the contract and destination remains valid. |
| Transferred or retained-away position | Do not destroy the value a second time; preserve the unavailable/dead effect. |

For a returned value, inspect its complete structural mirror and the
ownership links of its components. A tuple may carry external acquisitions.
Every struct field must satisfy CORE-07 independently of the return contract.

The existing return rule applies to definitively owned local values
contained in the return. It does not implicitly retain temporary or
partial acquisitions. Do not invent a special return rule to force
an otherwise invalid escape to pass.

### 7.3 Obligations that survive a scope

A return can carry a temporary acquisition when the existing language
contract allows it. Intermediate local ownership positions may expire
while the active possession survives.

In that situation:

- Preserve the original live external destination.
- Remove or bypass expired intermediates without satisfying an
  obligation prematurely.
- Relocate the active owner and relevant links to the receiving
  context.
- Preserve the suspended state of the original source until actual
  restitution.
- Reject an escape that leaves an outstanding obligation without a
  valid destination. Do not silently drop a restitution link.

Use the established relationships to determine what has to survive.
Do not infer that every returned value is a permanent transfer.

### 7.4 A result that carries an acquisition

```corbo
fn wrap(value: str) (str, i64)
#(return: value) {
    return (value, 1);
}
```

The tuple carries the acquisition of the caller's value. Until the tuple
restitutes it, the caller cannot use the original label. Returning the tuple
preserves the original destination. Storing that tuple in a struct field
while the obligation is outstanding violates CORE-07.

An iterator implemented as a struct cannot use a temporarily acquired
collection as a stored field. Its representation remains open.

## 8. Scope lifecycle and exit-state processing

### 8.1 Enter scope

For a given incoming path state:

1. Identify the semantic scope and parent through Program.
2. Push its analysis frame with local maps.
3. Establish the entry contract and inherited context.
4. Process its instructions using the common transition engine.

Local maps receive authoritative views of affected inherited regions
as necessary. The parent context persists for resolution.

### 8.2 Build exit states

Control-flow analysis is responsible for constructing reachable
possible exits from the current scope.

Each candidate exit state contains, directly or by stable reference:

- The path-specific local scope ownership state.
- The effective enclosing context for that path.
- The outstanding obligations and contractual effects.
- Any value or ownership relationships that are carried out.
- The successor/receiver to which the valid exit effect is applied.

Control flow may attach source positions and exit kinds for diagnostics
and routing. The restitution validator must not select different
ownership rules based on the exit kind.

A normal block exit, return, break, continue, or propagation operator
can require ending one or more scopes. The control-flow builder
determines which scopes actually end. The scope resolver operates on
one ending scope at a time, innermost first.

### 8.3 Resolve one exit

Run the same resolver for every reachable exit state.

The resolver works on a candidate state, not by immediately mutating
the shared Program.

1. Determine the possessions and obligations that must survive this
   boundary, including those contained in the outgoing value.
2. Verify their permitted destinations and preserve the required links.
3. Resolve ending local ownership positions in dependency-compatible
   order: restitute temporary possessions, clean/destroy definitive
   local values, and account for previously consumed positions.
4. Check that every due obligation is satisfied or has an explicitly
   permitted, valid continuation.
5. Check that no remaining link points into a destroyed scope/frame.
6. Build the resulting parent/receiver state and any cleanup or
   restitution actions.
7. Verify finalization completeness: every ending definitive possession
   is scheduled for cleanup/destruction exactly once; every ending
   temporary possession is scheduled for required restitution; no active
   surviving possession is scheduled for finalization.
8. Only on success, emit the outgoing state and discard the ending
   scope frame from that path.

The ordering in step 3 must respect dependencies: a parent owner
cannot be destroyed before a required component is restored, and an
intermediate temporary owner cannot be restored before it receives
the value it must forward. A deterministic simple ordering or
dependency traversal is acceptable. Reject an unresolvable exit,
rather than looping indefinitely or losing an obligation.

A surviving value must not be cleaned as an ending local value. A
temporarily acquired value must be restituted rather than destroyed.
Cleanup, destruction and restitution are resolved together, using the
same dependency information and scope-exit processing. Emit a single
ordered finalization effect for the boundary; later code generation
consumes it rather than deciding ownership again.

### 8.4 Validate every exit

```rust
// Conceptual pseudocode.
fn validate_scope(scope: ScopeId, exits: Vec<ExitState>)
    -> Result<Vec<OutgoingState>, OwnershipError>
{
    let mut outgoing = Vec::new();

    for exit in exits {
        outgoing.push(resolve_and_validate_exit(scope, exit)?);
    }

    Ok(outgoing)
}
```

resolve_and_validate_exit is the single implementation of scope
boundary validation. It is not a dispatcher to specialized return,
break, or loop restitution validators.

The scope is valid only when **all reachable candidate exit states
pass**. An analysis that has not accounted for a possible path must
not report success by treating the omitted path as unreachable.

A genuinely unreachable exit need not be checked. A scope with no
reachable exit produces no outgoing states; this does not excuse
invalid accesses on reachable instructions inside that scope.

## 9. Control-flow integration

Control flow builds possible states; ownership checks those states.

Use path-specific ownership state at instructions and at scope exits.
A simple initial implementation may preserve separate distinct states.
Equivalent states may be deduplicated without changing their meaning.

For a condition that cannot be decided statically, analyze both
reachable successors. For a statically established condition, only
its reachable successor contributes.

At a join, an access is valid only if admissible on every reachable
incoming state. Do not union available owners in a way that turns
a possibly suspended label into an available one. Preserve correlated
ownership and restitution relationships, especially when different
paths carry different destinations.

Example, assuming consume has a retain contract:

```corbo
let data = Vector::new();

if condition {
    consume(data);
}

use(data);
```

Two reachable states reach use(data):

- data was retained away and is unavailable.
- data is still available.

The access is rejected by the ordinary availability check across
the incoming states; no special conditional rule is needed.

For loops, every reachable iteration/back edge and exit must be
represented soundly. Use the existing control-flow machinery where
available. A fixpoint or equivalent sound representation is needed
for unbounded iterations; do not simply analyze the first iteration
and assume the state is stable. If the current implementation cannot
prove a case, report that limitation rather than accepting it without
proof.

The ownership engine does not evaluate conditions itself or decide
which scopes break/continue/return exits. That is control flow's job.

Scalar pattern equality retains an explicit TestEqual edge with its source and
immutable typed operand identity. Ownership explores both successors through
the existing access/boundary machinery; the backend consumes the saved numeric
or character value to execute the predicate. Sum finalization composes the
existing alternative-restriction primitive with transactional outcome exploration
before invoking payload cleanup. Temporary whole sums restore without payload
destruction. Code generation carries incoming definitive/temporary dispositions
parametrically so a symbolic input shape never authorizes cleaning a caller's
temporary payload. This adds evidence transport, not another ownership rule.
See [Stage 57](docs/stages/57-enum-backend.md).

### Shared proof event histories

TraceStep and Action histories use immutable append-only ProofLog entries. A clone
shares its existing prefix without cloning payloads; append creates one new entry.
Chronological reads retain every event, source coordinate and nested-call witness.
Clearing/releasing unique predecessor chains is iterative. Indexed proof-step and
action vectors retain their existing witness identities.

The approved compact representation separates CurrentOwnership/PositionFacts,
AccessEffects and EffectWitness. Declaration/origin/type information remains in
its existing saved resources; initialization is a current state. Acquire followed
by restore leaves no outstanding debt, while write effects and acquisition
prerequisites remain. OwnershipCheckpoint stores directly readable current facts
and summarized effects without cumulative event histories. Scope maps, owner
stacks, PositionFacts and unchanged subtrees use immutable copy-on-write sharing;
primitive edits and rollback preserve predecessor and sibling snapshots.

LifetimeEvidence retains indexed source/CFG rows, convergence correspondences,
all construction/return witnesses and suspension/destruction outcomes. Each row
saves its ProofOperation directly. Its selected callee requirement witness remains
separate even when several constructions yield one canonical caller outcome.
Currently opened capture descriptors are current dependencies: the matching call
removes its entry; memory planning reads the mapping rather than scanning history.
Effect contracts save symbolic postconditions and ordered requirement paths;
applying them still uses the shared engine against actual caller restrictions.
Net-zero ownership is not proof of no input requirements or observable effects.
No later pass reconstructs ownership by replaying a history. Analysis budgets,
branch correlations, storage generations and required finalization remain intact.
See [Stage 78](docs/stages/78-compact-ownership-evidence.md).

### Shared conditional acquisitions

Current facts may use `CanBe<T>` with shared conditional acquisition relationships.
All columns of one state use the same decision domain. Equal branches reduce;
`CanBe(Available, Transferred)` remains mixed. A holder's conditional predecessor
retains its exact storage/owner/activation/path target; source availability is
derived from those acquisitions, not an independently chosen set of origins.
Two independent choices retain all four correlated outcomes without four deep
copies of the common facts. Ending one acquisition restores only its selected
source and preserves unrelated choices, effects and lifetime evidence.

A primitive must pass for every reachable incoming case under the established
condition. One failed case rejects the transition transactionally, including fresh
identity rollback. Conditions cannot be borrowed from an unrelated decision
domain or retained after the relevant value changes. Boolean scalar copies keep
value-equality evidence without sharing ownership or storage; writes detach the
changed copy and unknown effects invalidate facts conservatively. Source boolean
branches save explicit RestrictBoolean primitives for contract replay.

The current implementation shares facts but still checks exact cases through the
common engine. All canonical case visits count against the existing state guard;
packet grouping does not raise the budget or establish scalability. Saved concrete
rows and shared conditional proofs retain complete construction/return, cleanup,
suspension and convergence evidence. Later consumers do not reconstruct ownership.
See [Stage 79](docs/stages/79-conditional-ownership.md).

### Evolving scope state amendment

The user validated replacing the pointwise implementation with one evolving
working state. Current facts and conditional owner stacks update in place under
saved guards. Binding records contain the variables encountered so far, including
explicit ended/consumed records where needed; absence does not confer eligibility
for initialization. The selected owner-stack top determines masking. A temporary
end exposes its valid predecessor; permanent consumption cannot reactivate one.
All exact structural/bounded regions and inherited contracts remain represented.

Introduce guard choices at their saved predicate/value identities. Check and
update shared decision/stack nodes directly, without indexing or reconstructing
complete combinations. Child-scope entry may save its parent's entry context and
continuation. Resume with validated surviving changes, not a wholesale restoration
of the old parent. Ordinary instructions retain no whole before/after state or
fact-map snapshots. Atomic primitive rollback journals only touched edits.

Effects and complete proofs remain separate. Save resolved guarded facts needed
by later consumers, including all construction/return alternatives, exact scope,
activation and invocation provenance, cleanup/restitution order, convergence
correspondences and suspension destruction witnesses. Later memory/backend passes
consume these outputs directly; they never replay ownership analysis or expand
combinations to reconstruct eliminated snapshots. This amendment supersedes the
older clone/snapshot/pointwise implementation choices, not the language rules.
Scope settlement drives the same resumable finalizer over guarded position
relationships. Determine dependencies from selected stack members, including
zero-byte loans; do not retry cleanup by cloning an instruction's input. A
nonreturning clean produces no exit on that guard: do not destroy its still-live
value or claim restitution. Carried results acquire their existing parent-owned
receiving positions before the child activation ends, preserving storage.

Saved boolean/tag decisions belong to observed values. Scalar copies retain
value correlations without sharing ownership; mutation updates the affected
value version. Ordered tag tests partition one sum value, not combinations of
scope states. Publish complete effect/lifetime witnesses from committed resource
changes. Dirty keys contain no previous environment and may not be drained before
the enclosing primitive commits. Scope and instruction coordinates remain saved
provenance rather than requests to rebuild earlier analysis.

Flow slots distinguish owned labels, immutable constant values and vacancies.
Constants do not acquire fictitious ownership addresses. Explicit materialization
keeps its saved constant origin and follows the provisional policy in section
6.6 (**to be challenged**). Preserve call-local slot/token namespaces and guarded
lexical result propagation. Before index evaluation, freeze the selected receiver's
region, logical position and actual storage as one evaluated operand. Consume it
only on the selected guard after verifying those identities; this is not a scope
snapshot or an additional possession.

See [Stage 80](docs/stages/80-evolving-scope-state.md). The normal-flow cutover
and final integrated measurement remain implementation work.

The saved instruction adapter must retain independent source/destination fields,
not tuples of ownership alternatives. Ending membership includes a guard per
OwnerId; a holder ending on one branch is still a survivor on another. A masked
slot remains a valid source of ending identities. Awaiting cleanup retains only
its effect cursor and operands; the actual saved clean body must run before
resumption. A partial scope settlement retains its outstanding child guard and
reports the parent continuation separately.

Constant descriptor fields are immutable operands separate from owned children,
without invented addresses or restitution origins. Conditional owned/constant
captures preserve that distinction through composition, transport and extraction.
The constant policy remains provisional and to be challenged.

Callable entry consumes saved parameter schemas and uses real symbolic caller
shadows for local body analysis. Actual call application receives pre-evaluated
arguments, isolates callee slots and preserves existing acquisition links. Return
uses the same carry/settlement operation with an explicit caller receiving label;
it does not copy payloads, rebuild a caller environment or export callee SlotIds.
Validated rehome makes a newly named receiving binding part of its destination
activation. Its temporary rollback journals both touched binding records.

A real suspension may retain one complete running context for cancellation
analysis, the approved exception to ordinary snapshot removal. Narrow that proof
context's scope-entry guards to the suspension's actual reach. Cancellation and
normal resumption share append-only identity/predicate arenas; restore running
ledgers and current value versions afterwards, including on validation failure.
Keep cancellation effects/exits in their own saved proof context. No ordinary
instruction, branch, cleanup alternative or convergence query may use that full
context-copy operation.

Control-frontier items contain activation, cursor/exit continuation and guard,
never ownership maps. Guards join at common cursors; parked parent work waits for
its own activation. Scheduling order alone does not establish a cyclic fixed
point and must not discard a previously visited backedge. Saved consumer columns
retain each resource's guards and explicit end updates. Immutable guard queries
read published predicate equations and never rerun validation or expand worlds.

## 10. Function contracts and local analysis

**Level scheduling correction.** Begin at main and check one complete frontier
through callee contracts, collecting those callees without entering their CFGs.
Only after the frontier finishes are their bodies checked in the next level.
This replaces the earlier dependency-first per-callable order. A caller may use
an unverified contract as an explicit private proof hypothesis; the program cannot
publish until every later body, call dependency, recursive certificate and
finalizer discharges. Deduplicate BodyKeys without dropping invocation witnesses.
The strict level draft and contract-created state entries are tested. Finite
constructors, variants and fresh scalar/aggregate results reuse common creation
and initialization primitives with fresh invocation identities and exact carried
obligations. Production cutover remains blocked on general guarded output and
loop-proof composition, not on permission to create new entries. Do not use a hidden graph fallback or a
fabricated result to make the level pass succeed. See
[Stage 82](docs/stages/82-callable-levels.md).

**Approved state-function separation.** Each concrete callable describes a
required input state and an output mapping over formal parameter/capture/result
positions. At a call, substitute actual caller positions, check requirements and
apply that mapping through the shared primitives; do not recursively validate
the called body. Local body conformance and its complete proof remain separate.
Retain prefix effects even when the final state restores an input. Preserve
conditional predecessor relationships, construction/lifetime evidence and
nonreturning behavior. Independent ready bodies may be checked separately;
recursive groups require discharged contract assumptions before publication.
The interim production implementation uses dependency-first scheduling and
initial empty-body/direct-parameter-return state functions; this does not implement
the level ordering above. Qualified calls use the shared boundary primitives without
walking the called CFG, retaining complete local proofs and original invocation
witnesses. The user selected simple ownership mappings first; symbolic length/bounds
expressions are deferred. Other bodies retain complete graph application, so the
general separation remains incomplete. See [Stage 81](docs/stages/81-callable-state-functions.md).

Validate a function body against its own contract using symbolic
parameter ownership origins. Function calls elsewhere must rely on
the validated contract and its ownership effects rather than
reanalysing the entire function body for each call.

A call contract must provide sufficient information for the caller
to determine, for each reachable result/effect:

- Which argument regions are acquired.
- Which restrictions apply to their use.
- Which are restored when the call completes.
- Which are retained definitively.
- Which permitted obligations survive in a returned value and how
  they correspond to input ownership positions.

Use existing function contract syntax and semantics. Where ownership
effects needed by the validator are not yet represented in Program,
add internal metadata derived from the existing rules. Do not silently
change the user-facing function contract model.

Recursive or unresolved contract effects require sound handling.
If this is not yet possible with the existing analysis, raise an
explicit implementation gap rather than assuming an unknown effect
is harmless.

### 10.0 Provisional declared return relationships

[RETURN_CONTRACTS.md](RETURN_CONTRACTS.md) records the approved provisional
`#(return: ...)` suffix. Its inputs describe identity/containment relationships
available to callers from the interface. An omitted annotation describes an
independent result. Body analysis verifies the declaration; it does not infer a
richer public contract as a substitute for the annotation.

This definition-level contract may conservatively permit more paths than the
body actually uses. Validate actual returns against the permitted alternatives;
do not require all alternatives to occur. `a | b` is complete without specifying
which flag chooses either source. Conditional `when` clauses have been removed:
return annotations contain source paths and grouping only. A known input Boolean
does not identify the selected source from this declaration. Caller checks retain
all permitted possibilities: while the result lives, neither potentially masked input can be
accessed unconditionally. This conservative policy encourages clear ownership
flows. It does not assert both inputs are simultaneously acquired at runtime.

Save resolved formal positions, qualifier contracts and return relationships in
the semantic signature/callable/call resources. Check each reachable return using
the successful common primitive proof, including both actual storage identities
and outstanding restitution predecessors. A replacement can change storage while
keeping a debt; a settled debt is no longer an input relationship. Preserve joint
guards and the exact conformance/body-proof link. Queries must not reexecute a
body, enumerate worlds or reconstruct current state from history.

Independent paths are permitted under explicit annotations. A non-independent
path must satisfy the complete declared alternative: `(a,b)` requires both,
while `a | b` permits either. Exact input field paths are approved, including
nested paths, alternatives and groups. Preserve resolved field symbols alongside
formal positions. A descendant cannot establish whole-parent identity; a parent
cannot masquerade as only a permitted field. A `partial` source instead requires a proper
descendant. A scoped unique key narrows the sequence selection only after
a structural body check. Freeze each evaluated key at the call and use
the same active positions, selection guards and restitution stacks as
direct indexing. Require proof of disjointness for every simultaneous
acquisition. Restore availability only when that acquisition ends.
The specification remains
provisional as new cases arise. See [Stage 83](docs/stages/83-return-annotations.md).

### 10.1 Argument evaluation and acquisition

Evaluate arguments from left to right. Immediately after evaluating
each argument expression, acquire its resulting value according to
the call contract before evaluating the next argument. Do not first
evaluate every argument and then acquire their values as a separate
phase. Begin executing the callee only after every argument evaluation
and acquisition has succeeded.

Earlier acquisitions remain effective while later arguments are
evaluated and during the call, until restitution or a permitted
outgoing transfer. Every later access must therefore respect the
availability and restrictions established by earlier arguments.

For a composite `a`, this is invalid:

```corbo
f(a, inspect(a));
```

The first argument acquires and masks `a` before `inspect(a)` is
evaluated. Explicit sequencing can perform the inspection first:

```corbo
let info = inspect(a);
f(a, info);
```

Here `inspect` returns a scalar or an independent value. Its temporary
acquisition of `a` has been restored by the end of the initialization;
when the result is a scalar, initialization copies it and restores any
temporary acquisition carried by that result. A result that still
holds an acquisition of `a` would not make this sequencing valid.

Lower this ordering into the common ownership transitions. Do not
introduce an independent argument-specific ownership validator.

### 10.2 Propagation of effective read restrictions

`read` propagates through temporary acquisitions, nested calls and
captured acquisitions. A nested call cannot grant write access to a
region acquired read-only, including its descendants.

An unannotated helper may receive an effectively read-only argument
when its validated ownership/effect summary proves that it does not
modify the acquired region. For example, an `outer` function with a
`read` parameter may pass that parameter to an unannotated `inspect`
helper whose validated effects are read-only. The helper does not
have to repeat the `read` annotation merely to preserve this effective
restriction.

Instantiate the helper's validated effects against the actual argument
ownership positions. Reject the call if any reachable effect, including
an effect through a nested call, may modify the acquired region or its
descendants through that acquisition. Do not reanalyse the helper's
AST at each call site. Unknown or unresolved effects are not proof of
read-only behavior; report an explicit implementation gap if the
analysis cannot establish compatibility.

An independent scalar copy is a new value, not a continuation of the
source acquisition. Do not propagate the source's effective `read`
restriction onto that independent value. These call-site rules do not
change the exact `read`/`retain` contract matching required for feature
signature compatibility.

#### Shared scalar-prefix coverage

After successful body validation, a synchronous acyclic scalar-only primitive
graph can publish ScalarPrefixCoverage on its EffectContract. All inputs and
constructed values must be builtin scalars, every reachable path must return,
no input may be written, and each result must be independent definitive storage.
Exclude calls, captures, native/address effects, suspension, aggregate/sequence
operations, borrowed/retained-input returns and provisional constant operands.
Inputs may be constant operands at a real call. Input reads/copies are value
operations; a temporary assignment or source-position check is not covered merely
because an owned symbolic prototype passed. Exclude such position-dependent
input operations. Internal moves/acquisitions may use only local scalar slots
established by fresh/copy initialization, preserving their owned positions.
A missing fact retains ordinary analysis; it never assumes an unknown effect safe.

Entry acquisitions cover this class's read-only scalar prefixes. Omit their
redundant separate replay. Preserve exact invocation operands, caller read/write
requirements and every complete returning/construction witness. Callers outside
the class keep ordinary analysis; no result-identity join is introduced. This does not
change argument acquisition, scalar return semantics, arithmetic checks or
result placement. Body validation and ordinary argument checks still run.
See [Stage 76](docs/stages/76-scalar-prefix-coverage.md) for proof boundaries,
complete-witness preservation and tests.

### 10.3 Closure initialization and captured ownership

A closure is a descriptor containing its captured values. Creating the
closure initializes those capture fields and establishes their
ownership at that moment, before any invocation:

- By default, a composite capture is temporarily acquired at closure creation.
  Mask its previous owner immediately and preserve its actual origin,
  restitution destination and effective restrictions, including `read`.
- A scalar capture is copied during descriptor initialization. Give
  the copy an independent identity; its source remains available and
  unchanged. The copied scalar carries no restitution obligation to
  that source. This initialization rule does not introduce implicit
  copying for ordinary function arguments or returns.

Invocation uses the descriptor's existing captured ownership positions.
Any temporary acquisition needed by the invocation is restored to
those positions according to the call contract. Ending an invocation
does not release the stored captures back to their original owners:
their acquisitions remain held between calls until the capture's
possession ends or a valid outgoing transfer carries it further.

Likewise, ending a temporary acquisition of the closure restores the
closure as a whole; it does not destroy its descriptor or finalize its
captures. When the descriptor is finally destroyed, use the common
recursive aggregate finalizer: restore temporary captures and
clean/destroy definitive captures, exactly once.

Moving or returning a closure preserves the external obligations of
its captured values. Reject an escape that would outlive an actual
restitution destination. Lower capture initialization into the existing
Create/Copy/Transfer operations, invocation into the existing access
and acquisition operations, and finalization into the shared boundary
resolver. Do not implement separate closure ownership invariants.

### 10.4 Recursive callable effects

**Implemented.** Recursive calls obey the existing
acquisition, read, retain and restitution rules. Supporting them does not add
a user-facing ownership rule or require a new function annotation.

Detect recursive dependencies, including indirect cycles, using resolved callable
identities and saved effect programs. Analyze each body symbolically once to
produce ownership constraints. At a recursive call, check the arguments and
acquisitions, then apply the assumed callee contract without entering its body
again. Continue validating the caller and every reachable exit. Skipping callee
expansion must not skip the recursive call's effects or its containing path.

Describe contracts parametrically in terms of inputs, contained regions,
restrictions, outgoing values and restitution relationships. They must include
returned ownership origins beyond the source header's types and read/retain
modifiers. For example, a base return of the first input combined with a recursive
call that swaps two inputs may produce a result related to either original input.
Considering only the base return's first-input relationship is insufficient.

Resolve the cyclic constraints and verify that every body in the cycle satisfies
the contracts assumed for its calls. A provisional description is a proof
hypothesis, never an assumed harmless effect. Discharge its relationships and
cover all reachable outcomes before accepting it. Preserve alternatives for
different input origins, component obligations and definitive possessions.
Constraint solving may require iterative propagation over saved metadata; it
does not require another AST traversal or an arbitrary number of expanded calls.
Calls use the resulting representation without reanalyzing the callee AST.
An incomplete or unproved result remains an explicit implementation gap.

The proof concerns all reachable exits, not termination. A non-returning
execution has no returning scope state to validate. Returning executions must
satisfy their contracts for arbitrary recursion depth; validating a fixed
number of expanded calls is insufficient.

The normal mutation producer lowers each typed body once. It checks bodies
in main-first levels using declared call effects. For a recursive edge the
first hypothesis preserves the prefix and supplies no continuation. Each
subsequent equation generation uses the same prepared local primitives with
the previous immutable hypotheses. A continuation binds actual input facts
before mutation and keeps the declared set of permitted return sources.
Publication requires both directions of guarded interface simulation, the
corresponding local proof and invocation bindings, prefix checks and complete
finalizer discharge. Failure to converge rejects publication. See
[Stage 91](docs/stages/91-recursion-and-call-state.md).

After a mutable call, distinguish current contents from outstanding ownership.
The entry values remain available to proof consumers. Reopen mutable tags
on the affected guard and retain exact component predecessors. A disappearing
field path with an outstanding acquisition keeps its receipt as a guarded
resource of the carrier. Callable and future captures follow the same stored
component traversal. A changed sequence length does not erase inserted
identities or grant wider bounds. Settle explicit children and apply typed
finalization to remaining incoming contents, preserving one physical cleanup
per initialized item. No source-level storage or return rule changes here.

The current evolving-state implementation saves parametric input disposition
fields, guarded returning-resource columns and guarded prefix requirements.
Versioned immutable primitive witness models refer only to prior hypotheses;
bottom explicitly has no returning successor. Acceptance requires a saved
bidirectional field simulation at the least fixed point, with formal input
predicates preserved and internal variables quantified consistently across all
factors. This compares correlated storage/predecessor/bounds/structure/value
relationships without enumerating complete states or keeping instruction
snapshots. The equation generation is not an allowed recursion depth. Original
construction, lifetime, invocation, cleanup and cancellation witnesses remain
attached; consumers read those successful resources. See Stage 80.

Saved proof rows retain invocation boundaries during contract replay just as
ordinary graph traversal does. Each FlowStep also records its lexical invocation
path as resolved call NodeIds. These are provenance facts for later storage/ABI
consumers, not new ownership operations or runtime instance identities. Recording
them does not replay a callback twice or alter the saved transition order. A
consumer must not infer missing call boundaries from subsequent syntax or ask
ownership analysis to run again. See [Stage 49](docs/stages/49-linked-placement.md).

Cleanup invocations retain the same source-context and lexical-call-path witnesses
as explicit invocations, including nested construction and replacement. The
shared cleanup transaction publishes its saved invocation observations before
its enclosing boundary row. Its flattened action list remains a semantic effect
summary; it must not be emitted as another execution of the cleanup body. Actual
traversal and contract replay preserve the same metadata. Speculative suspension
destruction observations remain separate from normal execution witnesses. This
changes evidence retention, not ownership transitions or the selected outcome.
See [Stage 56](docs/stages/56-composite-backend.md).

### 10.5 Recursive finalization effects

**Implemented.** Apply the same reasoning as section
10.4 to generated finalizers and their calls to user-defined clean effects.
Validate the finite symbolic finalizer description using contracts at recursive
dependencies, then discharge the constraints for the complete recursive cycle.
Do not expand every node of a runtime structure during compilation or accept
a proof merely because an expansion-depth limit was reached.

Use the existing finalization decisions and their order:

1. A temporary possession is restituted through its recorded relationship.
   Restitution does not clean or destroy the acquired value, including when
   its internal recursive structure is opaque to this analysis layer.
2. A definitive ending possession invokes its clean implementation under its
   validated contract. Account for the resulting ownership metadata before
   finalizing contained possessions.
3. Restitute temporary contained possessions and clean/destroy definitive
   contained possessions using the same operation. Recursive child finalizers
   use the corresponding assumed contract rather than expanding their bodies.
4. Release the ending value's storage after its required contained effects
   complete. Preserve exactly-once finalization and every external obligation.

An opaque recursive region must carry a proved finalization effect contract;
it must never stand for a known empty value. That contract must account for
contained obligations and ownership relationships already recorded in the
representation. Crossing an opaque boundary cannot discard an obligation or
rediscover its destination from syntax. Continue to use the scope-local maps,
owner mirrors and shared boundary resolver; add no independent obligation table
or syntax-specific recursive ownership validator.

Runtime execution applies the validated finalizer to the actual structure.
As with recursive call analysis, this is a contract proof for reachable effects
and exits, not a proof of termination. An unproved or unavailable recursive or
intrinsic contract remains an explicit implementation gap. The present compiler
now validates generated type-finalization equations and clean callbacks before
publishing their contracts. An unexpanded child emits a `FinalizeRecursive`
contract action; concrete mirrored children/loans are reified and settled by the
ordinary engine, preserving clean-before-children ordering. No concrete debt is
folded into a type-only contract. The backend must eventually execute the saved
contract over actual runtime storage. See [Stage 37](docs/stages/37-constants-recursive-contracts.md).

### 10.6 Standard-library threads and memory planning

Thread creation is implemented by std. Its contract requires captured values
to satisfy `send` and initializes thread captures with `retain`.
That initialization establishes definitive possession: no restitution to the
captured source is due. There is no requirement for the capture to exist as a
definitive possession before initialization. The thread entry takes its closure
descriptor with `retain` under the ordinary call contract.

Use the common source-eligibility, acquisition, integrity and finalization
primitives. `send` is the std API's type/capability requirement; its
precise checking belongs with that API's implementation. Ownership validation
does not construct a separate concurrent ownership graph or prove scheduling
and joins. General closures retain the default capture rules in section 10.3.

Branch/join annotations are removed from the grammar and AST:
`#(branch)`, `#(branch:join=call())` and `#(branch:join=result.await)` are rejected.
There is no retained annotation payload or annotation-derived ownership effect.
Memory planning uses validated ownership effects and ordinary std call contracts.
Runtime lock effects still require explicit contracts. Async lifecycle validation
is implemented in section 10.7.

The current validator checks active indexed lock annotation components before
building draft ownership resources. `LockAnnotation` on a struct and
`LockOnAnnotation` on a method header cannot bypass this check, including on an
unused generic declaration. Block AST metadata uses the same check. Inactive
components are excluded using the resolver's saved target selection. A missing
runtime effect produces an implementation-gap diagnostic at the annotation's
existing NodeId/span; no partial ownership certificate is published. This
support check does not define a locking effect or replace primitive validation.

The `send` requirement is implemented as a parameter qualifier, alongside
`retain` and `read`, rather than a trait. Use `value: retain send T` for a typed
parameter, `self: read send` for a receiver, and `|value: send|` for an inferred
closure parameter. Named qualifiers follow the colon in `retain read send`
order. Partial parameters allow `read send` and continue to prohibit `retain`.
The syntax and meaning of `with(retain value)` are unchanged.

Types are send by default. The definition syntax explicitly marks a
struct or enum non-send, directly after its name:

```corbo
struct Local: !send {}
enum LocalResult: !send { Success, Failure }
```

**Implemented.** This replaces `#(thread:transfer=false)`, which is now rejected.
`StructDefinition::not_send` and `EnumDefinition::not_send` retain the optional
`NonSendQualifier` component with its original CST, span, node ID and scope.
Send validation reads that component's identity as the opt-out origin. No
negative parameter qualifier is introduced by this declaration syntax.

Stored fields, enum payloads, tuples and closure/bound-receiver
captures propagate this property. Unused generic arguments and callable
input/output types alone do not block send. Concrete requirements are validated
by type analysis and stored in `Program::send_types()`; ownership consumes these
saved contracts and capture types. `send` neither retains a value nor erases an
existing restitution obligation. No thread-specific ownership primitive exists.

Propagation is automatic and transitive. An outer type containing a non-send
stored value is itself non-send even when its author omits `: !send`:

```corbo
struct Local: !send {}
struct Outer { value: Local; }
```

`Outer` is non-send without an explicit marker. The same rule continues through
further containing types, enum payloads, tuples and captured values. Leaving an
outer declaration unqualified does not override a contained non-send restriction.

The std runtime thread API remains to be supplied. The compiler provides the
ordinary qualifiers and marker checks needed to express its contract. See
[Stage 38](docs/stages/38-parameter-qualifiers-send.md).

### 10.7 Async state, suspension and consuming await

**Implemented for async functions and methods.** Calling an async callable
creates an inactive, non-copy future and immediately acquires each input under
its parameter contract. Evaluate/acquire the receiver first, then arguments
left to right. Already prepared operands remain protected if a later argument
suspends. Scalar arguments keep their ordinary acquisition contracts; the
closure scalar-capture copy convention is not applied to function arguments.
The body executes only when the future is driven.

The declared return type describes the awaited output. Each concrete definition
has a generated future type referencing its declaration, captured input types,
contracts, generic arguments and output type. Source type annotations may name
that definition (`work`, `work<T>`, or a qualified definition path). A synchronous
function may construct and return an inactive future under the ordinary exit
rules; its captured acquisitions cannot outlive their actual destinations.

Await consumes the future. It extracts stored inputs without copying them,
applies the saved body effects, and completes ordinary boundary settlement
before returning the output. Temporary acquisitions actually carried by the
output survive with their original restitution destinations. Other temporary
acquisitions are restituted. Ending definitive possessions and locals are
cleaned/destroyed exactly once. A named temporary acquisition of a future cannot
be consumed to evade its own restitution contract. Destroying an unstarted
future uses the aggregate finalizer without executing its body.

Await and `yield;` require an async body; synchronous code uses a std executor.
Ordinary closures introduce a synchronous boundary. Async bodies may call
synchronous helpers. Blocking offload is the programmer's explicit choice of
runtime API; the old AS1 prohibition of synchronous helper calls in the sibling
reference does not apply here.

Suspension does not exit a scope. Save the active owners, initialized locals,
prepared operands, read restrictions and exact restitution links. Resumption
continues with the same state. At every reachable suspension, validate a
separate destruction outcome using the shared resolver and finalizer, ending
the enclosing async activation and nested active invocations in dependency
order. The destruction proof must not mutate the resumption state. This includes
partially acquired aggregates, nested futures, branches and recursive contracts.

Future sendness uses the existing stored-component rule. Initial inputs, locals
whose lexical lifetime spans suspension, pending child futures and earlier
prepared operands contribute their saved semantic types. A local destroyed in
a preceding scope contributes no suspension field. Ordinary async execution
requires no send marker; an API with a `send` contract enforces the derived
property. The current storage inventory conservatively retains lexically live
locals; it does not perform general early-death or move-sensitive slot elimination.

The implementation introduces `Capture`, `OpenCapture` and `Suspend` in the
shared flow representation. Capture/open compose and unpack the ordinary owner
trees; immutable constant fields remain owner-free operands. Suspend records
both the preserved state and validated destruction outcomes. Execution, cleanup,
read and restitution checks all use the existing engine. Saved type/await/send
metadata and body graphs are consumed directly, with no request to rerun an
earlier stage. See [Stage 39](docs/stages/39-async-validation.md) for APIs, tests,
publication behavior and remaining runtime/backend boundaries.

## 11. End-to-end analysis sequence

```text
Program (AST + symbols + types + semantic scope hierarchy)
    |
    v
Control-flow traversal / reachable states
    |
    v
Lower individual instructions to common ownership operations
    |
    v
Scope-local path state
    labels -> addresses -> OwnerStacks -> complete OwnerTrees
    |
    +-- Each transition: validate exclusivity and maintain state
    |
    +-- Each scope exit: resolve restitution, cleanup and destruction
    |                    for every reachable exit state
    |
    v
Validated outgoing states and boundary effects
    |
    v
Continue at the actual successor with the resulting state
    |
    v
Diagnostics + validated ownership/cleanup information
```

A failed invariant produces a diagnostic. Successful validation can
provide ownership and cleanup information for future memory planning
and code generation; do not intertwine those later optimization
passes with ownership correctness.

## 12. Complexity and optimization policy

The objective is a simple verifier, not a blanket O(1) bound.

| Operation | Expected cost |
| --- | --- |
| Label/address lookup inside one scope | O(1) average per hash lookup |
| Ancestor lookup | Depends on scope depth |
| Top of an already resolved owner stack | O(1) |
| Complete availability check of a resolved active owner | O(1) |
| Stack push/pop itself | O(1) amortized |
| Direct restitution target identification | O(1) with stable direct indexing; otherwise depends on its lookup |
| Component traversal / ancestor mark update | Depends on structure depth and child representation |
| Complete mirror creation or path-state copying | Depends on mirror/state size |
| Restitution over a scope exit | Depends on affected possessions and links |
| Multiple control-flow paths | Depends on reachable abstract states |

Do not add caches, sparse trees, or global indexes merely to achieve
constant-time claims.

**Deferred optimization: sparse owner trees.** Once full-tree tests
pass and profiling demonstrates a need, evaluate representing only
branches affected by ownership changes. An absent branch would mean
available only when its ancestors permit it. Preserve all validation
semantics and reuse the same tests.

## 13. Implementation plan and acceptance criteria

Implement these stages in order, keeping the previous test suite green.

### Stage A — State representation

- Reuse the Program scope IDs and parent links.
- Implement identities, two scope-local maps, rich owner stack entries,
  full owner mirrors, and stable links.
- Implement effective ancestor lookup including local precedence and
  explicit unavailable states.
- Add debug representations for complete states.

Acceptance: tests can construct and inspect independent nested scope
states without invoking the parser or running control flow.

Implemented by `src/ownership`: identities, explicit complete shapes, composition
of existing regions, scope-local maps, cached mirrors, independent path forks,
ancestor lookup and stable per-region restitution relations. See
[the technical state contract](docs/stages/31-ownership-state.md) for APIs,
construction preconditions, tests and the boundary with later stages. This is
state construction alone; the integrated analyzer publishes validated results
separately after the remaining layers succeed.

### Stage B — Common transitions and exclusivity

- Implement Create, Access, Transfer and Restore with whole and partial
  selectors through the common API.
- Maintain ancestor availability marks and conservative container
  restrictions.
- Implement copy/permanent consumption/destruction using the current
  language rules and the same state operations.

Acceptance: positive and negative transition tests assert exact state
effects, not only success/failure. Failed operations leave state
unchanged.

Implemented by the shared [transition engine](docs/stages/32-ownership-transitions.md).
[Stage 74](docs/stages/74-array-partial-availability.md) adds saved element
coordinates and common overlap checks for access, copy, assignment and acquisition.
Partial ancestors no longer receive a separate direct whole-container mask.
Unknown competing coordinates remain conservatively rejected; the whole position
remains unavailable while any nonempty child is outstanding.
[Stage 60](docs/stages/60-byte-intervals.md) adds shared bounds evidence and
same-type interval components over those resources. BindAddressRange and
UpdateBounds preserve storage identity and usable capacity; SelectInterval checks
initialized extent and disjointness before ordinary Transfer. Empty intervals
mask no bytes but retain distinct restitution/liveness obligations. Runtime
intervals retain exact links and conservatively reject unproved competing regions.
No separate range ownership validator is used.

### Stage C — Scope contracts and restitution

- Establish obligations when temporary acquisitions occur.
- Implement one resolver for scope exit and dependency-compatible
  restitution, cleanup and destruction. Apply the finalization decision
  to every ending possession, including contained values.
- Preserve permitted outgoing relationships and reject invalid escapes.
- Apply validated effects to the receiving state.

Acceptance: scope-exit tests exercise multiple local owners, parent
restoration, outgoing composites, and live destinations without any
syntax-specific restitution implementation.

Implemented by [boundary settlement](docs/stages/33-ownership-boundaries.md).
`Rebase` is a common relationship primitive that bypasses an ending intermediate
owner while preserving its effective mirror and outgoing component links. A
partial rebase transfers the existing unavailability to the surviving predecessor;
recorded incoming links to its contained positions must also follow that
predecessor. Links already redirected to a surviving owner remain there;
suspended snapshots cannot overwrite those surviving relationships.
It does not assert full restitution of outstanding regions. The same settlement
algorithm accepts explicit ending possession IDs for call lifetimes, without
inventing lexical scope IDs or an independent call-side validator.

### Stage D — Reachable paths

- Connect to the existing control-flow traversal and scope boundaries.
- Produce all reachable candidate exit states and validate every one.
- Preserve distinct effects at joins and account for loop back edges.

Acceptance: a scope with one invalid reachable exit fails even if
every other exit succeeds. Unreachable invalid examples do not cause
false failures, provided unreachability is proven.

Implemented by the [primitive flow worklist](docs/stages/34-ownership-flow.md).
Loop convergence compares complete live ownership graphs modulo fresh identity
renaming; it preserves aliases, predecessor links, restrictions and input mutation
facts. Exceeding the explicit convergence resource limit is a failed proof, never
successful validation of a truncated path set.

### Stage E — Typed AST / contract integration

- Lower the supported language constructs into shared operations.
- Integrate callable ownership effects with type-resolved arguments.
- Preserve immediate left-to-right argument acquisitions and check
  inherited read restrictions against validated callable effects.
- Lower closure descriptor initialization, invocation and finalization
  through the same operations, distinguishing scalar copies from
  composite capture acquisitions.
- Add end-to-end parsing-to-ownership tests and diagnostics.

Acceptance: the ownership validator itself contains no separate
implementation of its invariants for each AST construction.

Implemented by the [ownership analyzer](docs/stages/35-ownership-analysis.md).
Typed AST lowering produces shared primitive graphs once. Invocation instantiates
those saved graphs without consulting the callee AST or rerunning typing.
Clean effect programs update the same metadata before component finalization;
branching cleanup is explored transactionally. Program stores immutable proofs
and hides them after upstream invalidation. The technical contract lists explicit
unproved effects that reject validation; successful storage is never a certificate
for skipped or unknown runtime behavior.

## 14. Required test matrix

Tests should challenge the model, not mirror implementation details.
For each state-level test, assert the verdict, active owners, affected
mirror marks, remaining obligations and scope effects where relevant.

| Scenario | Expected validation / effect |
| --- | --- |
| Fresh non-scalar | Available, one active owner. |
| a -> b -> c in one scope | Only c active; ordered restoration. |
| Transfer outer a into local b | Outer a unavailable in effective child state. |
| Restore b at child exit | Parent a available again. |
| Child performs permanent allowed consumption of outer value | No fallback resurrects a. |
| Distinct bindings with same spelling | Independent resolved identities. |
| Nested field transfer | Reject whole aggregate; allow available sibling. |
| Two disjoint field transfers | Both tracked; first restoration does not clear second. |
| Partial transfer in child scope | Parent's effective mirror within child is correctly marked. |
| Attempt complete transfer of partial aggregate | Reject. |
| Distinguishable container components | Apply normal partial ownership checks where permitted. |
| Indistinguishable container access | Conservative container unavailable; exact destination preserved. |
| Fully transferred ancestor | Descendant unavailable through that owner. |
| Scalar assignment | Independent copied possession. |
| Scalar function parameter | Transfer and restore according to contract. |
| Earlier argument acquires a composite used by a later argument expression | Reject the later access; acquisition happens before evaluating that expression. |
| Inspect a composite into an independent result before passing the composite | Allow after the inspection acquisition has been restored. |
| Read-only acquisition passed to an unannotated helper with validated read-only effects | Allow; preserve the effective restriction through the call. |
| Read-only acquisition passed to a helper that may modify it or its descendants | Reject, including mutation through nested calls. |
| Unknown helper effects with a read-only argument | No silent acceptance; report an implementation gap if compatibility cannot be established. |
| Independent scalar copy of a read-only source | Independent value; no inherited read restriction on the copy. |
| Composite captured at closure creation | Source masked immediately; preserve origin, restitution target and restrictions. |
| Scalar captured at closure creation | Independent copied capture; source remains available and unchanged. |
| Closure invocation completes while its descriptor remains alive | Stored composite captures remain acquired between calls. |
| Temporary acquisition of a closure ends | Restore the whole closure without finalizing its captures. |
| Closure descriptor is finally destroyed | Common finalizer restores temporary captures and cleans/destroys definitive captures exactly once. |
| Escaping closure whose capture targets a dead restitution destination | Reject; moving the descriptor does not erase captured obligations. |
| Return locally constructed definitive value | Value survives; not cleaned in exiting scope. |
| Return aggregate containing external temporary possession | Preserve permitted external obligation; original unavailable until restoration. |
| Outgoing value with obligation targeting a dead scope | Reject unless existing rules resolve the obligation without a dead destination. |
| Illegal retain of a partial acquisition | Reject without deleting obligation. |
| Clean an incomplete aggregate | Reject if required missing region cannot be restored before cleanup. |
| Ending temporary owner | Restitution, not cleanup/destruction of underlying value. |
| Ending definitive local owner | Invoke clean and destroy exactly once. |
| Definitive wrapper with a temporary component | Clean the wrapper, preserve and resolve the component's restitution obligation instead of destroying the acquired component. |
| Value carried out of scope | Do not clean/destroy it at this boundary. |
| Explicit permitted early drop | Apply the same finalization logic; no second cleanup at scope exit. |
| Unsatisfied restitution obligation | Reject; destruction is not a fallback. |
| Branches with different valid exits | Each independently validated. |
| One reachable invalid exit | Reject scope. |
| Unreachable exit | Ignore only when unreachability is established. |
| Conditional permanent consumption then access | Reject access if any reachable incoming state is unavailable. |
| Early exits crossing multiple scopes | Apply common resolver innermost first. |
| Loop with ownership effect on back edge | Validate all reachable iteration states. |
| Failed transition or exit | No partial state mutation leaks to alternate paths. |
| Contract reused across calls | Instantiate independent origins correctly. |

## 15. Instructions to the implementer

- Start from the existing Program structures and current repository
  specifications. Inspect them before changing code.
- Favor explicit structs, maps, complete trees and straightforward
  functions. The code names in this document are suggestions, not
  instructions to create duplicate representations.
- Keep scope-local ownership as the architectural source of truth.
- Do not introduce a new rule to fix a difficult test. First determine
  whether the existing rules, ownership transitions or contract
  representation already settle it.
- Do not silently choose semantics when the current language specs
  leave a case genuinely undecided. Report the exact example, the
  competing interpretations, and what decision is required.
- Do not claim complete validation based on passing a limited test
  matrix. List supported constructs and remaining analysis gaps.
- Do not prematurely optimize paths, owner trees or scope lookup.
- Do not proceed to memory planning or code generation until the
  common validator and its tests are established.

The implementation choices not prescribed by the discussions (exact
Rust structs, representation of path snapshots, stable ID strategy,
operation names, dependency traversal, and test harness) are engineering
choices. Choose the simplest sound implementation consistent with the
existing code.

**Final principle:** Maintain ownership information explicitly within
each scope, use one transition engine to enforce exclusivity, and use
one scope-exit resolver to check restitution and account for cleanup
and destruction for every reachable exit state.

### Exact prefix witness coverage

A complete returning effect witness covers its exact ordered execution prefixes,
including prefixes ending inside a nested invocation. Such prefixes need not be
replayed independently. Preserve instruction/constraint order and invocation
identity; equal effect sets alone do not prove coverage. Accumulate read/write
requirements before pruning. Uncovered divergent/recursive prefixes remain
validation obligations. See docs/stages/37-constants-recursive-contracts.md.

### Saved convergence provenance for storage consumers

FlowStep records the actual successor for each traversed CFG edge, after its
constraints and unwind. FlowResult also retains canonical convergence inputs and
the address correspondence established by that same equality computation. This
is saved evidence, not an additional transition or ownership rule. Allocation
origin is deliberately not an ownership convergence fact; memory planning uses
these correspondences to preserve possible origins through renamed states and
forward joins. Contract-only replay does not fabricate CFG successors. See
[Stage 70](docs/stages/70-repeated-placement.md).


### Integration note: guarded saved consumers

The evolving runner's publisher writes distinct resource-field versions and
ordered effect witnesses. Saved point/slot/selection/storage/read conditions must
be queried as one exact conjunction, not pairwise compatibility or independent
unions. A masked position can remain physically live; unavailability does not
permit storage reuse. Conditional physical interference uses saved guard
relationships and includes original point reachability.

Opening a stored callable/future capture can end its ordinary descriptor position
before the saved body finishes executing. Preserve an explicit code-descriptor
lifetime witness from opening through actual call completion, with creator scope,
actual storage, invocation provenance and guarded release. Nonreturning execution
does not synthesize a release. Cancellation/resumption uses the established context
rule and must preserve the running descriptor lifetime. This is operation/lifetime
evidence, not a new source owner, reference or restitution contract. See Stage 80
for the replacement-component coverage and remaining normal-driver integration.

### Direct lookups during settlement

The evolving ledger maintains reverse lookups for activation owners,
possible labels, stack memberships, possible restitution targets and
selection parents. Mutations, rollback, exports and suspension must keep
them consistent with the visible state. A lookup can narrow a search only.
Resolve the actual binding and predecessor under the applicable guards,
retain the order of cleanup and test all outstanding obligations. Omit an
unrelated stack from a relationship query only if its links are known to
respect the corresponding structural regions on every path. See
[Stage 102](docs/stages/102-ownership-exit-indexes.md).
