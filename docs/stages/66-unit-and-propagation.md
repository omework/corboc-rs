# Explicit unit values and generic error propagation

## Syntax and saved components

`()` is the explicit type and value with no payload. `fn main() {}` continues
to declare a function returning no value. A function returning a non-unit value
still declares that return type; nothing here introduces return-type inference.
Examples include `fn empty() () { return (); }` and `Result<(), Error>`.

The grammar distinguishes UNIT_TYPE from unit_expression by context. Tuple
expressions/types still require at least two elements. UnitType and UnitExpression
keep their original CST, IDs, scope and source locations. Declaration typing and
expression inference map them to the existing canonical Type::Unit. Ownership
uses ordinary value creation/transfer/finalization; layout and execution reuse the
existing zero-payload unit representation. No reference or new copy contract is
introduced. `()::SIZE` and `()::ALIGN` consume the saved unit layout.

return, break and continue are reserved in identifier positions. Their control
productions and question suffixes remain unchanged. In particular,
`return (status,ticks);` has one CST: a return carrying a tuple, rather than a
competing call to a function named return.

## Tuple result inference

A destructuring declaration creates tuple equations between the initializer and
its binding slots. Those equations validate arity and component types. Once a
resolved call/member's input dependencies are ready, its output is ready for
projection as well. Inference publishes the existing projected binding slots;
it does not type the call again or request work from a preceding stage.

## Propagated wrapper specialization

The existing question typing rule requires the same enum declaration and equal
failure payload types. Its success type may differ from the enclosing result:
`Result<Duration, Error>` can propagate into `Result<(), Error>`.
QuestionTyping now saves the validated propagation target alongside the source,
success/failure identities and extracted value type. Let conditions have no
propagation target. Concrete body contexts publish their own saved facts.

Ownership lowering returns the existing value when both enum types are equal.
Otherwise it composes existing Unpack, Aggregate, Expand, RestrictAlternatives
and Finish operations to construct the target wrapper around the active failure
payload. The wrapper receives its own planned storage; payload bindings preserve
their original storage and obligations. This does not reinterpret or copy the
whole source enum. Empty and multiple-payload failure variants use the same path.
The shared engine validates exclusivity, restitution and cleanup as usual.

Memory planning and the backend consume that ordinary graph. The original
construction restriction supplies the saved runtime discriminant; observing a
variant on an edge still never writes its tag. No error type spelling is special.

## Verification

Parser tests cover unit types/values/layout queries, tuple returns, and rejected
control-word identifiers. AST tests check CST and source location retention.
Type-stage tests cover tuple-return projection, generic calls, bad tuple arity
and invalid value returns. Native tests exercise unit parameters/enum payloads
and layout constants in debug and optimized builds. Propagation tests cover
empty, multiple and non-copy failure payloads with restitution and cleanup.
Actual std Result/Option/time imports are additionally tested through the CLI.

The complete constant ownership/materialization policy remains **provisional and
to be challenged**; this change does not revise that policy.
