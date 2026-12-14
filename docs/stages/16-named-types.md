# Named-type resolution

Implementation: [resolver/named_types.rs](../../src/resolver/named_types.rs),
[declarations.rs](../../src/resolver/declarations.rs) and
[ResolutionTable](../../src/symbol/resolution.rs).

## Entry point and input

Named-type lookup runs inside `Resolver::new().resolve(&mut program)`, alongside
value-name resolution. It reads the already-built, indexed AST and uses the
same declaration symbols, scopes, module namespaces and visibility rules.
It does not invoke the parser or AST builder, or introduce a second AST model.

Lookup occurs during the existing traversal, when each usage's declarations are
visible. This preserves local declaration order without looking names up again
in a completed scope whose bindings may have changed through shadowing.
No additional public invocation is required after symbol resolution.

## Stored connection

For `struct User {}` and `fn process(value:User) {}`, the `NamedType` representing
the parameter's `User` receives this existing-table connection:

```text
NamedType.node_id → ResolutionTable.bindings → SymbolId
Symbol.declaration → NodeId of the existing StructDefinition
```

The named-type component, its `Path`, final `PathSegment` and final `Identifier`
all bind to the selected type symbol. Qualified prefix segments and identifiers
bind to their own namespace symbols. For `pkg::User`, `pkg` binds to the module
and the complete named type binds to `User`.

The existing public accessors work for these type usages:

```rust
use corboc_rs::{Program, ast::{Component, NamedType}};

pub fn type_declaration<'a>(
    program: &'a Program,
    usage: &NamedType,
) -> Option<&'a dyn Component> {
    program.resolved_declaration(usage.node_id?)
}
```

`program.symbol_of(usage.node_id?)` retrieves the selected symbol instead.
These accessors follow stored links; they perform no name lookup or analysis.
Declarations, source spans and originating CST nodes remain owned by the AST.

## Lookup and traversal

The first path segment uses lexical lookup up to the module boundary. Subsequent
segments use only the preceding symbol's member namespace. Import aliases retain
the canonical target symbol. Visibility is checked on every selected binding.

The final symbol must be a `Struct`, `Enum` or `TypeParameter`. A module or value
symbol cannot serve as the final type. The current table uses one namespace per
scope; finding a value with the requested name does not skip it to find a type
in an outer scope.

Type arguments are independent existing `Type` nodes. `Container<T>` binds the
outer named-type node to `Container` and the argument node to `T`. Recursive type
references create declaration links without expanding definitions.

Traversal includes struct fields, enum payloads, function/method/closure
signatures, local annotations, feature requirement signatures, tuples, partial
type bases, and type arguments attached to expression paths or field accesses.
Partial-field selections and ordinary field labels remain unresolved labels.
Builtin types retain their AST kinds without declaration symbols. Tuple and
partial wrappers also have no single declaration-symbol binding; their
constituent named/Self type nodes carry those connections.

`SelfType` normally links to the enclosing struct/enum declaration, including enum
payloads and static method signatures. Inside a feature block, Self instead links
to the constrained generic parameter: in `#(type:T with {fn clone(self) Self;})`,
it binds to T's existing `TypeParameter` symbol and `GenericTypeDeclaration`.
This applies to both method and function requirements, including Self in compound
parameter/return types and the named-path representation of Self.

Each feature block temporarily replaces the Self owner, including every
alternative. Nested features use their own parameter and restore the outer
feature's parameter afterward. Leaving the block restores the enclosing
struct/enum owner, or no owner for a free function, even when signatures report
errors. Ordinary nested type traversal likewise saves/restores its owner.
Self outside both a type and a feature block produces an unknown-name diagnostic.

Module-level types remain hoisted; local types become visible when their
declarations are reached. Generic declarations are registered before their
owner's ordinary signature types. The separate source-order rule for arguments
inside a declaring `#(type:Container<T>)` annotation remains unchanged: T must be
declared above that annotation. Excluded conditional sections retain AST nodes
but contribute no type bindings or errors.

## Diagnostics and publication

The pass reuses `UnknownName`, `UnknownMember`, `NotNamespace`, `NotType` and
`PrivateSymbol`. Name/path diagnostics identify the offending existing identifier
and its span; an invalid standalone `SelfType` identifies that component directly.
Errors prevent publication of all draft scope, symbol and usage resources.

Successful resolution publishes value and type bindings together. Reruns retain
node IDs, values, spans and CST origins and deterministically replace analysis
resources and clears downstream semantic type storage. The
[semantic type model](17-semantic-types.md) provides `TypeId`, a canonical table
and node bindings, but this pass does not populate them.
[Declaration typing](18-declaration-types.md) and [generic resolution](19-generics.md)
now construct those later resources. Constraint satisfaction and expression
type inference remain unimplemented.
Those remain [subsequent type-analysis work](11-planned-stages.md).

## Tests

[named_types.rs](../../src/resolver/tests/named_types.rs) covers declaration
identity, path-prefix links, forward/recursive types, nested arguments, generic
scope isolation, local order/shadowing, tuples, partial bases, closures, expression
type arguments, modules, access checks, diagnostics, Self ownership, transactional
failure and reruns. [conditional.rs](../../src/resolver/tests/conditional.rs)
also verifies excluded unknown type names remain inactive and unbound.
[feature_self.rs](../../src/resolver/tests/feature_self.rs) covers parameter
declaration identity, static/method requirements, compound Self types,
alternatives, successive/nested features, owner restoration on success/error,
transactional failure and deterministic reruns.

Some Self and generic method fixtures use narrower CST productions to keep
existing parser ambiguities/recognition limitations separate from resolver
behavior. They still exercise the actual typed AST and retained CST data.

```sh
cargo test resolver::tests::named_types
```
