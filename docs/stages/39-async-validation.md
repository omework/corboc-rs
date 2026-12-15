# 39 — Async validation

## Accepted model and scope

The current model is specified in process [section 10.7](../../OWNERSHIP_VALIDATION_PROCESS.md#107-async-state-suspension-and-consuming-await).
It reuses the ownership rules and the assignment amendment, including the
provisional constant policy, which remains **to be challenged**.

```corbo
async fn work(value: str) str {
    yield;
    return value;
}

fn prepare(value: str) work {
    return work(value);
}

async fn run(value: str) {
    let task = prepare(value);
    let result = task.await;
}
```

Creation acquires inputs immediately. It does not execute body effects.
Arguments, including scalars, retain their parameter acquisition contracts.
Await consumes the future and returns the header's declared output. Only
obligations actually carried by that output survive; other inputs are
restituted before await returns. Ending definitive values and locals are
finalized through the ordinary engine. Destruction before execution finalizes
stored captures without running the body.

Await and yield require an async function/method. Ordinary closures are
synchronous boundaries. Async bodies can call synchronous helpers. The
programmer chooses runtime APIs for blocking work. These are the current
agreements; older reference syntax involving references, `mut` or branch
annotations is not imported.

## Source and saved types

[Grammar](../../src/corbo.ebnf) adds `AWAIT`, `YIELD`, `await_expression` and
`yield_instruction`. Await accepts a call, reference expression or parenthesized
expression, and can precede a question suffix. Parentheses can delimit nested
await operands. The existing member-name production excludes the await suffix.
Exact terminal exclusion uses already recognized lexical spelling; syntactic
CST trees remain opaque. This is general `ExceptMatcher` behavior, not a
keyword list in the parser.

The [AST](../../src/ast/expressions.rs) adds `AwaitExpression`; the
[statement model](../../src/ast/statements.rs) adds `YieldInstruction`. Both
retain the original CST/span and receive normal Program node/scope identities.

`Type::Future(CallableType)` is a per-definition generated state type:

- `declaration` links to the existing async definition.
- `parameters`/`contracts` describe input domains, including a method receiver.
  Partial domains use their base type for stable generated-type identity.
- `arguments` preserves the concrete generic environment.
- `return_type` is the awaited output, not the type of the async call expression.

Future types participate in canonical interning, substitution, inference,
dependency checks and Program type validation. Callable interfaces keep their
declared output; call inference wraps asynchronous invocation results in the
generated future type. Source types can name a definition, including explicit
generic arguments and qualified method names. Name resolution binds the
existing async declaration; it does not manufacture another declaration.
Actual capture layouts, including selected partial fields, are read from saved
signatures and concrete body contexts by
[the input-layout reader](../../src/types/asynchronous.rs). Later stages neither
re-resolve those selections nor equate the whole base type with stored fields.

`ValueTable::awaiting(node)` publishes `AwaitTyping { node_id, future, result }`
in ordinary and concrete generic body contexts. Context validation stops at a
closure boundary. Awaiting a non-future or suspending in synchronous code fails
type analysis transactionally. Generic future operands are checked in their
concrete contexts using the existing body-typing machinery.

## Shared flow operations

Implementation: [deferred.rs](../../src/ownership/deferred.rs),
[async lowering](../../src/ownership/lowering/asynchronous.rs),
[flow runner](../../src/ownership/flow.rs), and
[callable effects](../../src/ownership/effects.rs).

| Operation | Representation and transition |
| --- | --- |
| `Capture` | Compose already acquired operand positions into one ordinary structural owner tree. Preserve their debts, read restrictions and storage identities. |
| `OpenCapture` | Unpack stored operand positions without copying or erasing their obligations. Restore immutable constant operands as values. |
| `Suspend` | Preserve the running state and separately validate destruction of the async activation and nested active invocations. |

Creation evaluates/acquires the receiver and arguments in order, then captures
those positions. `Finish` settles expression intermediates while carrying the
new descriptor. No async-body `Invoke` is emitted at creation. A synchronous
factory returning a future still executes its own ordinary body immediately.

Await takes the descriptor through the ordinary consuming/retain transfer,
opens its stored operands, and invokes the already compiled body graph.
Consequently, a named temporary acquisition of a future cannot be consumed.
Nested calls use existing activation and boundary rebasing. Result extraction,
unused-input restitution and cleanup use existing exit rules. Enum constructor
callable interfaces now advertise the same temporary-input contracts as their
compiled ownership programs; enum results can preserve composite acquisitions.

Immutable constant fields live in `FlowState::constant_fields`, indexed by the
descriptor's existing storage identity. They contain symbols/values, not owners
or restitution links. Moving descriptors preserves that identity. Call outcomes
carry this data along with the ordinary state. Canonicalization includes constant
fields of live descriptors so distinct future states cannot be conflated.

## Suspension and destruction proofs

Suspension leaves scopes, active owners, initialized locals, prepared arguments,
read restrictions and exact restitution links intact. A child suspension also
suspends its enclosing async execution. Each `Suspend` runs the common boundary
resolver on an independent state copy, ending async frames from inside out up
to the original caller boundary. Cleanup alternatives use the existing
transaction explorer. The resumption state is unchanged.

`FlowResult::suspensions` stores `SuspensionProof { node, state, destruction }`.
Each destruction outcome contains the resulting state and ordered actions.
Callable invocation and contract replay preserve nested suspension proofs.
Recursive async calls use the existing effect fixed point; neither recursive
depth nor the number of suspensions is truncated into a successful proof.
Existing convergence bounds still produce explicit failed proofs.

These are validation checkpoints and continuation graphs. They are not an
implementation of runtime polling or physical state-machine code generation.
Stable logical identities are preserved; later storage planning must supply
stable runtime storage for values surviving suspension.

## Send inventory

[Send checking](../../src/send_checker.rs) applies ordinary structural
propagation. Async does not imply send. `SendTable::future_fields(type_id)`
retains source NodeId/type pairs for:

- Initial arguments and receiver captures.
- Locals whose lexical lifetime spans suspension, including cleanup-only locals.
- Pending child futures.
- Earlier evaluated operands of enclosing calls, tuples and index operations.

The inventory uses saved concrete body types and source/scope identities. It
does not invoke type inference or ownership validation. A local destroyed in a
preceding scope contributes no suspension field. Explicit `!send` restrictions
propagate automatically through the inventory and normal stored-field graph.
Only APIs requesting `send` impose a send requirement.

The current inventory conservatively retains lexically live locals; general
early-death and move-sensitive slot elimination are not implemented. It may
therefore reject transfer where more precise liveness could establish eligibility.

## Publication and boundaries

Type resources remain under TypeAnalyzer's transactional publication. Ownership
requires completed type analysis and reads saved future/await/send data directly.
No earlier stage is called to rebuild data. Successful validation installs
immutable effects, suspension proofs and body proofs through `OwnershipInfo`.
Failure publishes nothing; upstream changes invalidate ownership, while clones
retain their own prior immutable resources.

This pass supports async functions and methods. It does not introduce anonymous
async-block syntax, a scheduler, state pools, native polling, a std executor, or
code generation. Runtime locking and trusted external effect contracts remain
explicit proof gaps. No thread/branch annotation or concurrency ownership graph
is introduced. Constructors are outside this work.

## Validation

Full regression: **838 unit tests and 2 doctests pass**, including 167 ownership
tests. Changed Rust modules pass targeted formatting checks; Markdown links and
fences and `git diff --check` pass.

- [Primitive tests](../../src/ownership/validation_tests/deferred.rs): stored
  acquisition identity, exact restitution, opening without copying or early
  restitution, and destruction proofs that leave resumption state unchanged.
- [Async integration tests](../../src/ownership/async_tests.rs): immediate/lazy
  capture, consuming await, read propagation, methods, partials, generic bodies,
  synchronous factories/helpers, returned obligations, constants, question
  extraction, recursive contracts, send propagation, and publication/invalidation.
- [AST tests](../../src/ast/builder/tests.rs): source CST, spans, postfix ordering
  and named generated types.
- [Matcher regression](../../src/cst/consumer/matcher_tests.rs): lexical terminal
  exclusion and syntax opacity.

The two-name argument fixture composes parsed AST components to avoid an existing
slow general parse. It still runs normal resolution and full type/ownership
analysis. The validation passes themselves never reconstruct those components.
