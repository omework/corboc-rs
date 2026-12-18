# Declaration types and signatures

Implementation: [type_resolver.rs](../../src/type_resolver.rs),
[types/signatures.rs](../../src/types/signatures.rs) and
[program/types.rs](../../src/program/types.rs) and
[types/info.rs](../../src/types/info.rs).

## Input and execution

`TypeResolver::new().resolve(&mut program)` returns
`Result<(), Vec<TypeResolutionError>>`. It requires `program.is_resolved()` to
be true and reads the completed AST, symbols, saved name bindings and conditional
activity metadata. It never invokes a parser, builder or name resolver, loads
modules, or repeats lexical lookup. A missing saved binding is an error.

The pass builds fresh resources in deterministic declaration/node order:

1. Intern open struct/enum/generic declarations using existing symbols and formal
   generic argument links, without expanding fields recursively.
2. Lower active builtin, named, tuple and Self syntax into canonical types.
3. Assign declaration types and record parameter/function/method/variant signatures.

Named syntax uses its saved `NodeId -> SymbolId` binding and explicit arguments.
Self uses its saved owner and that owner's formal arguments, so Self in a
generic Box<T> method is Box<T>. A feature's Self and receiver use its constrained
parameter. Receiver owners are found through existing AST parent/declaration
links, without resolving names again. Recursive nominal types link to declarations;
cyclic formal argument graphs produce `RecursiveGenericDeclaration`.
Formal constructor parameters are stored as bare parameter variables; their
signature argument kinds remain in symbol metadata. An application such as
Container<T> is a distinct semantic record with explicit arguments.

## Published resources

The type table, node-to-type map, symbol-to-type map and signature table are
published together only if there are no errors. Success sets
`Program::has_declaration_types()` to true. This records completion of this pass,
including explicitly deferred partial selections and absent return annotations;
it does not certify expression typing or a fully validated program.

| Resource/API | Meaning |
| --- | --- |
| `types()`, `type_of(node)`, `resolved_type(node)` | Canonical descriptions and existing node bindings |
| `symbol_types()`, `type_of_symbol(symbol)` | Semantic type of a typed declaration symbol |
| `signatures()`, `signature(symbol)` | Signature table / function or method signature |
| `signature_of(node)` | Definition/header or saved usage binding to its function signature |
| `signatures().parameter(symbol)` | Parameter/receiver record, including deferred partial types |
| `signatures().variant(symbol)` | Enum constructor payload and containing enum type |
| `signatures().restriction(symbol)` | Allowed canonical types and the original restriction NodeId |
| `signatures().partial_type(node)` | Source partial descriptor, retained after later field resolution |

Stored symbol types include struct/enum/generic declarations, fields, constants,
whole typed parameters/receivers and explicitly annotated locals. Declaration
and binding-name nodes also receive node type links where applicable. Ordinary
type syntax nodes are bound independently. Namespace labels do not receive the
final type's semantic identity.

Explicit tuple bindings preserve the tuple type on their declaration and assign
each binding identifier/symbol its own element type. A separate symbol map is
needed because several tuple symbols share one declaration NodeId. Different
binding/type counts produce `TupleBindingArity`. Unannotated locals and inferred
closure parameters stay untyped. Explicit closure parameters and expression
type-argument syntax are processed; expression result inference remains later work.

## Signature records

`FunctionSignature` contains existing declaration/header/symbol IDs, formal
generic TypeIds, an optional receiver, ordered parameters, optional return TypeId
and the existing async flag. Definitions and feature requirement headers share
this record. `ParameterSignature` holds declaration/symbol IDs, `SignatureType`
and copied retain/read/send flags from post-colon qualifiers. Original contracts, spans and CSTs remain reachable
from the declaration.

For `fn is_adult(user:User) bool`, the parameter type is User and the return type
is builtin Bool. An absent return annotation remains `return_type: None` as source metadata;
the declaration pass also stores its effective Unit result in
`SignatureTable::return_type(symbol)` / `Program::function_return_type(symbol)`.
Explicit results are stored there too. A value result requires an explicit
annotation. This pass never inspects a body to infer its result.

`VariantSignature` holds variant declaration/symbol IDs, the open containing enum
TypeId and ordered payload TypeIds. Empty variants have no payload. Functions and
payload-bearing variants use signature records; the later [callable pass](25-callable-values.md) materializes first-class
callable types. Functions are never assigned their result as their value type. Signature table iteration order is unspecified; public access is immutable.

## Deferred partial types

Ordinary references use `SignatureType::Resolved(TypeId)`. A partial parameter or
receiver uses `SignatureType::Partial(PartialTypeSignature)`, which stores its
existing partial-type/self-parameter NodeId, resolved base TypeId, and the existing
`PartialFields` NodeId containing all source paths.

The wrapper/parameter gets no full TypeId or symbol-type binding until fields
are resolved. `SignatureType::type_id()` explicitly returns None for a partial
signature, preventing its base from being mistaken for the complete parameter
type. Partial contracts carry `retain: false` and their existing read flag.

[Partial-field resolution](20-partial-fields.md) now consumes these records,
stored field types and generic substitutions. Declaration typing performs no field lookup, accessibility or
selection validation, or construction of `Type::Partial`. Even an invalid nested
selection remains visible as deferred input for that later check.

## Errors, publication and invalidation

Failure preserves all resources present at entry. Diagnostics contain an existing
NodeId, source span and structured kind: `NameResolutionRequired`,
`MissingNameBinding`, `MissingDeclaration`, `NotTypeSymbol`, `MissingSelfOwner`,
`RecursiveGenericDeclaration`, `ExpectedTupleType`, `TupleBindingArity`, or wrapped
`InvalidType` storage errors. AST values, CST origins, IDs, scopes, symbols and
saved name bindings remain unchanged. Clone/rerun navigation uses each Program's
own AST. Successful reruns replace the entire type/signature resource set; old
TypeIds belong to the replaced table even if the same numbers are reused.

Name-resolution mutations/publication clear all downstream resources as before.
Adding an unused interned type preserves signatures. A successful manual
`assign_type` clears derived symbol types/signatures and their completion flag
while retaining node/type storage. Failed manual operations preserve state.

## Entry point and tests

Call this after the caller has explicitly completed name resolution:

```rust
use corboc_rs::{Program, type_resolver::{TypeResolver, TypeResolutionError}};

pub fn resolve_declaration_types(
    program: &mut Program,
) -> Result<(), Vec<TypeResolutionError>> {
    TypeResolver::new().resolve(program)
}
```

The [stage inventory](README.md) shows full orchestration. Each pass consumes
prior results without asking a previous pass to rebuild them.

[Tests](../../src/type_resolver/tests.rs) cover declaration identity, contracts,
async/static/receiver signatures, generic applications, formal Self/feature
ownership, enum payloads, imports, constants, tuple locals, deferred partials,
excluded ASTs, missing prerequisites/bindings, transactional errors, source
locations, reruns, clones and invalidation. Narrower CST fixtures isolate existing
parser ambiguities from this pass.

```sh
cargo test type_resolver::tests
```

[Generic validation/substitution](19-generics.md) now consumes these results.
[Partial-field resolution](20-partial-fields.md) completes known selections;
[Feature checking](21-feature-constraints.md) compares known signatures.
[Basic expression typing](22-expression-types.md) now adds names, literals and
tuples using these declarations. [Operator typing](23-operator-types.md) now
adds builtin unary/binary inference. Dependent generic paths/constraints,
callable value types, remaining body inference, call/assignment/return checks,
layout and ownership remain [subsequent work](11-planned-stages.md).

Allowed-type constraints are saved alongside signatures after lowering their
existing Type nodes. Their canonical TypeIds and AST origin survive subsequent
passes; checking and substitution use these saved values. See
[type alternatives](58-type-alternatives.md).
