# 09 — Program, identities and symbol storage

Implementation: [program.rs](../../src/program.rs),
[symbol/mod.rs](../../src/symbol/mod.rs),
[symbol/scope.rs](../../src/symbol/scope.rs), and
[ast/children.rs](../../src/ast/children.rs).

## Program construction

`Program::new(ast: ast::SourceFile) -> Program` consumes one source-file AST.
It owns that AST, a node index, a `SymbolTable`, a node-to-scope map and a
`ResolutionTable`. The type is also re-exported as `corboc_rs::Program`.

Construction walks existing concrete AST components in preorder, assigns fresh
`NodeId`s, clears prior scope assignments and creates a root scope. The source
file is assigned that root scope; other nodes remain unassigned until resolution.
Existing node/scope assignments on the input belong to a previous compilation
and are replaced. Values, spans and originating CSTs are retained.

Construction does not register functions or resolve usages. Those are resolver
operations, not lazy work performed by getters.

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
| `scope_of(id)` / `node_scopes()` | Assigned scope / all current assignments |
| `declared_symbols(id)` | Symbols introduced by this declaration |
| `declaration(symbol)` | Actual AST component declaring that symbol |
| `symbol_of(usage)` | Previously resolved symbol for a usage |
| `resolved_declaration(usage)` | Usage → symbol → declaring AST component |

`node(id)` follows stored child positions from the root, with cost proportional
to AST nesting depth. It does not search the tree by comparing IDs. Direct
child selection avoids enumerating sibling vectors. Parent/child-ID access is
direct indexed access. This is not a constant-time arena lookup.

The AST's structure is private behind read-only `Program` accessors so that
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
}
```

`SymbolKind` includes function, method, constant, struct, enum, variant, field,
parameter, variable, type parameter and import. The enum's vocabulary is broader
than the current resolver's implemented declaration subset.

`SymbolTable` stores scopes and symbols in append-only vectors. A scope records
its ID, optional parent, children, a name-to-symbol hash map and symbols in
insertion order. Root scope zero has no parent. Child creation validates the
parent and records both directions; IDs do not contain a path string.

`declare(scope, name, kind, declaration)` rejects an invalid scope or duplicate
name in that same scope without replacing an earlier symbol. A nested scope may
contain the same name. The current storage has one name map per scope; separate
type/value namespaces and overload sets are not implemented.

`lookup_local` checks only one scope. `lookup` searches that scope, then parents,
and never implicitly searches children or siblings. It returns a `SymbolId`;
`symbol(id)` returns the corresponding record. Lookup is hash-based per scope
and proportional to the number of enclosing scopes visited.

A final symbol table does not encode declaration-order visibility for every
source position. The resolver enforces insertion order when resolving usages
and saves the selected symbol in the resolution table.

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

`ProgramError` distinguishes invalid node IDs, conflicting declaration scopes
and wrapped `SymbolTableError`s. Read-only lookups return `None` when absent.
Mutating APIs validate before changing stored results.

These are storage operations, not incremental analysis. They do not recompute
previous usage bindings. A resolver rerun creates fresh analysis tables, replacing
previous tables and any manually registered entries on successful completion.

## Tests

[program/tests.rs](../../src/program/tests.rs) covers indexing, object identity,
scope-map consistency, invalid operations, clone independence and declaration
navigation. [symbol/tests.rs](../../src/symbol/tests.rs) covers lexical lookup,
shadowing, duplicate detection, stable IDs and scope hierarchy.

```sh
cargo test program::tests
cargo test symbol::tests
```
