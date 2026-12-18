# 08 — CST to typed AST

Model: [ast/mod.rs](../../src/ast/mod.rs) and its declaration, expression,
statement, type, pattern and annotation modules.
Conversion: [ast/builder](../../src/ast/builder).

## Interface and ownership

```rust
use corboc_rs::{ast, cst};

pub fn build_file(cst: &cst::Node) -> Result<ast::SourceFile, ast::BuildError> {
    ast::Builder::new().source_file(cst)
}
```

`Builder` is stateless. `build(&cst::Node) -> Result<ast::Node, BuildError>`
dispatches by production name. Typed entry points include `source_file`, `item`,
`statement`, `block`, `expression`, `literal`, `ty`, `partial_type`, `parameter`,
`place`, `pattern` and `annotation`.

The builder borrows the CST only during conversion and returns owned AST data.
It accepts neither source text nor `Grammar`, and never invokes the parser.
Typed entry points validate the expected CST component shape; unknown production
names or unexpected children are errors.

## Node model and metadata

`ast::Node` groups `SourceFile`, `Item`, `Statement`, `Expression`, `Type` and
`Pattern`. These enums contain concrete structures with typed fields.
Auxiliary components, such as parameters, annotations and partial types, have
their own concrete structures without requiring a top-level `ast::Node` variant.

Every concrete language component carries:

| Field | Contract after AST construction |
| --- | --- |
| Typed fields | Owned semantic structure and values derived from the CST |
| `syntax: cst::Node` | Originating existing CST component |
| `span: Span` | Its existing source range, or a range composed from existing child spans |
| `node_id: Option<NodeId>` | `None`; assigned by `Program` indexing |
| `scope_id: Option<ScopeId>` | `None`; assigned during program setup/resolution |

Values are copied into the typed representation while the CST origin remains
available for syntax-sensitive checks and diagnostics. Tree-origin clones share
existing CST child storage. No borrowed CST lifetime reaches the AST.

Some AST nodes fold a portion of a CST production rather than correspond to a
single grammar node. For `8 - 3 - 1`, the intermediate `8 - 3` binary node retains
the enclosing additive production; its narrower `span` identifies its range.
The retained `syntax.span()` can therefore be larger than the AST node's span.

## Conversion mechanics

- A cursor reads recognized CST children and skips only explicitly marked trivia.
- Forwarding productions and no-operation precedence layers are traversed in a
  loop. Recursion is reserved for actual expression children, avoiding stack
  growth for every alias layer around a nested call.
- Flat operator sequences fold left to right. The CST's precedence hierarchy
  already determines operand grouping; the builder does not reparse precedence.
- Names, call arguments, projections, declarations and control constructs become
  their corresponding typed components.
- Struct visibility, like function/enum/member visibility, is retained as a
  typed `Visibility` value. Consuming `pub` does not enforce accessibility.
- Integer digits and float spellings remain strings until numeric type analysis.
  Character/string escape decoding converts existing literal characters once.
- Punctuation and trivia need not remain separate AST children because the CST
  origin retains them. Parenthesized forwarding forms can collapse in the AST.

The builder trusts grammar recognition for lexical validity. Manually labeling
an arbitrary word `NAME` is not a request to lex or validate that spelling again.

## Structural access

| Trait/API | Use |
| --- | --- |
| `Spanned::span()` | Read the component's AST range |
| `HasSyntax::syntax()` | Access its retained CST origin |
| `Identified::node_id()` | Read its assigned program identity, if any |
| `Scoped::scope_id()` | Read its assigned containing scope, if any |
| `Component::child(i)` / `children()` | Read existing concrete AST children |
| `Component::as_any()` | Downcast an indexed component to its concrete type |
| Enum `as_component()` | View the concrete component behind an enum wrapper |

Enum wrappers delegate metadata and do not receive additional identities.
Child traversal excludes metadata and CST origins. `children()` allocates a
temporary vector of references; `child(i)` directly selects an existing child.
Mutable structural access is available on standalone AST components, while an
indexed `Program` exposes its AST read-only to keep IDs valid.

## Errors and boundary

`BuildError` contains `production`, `span` and `message`. It implements `Display`
and `std::error::Error`. Malformed child sequences, unsupported productions,
unknown operators and invalid recognized literal representations are reported
with the CST's stored location.

This stage constructs representation. It does not resolve names or types, prove
ownership, validate call signatures, or choose between ambiguous CSTs. The parser
must already have produced one selected CST.

## Tests

[builder/tests.rs](../../src/ast/builder/tests.rs) covers declarations, control
flow, ownership syntax, literals, operators, annotations, errors, nested calls,
source locations and retained CST data after inputs are dropped.

```sh
cargo test ast::builder::tests
```

## Assignment revision

Variable declarations and assignments retain an `AssignmentOperator` component
with its original CST/span. `AssignmentOperatorKind::Temporary` represents :=;
Assign represents =. Declaration operators participate in the ordinary node and
scope index. See [Stage 36](36-assignment-operators.md) for grammar, typed metadata
and ownership semantics.

## Post-colon contracts

[Stage 38](38-parameter-qualifiers-send.md) moves parameter qualifiers after the
colon and adds send. OwnershipContract retains read/retain/send; PartialContract
retains read/send. Receiver/inferred contracts preserve their colon wrappers and
original CST spans. Struct and enum definitions retain optional `NonSendQualifier` components for
`: !send`, with source CST/spans and indexed node/scope identities.
`with(retain value)` keeps its existing acquisition syntax.


`ast::SequenceType` owns the boxed element Type for `[T]`, preserving its
SEQUENCE_TYPE CST, complete span and independently indexed element nodes/scopes.
It uses the same component traversal as other types. `[T; N]` is not introduced.
See [Stage 46](46-sequence-regions.md).

## Range access lowering

`RangeAccessExpression` retains bracket-range syntax and owns the ordinary
`CallExpression` built by the AST builder for `receiver.range(start, end)`.
Receiver and endpoint nodes occur once. The implicit method identifier retains
the two-dot source origin; endpoint arguments retain their CSTs and spans. All
nested components receive normal Program node/scope identities. Later stages
consume this call rather than constructing one. LetCondition retains an
Expression so either a regular call or a range call keeps its source component.
See [range access](59-range-access.md).
