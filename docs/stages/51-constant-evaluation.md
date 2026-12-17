# 51 — Checked compile-time constant evaluation

## Entry point and stage order

[ConstantEvaluator::evaluate](../../src/constant_eval.rs) consumes a Program with
current successful memory planning. The order is:

```text
resolved typed AST + concrete body typing + parsed numeric values
  -> ownership validation
  -> physical layouts and memory plan (including numeric SIZE/ALIGN)
  -> constant evaluation
  -> later backend consumers
```

This is a separate pass. It never invokes a parser, AST builder, resolver,
inference, numeric validator, ownership analyzer or memory planner. It does not
execute user functions or create runtime owners. All syntax, names, source
locations, types and layout values come from saved resources.

Requiring the memory resource means that `T::SIZE`/`T::ALIGN` are available even
for generated future layouts that need saved suspension state. This pass does
not change memory policy syntax or make annotations depend on newly evaluated
values; the existing allocation capacities keep their existing contracts.

```corbo
const COUNT: usize = 64;
const POOL_BYTES: usize = u64::SIZE * COUNT;
const ALIGNED: usize = (POOL_BYTES + u64::ALIGN - 1) & ~(u64::ALIGN - 1);
```

The values above are 64, 512 and 512 on the supported compiler ABI. General
constant evaluation introduces no new grammar production: it evaluates the
existing restricted `const_expression` tree and its already typed operators.

## Inputs reused from preceding stages

- The AST supplies the existing expression/component nodes, operator kinds,
  decoded bool/string/character data, original CST nodes and source spans.
- The resolver supplies original declaration symbols, imports, namespace/privacy
  bindings and active/inactive selection. No lexical lookup is repeated.
- Declaration/type resources supply fixed scalar types and actual generic
  arguments. Contextual static resolutions now preserve concrete owners for
  ordinary associated constants as well as paths rooted in type parameters.
  This lets BodyTyper save the required struct constant context even for a
  reference such as `Item<T>::N` in another generic body.
- [NumericValue](../../src/numeric_validator.rs) now retains a
  `NumericLiteralValue`: integer magnitude as u64, or selected f32/f64 IEEE bits.
  The existing validation pass already parses each literal to check its range;
  it saves that result instead of discarding it. Evaluation never reparses a
  spelling. Generic contexts keep their own rounded/validated literal values.
- MemoryInfo supplies the already computed layout constants and TypeId layouts.
  Queries use the exact BodyKey when needed and retain the target compiler ABI.

For a direct signed minimum, e.g. `-128:i8`, the numeric record contains magnitude
128 with the existing negative flag. Unary evaluation constructs -128 directly;
it does not publish an invalid positive i8 value for the literal child. Nested
negation still checks its result and rejects `-(-128):i8`.

## Resource and canonical identity

Successful evaluation publishes an immutable `ConstantInfo` through
`Program::constants()`; `has_constant_evaluation()` reads its availability.

```rust
pub struct ConstantKey {
    pub symbol: SymbolId,
    pub arguments: Vec<(SymbolId, TypeId)>, // sorted lexical generic binders
}
pub struct ConstantValue {
    pub ty: TypeId,
    pub data: ConstantData,
}
pub enum ConstantData {
    Integer(i128), // all supported signed/unsigned values; ty defines width/sign
    F32(u32),     // exact IEEE bit representation
    F64(u64),
    Boolean(bool),
    String(String),
    Character(char),
}
pub struct ConstantEntry {
    pub key: ConstantKey,
    pub declaration: NodeId,
    pub span: Span,
    pub value: ConstantValue,
    pub dependencies: Vec<ConstantKey>, // sorted unique direct edges
}
```

These IDs belong to the same Program as its existing resources. An ordinary
constant has an empty argument vector. A generic constant is identified by its
original declaration plus concrete bindings of its lexical generic parameters;
unrelated caller binders do not create different constant identities.

`ConstantInfo` exposes:

| Accessor | Saved result |
| --- | --- |
| `declaration(symbol)` | Nongeneric declaration entry |
| `get(&key)` / `entries()` | Concrete declaration entries and dependencies |
| `expression(node)` | Global evaluated initializer nodes and constant usages |
| `in_body(&body, node)` | Values in that exact concrete context |
| `usage(body, node)` | Existing name-expression node to canonical ConstantKey |
| `operand(&ownership_value)` | Value of a saved immutable ownership operand |
| `templates()` | Generic constant declaration symbols retained as templates |

Only constant initializers are executed. Ordinary runtime arithmetic/calls are
not speculatively evaluated. Constant name usages outside initializers receive
saved bindings/values for later consumers, without executing their surrounding
expressions. Character data is supported by the scalar representation; this
pass does not expand the grammar's currently allowed constant header types.

## Dependencies and cycles

The pass registers all active nongeneric constants and all saved concrete
instances of generic constant declarations. It visits roots in canonical key
order, evaluates dependencies recursively and memoizes every successful entry.
Forward declarations and diamonds therefore work independently of source order.
Repeated references record one direct edge and reuse the same evaluated result.

A key on the active declaration stack is a cycle. `ConstantErrorKind::Cycle`
contains the closed path, including the repeated first/last key. The diagnostic
points at the existing usage node that closes it, with its source span and
concrete BodyKey where applicable. Direct, indirect and generic cycles use the
same dependency mechanism. Inactive declarations are absent; unused generic
templates receive no guessed concrete value. Their instantiations are checked
when the preceding type stage supplies concrete contexts.

The current recursion budget is 256 nested declarations/expressions.
Exhaustion reports EvaluationLimit and publishes nothing; it never certifies a
truncated dependency graph. Each successful resource covers all registered
concrete declarations, including unused nongeneric constants.

## Arithmetic semantics

The [scalar operation implementation](../../src/constant_eval/arithmetic.rs)
works at the saved type's width, not the Rust host's usize. Current supported
pointer integer types are 64 bits, matching the explicit target/compiler ABI.

- Integer `+`, `-`, `*`, unary minus and left shift must produce a representable
  result at **each** operation. There is no wrapping or later cancellation of
  an overflowing intermediate value.
- `/` truncates toward zero; `%` has the dividend's sign. Both reject zero
  divisors and the signed minimum/-1 overflow case.
- Shift counts may use any integer type, as established by typing. Negative
  counts and counts at least the left operand's width reject with InvalidShift.
  Signed right shift preserves the sign. Left shift that loses representable
  bits is an overflow.
- `&`, `|`, `^` and `~` use the selected width. Unsigned complement masks to that
  width, so `~0:u8` is 255. Signed complement uses two's-complement values.
- f32 and f64 operations preserve their selected IEEE width, including literal
  rounding and each intermediate operation. Signed zero is preserved. Finite
  underflow follows IEEE representation. Division by either signed zero rejects;
  a non-finite arithmetic result rejects with NonFinite.
- The shared operation core also understands typed comparisons/logical operators;
  AST logical forms short-circuit. This does not add those forms to the restricted
  source constant grammar or relax earlier operator type checking.

Arithmetic errors identify the existing failing expression, selected TypeId and
context. Their kinds distinguish Overflow, DivisionByZero, InvalidShift and
NonFinite. Missing saved evidence and nonconstant AST operations reject explicitly.

## Ownership connection

The **constant ownership policy remains provisional, to be challenged**; see
[Stage 37](37-constants-recursive-contracts.md). Evaluation does not change read,
retain, scalar materialization or restitution rules and does not rerun ownership
validation using folded values.

`ConstantOrigin::SpecializedSymbol { symbol, owner: TypeId }` preserves a generic
associated constant's concrete owner through ordinary immutable operand
forwarding, calls and materialization. Nongeneric origins keep Symbol(SymbolId),
and layout properties keep TypeLayout(query). The common Engine checks the
specialized origin's concrete namespace; it grants no new access privilege.
`ConstantInfo::operand` maps these saved origins to evaluated declaration values
or the existing layout integer. Later consumers need no source reconstruction
to distinguish `Item<u8>::N` from `Item<u64>::N` after a helper forwards it.

Struct BodyTyping contexts exist to type their constant initializers; they are
not executable ownership effect programs. The ownership work queue includes
callable contexts through their saved interfaces and leaves data contexts to
constant evaluation. The shared ownership validation machinery is unchanged.

## Publication, invalidation and remaining boundaries

Evaluation builds a local draft and publishes only after all required constants
and usage bindings succeed. Failure leaves AST, types, ownership, memory and any
previously published resource unchanged. The diagnostic API returns the first
error in a Vec, consistent with stage entry-point conventions.

ConstantInfo retains the exact MemoryInfo Arc it consumed. Its getter hides stale
values when that memory generation, ownership, types, names, modules or target
changes. A new successful memory plan clears constant output; clones retain
independent valid resources. No getter starts work or falls back to another
instantiation. Repeated evaluation is deterministic.

This pass does not implement const functions, loops during evaluation, runtime
optimization, configurable-constant overrides, std pool allocation, or a C++
emitter. Future consumers must read saved values and bindings rather than call
this evaluator to build missing resources.

## Verification

[Integration and scalar tests](../../src/constant_eval/tests.rs) cover arithmetic
precedence, target layout calculations, memoized forward/diamond dependencies,
direct/indirect/generic cycles, every integer width, signed minima, unsigned
complement, intermediate overflow, invalid division/shifts, float rounding,
non-finite results, decoded literals and aliases, imports and associated names,
concrete generic owners, preserved operands through calls, inactive declarations,
templates, source locations, transactional publication and invalidation.
[Ownership primitive tests](../../src/ownership/validation_tests/constants.rs)
verify specialized-origin reads, materialization and rejection of invalid owners.
