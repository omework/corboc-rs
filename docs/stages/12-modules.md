# Module resources and imports

Implementation: [program/modules.rs](../../src/program/modules.rs) and
[resolver/imports.rs](../../src/resolver/imports.rs).

`Program::new` owns the main source-file AST, identified by `ModuleId(0)`.
`add_module("util", ast)` registers an additional already-built AST.
`add_module("pkg::util", ast)` requires `pkg` to have been registered first.
The semantic module registry has no filesystem callback: callers supply built
ASTs. [Stage 54](54-package-driver.md) now implements a separate package/source
loader with directory modules and companion-file origins before registration.

All concrete nodes across the AST forest receive unique program-local `NodeId`s.
Adding a module preserves earlier IDs and invalidates previous analysis tables.
This includes semantic type records and node-to-type bindings; type IDs from the
previous table must not be reused after registration.
Invalid paths, duplicate modules and missing parents fail without changing the
existing registry. `module_of(node)` identifies the source module for a node or
diagnostic; spans remain local to each source file. `module_ast`, `module_root`
and `modules` expose read-only registered data. Cloning a program retains a
complete independent AST forest and its navigation index.

## Namespace and lexical scopes

A registered module has a `Module` symbol whose declaration is the module's
source-file root, with `member_scope` pointing to its namespace. The source-file
root belongs to the enclosing namespace, while its declarations belong to its
own module scope. The main file is the root-scope special case.

Module scopes record their parent for namespace traversal but stop ordinary
lexical lookup. Nested functions/types still walk their enclosing lexical scopes
up to that boundary. Parent-module names require an explicit import.

## Import resolution

Import paths are absolute from the compilation root. `use pkg::util::helper;`
binds `helper` in the importing module. Nested groups such as
`use pkg::util::{helper,Foo};` flatten into individual bindings. Importing a type
or module retains its existing member namespace.

Imports bind existing `SymbolId`s instead of copying declarations or creating
replacement definitions. `SymbolTable::lookup_binding` also exposes the node
where a local binding was introduced, distinguishing an import site from its
target definition. `ResolutionTable::import_targets(import_id)` returns all
targets for a grouped import; leaf import paths and identifiers have ordinary
usage bindings.

All modules' declarations and type member namespaces are prepared before imports
or executable bodies. Pending imports are retried to a fixed point. For example,
`use alias::helper; use source::alias;` can resolve in the main module when
`source::alias` is a registered module, regardless of the request order.
If no progress remains, missing paths or cycles without a defining target produce
`UnresolvedImport`. Conflicting local names produce duplicate diagnostics.
Repeated bindings of the same name to the same target are idempotent.

Each resolved path segment is checked for [visibility](15-visibility.md).
Imported bindings remain private to the importing module; the grammar has no
public import form. Fixed-point lookup does not make aliases into public re-exports.

Import aliases appear in a scope's insertion-ordered binding list; the target
symbol retains the scope and declaration where it was originally defined.
Failure leaves all previously installed program analysis resources unchanged.

## Tests

[imports.rs](../../src/resolver/tests/imports.rs) covers declaration identity,
grouped/nested imports, fixed-point chains, lexical module boundaries, missing
and cyclic imports, collisions, registry errors, stable IDs and reruns.

```sh
cargo test resolver::tests::imports
```

## Package and entry metadata

The command driver registers the root package as an ordinary named module below
an empty compilation namespace. It saves module-to-package ownership and direct
dependency sets; the resolver checks those namespace accesses. Explicit local
namespace imports can anchor subsequent imports in nested modules. Plain module
clients remain unrestricted by absent package metadata.

`Program::set_entry_module` selects an existing module without rebuilding ASTs.
`entry_scope` reads the scope from saved namespace symbols. Entry changes clear
memory/constants/backend resources while retaining type and ownership analysis.
The backend and native configuration consume this saved selection; see Stage 54.
