# Semantic type model and Program storage

Implementation: [types/mod.rs](../../src/types/mod.rs),
[types/info.rs](../../src/types/info.rs),
[program/types.rs](../../src/program/types.rs) and
[program.rs](../../src/program.rs).

## Contract and boundary

`types::Type` describes a semantic type using already-built values and IDs.
`TypeTable` interns those descriptions. Program owns a `typing: TypeInfo`
resource containing that table, the node/symbol type maps, signatures and all
derived type-analysis tables/flags. `Program::typing()` exposes the resource;
existing Program type getters delegate to it. These are storage resources for
subsequent analysis.
They do not resolve declarations, derive signatures, infer expression types or
call earlier compiler stages.

`Program::new` starts with an empty type table and node map. Name resolution
populates `NodeId -> SymbolId` links but does not automatically populate semantic
types. `Program::is_resolved()` still describes successful name resolution; it
does not certify type-analysis completion.

Declaration-level read properties are saved in TypeTable by canonical SymbolId,
with the qualifier's existing NodeId as source origin. `is_read(type_id)` and
`read_origin(type_id)` query those saved properties for nominal/partial types;
they do not run resolution. Generic substitution preserves declaration identity,
and cloning/invalidation includes these properties. See
[Stage 41](41-type-read.md) for initialization and enforcement.

## Representation

`TypeId` is a distinct numeric wrapper, with `new` and `index` accessors. It
indexes one owning type table and has no source/path information. It must not be
used with another table, or retained across replacement/invalidation of its table.
IDs are stable while entries are appended. Numeric slots can be reused after a
reset; IDs do not carry a generation tag that detects such misuse.

| Variant | Stored data |
| --- | --- |
| `Unit` | No-value type; an omitted named return annotation denotes Unit |
| `Builtin(BuiltinTypeKind)` | Reuses the AST's existing builtin-kind value |
| `Struct { symbol, arguments }` | Original struct declaration symbol and ordered argument `TypeId`s |
| `Enum { symbol, arguments }` | Original enum declaration symbol and ordered argument `TypeId`s |
| `Parameter { symbol, arguments }` | Original generic declaration symbol and ordered argument `TypeId`s |
| `Tuple(Vec<TypeId>)` | Ordered element types, preserving nesting |
| `Partial { base, fields }` | Named base `TypeId` and selected declaration paths |
| `Callable(CallableType)` | Declaration identity, parameter/result types, exact contracts, open binders, captured/specialized arguments and dependent partial descriptors |

The parameter variant supports both a plain T with an empty argument vector and
an applied constructor such as Container<T> declared by a generic annotation.
It preserves the distinction through its symbol and explicit arguments. A formal
constructor parameter itself has no applied arguments; its kind comes from the
symbol's signature. Generic arity/kind checking and substitutions are not performed
during storage; the [generic resolver](19-generics.md) now provides that pass.

`Type::symbol()` returns the original declaration symbol for structs, enums and
parameters. Unit, builtin, tuple, callable and partial types have no single direct symbol;
a partial type retains its base link separately.

For example, `Box<u8>` and `Box<u16>` share Box's `SymbolId` but have different
argument IDs and therefore different semantic `TypeId`s. Two same-spelled types
declared in different scopes/modules also have different declaration symbols.
Recursive nominal types link to declarations without expanding their fields;
structural children are existing table IDs.

## Type interning

`TypeTable::intern(Type) -> Result<TypeId, TypeTableError>` validates and stores
an immutable description. Equal normalized descriptions return the same ID.
The table exposes `get`, `len`, `is_empty` and insertion-ordered `iter`, yielding
`(TypeId, &Type)`. Interning uses hash lookup; ID lookup uses vector indexing.
There is no mutable accessor to an interned description.

All argument, element, callable child and base IDs must already exist in the table.
Callable contract arity and dependent partial parameter positions/bases are checked.
Captured argument maps sort by symbol and deduplicate equal bindings; conflicting
bindings fail without insertion. Tuples need
at least two elements, matching the current type syntax. Partial bases must be
struct, enum or parameter descriptions, and selections/paths must be nonempty.

`PartialFieldPath { fields: Vec<SymbolId> }` records a selected field followed by
its nested fields. Inter-field order in each path is preserved. The collection
of selected paths is sorted lexicographically by field IDs and exact duplicates
are removed before interning, so reordered selections share an ID. Parent/child
overlaps are not simplified. [Partial field resolution](20-partial-fields.md)
now checks path membership/accessibility, substitutes field types and constructs
partial records for known bases. Storage alone does not perform those checks.

Standalone `TypeTable` can validate structural references/shapes but has no AST
or symbol table. It cannot verify declaration/field symbols. All validation
happens before insertion, and failure leaves the table unchanged.

## Program APIs and declaration checks

| API | Behavior |
| --- | --- |
| `typing()` | Read the owned `TypeInfo` grouping and its analysis results |
| `types()` | Read the `TypeTable` owned by TypeInfo |
| `node_types()` | Read all stored node-to-type bindings |
| `intern_type(ty)` | Validate declaration links, then intern a description |
| `assign_type(node, ty)` | Validate node/type IDs, then attach or replace one binding |
| `type_of(node)` | Read an existing `TypeId` binding |
| `resolved_type(node)` | Read the corresponding existing semantic description |

TypeInfo owns result publication and invalidation. Program retains AST/symbol
validation and navigation across the separate resource groups; see
[TypeInfo ownership](09-program.md#typeinfo-ownership). This grouping introduces
no new analysis pass or change to the existing type/ID lifecycle.

`Program::intern_type` additionally checks that a struct/enum/parameter symbol
exists and has the matching `SymbolKind`, and every partial-path symbol is a
`Field`. It checks no generic arity, owner chain or expression compatibility.
`assign_type` accepts an existing AST component ID; it does not derive types,
propagate assignments to children or validate that the assigned type fits the
component. Those decisions belong to the analysis pass producing the assignment.

Missing read-only lookups return `None`; getters never build missing records.
Invalid mutations return `ProgramError::InvalidNode`, `InvalidSymbol`,
`TypeSymbolKindMismatch`, or wrapped `Types(TypeTableError)` errors. The latter
include missing type IDs, tuple arity and partial-shape errors. Storage errors
have no synthetic source spans: a future analysis pass can attach the originating
AST node's existing location when producing a user diagnostic.

This example stores an already-selected Box declaration/type argument and attaches
the resulting type to an existing usage node. It performs no name lookup:

```rust
use corboc_rs::{Program, ast::{BuiltinTypeKind, NodeId}, program::ProgramError,
                symbol::SymbolId, types::{Type, TypeId}};

pub fn store_box_u8(
    program: &mut Program,
    usage: NodeId,
    box_symbol: SymbolId,
) -> Result<TypeId, ProgramError> {
    let u8_type = program.intern_type(Type::Builtin(BuiltinTypeKind::U8))?;
    let box_type = program.intern_type(Type::Struct {
        symbol: box_symbol,
        arguments: vec![u8_type],
    })?;
    program.assign_type(usage, box_type)?;
    Ok(box_type)
}
```

Each storage call validates before mutation. A sequence of successful calls is
not an atomic analysis pass. The [declaration type resolver](18-declaration-types.md)
now builds and publishes its own type/signature resources transactionally.

## Source origins, cloning and invalidation

Shared semantic types have no single source location. Every assignment retains
the source connection through its existing `NodeId`; `Program::node` reaches the
AST component, span and retained CST. Nominal/parameter types and partial paths
reach existing declarations through their `SymbolId`s. No AST declarations are
copied into semantic records, and AST values/scopes and name bindings remain
unchanged when interning or attaching types.

`Program::clone` preserves IDs, descriptions and mappings while owning independent
type storage and AST values. Each clone's IDs belong to that clone; their tables
can diverge afterward. Retained CST child storage keeps its existing sharing.

Semantic types and node assignments are cleared together after:

- Successful scope creation, scope assignment or manual declaration registration.
- Successful module registration or a target change.
- Successful resolver publication, including a deterministic rerun.

These operations change the declaration/scope resources used by type records.
Existing node IDs, spans and CST origins remain intact. Failed mutations and
failed resolver passes preserve the storage present at entry. Later type passes
must also respect `Program::is_active` when traversing retained conditional ASTs.

## Tests and next work

[types/tests.rs](../../src/types/tests.rs) covers builtin/unit identity, nominal
declarations, generic applications, ordered arguments, tuple nesting, partial
selection normalization, invalid references/shapes and independent clones.
[program/tests/types.rs](../../src/program/tests/types.rs) covers declaration
navigation, shared node bindings, source retention, invalid operations,
reassignment, cloning and successful/failed invalidation boundaries.

```sh
cargo test types::tests
cargo test program::tests::types
```

The [declaration type resolver](18-declaration-types.md) now lowers resolved
syntax into this model and publishes node/symbol types plus signatures.
Manual node reassignment clears derived symbol/signature records and their
completion flag; unused type interning preserves them. Adding a new type also
invalidates generic results, while interning an existing type preserves them.
[Generic validation/substitution](19-generics.md) now builds known specializations;
known partial fields are resolved by [their dedicated pass](20-partial-fields.md).
[Feature checking](21-feature-constraints.md) now records proofs and obligations
for known applications. [Basic expression typing](22-expression-types.md) now
adds names/literals/tuples and inferred local bindings. Dependent selections and
constraints and callable type representations remain separate work.
[Operator typing](23-operator-types.md) now refines builtin unary/binary results.
Call/member/index checking and layout/ownership analysis remain later work.

## Send marker resources

TypeInfo owns the [Stage 38](38-parameter-qualifiers-send.md) SendTable, exposed
through `Program::send_types()`. It records type eligibility, contextual source
requirements and captured symbol/type pairs. Upstream invalidation clears it.
`ParameterContract` and callable identities include read, retain and send flags;
these qualifiers do not produce distinct underlying value types.


`Type::Sequence(element)` represents `[T]` using the existing element TypeId.
Capacity is absent from type identity. Generic substitution, call inference,
feature compatibility, concrete-context traversal and send propagate through the
element. See [Stage 46](46-sequence-regions.md).
