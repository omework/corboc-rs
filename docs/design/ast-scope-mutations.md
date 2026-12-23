# AST ownership scope mutations

Status: producer API and checked primitive consumer implemented. The current technical contract and
remaining integration work are in [Stage 87](../stages/87-ast-ownership-mutations.md).

## Validated boundary

Every AST component exposes an inherent
`scope_mutation(&self) -> Option<OwnershipScopeMutation>`. Enum wrappers delegate
to concrete payloads. There is no context object, new trait or ownership method
on the structural Component trait.

The result describes direct binding/value/owner-stack updates, not an Assign
instruction for OwnershipState to interpret. Value-targeted stack updates carry
the source expression's NodeId; the state maps that scoped key to its current
value and exact position. Preserve bounds, holes, restrictions, predecessor links
and distinct invocation/evaluation identities.

Copy versus transfer follows the already resolved RHS type. The user selected
an explicit upper-stage marker where that saved fact is absent from AST fields.
Read the successful existing resources; do not infer a type again or enter a
callee body. No runtime scalar condition or generic resolver was selected.

Known AST facts are used immediately: explicit temporary acquisitions, retain
headers, fresh literal/operator results, known non-copy result forms and scope
entry have concrete updates. Other specific missing bindings remain visible in
located markers. None cannot hide an unresolved effect.

## Separation and current boundary

Static declarations and annotation/type syntax have no direct runtime ownership
change. Their saved interfaces remain available for separate call processing.
Flow schedules children, branches, statement boundaries and actual exits. A block
entry delta does not execute its body or settle its exit. A with-header entry
batch acquires its written inputs without running the body.

The checked consumer applies prepared batches to the existing evolving state,
validating active ownership, initialization and restitution. Write authorization
belongs to the separate Permission pass; that pass is not implemented here.
A ready descriptor is not a proof. Complete upper-stage resolution and normal
flow cutover remain unfinished. The state-only stage endpoint is documented in
[Stage 88](../stages/88-state-only-ownership.md); it does not publish the physical
proof resource required by the existing memory/backend consumers.

Do not blindly walk the AST and apply every returned delta. A component can
correspond to several lowered instructions; preserve its actual evaluation role
and original coordinate. Resolve a whole batch before applying any update.
Never fabricate identities, erase debts, drop witnesses or save instruction-state
snapshots to implement this interface.

## Parked integration questions after the hex profile

The user's current work boundary is ownership state and mutations only. Do not
implement Permission or change memory planning to finish this measurement.

Two boundaries are still open, rather than solved by the measurement endpoint:

1. The source batch consumer is verified, but complete prepared flow still uses
   the existing shared primitive adapter. Remaining AST markers need concrete
   saved input/result/field bindings before that controller can consume their
   direct batches. Do not claim that a successful state-only run proves this
   AST-to-batch cutover or add a second syntax interpreter to bypass it.
2. The normal driver publishes OwnershipInfo for existing downstream consumers.
   A count-only state result cannot replace that resource. The output contract
   for those consumers needs an explicit follow-up before switching the driver;
   do not secretly run the old validator afterward or pretend that memory proof
   was produced. No downstream representation change was made in this task.

Unsupported joint/contained result, constant-mode, awaited-future and general
loop mappings stop the endpoint explicitly. These questions remain documented
for follow-up; they are not reasons to extend the language or modify the hex
fixture during ownership profiling.
