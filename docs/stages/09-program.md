# 09 — Program, identities and symbol storage

Implementation: [program.rs](../../src/program.rs),
[types/info.rs](../../src/types/info.rs),
[program/types.rs](../../src/program/types.rs),
[symbol/mod.rs](../../src/symbol/mod.rs),
[symbol/scope.rs](../../src/symbol/scope.rs), and
[ast/children.rs](../../src/ast/children.rs).

## Program construction

`Program::new(ast: ast::SourceFile) -> Program` consumes the main source-file AST. Additional prebuilt module ASTs
can be registered with `add_module`; see [Modules](12-modules.md).
It owns that AST, a node index, a `SymbolTable`, a node-to-scope map,
`ResolutionTable` and one `typing: types::TypeInfo` resource. TypeInfo owns the
semantic tables, analysis results and type-pass completion flags. Program is also
re-exported as `corboc_rs::Program`.

Construction walks existing concrete AST components in preorder, assigns fresh
`NodeId`s, clears prior scope assignments and creates a root scope. The source
file is assigned that root scope; other nodes remain unassigned until resolution.
Existing node/scope assignments on the input belong to a previous compilation
and are replaced. Values, spans and originating CSTs are retained.

Construction does not register functions or resolve usages. Those are resolver
operations, not lazy work performed by getters.
Semantic type resources start empty; name resolution does not derive them.

## Node identity and navigation

The node index records each node's parent ID, child position, child IDs and
symbols introduced by that declaration. It does not duplicate AST declarations
or convert the typed AST to an arena.

| API | Result |
| --- | --- |
| `ast()` | Shared reference to the owned `SourceFile` |
| `root_node()` / `node_ids()` | Root ID / all indexed IDs |
| `node(id)` | Borrowed `&dyn ast::Component`, or `None` for an invalid ID |
| `parent(id)` / `children(id)` | Indexed structural relationships |
| `scope_of(id)` / `node_scopes()` | Containing scope / all current assignments |
| `introduced_scopes(id)` | Existing lexical scopes opened by this node, recorded by resolution even for empty blocks |
| `ownership()` / `has_ownership_validation()` | Saved immutable ownership resource / valid completed proof for current upstream generation |
| `declared_symbols(id)` | Symbols introduced by this declaration |
| `declaration(symbol)` | Actual AST component declaring that symbol |
| `symbol_of(usage)` | Previously resolved symbol for a value or named/Self type usage |
| `resolved_declaration(usage)` | Usage → symbol → declaring AST component |
| `typing()` | Shared reference to the owned `types::TypeInfo` |
| `types()` / `node_types()` | Semantic type table / node-to-type bindings |
| `type_of(node)` / `resolved_type(node)` | Existing `TypeId` / semantic description |
| `type_of_symbol(symbol)` / `symbol_types()` | Typed declaration symbol / all symbol type bindings |
| `signatures()` / `signature(symbol)` / `signature_of(node)` | Stored declaration signatures and direct navigation |
| `has_declaration_types()` | Successful declaration-type pass publication; not full expression checking |
| `generics()` / `has_generic_types()` | Generic kind/application/specialization resources / publication status |
| `field_resolutions()` / `has_partial_types()` | Contextual partial selection results / pass publication status |
| `features()` / `has_feature_checks()` / `has_deferred_features()` | Feature proof/obligation table, pass status and pending-work query |
| `expression_types()` / `has_expression_types()` / `has_deferred_expressions()` | Basic expression results, pass status and remaining expression obligations |
| `operator_types()` / `has_operator_types()` / `has_deferred_operators()` | Builtin operator proofs, pass status and remaining operator obligations |
| `field_symbol(node, base)` / `resolved_field_declaration(node, base)` | Contextual field symbol / existing AST declaration |

`node(id)` follows stored child positions from the root, with cost proportional
to AST nesting depth. It does not search the tree by comparing IDs. Each indexed node also records its owning module,
so paths start from the correct AST root. Direct
child selection avoids enumerating sibling vectors. Parent/child-ID access is
direct indexed access. This is not a constant-time arena lookup.

The AST forest's structure is private behind read-only `Program` accessors so that
paths and declaration links cannot become stale through vector insertion or
replacement. `Program::clone()` clones owned AST values and tables; its index
navigates the clone's AST, while retained CST child storage remains shared.

## Symbol table data

```rust
pub struct Symbol {
    pub id: SymbolId,
    pub name: String,
    pub kind: SymbolKind,
    pub scope_id: ScopeId,
    pub declaration: NodeId,
    pub visibility: Visibility,
    pub module: ModuleId,
    pub member_scope: Option<ScopeId>,
    pub generic_parameters: Vec<SymbolId>,
    pub constraint_scopes: Vec<ScopeId>,
}
```

`SymbolKind` includes module, function, method, constant, struct, enum, variant,
field, parameter, variable, type parameter and import. Imports bind canonical
symbols rather than creating replacement `Import` declarations.

Module, struct and enum symbols carry a `member_scope`. This namespace contains
module declarations, fields/methods/associated constants or variants. The symbol's
`scope_id` still identifies the enclosing scope where the type is declared;
it must not be used as the type's member namespace. Other symbol kinds have no
member scope. The resolver attaches this link during namespace preparation.

Generic parameter links and feature-alternative scopes are described in
[Generic annotations](13-generics.md). Defining-module and visibility metadata
support [access checks](15-visibility.md).

Given a type symbol and its owning program, member declaration navigation is:

```rust
use corboc_rs::{Program, ast::NodeId, symbol::SymbolId};

pub fn member_declaration(program: &Program, owner: SymbolId, name: &str) -> Option<NodeId> {
    let members = program.symbols().symbol(owner)?.member_scope?;
    let member = program.symbols().lookup_local(members, name)?;
    Some(program.symbols().symbol(member)?.declaration)
}
```

This retrieves a registered declaration. It does not resolve a receiver's type,
enforce visibility or validate an expression that accesses the member.

`SymbolTable` stores scopes and symbols in append-only vectors. A scope records
its ID, optional parent, children, a name-to-symbol hash map and symbols in
insertion order. Root scope zero has no parent. Module scopes stop lexical lookup at
their boundary, while preserving parent links for namespace navigation. Child creation validates the
parent and records both directions; IDs do not contain a path string.

`declare(scope, name, kind, declaration)` rejects an invalid scope or duplicate
name in that same scope without replacing an earlier symbol. A nested scope may
contain the same name. The current storage has one name map per scope; separate
type/value namespaces and overload sets are not implemented. Each struct shares
one member-name map across fields, methods and associated constants; collisions
between those categories are duplicate declarations under the current policy.

`lookup_local` checks only one scope. `lookup` searches that scope, then parents,
up to the module boundary, and never implicitly searches children or siblings. It returns a `SymbolId`;
`symbol(id)` returns the corresponding record. Lookup is hash-based per scope
and proportional to the number of enclosing scopes visited.
`lookup_local_binding` and `lookup_binding` additionally return the declaration
or import site that introduced a binding. These APIs do not enforce access rules.

A final symbol table does not encode declaration-order visibility for every
source position. The resolver enforces insertion order when resolving usages
and saves the selected symbol in the resolution table, including
[named-type usages](16-named-types.md).

## Mutation and validation

`Program::create_scope(parent)` validates and creates a child scope.
`assign_scope(node, scope)` updates both AST metadata and the node-to-scope map,
without propagating the assignment into descendants.

`Program::declare` additionally validates the AST declaration ID, registers the
symbol, assigns its containing scope and records the declaration-to-symbol link.
One tuple declaration can introduce several symbols. A registered declaration
cannot later be assigned a conflicting containing scope.

Standalone `SymbolTable::declare` has no AST to validate a declaration ID against.
Use the `Program` API when a live AST link must be checked.
Standalone storage defaults access metadata to private/main-module; the resolver
fills authoritative metadata from the indexed AST during analysis.

`ProgramError` distinguishes invalid node/symbol IDs, conflicting declaration
scopes, semantic declaration-kind mismatches and wrapped symbol/type-table errors.
Read-only lookups return `None` when absent.
Mutating APIs validate before changing stored results.

These are storage operations, not incremental analysis. They do not recompute
previous usage bindings. A resolver rerun creates fresh analysis tables, replacing
previous tables and any manually registered entries on successful completion.
Successful manual mutations mark resolution incomplete. `is_resolved` and
`is_active` are described in [Conditional compilation](14-conditional-compilation.md).
Registering a module or changing the target clears old analysis resources.

## TypeInfo ownership

Program owns separate lexical and semantic resources. Relevant fields are:

```text
Program
  ast: SourceFile
  symbols: SymbolTable
  resolutions: ResolutionTable
  typing: TypeInfo
```

TypeInfo owns the canonical TypeTable, node/symbol type maps, signatures,
generic specializations, partial-field resolutions, feature proofs, expression
results, operator results and their completion flags. Its fields are private;
`Program::typing()` exposes a shared reference. It is not a new compiler pass.

The existing Program typing accessors delegate to this resource. Both
`program.resolved_type(node)` and `program.typing().resolved_type(node)` read the
same stored description. Existing resolver entry points and publication order
are unchanged. Reading either API performs no compiler work.

TypeInfo also owns the type-result publication and downstream invalidation
operations. Program validates AST node IDs and declaration-symbol kinds before
public mutations, then delegates the storage operation. Name/scope/module/target
changes clear typing through the same resource. There is no public mutable
TypeInfo getter that could bypass those compilation checks.

SymbolTable continues to own declarations/scopes, and ResolutionTable continues
to own saved usage links. Operations needing both resource families remain on
Program: `signature_of(node)` combines direct signature bindings with a saved
usage binding, and `resolved_field_declaration` follows a field symbol into the
existing AST. TypeInfo's `signature_at(node)` reads only its own declaration/header
signature link. Its other getters mirror the type-related Program queries.

TypeInfo derives Clone/Default/PartialEq/Eq and starts empty. A Program clone owns
an independent TypeInfo with valid local IDs; mutations do not affect the original.
The IDs still belong to that compilation's AST/symbol resources. Grouping storage
preserves canonical identity, numeric default origins, saved constraints,
transactionality and the existing per-pass invalidation boundaries.

```rust
use corboc_rs::{Program, ast::NodeId, types::{Type, TypeInfo}};

pub fn type_description(program: &Program, node: NodeId) -> Option<&Type> {
    let typing: &TypeInfo = program.typing();
    typing.resolved_type(node)
}
```

## Semantic type storage

`intern_type(Type)` checks declaration symbols and interns an existing semantic
description; `assign_type(node, TypeId)` attaches an existing type to an existing
node. These operations preserve the AST and name-resolution resources and perform
no automatic typing. Equal descriptions share a type ID. A single shared semantic
type can be attached to many located AST occurrences.

Successful name-resolution mutations/publication clear the type table and node
map together. Failed operations preserve them. `is_resolved()` remains a
name-resolution status, not a type-analysis completion flag.

[Semantic types](17-semantic-types.md) documents the model, APIs, validation,
ID lifetime, source-origin navigation and invalidation contract.
[Declaration typing](18-declaration-types.md) consumes completed name bindings
and publishes node types, symbol types and signatures together. Manual node-type
assignment invalidates its derived symbol/signature resources; failed operations
preserve them. Function return absence and partial field selections remain
explicitly represented for subsequent work.
[Generic resolution](19-generics.md) appends specialized types and publishes a
separate result table without modifying original signatures or name bindings.
Its getters read existing results. Earlier-stage mutations, manual node-type
assignment and newly interned type records invalidate generic results.
[Partial field resolution](20-partial-fields.md) completes known selections and
signature types, with contextual source links for each actual base type. Generic
parameter dependencies remain explicit in its result table. Upstream changes
also invalidate these field results; getters perform no resolution work.
[Feature checking](21-feature-constraints.md), a separate pass within type
resolution, publishes witnesses and dependent obligations without changing
previous signatures or maps. All upstream changes, including partial-field
publication, invalidate its table and flag. Completion can include pending
obligations; `has_deferred_features()` distinguishes them from proved checks.
[Basic expression typing](22-expression-types.md) publishes names, literals,
tuples and newly inferred local bindings into the shared node/symbol type maps.
Its own table retains pending expressions and numeric default origins. Upstream
publication clears only its owned links while preserving prior declaration
bindings. Manual type assignment validates, clears expression additions, then
installs the requested new link. Completion does not mean full body checking.
[Operator typing](23-operator-types.md) resumes saved expression constraints,
refines provisional defaults and publishes operator facts with updated expression
links. Basic expression publication and earlier mutations invalidate operator
results. Existing canonical TypeIds and prior declaration resources remain valid.

## Tests

[program/tests.rs](../../src/program/tests.rs) covers indexing, object identity,
scope-map consistency, invalid operations, clone independence and declaration
navigation. [symbol/tests.rs](../../src/symbol/tests.rs) covers lexical lookup,
shadowing, duplicate detection, stable IDs and scope hierarchy.

```sh
cargo test program::tests
cargo test symbol::tests
```

## Completed type resolution and concrete contexts

[TypeAnalyzer](30-type-analysis.md) orchestrates the type passes transactionally.
`has_type_resolution()` / `typing().is_complete()` are the final status; upstream
publication clears it. `is_resolved()` continues to describe lexical resolution.

TypeInfo additionally owns member/callable/call/protocol/numeric results and
[concrete generic bodies](29-instantiated-bodies.md). `body_types().get(&BodyKey)`
reads a context's node/symbol types without modifying the prototype. Its TypeIds
index the same Program type table. Closure identities retain lexical generic
environments, and contextual static paths point to actual implementation symbols.
The AST, CST origins and original symbol/name tables remain source resources.

`function_return_type(symbol)` reads the declaration pass's stored semantic result,
including Unit for omission. `BodyTyping::return_type` stores its concrete result.
Later stages do not need to normalize source annotation absence themselves.

## Ownership analysis resource

Program additionally stores `Option<Arc<ownership::OwnershipInfo>>`. Getters return
saved information only. They never run validation. The accessor hides stale data
after upstream invalidation using TypeInfo generation identity, and successful
analysis publishes semantic extensions and the immutable result together. See
[Ownership analysis](35-ownership-analysis.md) for proof granularity, clones,
source origins, invalidation and explicit proof gaps.


## Memory planning resource

`Program::memory()` reads `Option<Arc<memory::MemoryInfo>>` after successful
`MemoryPlanner::plan`. It contains physical layouts, body storage plans, scope
reclamation and final-destination placement, retaining the exact OwnershipInfo
Arc used as evidence. The accessor hides stale data when that proof is replaced
or upstream type/name/target information changes. Failed planning leaves an
existing valid resource intact; clones preserve independent valid resources.
See [Stages 42–45](42-memory-layouts.md). No getter invokes an earlier stage.


## Bounded address resource

`Program::addresses()` reads the current MemoryInfo's immutable AddressResource,
keyed by existing BodyKeys. Body-local MemoryAddressIds identify storage records
with byte size/bounds, alignment and ordinary reservation linkage. Symbol lookup
reads saved ownership states, and runtime bindings resolve actual virtual bases
without reconstructing an earlier stage. Publication, clone independence and
invalidation follow Program::memory(). See [Stage 47](47-bounded-addresses.md).

## Type layout constant resource

`Program::layout_constants()` reads the current memory plan's
`LayoutConstantTable`; it never runs the planner. Global concrete queries use
`get(node)` and generic instances use `in_body(body_key, node)`. A value retains
its query TypeId/property, usize TypeId and computed integer. Dependent template
nodes have no guessed global value. `Program::memory().layouts` also exposes
`size_of(ty)` / `align_of(ty)` for all concrete saved types. See
[Stage 50](50-type-layout-constants.md) for phase ordering and invalidation.

## Constant evaluation resource

`Program::constants()` reads saved ConstantInfo after
`ConstantEvaluator::evaluate`; `has_constant_evaluation()` checks availability.
Canonical ConstantKeys combine a declaration SymbolId with sorted concrete
lexical generic bindings. Entries retain their source declaration/span, selected
type, checked scalar value and direct dependency keys. Existing initializer and
usage nodes are indexed globally or by exact BodyKey. `operand` reads a saved
immutable ownership operand's value, including concrete generic origins.
The resource retains its input MemoryInfo Arc; memory replacement or upstream
invalidation hides stale values. No getter runs evaluation. See
[Stage 51](51-constant-evaluation.md).
