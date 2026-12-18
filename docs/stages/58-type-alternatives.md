# Explicit allowed-type constraints

Implementation: [grammar](../../src/corbo.ebnf),
[annotation AST](../../src/ast/annotations.rs),
[generic declaration registration](../../src/resolver/generics.rs),
[declaration types](../../src/type_resolver.rs),
[saved restrictions](../../src/types/signatures.rs) and
[shared constraint checking](../../src/types/feature_ops.rs).

## Syntax and meaning

```corbo
#(type:I is i8 | i16 | i32 | i64 | isize
        | u8 | u16 | u32 | u64 | usize)
enum Bound {
    Unbounded,
    Included(I),
    Excluded(I)
}
```

`is` declares an explicit, nonempty list of allowed semantic types. Each
instantiation selects one type; this is neither a runtime union nor an implicit
conversion. Membership uses canonical type identity, including nominal declaration
identity and concrete arguments. Duplicate alternatives have no additional effect.
Builtin, named, specialized, tuple and sequence types use the ordinary TYPE grammar.
There is no compiler special case for integer families, Bound, or range APIs.

The annotation introduces I in its owner's generic scope. Allowed types resolve
in the environment preceding that annotation, before I is registered. Referenced
local declarations/import bindings must precede the annotation; imported target
file offsets are not compared with local offsets. Missing, later, inaccessible
or non-type names use the existing resolver diagnostics. References to preceding
generic parameters remain dependent until substitution.

Annotations are available on functions, methods, structs and enums. Existing
`enum E<T> { Value(T) }` remains supported. Annotation parameters precede inline
enum parameters in the saved ordered argument list; declaring the same parameter
twice is an error. Inline parameters are not visible to earlier annotations.
Enum visibility and `: read` / `: !send` qualifiers retain their normal behavior.

## Combination with method requirements

```corbo
struct A { fn len(self: read) u8 { return 1; } }
struct B { fn len(self: read) u8 { return 2; } }
#(type:T is A | B with { fn len(self: read) u8; })
enum Container { Value(T), Empty }
```

Both clauses are optional. `#(type:T)` is unconstrained, `is` alone restricts the
type argument, and `with` alone retains existing structural signature requirements.
When both occur, `is` precedes `with` and both must hold. The method requirement
applies to the entire allowed list. `with { ... } | { ... }` continues to mean
alternative complete requirement blocks, with conjunction inside each block.
There is no association between individual allowed types and individual blocks.
A listed type missing a required method is rejected when supplied as an argument.
`Self` inside a requirement block still denotes the constrained parameter.

## Stage resources and checking

1. The CST retains `type_restriction` and `enum_annotation` productions. The AST
   builder creates `ast::TypeRestriction { alternatives, syntax, node_id,
   scope_id, span }`, held optionally by TypeAnnotation and FeatureTypeAnnotation.
   EnumDefinition owns its annotation list. Ordinary component traversal indexes
   and scopes every child and retains its original CST and locations.
2. The symbol resolver saves `Symbol::type_restriction: Option<NodeId>` and the
   existing ordered generic parameters and independent constraint block scopes.
3. Declaration typing resolves allowed Type nodes once and publishes
   `SignatureTable::restriction(parameter) -> Option<&types::TypeRestriction>`.
   The saved record contains its AST origin and canonical `Vec<TypeId>`.
   Generic resolution validates the alternatives' ordinary kinds and arities.
4. Feature checking and the shared operations for inferred callable arguments,
   materialized types and concrete body contexts consume these saved resources.
   They substitute the complete argument environment, prove membership, then
   conjoin the result with existing method checks. A dependent membership does
   not skip a definite method failure. No later pass reparses syntax, performs
   lexical lookup or invokes an earlier resolver.

A parameter with a finite allowed domain proves membership when every possible
argument is allowed. A partly overlapping or unresolved dependent domain remains
an explicit `PendingFeature::TypeRestriction`; a known disjoint domain is rejected.
A finite domain can also prove method requirements when every alternative satisfies
them. Concrete instantiations recheck dependent obligations through the shared
argument checker; completion does not certify unresolved concrete obligations.

Generic method compatibility is universal: an implementation may accept a broader
allowed domain, but cannot require a narrower domain than callers were promised.
Higher-kinded input requirements use the same implication check. A restriction on
`C<T>` is checked on the actual constructor applied to the promised input types,
for example `#(type:T) #(type:C<T> is Vec<T>)`.

Successful constraints are stored in the existing FeatureTable by source node,
application and parameter, including substitution and method witnesses. An is-only
success has no method witnesses; its allowed types remain in SignatureTable.
Failures use `FeatureErrorKind::TypeRestriction { parameter, restriction }` with
the application span and stable source origin; diagnostics do not retain TypeIds
created only in an unpublished draft. Failed checks publish no partial results.
Existing declaration/type-resource invalidation also invalidates saved restrictions
and their dependent checks.

## Verification and boundaries

Tests cover grammar rejection of empty/misordered clauses, CST/span preservation,
annotation and inline enum registration, source order, Self, every listed integer
type, rejected float/bool/string/tuple arguments, dependent substitution, conjunction
with method blocks, generic method variance, higher-kinded input domains, inferred
calls, and native enum construction/match execution through the unchanged ownership,
layout and backend stages.

```sh
cargo test --lib
cargo test --test backend annotated_enum_constraints
```

This implements generic constraints and enum annotations. The Bound example is
illustrative and installs no std type. Bracket ranges now use direct integer
arguments to `range(x, y)`, independently of Bound/Range declarations; see
[range access](59-range-access.md). General interval-storage construction and
selection remain the separate work in
[PARTIAL_RESOURCES.md](../../PARTIAL_RESOURCES.md).
