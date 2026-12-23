# 89 — Saved RHS facts connected to ownership mutations

Status: RHS type/disposition completion is connected to the normal ownership
dispatcher. This closes the missing RHS connection identified in Stage 87.
It does not claim that every other AST request or the main-first state-only
endpoint has replaced the normal stage.

## The source-to-state connection

For `let a=1; let b=a;`, VariableDeclaration::scope_mutation cannot read Program's
type tables. Its explicit pending request now carries RhsMutationInput with the
source-expression NodeId and receiving binding NodeId, in addition to the
original source location. Ordinary assignments carry their exact RHS/place IDs
in the same form. No context object or trait method is added to the AST API.

Typed Lowerer already owns the successful concrete BodyTyping and the evaluated
source's saved type/ownership disposition. It calls the source component's
scope_mutation method, then completes that request into a PreparedRhsMutation.
It verifies that the request's operands match the evaluated source/receiver;
unindexed, mismatched and unstructured RHS requests are errors, never no-ops.
It does not compare the diagnostic reason text or run name/type resolution again.

For tuple declarations, the existing saved tuple shape first supplies exact
selected component operands. These already-resolved selections produce their
own RHS batches; a whole-tuple unresolved request is not passed off as an
individual element binding.

The saved batch uses these concrete updates:

| Saved RHS disposition | State update |
| --- | --- |
| Scalar `=` | CreateValueFrom: create an independent value from the active source |
| Non-scalar named `=` | ReplaceDefinitiveTopOwner: retain-eligible top replacement |
| Explicit `:=` | PushOwner with the exact source predecessor |
| Produced non-scalar result | ReplaceTopOwner preserving the receipt's existing obligations |

The choice is made once from saved concrete typing, separately for each BodyKey.
There is no scalar-versus-transfer condition left for the normal dispatcher to
decide. The common primitives still check type compatibility and scalar-copy
eligibility as invariants; those checks do not select a different effect.

## Saved output and execution

EffectTable stores the completed batches by BodyKey, block and instruction.
rhs_mutation is a saved-data getter. The compiler does not rebuild the request
or query Program's type tables while applying it. Every production source
assignment must have an entry. Missing or unresolved entries stop validation;
the normal dispatcher has no fallback to the unprepared RHS interpretation.
Hand-built primitive fixtures retain their explicit kernel API in tests.

The assignment continuation retains its existing destination validation,
replacement/finalization, installation and source-ending order. At the RHS
acquisition step it applies the prepared batch through the same checked
apply_scope_mutation consumer used by the AST primitive tests. An initialized
scalar target keeps its current owner: the common content-write operation
updates that value under its existing obligations, without creating an additional
ownership copy. The prepared scalar effect selects that path.

The consumer receives only the already-evaluated source Region and fresh
receiving label as temporary NodeId aliases. These aliases occupy a two-entry
local table, not hidden executable slots, duplicate owners or a saved scope
snapshot. A projected/indexed source keeps its frozen region and coordinates.
Repeated evaluations and calls still receive fresh compiler identities.

The batch consumer returns the actual shared primitive transition/actions so
the normal stage retains its existing saved semantic output. Memory/backend
consumers keep receiving real creation/copy/retain/restore evidence. No proof
is fabricated from a count-only result and no second validator is run afterward.
Copying keeps the source available; retain cannot erase the source's own debt;
transporting a produced receipt preserves its existing predecessor and all
contained obligations. Failed edits roll back through the existing transaction.

## Verification

Source-driven tests run the ordinary grammar/CST/AST, symbol and type stages,
then OwnershipAnalyzer::resolve and inspect the successful saved batches. They
cover names, literals, calls, constants, fields, tuple destructuring, Boolean
copies, explicit temporary acquisition, definitive transfer, produced return
obligations and different concrete generic types. Removing a saved batch or
poisoning it with Unresolved makes the normal dispatcher fail, proving that
the table is consumed rather than merely populated.

Primitive tests verify independent copied identities, source availability,
real Read/Copy actions and rejection/rollback for an occupied receiver. The
native regression exercises named/field copies, constructor initialization,
returned restitution and tuple destinations through the normal complete pipeline,
and exits 42.

The unchanged full hex fixture also builds/runs through the normal CLI and exits
42. Ownership takes **23.446 s**, including **6.913 ms** of typed lowering and RHS
preparation. The native binary hash matches the previous full-build result. Raw
logs, frozen input/compiler hashes and stage boundaries are in
[measurement 96](../measurements/96-rhs-normal-profile.md). This is a duration
measurement of the current production stage, not a claimed performance improvement.

The provisional constant policy remains implemented and **to be challenged**.
This change preserves its existing materialization and rejection behavior.
Write authorization still belongs to the separate Permission work. The current
normal stage's existing combined checks remain intact; this RHS connection does
not implement a Permission pass.

## Remaining boundary

The completed work is the RHS type/disposition connection. Other AST requests
for calls, captures, pattern bindings and control/suspension exits retain their
separate preparation work. Stage 88's count-only state endpoint is not silently
substituted for the normal Program output. Keep those claims separate from this
verified normal RHS path and from its measured duration.
