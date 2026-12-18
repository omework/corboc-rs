# Generic annotation declaration registration

Implementation: [resolver/generics.rs](../../src/resolver/generics.rs).

Annotations are processed in source order in their owner's generic scope:

```text
#(type:T)
#(type:Container<T>)
fn apply(value:Container<T>) T { return value; }
```

The first annotation declares `T`. The second declares `Container`; it does not
require a preexisting Container definition. Its argument T is a reference to a
type/type parameter declared above the annotation, not a second declaration.
It may therefore be used plainly in the function because the preceding annotation
introduced it. Without that earlier declaration, the Container annotation fails.

A type argument must name a struct, enum or type parameter. Hoisting does not
bypass the source-order rule: a type definition below the annotation produces
`UseBeforeDeclaration`. Imported arguments use the import binding's source
position rather than the target definition's unrelated file offsets.

Each annotated declaration receives ordered `Symbol::generic_parameters` links.
Each constructor parameter retains its referenced argument symbols in the same
field. Type-argument identifiers in annotation signatures receive resolution
bindings. [Named-type lookup](16-named-types.md) now connects ordinary type
syntax in parameters, returns, fields and other positions to these same symbols.
This does not implement substitution or arity checks.
[Generic resolution](19-generics.md) performs those checks and stores substitutions
after declaration types/signatures have been built.

Structs and enums use their type context; functions and methods use their own signature
scope. Method generics can refer to an earlier enclosing struct parameter.
Duplicate parameters use normal duplicate-declaration diagnostics.

Feature annotations register their declaration in the same way. Each alternative
feature block has its own scope with signature declarations and parameters.
`Symbol::constraint_scopes` preserves the alternatives; they are not merged into
a single member namespace that could falsely promise all methods simultaneously.
Constraint satisfaction and generic member lookup remain type-analysis work.

Within each feature block, `Self` denotes the constrained parameter:

```text
#(type:T with {
    fn clone(self) Self;
})
struct Box {
    value:T;
}
```

Here the return type binds to T's existing `TypeParameter` symbol, pointing to
its `GenericTypeDeclaration`, rather than the Box declaration. The same rule
applies to function requirements without a receiver, and Self occurrences inside
compound signature types. The binding is stored in the shared `ResolutionTable`.

The resolver temporarily sets the Self owner while visiting a block, then
restores it even if signature resolution reported errors. Each alternative uses
the same constrained parameter. A nested feature on U uses U within that nested
block, then restores the outer feature's T. Leaving the outer feature restores
the enclosing struct/enum, or no owner for a free function. Signature traversal
reads existing AST/CST data and creates no replacement declarations.

Tests: [generics.rs](../../src/resolver/tests/generics.rs) and
[feature_self.rs](../../src/resolver/tests/feature_self.rs).

```sh
cargo test resolver::tests::generics
cargo test resolver::tests::feature_self
```

[Feature checking](21-feature-constraints.md) consumes these saved alternatives
and typed signatures as a separate pass within type resolution. It does not
repeat registration or lexical lookup.

Allowed-type clauses `#(type:T is A | B)` register the same parameter and save
`Symbol::type_restriction` pointing at the indexed restriction AST component.
They may precede `with` in the same annotation. Enum annotations use the same
registration path; existing inline enum binders remain supported and follow the
annotation binders. See [type alternatives](58-type-alternatives.md) for source
order, saved semantic resources and satisfaction checks.
