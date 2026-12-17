# Concrete generic-body typing

Implementation: [body_typer.rs](../../src/body_typer.rs), the saved constraint
[worklist](../../src/types/execution.rs), [inference graph](../../src/types/inference/graph.rs)
and [dependent path operation](../../src/types/static_ops.rs).

## Instantiation model

Generic bodies are checked for each concrete instantiation. An unbounded T does
not promise builtin arithmetic, but `sum<i64>` may use `+`; `sum<SomeStruct>` is
rejected. Declared feature contracts still apply to actual arguments, including
exact read/retain contracts. Nominal operator overloading is not implemented.

The prototype retains its original generic types and pending constraints. A
context never overwrites the AST, symbols, original signature or prototype node
map. BodyKey contains the existing declaration NodeId and a sorted complete
SymbolId-to-TypeId environment. BodyTyping contains contextual node/symbol maps,
expression/operator/member/callable/call/protocol tables, an effective return type
for callable bodies, and numeric proofs.
All TypeIds index the same append-only Program type table.

```rust
use corboc_rs::{Program, ast::NodeId, body_typer::BodyKey, types::Type};

pub fn instantiated_type<'a>(
    program: &'a Program, context: &BodyKey, node: NodeId,
) -> Option<&'a Type> {
    let body = program.typing().body_types().get(context)?;
    program.types().get(body.type_of(node)?)
}
```

A source node can therefore have u8 in one body context and i64 in another.
Getters only read published resources. Declaration IDs, source values/spans and
CST origins remain those of the original AST. Context keys preserve lexical
captures: closure interfaces carry their visible generic environment even when
their ordinary parameter/result types do not mention it.

## Execution and dependencies

BodyTyper requires numeric/value typing and the saved basic inference plan. It
substitutes existing graph/type data, resolves dependent partial parameters, then
uses the shared value/call/member/operator operations. It never executes a
previous parser, AST builder, symbol resolver, type resolver or typer pass.

Prototype equalities involving rigid parameters are retained rather than guessed.
The context applies its substitution and rechecks them. Numeric literals with a
parameter-dependent context remain pending in the prototype; a concrete context
selects the numeric width and validates magnitude. No named function return type
is inferred from its body; source omission continues to mean Unit.

A work queue begins with concrete call substitutions. Nested calls add their
concrete bodies, and repeated identical keys are processed once. Owner arguments
are included for generic methods, including partial receivers and static method
paths. Generic type contexts also validate their constant expressions. Namespace
specialization is finite: recursively declared fields are not expanded forever.
A chain exceeding 128 nested distinct body instantiations reports
RecursiveExpansion rather than publishing an incomplete successful analysis.

Callable uses in saved generic bodies supply bidirectional equations for inferred
closure arguments. These equations do not certify a body: once the callable type
is concrete, BodyTyper still checks the full body and its numeric/feature rules.
Fresh invocation slots keep different calls independent. Open binders inside a
polymorphic function item are bound variables, not unresolved outer dependencies.
Recursive references instantiate their own binders freshly; a recursive call may
therefore switch to another concrete type. Captured environments include only
lexically relevant binders and explicit/owner arguments, not unrelated caller
binders. Callable argument maps are sorted and canonicalized during interning.

## Dependent namespaces

The symbol resolver records value paths rooted in a declared parameter as
DependentPath resources: source name NodeId, owner SymbolId and existing tail
segment IDs. It binds the lexical root but does not invent a member declaration.
Expression typing retains that dependency explicitly.

For `T::make`, `T::Some` or `T::VALUE`, a concrete body selects the actual member,
checks module visibility, specializes the saved signature/type and records a
StaticResolution in its callable table. Constructor parameters such as C<T>
apply their already-declared input types before namespace selection. Selected
method bodies enter the same instantiation queue. The earlier lexical table is
preserved; downstream consumers use the contextual static/member records.

## Publication, failures and validation

Unresolved expressions/equalities in a concrete body, nominal operators,
unsatisfied concrete features, incompatible returns and invalid literal values
fail analysis. Pointer-sized literals require an explicit Program target.
Uninstantiated templates remain available as templates; they are not reported as
already checked concrete bodies.

Publication appends type descriptions and installs BodyTable transactionally.
Upstream numeric/value/expression or declaration publication clears body output
and final completion. Repeating the pass preserves IDs and content.

Tests cover independent numeric instantiations, nested/recursive calls, partial
parameters and receivers, tuple/range/pattern bindings, callback inference,
closure identity, generic literals/conditions, actual method selection, dependent
static paths, higher-kinded static dispatch, type-level constants, source
preservation, diagnostics, cloning, reruns and invalidation.

## Associated constants and data contexts

Concrete static resolutions preserve an associated constant's actual owner,
including ordinary `Item<T>::N` paths as well as dependent `T::N` paths. Saved
owners enqueue the required generic struct typing context before later passes.
These struct contexts type constant initializer expressions; they have no
runtime callable interface and are not compiled as ownership effect programs.
[Stage 51](51-constant-evaluation.md) evaluates each concrete declaration using
those existing contextual types, numeric payloads and layout constants.
