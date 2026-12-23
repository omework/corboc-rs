# 87 — Context-free AST ownership mutation producers

Status: initial inherent API implemented on every AST component and transparent
enum. Known effects produce direct record updates; concrete missing inputs stay
explicit. The evolving ledger has a checked primitive batch consumer; complete
upper-stage preparation and normal flow integration remain pending. Normal
ownership validation and all proof/memory/backend consumers remain unchanged.
This is not contract-only cutover, a new compiler path or a performance claim.

## Interface and placement

```rust
impl Statement {
    pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation>;
}
```

The methods are inherent. No ownership method was added to `Component` and no
new trait or context object was introduced. Transparent enums delegate to the
concrete payload. The existing component-registration macro includes a compile-
time function-pointer check, so a newly added concrete component cannot silently
lack the parameterless API.

`None` means no direct binding/owner change at this node's own evaluation role.
It does not mean that children can be skipped or that access/type checks passed.
Static function/method/type/constant declarations are inert; their bodies and
call interfaces are processed separately. Syntax-only qualifiers, operators,
paths and annotations also return None. Control wrappers do not eagerly apply
both branches or execute child bodies.

The implementation is in `src/ast/ownership.rs`; the shared data type is in
`src/ownership/scope_mutation.rs`. No getter calls a previous compiler pass,
interprets native text or enters a called body.

## Direct updates

OwnershipScopeMutation describes field/stack changes, not an Assign instruction:

- SetBinding / SetBindingState establish a binding or mark it consumed/ended.
- ReplaceTopOwner includes the source expression's value_node_id and the expected
  and replacement binding keys. Existing predecessors and contained debts remain.
- PushOwner records a temporary holder and its exact restitution predecessor.
  Masking remains derived from the selected top; it is not independently stored.
- PopOwner and SetValueInitialization describe known fresh-scalar temporary ends.
- CreateValue establishes a fresh identity for this evaluation; it allocates no
  physical storage and does not change the compiler ABI.
- SetBooleanValue retains a Boolean already decoded in the AST; the From variant
  copies an existing optional Boolean fact without sharing storage/read flags.
- SetReadRestriction adds read without clearing inherited/intrinsic restrictions.
- SetCurrentScope describes block entry using the block's introduced-scope link.

Batches preserve order and must commit atomically. Input value/predecessor keys
are resolved before binding writes; output binding keys identify the new records.
Engine::apply_scope_mutation applies prepared primitives to the existing evolving
ledger. EvolvingScopeState::for_mutations disables resource recording: its state
updates do not allocate a proof publisher, history or memory consumer. A temporary
transaction retains only touched entries until commit. Merely constructing a
delta does not discharge initialization, restitution, cleanup or destruction
requirements.

The user assigned write authorization to a separate Permission pass. A scalar
content write can therefore have no ownership delta. This consumer checks active
owners and availability, not whether read permits the write. It preserves saved
qualifiers for the separate consumer; it does not implement that pass.

Typed lowering registers each node's current slot/path, concrete saved shape and
origin before application. These aliases follow the existing call-scope boundary;
they do not introduce a second ownership map or equate repeated evaluations.
Scope headers use saved introduced scopes. If an acquisition in a header fails,
the primitive edits and newly entered child frame both roll back. An alias cannot
establish a second binding without the corresponding owner-stack update.

The raw pop operation restitutes an acquired value through the common restoration
kernel. Ending a fresh scalar needs no user cleanup. Ending an independent
aggregate still requires prepared finalization; it is explicitly rejected here
rather than dropping its children or skipping clean. This primitive consumer is
not a completed callable/loop validator or a production cutover.

NodeIds are scoped lookup keys. The state connects a source-expression occurrence
to its current value/position in the active invocation. They are not global
runtime value identities, physical addresses or permission to conflate repeated
evaluations. A CreateValue at a repeated site still needs a fresh identity for
each evaluation. Exact selected positions, bounds, holes and guarded predecessor
links must survive that connection. No owner mapping is fabricated by the AST.

## Known effects implemented

- Explicit `:=` into a single binding/destination pushes a temporary owner and
  leaves the predecessor live. It does not use scalar assignment copying.
- Scalar literal/operator initializers establish an independent destination and
  end their known fresh scalar source; SIZE/ALIGN values remain constant operands.
- String/unit/tuple/closure results are non-copy values and are handed off rather
  than silently given scalar-copy semantics. Their child preparation remains
  mandatory; a ready parent is not proof that its source exists or is valid.
- Current numeric/logical unary and binary forms create independent result values.
  Flow retains short-circuit selection and operand lifetime processing.
- Literals create their ordinary temporary value/descriptor; Boolean literals
  retain their decoded truth. This follows the current lowering, distinct from
  immutable named constants. The overall constant policy remains provisional,
  explicitly to be challenged.
- Address formation describes its new compiler/native result resource and does
  not acquire or relocate its pointed-to value.
- With headers enter their scope and emit written acquisitions without running
  the body. Retain remains non-restitution, including for scalars. Partial/read
  cases needing saved input information remain explicit, as described below.
- Non-read formal parameters use ordinary temporary/retain entry updates, not
  assignment copying. Partial formal inputs keep their selected-region alias
  and restitution. Actual invocation aliases must be installed before application.
- Range syntax delegates to its already-built ordinary call, preserving one
  receiver/endpoint evaluation and the actual call's identity.

## Specific upper-stage inputs

An Unresolved record carries its occurrence NodeId, existing Span and concrete
missing input. It is not a state opcode and must not be interpreted by the state.
`ensure_resolved` rejects a batch containing any such record before application;
it is a preparation check, not an ownership proof.

For `=` with a named/called RHS, the selected effect follows the saved resolved
RHS type. No runtime scalar condition or generic resolution framework was added.
The upper stage reads its successful type resources and replaces the marker with
the appropriate direct updates. It must not infer the type again or enter a body.
Compound scalar writes keep owner identities; their access/write validation still
runs through the existing pipeline. For the new ownership-only endpoint, active
availability remains an ownership check and write authorization is left to the
separate Permission pass.

Other markers identify actual information absent from the source AST itself:

| Producer | Required saved input |
| --- | --- |
| Name/member/index | Resolved origin, field versus callable selection, or index interface |
| Call/range call | Concrete signature/contract and invocation input/result bindings |
| Tuple binding/assembly | Selected element bindings and component ownership dispositions |
| Closure | Captured values and their copy/temporary/retain modes |
| Read formal/with name | Immutable constant versus ordinary owned input |
| Partial with/self | Exact selected-field/receiver value and receiving binding |
| Pattern/if-let/for | Selected payload or iterator/item bindings |
| Return/break/continue | Outgoing survivor and exact crossed-scope finalization |
| Expression statement | Alias versus ending temporary result |
| Await/yield | Future/output bindings and suspension/cancellation settlement |
| Native/valueof | Validated access effects and actual native provenance |

These markers are not permission to postpone facts already known in AST fields,
drop a check, publish partial success or create a fallback body walk. Resolving
them and integrating the checked applier into normal flow remain explicit follow-up work. An
unindexed effectful node also remains explicit rather than returning None.

The RHS type/disposition input above is now connected in the normal dispatcher.
AST requests carry structured source/receiver IDs; typed lowering completes and
saves their concrete batches, and the live assignment continuation consumes
those batches through the checked primitive consumer. Missing batches stop
production validation. See [Stage 89](89-rhs-mutation-completion.md). The other
request families in the table are not implicitly completed by that connection.

## Verification

Source-driven tests use the shared grammar/parser/CST/AST, Program indexing,
symbol resolution and successful type analysis before querying the methods.
They cover temporary scalar acquisitions, source-use versus declaration IDs,
retained top replacement with the value NodeId, fresh literal/result identities,
read restrictions, scope entry, explicit upper-stage markers and enum delegation.
The existing validator still rejects invalid temporary literal acquisition and
read-only writes even when a new descriptor is ready or contains no binding delta.

The new source test exposed an existing grammar overlap: self matched both NAME
and SELF in with headers. WITH_PARAM now excludes the exact self spelling from
its NAME arm, as return paths already do. The SELF arm, spelling and qualifiers
remain unchanged; whole and partial targets share the fix. See PARSE-005.

The initial producer verification passed 1,560 library tests, including the 19
producer/source-boundary tests, and all 26 evolving-pipeline integration tests.
The source with-self regression
builds and runs through the normal native pipeline, exiting 42. PARSE-006 remains
explicitly open. These checks do not establish the new state applier, signature-
only call cutover, native integration of these descriptors or full-hex scaling.

Subsequent primitive-consumer tests cover live Boolean facts, fresh scalar
initialization, temporary acquisition/restitution, exact disjoint fields,
unresolved-batch rejection, illegal alias creation, masked-owner rejection and
scope/identity rollback. The state-only controller, separate Permission boundary
and measurement endpoint are described in [Stage 88](88-state-only-ownership.md).
The full controller still consumes the shared prepared flow adapter; complete AST
marker resolution into these direct batches remains unfinished.
