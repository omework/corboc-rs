# Partial type field resolution

Implementation: [partial_resolver.rs](../../src/partial_resolver.rs),
[types/fields.rs](../../src/types/fields.rs),
[types/selection.rs](../../src/types/selection.rs),
[types/signatures.rs](../../src/types/signatures.rs) and
[program/types.rs](../../src/program/types.rs) and
[types/info.rs](../../src/types/info.rs).

## Input and execution

`PartialFieldResolver::new().resolve(&mut program)` returns
`Result<(), Vec<PartialFieldError>>` and requires `Program::has_generic_types()`.
It consumes existing partial signature descriptors, semantic types, field
namespaces, generic specializations and module metadata. It calls no earlier
parser/builder/resolver, reads no source files and performs no lexical lookup.

For `Foo{data.config}`, Foo is already resolved. The pass looks up data only in
Foo's member namespace, reads data's semantic type, and looks up config in that
type's struct namespace. Each selected member must be a Field. Missing members
never fall back to enclosing lexical scopes. Primitive, tuple, enum, unit and
partial intermediate types have no struct field namespace.

Each field must be public or belong to the module containing the selection's
source identifier. Private fields are accessible throughout their defining
module. A method's receiver selection is checked in its own defining module,
including when its signature is exposed through a public imported type.

Field types are first read from known generic specializations. If a finite path
encounters a newly generated nominal type without a cached specialization, the
pass applies that type's actual arguments to the already-stored field declaration
type using the shared substitution operation. It does not rerun generic analysis
or expand the entire new namespace. Each visited member type is cached.

## Canonical types and signatures

An entirely resolved selection is interned as:

```rust,ignore
Type::Partial {
    base: foo_type_id,
    fields: vec![PartialFieldPath {
        fields: vec![foo_data_symbol, data_config_symbol],
    }],
}
```

The representation retains its base and ordered declaration-symbol path. The
type table sorts/deduplicates the selected path set; equivalent selections share
one TypeId. Source-order paths and duplicate occurrences remain separately
recorded with their original node IDs. Parent/child overlaps are not simplified
or assigned new ownership rules in this pass.

`PartialTypeResolution` holds the input descriptor, canonical partial TypeId and
`ResolvedFieldPath` records. A path contains its source node, selected final type
and ordered `ResolvedField` steps. Each step retains the source identifier,
field SymbolId, actual intermediate owner TypeId and actual field TypeId.

For original declaration contexts, node types are attached to the partial type,
parameter/receiver, selection collection, path and field identifiers. Parameter
symbols and binding names receive the completed partial TypeId. Both indexed
parameter records and enclosing function/method signatures replace the deferred
type with `SignatureType::Resolved`. Contracts, declaration IDs, AST values and
CST origins remain intact.

Known generic method signatures are updated in their specialization cache too.
Their selected field types may differ from the original definition. A source
node can therefore have multiple contextual field bindings; the global node map
records only its original declaration context. The prior name-resolution table
is preserved rather than assigning one contextual field symbol to every instance.

## Contextual lookup APIs

`Program::field_resolutions()` exposes the immutable `FieldResolutionTable`:

| API | Stored result |
| --- | --- |
| `partial_type(node, base)` | Completed partial selection and resolved paths |
| `deferred_partial(node, base)` | Selection awaiting concrete generic type information |
| `field(identifier, base)` | Contextual field declaration and actual field type |
| `member_type(owner, symbol)` | Visited member type for its actual intermediate owner |
| `resolved_partials()` / `deferred_partials()` | Existing results; iteration order is unspecified |

Here base means the whole selection's base TypeId, not the resulting partial
TypeId or an intermediate owner. For example, config's token in Foo{data.config}
is queried with Foo's base ID; the returned field step records Data as its owner.

`Program::field_symbol(identifier, base)` reads the declaration symbol.
`resolved_field_declaration(identifier, base)` follows that binding directly to
the existing AST field component. Getters do no compiler work. `Program::node`
and `module_of` retain source/CST and file identity for every record.

## Generic dependencies and finite processing

Inputs include original source partial descriptors and partial receiver/parameter
contexts in known specialized methods. They are keyed by source partial-node ID
and actual base TypeId. Original source descriptors remain in `SignatureTable`
after completion; they are not a list of unfinished work. The field table
supplies completion/dependency status per context.

When a path reaches an unresolved `Type::Parameter`, it remains deferred instead
of acquiring a false complete type. `DeferredPartialType` preserves complete
paths plus `DeferredFieldPath` records containing the unresolved identifier,
receiver type and known field prefix. `SignatureType::Partial` and absent full
node/symbol type bindings remain explicit for that context. Known concrete
instantiations can resolve while the original generic context remains dependent.

For example, Box<T>{value.inner} can stop at T, while the same method instantiated
for Box<Data> resolves Data.inner. Each context gets its own selected field types.
The pass processes finite source paths, including through recursive generic
fields; it creates no recursive closure of all possible instantiated types.

## Publication, errors and invalidation

The pass drafts types, node/symbol maps, signatures, specialized signatures and
field results. It publishes them together only on success and sets
`has_partial_types()` to true. That flag means this pass completed for known
contexts; deferred generic paths can remain. Existing TypeIds are preserved as
new canonical partial/member types are appended. Name and generic stage flags
remain valid. Errors leave all resources present at entry unchanged.

`PartialFieldError` contains a source NodeId/span and structured kind:
`GenericTypesRequired`, `InvalidSelectionMetadata`, `UnknownType`, `NotStruct`,
`UnknownField`, `NotField`, `PrivateField`, `MissingFieldType`,
`InvalidGenericArguments`, `Substitution` or `InvalidType`. Unknown-field owners
are stable declaration SymbolIds. Non-struct diagnostics retain a type description
rather than an unpublished working-table type ID.

Upstream name/declaration/generic publication, manual node-type reassignment or
new type interning invalidates field results. Failed mutations and re-interning
an existing type preserve them. Source descriptors and existing partial type
records permit deterministic reruns, including after specialized signatures
were already completed. Program clones retain IDs while owning independent ASTs
and result tables. Excluded conditional ASTs supply no selection inputs.

## Entry point and tests

Call this after generic resolution has explicitly completed:

```rust
use corboc_rs::{Program, partial_resolver::{PartialFieldResolver, PartialFieldError}};

pub fn resolve_partial_fields(program: &mut Program) -> Result<(), Vec<PartialFieldError>> {
    PartialFieldResolver::new().resolve(program)
}
```

[Tests](../../src/partial_resolver/tests.rs) cover nested and recursive generic
paths, canonical identity, field/source navigation, signature updates, per-instance
types, dependent paths, privacy at each segment, missing/non-field members,
primitive receivers, incomplete previous resources, empty selections, excluded
ASTs, transactional errors, clones, reruns and invalidation.

```sh
cargo test partial_resolver::tests
```

The finite selection operation is shared with [feature checking](21-feature-constraints.md)
for new signature-instantiation contexts. Feature checking does not rerun this
pass, and this pass does not execute feature checking. Its successful publication
invalidates prior feature results.

This stage validates type selections and accessibility. Availability, transfer,
restitution, runtime ownership and control-flow proofs remain later analysis.
Ordinary dot access, assignments and with-selection projections depend on later
expression/member typing and are not processed as partial declaration signatures.
