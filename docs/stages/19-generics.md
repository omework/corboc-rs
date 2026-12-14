# Generic application validation and substitution

Implementation: [generic_resolver.rs](../../src/generic_resolver.rs),
[types/generics.rs](../../src/types/generics.rs) and
[program/types.rs](../../src/program/types.rs) and
[types/info.rs](../../src/types/info.rs).

## Stage contract

`GenericResolver::new().resolve(&mut program)` returns `Result<(), Vec<GenericError>>`
and requires `Program::has_declaration_types()`. It consumes existing symbols,
AST type locations, declaration types and signatures. It never invokes an
earlier resolver/builder/parser or repeats lexical lookup.

The pass validates known generic applications, builds substitutions and caches
specialized struct/enum member types and method/variant signatures. It appends
canonical types while preserving all previous TypeIds. Types and generic results
are published together only on success. Failure preserves the entire Program.
`has_generic_types()` reports successful publication of this pass, including
explicitly deferred receiver-dependent applications; it is not full type checking.

## Kinds and arity

`TypeKind::Type` denotes a proper type. `Constructor(Vec<TypeKind>)` denotes an
unapplied constructor with ordered parameter kinds, always producing a Type.
Kinds are derived from existing `Symbol::generic_parameters` links. For example:

```text
#(type:T)
#(type:Container<T>)
struct Box { value:Container<T>; }
```

T has kind Type, Container has kind Constructor([Type]), and Box has kind
Constructor([Type, Constructor([Type])]). Constructor parameter kinds can themselves
be constructors; kind graphs use declaration identity and detect cycles.

Formal generic parameters are bare `Type::Parameter { symbol, arguments: [] }`
records. The declared signature of Container is metadata on its symbol; the
formal parameter is distinct from an application `Container<T>`. Nominal open
types use these formal variables, so Box's open type is Box<T, Container>.

A type in an ordinary type position must be fully applied. An argument in a
constructor position can instead be an unapplied struct, enum or parameter with
exactly the expected constructor kind. Nonempty partial applications are not
supported. Too few/many arguments and wrong constructor shapes produce located
arity/kind diagnostics. Generic defaults or argument inference are not added.

For `Box<u8,Vec>`, where Vec takes one proper type, validation accepts Vec as a
constructor argument and substitution changes `Container<T>` into `Vec<u8>`.
Passing `u16` or a two-argument constructor for Container is a kind error.

## Stored results and navigation

`Program::generics()` returns a read-only `GenericTable`:

| API | Stored result |
| --- | --- |
| `kind(symbol)` | Unapplied declaration's kind |
| `application(node)` | Validated type-root or explicit nominal value-path application and its TypeId |
| `specialization(type_id)` | Known nominal instantiation, substitution and specialized members |
| `deferred_application(node)` | Dot-method application awaiting receiver/member resolution |
| `specializations()` / `deferred_applications()` | Existing results; iteration order is unspecified |

`TypeSpecialization` exposes `ty`, `substitution`, `member_type(symbol)`,
`method(symbol)` and `variant(symbol)`. Fields/associated constants retain their
original symbols. Specialized signatures preserve declaration/header/parameter
IDs, ownership contracts, async flags and absent return annotations. Enum payloads
and their containing enum type are specialized. Method-local generic symbols
remain distinct from the owner's parameters, including same-spelled shadowing.
Partial signatures retain their source selection node while specializing its base.
[Partial field resolution](20-partial-fields.md) subsequently completes known
selection types and updates those original and specialized signature slots.

The pass leaves AST values, CST origins, node/symbol type maps and original
signatures unchanged. Every specialized record still reaches the original
declaration/source through its IDs. Cached member data includes private members;
reading it does not authorize access. Later member resolution must enforce visibility.

## Substitution semantics

`Substitution` maps generic declaration SymbolIds to actual TypeIds. `get` and
`iter` expose the saved bindings. Substitution traverses nominal arguments, tuples,
parameter applications and resolved partial bases. Constructor replacement
replaces the head while preserving/substituting the application's arguments.

Replacement is simultaneous: with T -> U and U -> u8, substituting T yields U,
not u8. Actual arguments already belong to the caller's context and must not be
captured by substitution inside the callee. Symbol identity also prevents capture
of method-local generic parameters.

`Substitution::apply(&mut TypeTable, TypeId)` is an explicit type-data operation
for later analyses constructing new types. It runs no compiler stage and commits
to that supplied table only on success. Invalid IDs, invalid partial bases and
non-constructor replacements return `SubstitutionError`, preserving the table.
Getters never invoke this operation implicitly.

## Finite specialization boundary

Specialization targets are the finite types reachable through the incoming node
and symbol type maps plus explicitly typed nominal value-path applications.
Targets are ordered by TypeId; their structural type arguments are included.
Types generated by substituting member definitions do not become new targets.

For `Node<T> { next:Node<Node<T>>; }`, recursively specializing every generated
member would expand indefinitely. The cache instead stores a known application's
substituted member TypeId without recursively materializing that new type's own
members. Repeated passes use the same incoming roots and do not deepen expansion.
Read-only lookup of an uncached specialization returns None. Later analyses can
produce genuinely new instantiations using explicit type-data operations rather
than calling this earlier stage to rebuild work.

## Value applications and deferred work

Explicit nominal value-path arguments such as `Box<u8>()` are validated through
saved path-segment symbol bindings and get an `application(segment_id)` record.
This does not infer a constructor call's expression type, arguments or result.
Value paths without explicit type arguments remain for later call inference.

Dot-method labels have no selected method declaration yet. Their explicit semantic
argument IDs are stored in `DeferredGenericApplication`; their internal structure
is checked, while compatibility with the method's formal kinds awaits member
resolution. Feature requirements remain separate alternatives; this pass does
not merge them into a namespace or verify feature satisfaction. The separate
[feature pass](21-feature-constraints.md), after partial-field resolution, checks
known applications and records unresolved obligations. Excluded
conditional AST sections contribute no applications or diagnostics.

## Errors and invalidation

`GenericError` retains an existing NodeId, source span and structured kind:
`DeclarationTypesRequired`, `MissingTypeBinding`, `MissingSignature`,
`UnknownSymbol`, `CyclicKind`, `Arity`, `Kind`, or wrapped `Substitution` errors.
Arity diagnostics identify the declaration symbol and expected/actual counts;
kind diagnostics retain both kind descriptions. Source-root diagnostics cover
the corresponding existing application range.

Name/declaration typing changes and manual node-type assignments clear generic
results and their completion flag. Interning a newly added semantic type also
invalidates generic results, while re-interning an existing type does not.
These upstream changes also invalidate partial-field result tables.
Invalid mutations preserve state. Clones own independent generic tables and
canonical type storage; source/declaration IDs navigate each clone's own AST.

## Public entry point and tests

Call this after declaration typing has explicitly completed:

```rust
use corboc_rs::{Program, generic_resolver::{GenericResolver, GenericError}};

pub fn resolve_generics(program: &mut Program) -> Result<(), Vec<GenericError>> {
    GenericResolver::new().resolve(program)
}
```

[Pass tests](../../src/generic_resolver/tests.rs) cover arity/kinds, constructor
replacement, fields/methods/Self, generic shadowing, partial bases, enum payloads,
capture-free replacement, bounded recursive types, value/deferred applications,
module identity, excluded ASTs, transactional errors, clones, reruns and invalidation.
[Operation tests](../../src/types/generics/tests.rs) cover structural substitution,
constructor identity/replacement and rollback after intermediate type insertions.

```sh
cargo test generic_resolver::tests
cargo test types::generics::tests
```
