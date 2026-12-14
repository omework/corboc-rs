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
bindings. Named type syntax in ordinary parameters/returns still awaits the
type-resolution pass; this step does not implement substitution or arity checks.

Structs use their type context; functions and methods use their own signature
scope. Method generics can refer to an earlier enclosing struct parameter.
Duplicate parameters use normal duplicate-declaration diagnostics.

Feature annotations register their declaration in the same way. Each alternative
feature block has its own scope with signature declarations and parameters.
`Symbol::constraint_scopes` preserves the alternatives; they are not merged into
a single member namespace that could falsely promise all methods simultaneously.
Constraint satisfaction and generic member lookup remain type-analysis work.

Tests: [generics.rs](../../src/resolver/tests/generics.rs).

```sh
cargo test resolver::tests::generics
```
