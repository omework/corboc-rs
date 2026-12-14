# Unary and binary expression typing

Implementation: [operator_typer.rs](../../src/operator_typer.rs),
[types/operations.rs](../../src/types/operations.rs),
[types/operators.rs](../../src/types/operators.rs),
[types/inference.rs](../../src/types/inference.rs),
[types/inference/graph.rs](../../src/types/inference/graph.rs) and
[program/types.rs](../../src/program/types.rs) and
[types/info.rs](../../src/types/info.rs).

## Input and execution

`OperatorTyper::new().resolve(&mut program)` returns
`Result<(), Vec<OperatorTypeError>>`. It is a pass within type resolution,
after [basic expression typing](22-expression-types.md), and requires
`Program::has_expression_types()` plus its saved inference state.

The pass consumes existing operator kinds, operator/operand NodeIds, type
constraints, value-binding dependencies, tuple projections and numeric categories.
It invokes no earlier parser, AST builder, name/type resolver or expression
collector. A missing or malformed saved inference record is diagnosed rather
than reconstructed from source.

## Builtin rules

All arithmetic operand types match exactly. There is no implicit integer
widening, signedness conversion or integer/float coercion.

| Operator | Operands | Result |
| --- | --- | --- |
| Unary `-` | Signed integer or float | Operand type |
| Unary `~` | Integer | Operand type |
| Unary `!` | bool | bool |
| `+`, `-`, `*`, `/` | Same integer or floating type | Operand type |
| `%` | Same integer type | Operand type |
| `&`, `|`, `^` | Same integer type | Operand type |
| `<<`, `>>` | Integer left operand; any integer count type | Left operand type |
| `==`, `!=` | Same builtin scalar type: integer, float, bool, char or str | bool |
| `<`, `<=`, `>`, `>=` | Same numeric type, or char/char | bool |
| `&&`, `||` | bool/bool | bool |

Integer families include u8/u16/u32/u64/usize and i8/i16/i32/i64/isize.
Floating types are f32/f64. Remainder is integer-only. Shift counts need not
match the width or signedness of the left operand, and do not determine the
result type. String concatenation/ordering and boolean bitwise operations are
not builtin rules in this pass.

These are type rules. The pass does not evaluate division/remainder by zero,
negative/oversized shift counts, overflow, integer magnitude or floating-point
rounding. It preserves logical operator kinds for later short-circuit and
ownership/control-flow analysis.

## Saved constraints and numeric refinement

The basic pass now retains an `InferencePlan` immediately before numeric
fallback defaults. It contains the already-built equality graph, expression and
operator descriptions, symbol slots, initializer dependencies, binding/projection
records and declaration IDs. Unknown slots remain temporary constraint data;
they are not new semantic TypeIds or AST nodes.

The shared data operations live in `types::inference`. They operate on these
saved resources, not on source text or reconstructed expressions. The operator
pass resumes a clone, adds builtin constraints, then applies i64/f64 fallbacks
only where the enlarged context still leaves numeric types unknown.

```text
fn select() u8 {
    let original = 1;
    let pair = (original, 2.0);
    let (value, other) = pair;
    return value + 3;
}
```

Basic typing records original as a defaulted i64 and the addition as pending
with expected u8. Operator typing connects the addition, value and its tuple
projection. Original and 3 become contextual u8; pair's type becomes (u8,f64).
The float remains defaulted f64. The pass updates every affected inferred
expression/binding link together, including name paths and tuple declarations.

Canonical types are immutable: the old i64 and (i64,f64) TypeIds remain valid in
the shared table, while refined links use the existing/new u8 and (u8,f64) IDs.
Explicit declaration/signature types remain unchanged. `NumericLiteralTyping`
records the refined type and whether it is still defaulted.

The expression table retains its original basic plan for deterministic operator
reruns. The operator table also retains an enriched pre-default plan for future
passes to resume. Later context can therefore refine provisional numeric types
without asking either earlier pass to execute again. Operator kinds and operand
IDs remain available for validating newly concrete capabilities.

## Dependencies and unresolved capabilities

A proven operator requires valid builtin operand types and completed operand
producers. An expected type alone does not turn a call, member access, inferred
parameter or other pending producer into a completed value.

For example, `let result:u8 = make() + 1;` propagates u8 into 1 and records the
addition's expected u8. Because call typing remains pending, the addition itself
receives no `Program::type_of` result and no completed operator proof.

Generic parameters, nominal types, tuples, partial types and other non-builtin
operands require capability selection beyond these builtin rules. They remain
explicit pending cases. A feature method named add is not automatically an
operator implementation, and structural tuple equality is not assumed. The
checker does not impose builtin operand equalities on such unresolved dispatch.

Comparison/logical results carry a bool constraint even when operand completion
or capability selection is pending. Concrete incompatible builtin operands or
an incompatible contextual result produce errors. Compound expressions using
pending operators remain pending through their saved initializer dependencies.

## Output and navigation

`Program::operator_types()` exposes the immutable OperatorTypeTable:

| API/data | Meaning |
| --- | --- |
| `get(node)` / `resolved()` | Completed builtin operator typing records |
| `pending(node)` / `deferred()` | Pending operator descriptions |
| `OperatorInput` | Operator NodeId, reused AST operator kind, ordered operand NodeIds |
| `OperatorTyping` | Expression NodeId, input, ordered operand TypeIds and result TypeId |
| `DeferredOperator` | Expression NodeId, input, optional expected result and reason |
| `PendingOperator::Operands` | Source IDs of unfinished operand producers |
| `PendingOperator::Capability` | Non-builtin operand types awaiting operator capability selection |

`OperatorKind` wraps the existing AST UnaryOperatorKind/BinaryOperatorKind
values; no duplicate operator spelling parser or synthetic declaration is added.
Operator IDs identify the existing operator component and its precise span/CST.
Expression and operand IDs navigate the existing AST through Program.

The shared expression table is refined at the same time. Its pending operators
use `PendingExpression::OperatorOperands` or `OperatorCapability`; supported
subexpressions retain their own resolved/pending records. Existing APIs
`type_of`, `resolved_type`, `type_of_symbol` and `expression_types` expose the
refined types directly. Getters execute no analysis. Table iteration order is
unspecified; constraint processing follows sorted source node IDs.

## Publication, failures and invalidation

The pass drafts types, resumed constraints, expression refinements and operator
results. It publishes these together only on success. Failures preserve every
Program resource present at entry, including previously defaulted basic types
and pending records. Existing AST/CST values, source locations, symbols, name
bindings, declarations, signatures, generic specializations, partial selections
and feature proofs are preserved.

`has_operator_types()` means this pass completed for its finite known inputs.
`has_deferred_operators()` distinguishes pending producer/capability work.
`has_deferred_expressions()` reflects the refined expression table. These flags
are not claims of complete call, numeric-value, body or ownership validation.

Expression publication/reruns clear prior operator results. Earlier-stage
publication, new public type interning, manual type reassignment and
name/scope/module/target changes clear them through the expression invalidation
chain. Pass-owned expression links are removed while upstream declaration links
survive. Failed mutations and re-interning an existing type preserve results.
Operator reruns resume the retained basic baseline; clones keep independent
result tables with valid local IDs.

`OperatorTypeError` retains an existing NodeId/span. Its kinds are
`ExpressionTypesRequired`, `InferenceRequired`, `InvalidInference`,
`InvalidOperands` and wrapped `Constraint` diagnostics. Invalid operand-family
diagnostics point to the existing operator component and retain readable type
names; propagated literal/context errors retain their own source nodes. Errors
never require access to unpublished draft TypeIds.

## Entry point and tests

```rust
use corboc_rs::{Program, operator_typer::{OperatorTyper, OperatorTypeError}};

pub fn type_operators(program: &mut Program) -> Result<(), Vec<OperatorTypeError>> {
    OperatorTyper::new().resolve(program)
}
```

The [pipeline example](README.md) calls this explicitly after basic expression
typing. [Tests](../../src/operator_typer/tests.rs) cover arithmetic/unary/bitwise
rules, integer/float widths, comparisons/logical operators, mixed-width shifts,
context refinement through aliases and tuple projections, invalid type families,
unsigned negation, pending calls/capabilities, saved-state integrity, source
locations, inactive branches, transactionality, clones, reruns, upstream
invalidation and retained basic/enriched constraints.

```sh
cargo test operator_typer::tests
```

Member/index resolution, callable types and calls, numeric value validation,
assignments, full return/control-flow checking and non-builtin operator
capabilities remain later analysis.
