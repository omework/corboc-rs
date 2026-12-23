# 36 — Assignment operators and destination initialization

Normative amendment: [ASSIGNMENT_OPERATORS_REVISION.md](../../ASSIGNMENT_OPERATORS_REVISION.md).
Implementation: [grammar](../../src/corbo.ebnf),
[AST builder](../../src/ast/builder/statements.rs),
[value typing](../../src/types/values.rs),
[lowering](../../src/ownership/lowering.rs), and
[shared assignment transitions](../../src/ownership/evolving/assignment.rs).

[CORE-07](../../RULES_REVISION.md) makes struct fields ineligible as temporary
destinations even during construction. It also excludes external restitution
obligations carried into a field by a produced result. [Stage 92](92-definitive-fields.md)
describes the shared check on staged values, including contained resources and
restitution into a field.

## Grammar and AST contract

`INITIALIZATION_OPERATOR = EQUAL | COLON, EQUAL` recognizes `=` and `:=`.
`ASSIGNMENT_OPERATOR` includes that production and the existing compound
operators. Both ordinary and tuple variable declarations consume the new
initialization production. Existing character/word/tree stages recognize the
sequence; no separate lexer or hand-written breaking-character rule is added.
Constant definitions and control-flow let syntax retain their existing grammar.

`VariableDeclaration::operator` and `Assignment::operator` contain the same
`AssignmentOperator` component. `AssignmentOperatorKind::Temporary` denotes :=;
Assign denotes =. Each operator preserves its original CST and span and receives
its own NodeId/scope assignment through ordinary Program indexing. No prior stage
is asked to rebuild a token, CST node or AST component.

## Type-analysis output

`ValueTable::initialization(node)` returns `InitializationTyping` containing the
saved operator, initializer NodeId and semantic type. Declaration forms accept
only = or :=. Both forms use the existing type compatibility/inference rules;
compound assignment continues through its existing builtin operator checks.
`ValueTable::assignment(node)` keeps the operator for reassignment too.

Destination initialization/accessibility is an ownership-state question. The type
pass does not reject := by looking at whether its target syntax is a name, field
or index. Indexed assignment now saves its selected method symbol, receiver,
index and result types in `IndexTyping` for the projection node, including inside
concrete generic contexts. Ownership consumes this saved implementation link
without reselecting a method or invoking type resolution.

## Position state

`Initialization` is independent of cached value availability:

| State | Meaning |
| --- | --- |
| Uninitialized | Reserved position with no complete initialized value. |
| Initialized | A value has been installed. Availability still governs access. |
| Ended | The previous value/position has been consumed or ended. |

`PositionState` additionally distinguishes partially initialized construction,
suspension and other inaccessible positions. A partially constructed aggregate
contains initialized or ended subpositions and is not an empty receiver.
`Engine::position_state` reads the existing label map, nearest authoritative
stack and mirror. A missing label is UnknownLabel. A known binding whose owner
ended is Ended; an inactive predecessor is Suspended. Neither becomes eligible
for initialization by absence/fallback.

`Reserve` explicitly establishes a typed uninitialized position. A declared
aggregate reserves its known field/index layout recursively. Filling all required
components completes its initialization. Available initialized components can be
read independently while the aggregate remains incomplete. Source operations
requiring the whole value continue to reject incomplete values. Initialization
state participates in canonicalization and loop convergence.

This adds no `let x;` or constructor syntax. Structural construction is exercised
through the primitive API; source construction remains governed by existing rules.

## Shared assignment transition

`Operation::Assign { target, source, effect }` is transactional over path state,
identities and actions. Lowering supplies places/effects; all destination-state,
source availability, read, type, partial-transfer and debt checks happen here or
in the existing shared operations.

| Effect | Primitive behavior |
| --- | --- |
| Definitive, scalar | Copy on initialization; write contents under the target's existing contract on replacement. Source remains available. |
| Definitive, non-copy | Retain transfer of an eligible whole source. A source position owing restitution or a non-copy partial source cannot be retained. |
| Temporary | Require an accessible, wholly uninitialized destination and an existing restitution origin; acquire source and record its exact predecessor. Scalars also acquire. |
| Produced | Internal transport of an already produced whole result, preserving its current contract and component obligations. This is not a new source-language operator. |

Produced transport requires a temporary expression/result origin; an already
named acquisition cannot be relabeled as a produced result to bypass retain.
An eligible local receives a returned acquisition with its existing obligation in
`let result = identity(value)`. An owned returned aggregate also preserves every
component loan. Scalar = still copies its returned content and then finishes the
returned acquisition through the common resolver.

Before replacing a destination, validate/stage the source and end the prior
possession through the common finalizer: restore a temporary possession or
clean/destroy a definitive one. A parent binding's new possession keeps that
binding's original activation even when the assignment occurs in a child scope.
A field replacement keeps the exact structural destination and retargets the
recorded component relationships. Consumed sources never reactivate after a later
borrower ends.

A partially initialized aggregate rejects := as PartiallyInitialized. Whole =
replacement must first settle its already initialized components. Scope exit or
replacement of incomplete reserved storage restores/cleans initialized descendants
and emits Release for the uninitialized outer position, without calling clean on
a value that was never initialized. Nested partial construction follows the same
recursive finalizer. Rejected transitions leave all state/IDs unchanged.

## Restitution origins and expression lifetimes

A named ownership position, including a stored independent capture binding,
can be an origin. An anonymous produced acquisition
can designate an existing origin through its recorded predecessor relationships,
including inherited relationships of a selected subregion. Creating another
anonymous acquisition alone cannot manufacture an origin. The check uses semantic
labels/recorded relationships, not the spelling or syntactic category of source.

`let temporary := make()` and `let temporary := 1` reject when the source is fresh
and has no existing restitution origin. No hidden owner is invented. First binding
an owned value with = establishes a normal named position which can later be
acquired with :=. Function arguments and constructor/capture acquisitions retain
their established contracts; this explicit-assignment precondition does not change
default argument acquisition, including arguments created from fresh expressions.

Temporary tuple destructuring checks the whole source before introducing internal
receipts, then acquires each selected component. Definitive destructuring transfers
the whole wrapper and unpacks it atomically, preserving child contracts. Scalar
= bindings copy selected contents; := bindings acquire them. No direct permanent
partial extraction is introduced by this operation.

## Indexed destinations

`AssignmentTarget::Acquired` denotes an index result whose temporary possession
records the actual selected predecessor. The shared operation verifies mutable
access, restores the temporary receipt, and replaces that exact position using
the same assignment transition. A computed owned index result has no such place
and produces NotAssignmentPlace. Read-only results reject writes.

The selected runtime event is saved once. Its mirror survives restoration until
the atomic replacement completes, so its SelectionId/path is not lost or
reevaluated. Ordinary expression finishing later prunes unused selection views
only when their debts allow it. := to an already initialized indexed position
fails the same state precondition as an initialized independent binding or field.

These are ownership effects. Inline field placement, address stability and physical
storage reuse remain backend/memory-planning responsibilities.

## Boundary integration

Restoring an enclosing temporary aggregate can move a contained loan into a
surviving predecessor. Boundary settlement therefore rechecks outgoing/dead-target
relationships after every successful finalization step. The common rebasing
operation bypasses newly ending intermediates while preserving the original
external destination. It still rejects invalid escapes to ending definitive data.
No assignment-specific restitution implementation or second obligation table exists.

## Tests

- [AST tests](../../src/ast/builder/tests.rs): declaration, typed declaration,
  tuple binding and reassignment operators, original CST nodes and exact spans.
- [Value typing tests](../../src/value_typer/tests.rs): saved operators and type
  links; initialized destination rejection remains an ownership responsibility.
- [Assignment primitive tests](../../src/ownership/validation_tests/assignment.rs):
  source consumption, restitution, scalar behavior, destination states, partial
  sources, construction, indexed slots, saved dynamic selection, inherited read,
  component debts, fresh-origin rejection, boundary rebasing and rollback.
- [Ownership integration tests](../../src/ownership/integration_tests.rs): normal
  pipeline behavior, returned acquisitions, temporary scalars, tuple destructuring,
  partial extraction, indexed replacement and unchanged argument contracts.

The constant operand/materialization and recursive contract implementations are
covered by [Stage 37](37-constants-recursive-contracts.md). Scalar constants use
explicit materialization under the existing scalar `=` rule; static `str`
constants reject direct assignment, including after forwarding through calls.
The constant policy is **provisional and to be challenged**.
