# Expression typing — names, literals and tuples

Implementation: [expression_typer.rs](../../src/expression_typer.rs),
[types/inference/graph.rs](../../src/types/inference/graph.rs),
[types/inference.rs](../../src/types/inference.rs),
[types/expressions.rs](../../src/types/expressions.rs) and
[program/types.rs](../../src/program/types.rs) and
[types/info.rs](../../src/types/info.rs).

## Input and execution

`ExpressionTyper::new().resolve(&mut program)` returns
`Result<(), Vec<ExpressionTypeError>>`. This is a pass within type resolution,
after feature checking. It requires `Program::has_feature_checks()`; existing
generic feature obligations can remain deferred.

Inputs are the indexed AST forest, active-node metadata, saved value-name
bindings, declaration/symbol types, signatures, known generic specializations
and partial types. The pass reads these resources as data. It invokes no earlier
parser, AST builder or resolver and performs no lexical/member-name lookup.
Missing required saved bindings/types/specializations are errors rather than
requests to reconstruct previous results.

The supported expression forms are literals, name paths, self and tuples.
Parentheses were already normalized by the AST builder and need no new node.
Unsupported expression forms remain explicit pending records while their
supported subexpressions are visited.

## Literal types and numeric defaults

| Literal | Type |
| --- | --- |
| Boolean | bool |
| Character | char |
| String | str |
| Integer | Contextual integer builtin, otherwise i64 |
| Floating point | Contextual f32/f64, otherwise f64 |

Default integer and float types are **i64 and f64**. Defaults are assigned only
after all supported contextual constraints have propagated. Integer and floating
literal categories remain distinct: this pass introduces no integer-to-float
coercion or other implicit conversion. An incompatible numeric context is an
error. A generic parameter is not itself a known numeric builtin.

Expected types come from existing variable annotations, constant declaration
types, explicit function/method return annotations and direct function/method body
tails. Tuple expectations propagate element by element. Name aliases carry the
same equality constraints, so a later annotated use or return can determine an
earlier literal's type before defaulting:

```text
fn select() u8 {
    let first = 1;
    let alias = first;
    return alias;
}
```

Both first's initializer and alias have type u8. Without that contextual return
or another constraint, first's integer literal would default to i64.

`NumericLiteralTyping` records the literal NodeId, integer/float category,
TypeId and `defaulted` flag. This preserves the distinction between contextual
and fallback choices for later expression analysis. Integer digits, float
spellings, decoded strings, character values, spans and originating CST nodes
remain in the AST; the typer neither parses them again nor copies a converted
runtime numeric value into a new literal representation.

This increment selects types and checks their compatibility. Integer magnitude,
target-dependent usize/isize ranges, floating-point overflow/rounding and runtime
numeric representation are not validated here. Unsupported operators do not
propagate expectations into their operands yet. Later compound-expression
analysis can use saved expectations and numeric origins when refining defaults.

An absent return annotation remains `None` in the source signature and denotes
Unit semantically. This basic pass does not infer a named function result; final
body validation rejects value returns without an explicit annotation. Closure bodies are an expectation boundary: returns inside
a closure do not inherit the enclosing function's return type. Other nested
block tails are not implicitly treated as the enclosing function's return.

## Saved names and local bindings

A name or self expression follows its existing resolution-table SymbolId. Typed
parameters, constants, fields, generic values and whole/partial receivers reuse
their saved semantic types. Shadowed names are distinguished by SymbolId rather
than text. No name is looked up again in a lexical scope.

The pass also infers unannotated local binding types from supported initializer
expressions. Alias constraints are shared, so the resulting binding names,
declaration nodes and later usages reuse the same canonical TypeId.

For qualified associated constants, the pass reads the owner's saved application
and cached specialized member type. Empty enum variants are enum values and
reuse the saved variant signature's enum type, specialized for a saved owner
application when present. A payload-bearing variant is a constructor; its
callable type remains pending. Function/method values and type constructors
also remain pending because semantic callable types have not been implemented.
A namespace/module itself is not a value.

Some qualified value forms overlap in the current parser, and generic enum value
paths are not directly recognized by its variant-path production. Tests isolate
these boundaries with narrow CST/prebuilt AST fixtures. This pass consumes the
existing path components and saved arguments; it does not extend the grammar.

## Tuples and constraint solving

A tuple expression has the ordered element types `Type::Tuple(Vec<TypeId>)`.
Nested tuples retain their shape. Types are interned in the shared TypeTable,
so equal tuple shapes share identity. No tuple type is fabricated when an
element's actual expression type remains pending.

For `let (first, second) = value;`, each declared symbol is connected to its
corresponding tuple element. The pass checks arity and rejects non-tuple
initializers. Individual elements can be inferred while another element remains
pending; for example, the first binding in `(1, make())` can be i64 even though
call typing is not implemented. Existing annotated tuple bindings retain their
earlier declaration types.

The temporary equality graph has one slot per expression/binding, canonical
known-type slots and structural tuple slots. Union by rank merges equalities;
tuple constraints unify corresponding elements, and an occurs check rejects
recursive inferred tuple shapes. Unknown slots never become semantic TypeIds.
The pre-default graph and collected expression/operator/binding records are
retained in a private InferencePlan. Numeric defaults are the final solving step.
[Operator typing](23-operator-types.md) resumes that snapshot to add constraints;
it invokes no basic collection pass. Readiness checks follow initializer
and projection dependencies, with memoization per node/projection. An expected
type alone never completes an unsupported producer.

## Contexts and pending work

Executable initializers, constants, expression statements, returns, block tails,
condition/iterator/match subject expressions, index expressions and explicit
annotation expression/call values are registered. Assignment values are visited
without assignment checking or expectations from their targets. Call arguments
are visited without parameter inference. Pattern literals, size/count metadata
and excluded conditional ASTs are not standalone expression inputs.

`DeferredExpression` stores its existing NodeId, an optional expected TypeId, and
one `PendingExpression` reason:

| Reason | Meaning |
| --- | --- |
| `Unsupported` | Unary/binary operation, call, field/index access, closure or question expression needs a later pass |
| `SymbolType` | An inferred binding/parameter does not yet have a proved producer type |
| `CallableType` | Function/method or payload-variant value needs a callable type model |
| `Constructor` | Type constructor expression needs constructor/call typing |
| `PartialParameter` | Generic partial parameter/receiver still has an unresolved selection |
| `TupleElements` | Ordered source IDs of tuple elements that remain pending |
| `OperatorOperands` / `OperatorCapability` | Refined pending reasons supplied by the subsequent operator pass |

An unsupported call in `let value:u8 = make();` stores u8 as its expectation,
not its inferred result type. Its declaration's annotated u8 remains available;
the call itself has no `Program::type_of` result. An unannotated local with an
unsupported initializer likewise receives no inferred symbol type merely from
a contextual constraint. Known tuple projections can still be published.

## Program resources, errors and invalidation

`Program::expression_types()` exposes the immutable ExpressionTypeTable:

| API | Stored result |
| --- | --- |
| `type_of(node)` / `resolved()` | Successfully typed expression IDs and TypeIds |
| `pending(node)` / `deferred()` | Pending expression descriptions and expectations |
| `numeric(node)` | Numeric type/category and contextual/default origin |
| `inferred_symbols()` | Newly inferred local symbol types |

Resolved expressions and inferred binding/declaration/path links are also
published in the shared `Program::node_types()` and `symbol_types()` maps.
`Program::type_of`, `resolved_type` and `type_of_symbol` therefore work for these
new results without executing analysis. IDs navigate existing AST components,
CST origins, declarations and modules. Table iteration order is unspecified.

The pass drafts types, constraints and output tables. It publishes only on
success, appending canonical builtin/tuple types and preserving all previous
TypeIds, declaration bindings, signatures, generic resources, partial fields,
feature results and their completion flags. It adds no new nominal application
requiring an earlier pass. Failure leaves every Program resource present at
entry intact, including a previous successful expression result.

`has_expression_types()` records successful publication for this supported
subset. `has_deferred_expressions()` reports expressions awaiting further work.
Neither flag claims full body, call, ownership or control-flow validation.

The table privately tracks only the node/symbol links this pass added. Successful
upstream mutations/publication remove those owned links and clear its flag/table,
while preserving upstream declaration types. This includes feature or partial
resolver reruns, new public type interning, manual type reassignment, and
name/scope/module/target changes. Failed mutations and re-interning an existing
type preserve the results. Reruns strip their own old additions from the inputs
before solving again, preserving default origins and canonical identity. Clones
own independent tables and retain valid local IDs.

`ExpressionTypeError` contains a source NodeId/span and structured kind:
`FeatureChecksRequired`, `MissingNameBinding`, `MissingSymbolType`,
`MissingSpecialization`, `NotValue`, `TypeMismatch`, `ExpectedTuple`,
`TupleArity`, `InvalidTupleArity`, `NumericType` or `RecursiveType`. Type-mismatch
descriptions use readable type names rather than unpublished draft TypeIds.

## Public entry point and tests

```rust
use corboc_rs::{Program, expression_typer::{ExpressionTyper, ExpressionTypeError}};

pub fn type_expressions(program: &mut Program) -> Result<(), Vec<ExpressionTypeError>> {
    ExpressionTyper::new().resolve(program)
}
```

The [pipeline example](README.md) calls this explicitly after feature checking.
[Tests](../../src/expression_typer/tests.rs) cover defaults/context propagation,
all literal categories, retained AST/CST values, aliases, nested and partial
tuples, tuple destructuring and shape errors, shadowing, generic types, self and
partial receivers, imports/specialized values, closure boundaries, absent return
annotations, unsupported expressions, malformed/missing inputs, inactive nodes,
prerequisites, transactional publication, reruns, clones and invalidation.

```sh
cargo test expression_typer::tests
```

[Unary/binary typing](23-operator-types.md) is now the next implemented pass,
refining expression results while preserving the basic pre-default snapshot.
Remaining work includes receiver/member and index resolution, callable types,
calls, non-builtin operators, numeric value validation, assignments and full
return/control-flow checking. These consume the retained AST and analysis data
without invoking this or any earlier compiler pass to rebuild them.

Empty generic enum variants create occurrence-local inference slots and receive
arguments from context. Literals whose selected type is still a parameter retain
NumericContext obligations. Parameter-dependent equality conflicts are saved for
concrete body instantiation; they are not accepted as proved equalities.
