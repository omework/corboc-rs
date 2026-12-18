# Bracket ranges as ordinary method calls

Implementation: [grammar](../../src/corbo.ebnf),
[AST expressions](../../src/ast/expressions.rs),
[AST builder](../../src/ast/builder/expressions.rs),
[expression constraints](../../src/expression_typer.rs),
[shared call execution](../../src/types/execution.rs),
[value protocols](../../src/types/values.rs) and
[ownership lowering](../../src/ownership/lowering.rs).

## Syntax and dispatch

```corbo
let portion := data[x..y];
// Method selection and arguments are those of data.range(x, y).
```

The initial syntax requires two explicit endpoints. The API interprets x as
included and y as excluded. Single-element `data[i]` keeps its existing
`index(i)` protocol and usize parameter context. Range methods receive two direct
integer arguments, with their types supplied by the method signature and ordinary
inference. There is no Bound or Range wrapper and no new semantic range type.
Inclusive-end and omitted-endpoint bracket forms are not accepted. Existing
for-loop range syntax, including its inclusive form, is unchanged.

`range_access` is a postfix of reference_expression. It works on ordinary
reference/method-call receivers, with subsequent field/method access and repeated
range accesses. `range_call` identifies a final bracket range for semicolon
statements and if-let/while-let conditions. The question operand grammar accepts
that call, and the existing await grammar accepts a range receiver expression.
Endpoints use call_argument, preserving the existing source argument restrictions.
A bracket range is a call result, not a new assignment-target projection.

## CST and AST construction

The parser retains the range_access subtree, both call_argument subtrees and the
exact two-dot RANGE_ACCESS_OPERATOR. The builder creates:

```text
RangeAccessExpression
  call: CallExpression
    callee: FieldAccessExpression
      receiver: original receiver expression
      field: Identifier("range")
    arguments: [original start expression, original end expression]
```

The range wrapper and all call components are indexed/scoped through the ordinary
component traversal. Each receiver and endpoint occurs once. The implicit method
identifier retains the two-dot CST origin and span; call arguments retain their
own original CSTs and locations. Folded call/wrapper nodes retain the enclosing
source CST with spans identifying their covered expression. No synthetic source
text or replacement CST is parsed.

LetCondition now holds an Expression restricted by its builder to an ordinary
Call or RangeAccess. This keeps the range component and its protocol metadata
visible in conditional calls rather than stripping the wrapper and bypassing
endpoint validation. Ordinary call node identities remain transparent and stable.

## Type resources and checks

Basic expression typing collects the embedded call once and equates the wrapper's
result slot with the call result. The ordinary member/call constraint worklist
selects the accessible range implementation, checks arity, specializes receiver
and method generics, applies is/with constraints and propagates argument/result
context. No earlier stage is invoked by a later one.

On completion of value typing, the protocol requires an instance method and two
integer argument types. Every supported signed/unsigned integer is eligible;
there is no range-specific conversion to usize. Floating-point, boolean and other
concrete argument types are rejected even if a method with such parameters exists.
Dependent parameters remain subject to normal concrete-body rechecking. Numeric
literal range/overflow validation uses the existing parsed numeric payloads.
Async methods retain the ordinary future result type and await requirements.

`ValueTable::range_call(range_node)` returns the embedded call NodeId. Its
CallTyping retains the selected declaration, callee, parameter types, contracts,
result type and complete substitution. MemberTable retains the selected method
and receiver facts. Concrete BodyTyping contexts own their corresponding call,
value and expression resources. There is no duplicate range signature table.
Checking failure publishes no partial typing state; normal upstream invalidation
and retyping replace both the call records and the range-to-call links.

## Ownership, memory and backend

RangeAccess lowers through the existing call operation. Receiver evaluation and
acquisition precede the start argument; evaluation/acquisition of the start
precedes the end argument. Each expression executes once, and earlier
acquisitions remain effective during later evaluation. Scalar arguments retain
the ordinary temporary-acquisition rules: passing the same active position twice
can fail just as it does for an explicit method call.

Retain/read/send, async capture/await, result provenance, component availability,
cleanup and restitution are established by the shared invocation and finalization
machinery. Bracket syntax grants no mutation, duplication or extraction privilege.
A method returning an existing component preserves that component's storage and
restitution obligations through `:=`, scopes and control-flow exits.

The ownership graph contains ordinary Invoke/Capture and boundary operations.
Memory planning reads those saved trajectories and reserves the same ordinary
storage as for explicit calls. C++ emission uses the existing bounded places,
component layouts, call/result links and cleanup plans; there is no native C++
Range aggregate or separate allocation/alias-analysis path.

## API responsibilities and remaining boundaries

The protocol does not infer a storage interval from the spelling of a type or
from two numerical arguments. A method can return an existing field, a computed
value, a wrapper or another result allowed by its declared contract. The method
implementation must enforce the extent, half-open semantics, indexing units and
text boundaries appropriate to its API. Bracket syntax alone cannot prove
`x <= y`, translate UTF-8 positions to bytes, or validate an unknown container's
length. Existing bounded-address checks still protect accesses actually lowered
by the backend.

General sequence/text interval construction, interval-based ownership selection
and their std storage contracts remain separate work. This change does not add
raw slicing of builtin str/[T], a builtin String, a growth capability, or new
rules for empty ranges. The shared validator continues to check the callee's
actual resource operations, rather than inventing a slice from the call syntax.
See [PARTIAL_RESOURCES.md](../../PARTIAL_RESOURCES.md).

## Verification

Focused tests cover:

- Source locations, distinct node identities and single construction of receiver
  and endpoints; unchanged element indexing; malformed/deferred bracket forms.
- Concrete/generic integer parameters, feature requirements, method inference,
  visibility, non-instance methods, arity, non-integer endpoints and overflow.
- Transactional errors, repeated type analysis and saved call links.
- Receiver/argument acquisition order, read propagation, alias rejection and
  component restitution through the shared validator.
- Lazy async range calls, suspension and consuming await.
- Native integer/generic dispatch, evaluation order, endpoint mutation contracts,
  component storage reuse, if let, while let and question propagation.

```sh
cargo test --lib bracket_range
cargo test --lib range_access
cargo test --lib invalid_range
cargo test --test backend ranges::
cargo test
```
