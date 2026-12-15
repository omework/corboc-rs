# 10 — Symbol resolution

Implementation: [resolver.rs](../../src/resolver.rs).
Type/member registration: [declarations.rs](../../src/resolver/declarations.rs).
Qualified lookup: [paths.rs](../../src/resolver/paths.rs).
Type-name lookup: [named_types.rs](../../src/resolver/named_types.rs).
Result storage: [ResolutionTable](../../src/symbol/resolution.rs) and
[Program](../../src/program.rs).

## Entry point and publication contract

`Resolver::new().resolve(&mut program)` returns
`Result<(), Vec<ResolutionError>>`.

The pass reads an already-indexed AST. It builds a fresh symbol table,
node-to-scope map and resolution table using the existing node IDs and spans.
It neither reads source nor invokes grammar parsing, CST parsing or AST building.

When analysis succeeds, `Program::install_resolution` attaches scope metadata
to the existing AST, rebuilds declaration-to-symbol links and publishes all
resource tables and the conditional-compilation activity set. Every indexed
component then has a containing scope, including inactive AST nodes.
AST values, node IDs, spans and CST origins remain intact.
Publishing new name-resolution resources clears downstream semantic types and
their node bindings, including on a successful rerun; see
[Semantic types](17-semantic-types.md).

When analysis fails, the diagnostic vector is returned and `Program` remains
unchanged, including any previously installed resources. There is no partially
published symbol table. Re-running a successful pass deterministically replaces
its previous results; hash-map iteration order itself is unspecified.

## Declaration collection and source-order behavior

File-level function, constant, struct and enum names are registered before any bodies or
type contents are visited. This permits forward lexical references, recursion
and mutual recursion, including references in type positions.
Member namespaces are also prepared before executable code is visited, so a
function can resolve `Choice::Some` before the enum's definition is traversed.

Parameters are registered in a newly created function scope. The function body
introduces a child block scope. Local declarations are visited in statement
order; their initializers are resolved before their binding names are inserted.

For example:

```text
fn main(value:u8) {
    let before=value;   // parameter
    let value=value+1;  // initializer still uses the parameter
    return value;      // local declaration
}
```

Saved usage bindings retain those choices even though a later lookup in the
completed block's symbol table finds the local `value`.

The same scope cannot contain two declarations with the same name. Nested
scopes may shadow outer names. These are current resolver policies; they do not
perform ownership, reachability or type checks.

## Struct and enum registration

Each struct/enum symbol links to its actual AST declaration and exposes its
member namespace through `Symbol::member_scope`. Members never become names in
the enclosing file or block merely because the type is declared there.

The resolver allocates a type-context scope beneath the enclosing lexical scope,
then a member scope beneath that context. Inline enum parameters such as `T`
in `enum Choice<T>` are registered as `TypeParameter` symbols in the context;
variants are registered as `Variant` symbols in the member scope. Variant payload
types and annotations retain their data and scope for later checks. Payload type
names are resolved when the enum is visited; semantic payload validity and `#(?)`
constraints remain unchecked.

Struct fields, methods and associated constants are registered in the member
scope before any method bodies or constant initializers are visited. Their
symbol kinds are `Field`, `Method` and `Constant`. Associated constant initializer
names resolve in that member scope, permitting forward references to other
associated constants. Constant evaluation, dependency cycles and type validity
remain unchecked. Top-level constants follow the same declaration/initializer
rules in their module scope. Constant symbols point to their existing
`ConstantDefinition` nodes, retaining visibility and configurable annotations.
Unknown names or duplicate constants prevent publication of the draft analysis.

A method's declaration/header/name belong to the member scope. Its executable
scope is a separate child of the type context, alongside the member namespace.
Consequently, a method sees outer lexical names but does not acquire bare field
or method names through lexical lookup. An explicit receiver registers a
`Parameter` named `self`, linked to its `WholeSelfParameter` or
`PartialSelfParameter` AST node. Other parameters, annotations and body traversal
use the existing function mechanisms. Static methods do not add a receiver.
The resolver binds `self` usages, but a member label in `self.value` still awaits
receiver-type-based member resolution.

Local structs and enums are registered when their statements are reached and may
shadow enclosing type names. Their members are isolated exactly as for file-level
types. Duplicate type, member, variant and inline-parameter names reuse ordinary
duplicate diagnostics. A failed file-level type predeclaration is remembered so
the later visit does not report that same duplicate twice.

[Visibility](15-visibility.md) is checked on imports and resolved value paths.
Private members are accessible throughout their defining module.

[Generic annotations](13-generics.md) now register ordered owner parameters and
feature signatures; enum inline parameters retain their explicit declaration list.

## Scope assignment

`scope_id` means the scope containing a node. A node that introduces a scope
does not automatically belong to the scope it introduces.

| AST component | Containing/introduced scope behavior |
| --- | --- |
| Main source file | Root scope |
| Registered module source file / its items | Parent namespace / own module scope |
| Function definition, header, declaration name | Enclosing file scope |
| Function parameters, signature type data, function annotations | New function scope |
| Body `Block` node | Scope passed to that block, such as the function scope |
| Block annotations, statements and tail expression | New child block scope |
| Closure parameters | New closure scope enclosing its body block |
| `for` iterator | Enclosing scope, before the loop binding exists |
| `for` binding and body block | New loop scope; the body's statements occupy its child block scope |
| `if let` / `while let` call | Enclosing scope |
| `let` condition binding and success body | New success scope; unavailable in `else` or after the instruction |
| Match pattern bindings and arm body | Independent scope for each arm |
| Struct/enum definition and declaration name | Enclosing file/block scope |
| Struct annotations and inline enum parameter identifiers | Type-context scope beneath the enclosing scope |
| Fields, methods, associated constants, variants and payload type data | Type member scope beneath the context |
| Method receiver, parameters and signature type data | Method scope whose parent is the type context, not the member namespace |
| Active conditional section | Existing containing scope; no extra runtime scope |
| Inactive section and descendants | Containing scope only; no declarations/usages |

Scope assignment is also recorded on non-name components, including operators,
literal values, type syntax and ownership contracts. Having an assigned scope
does not mean a type or member name has been resolved.

## Declaration links

Each symbol links to an existing concrete AST node:

| Symbol | Declaring AST node |
| --- | --- |
| Function | `FunctionDefinition` |
| Typed parameter | `WholeParameter` or `PartialParameter` |
| Inferred closure parameter | `InferredParameter` |
| Local variable, including tuple names | `VariableDeclaration` |
| `for` / `let` condition binding | Binding `Identifier` |
| Match binding | `BindingPattern` |
| Struct / enum | `StructDefinition` / `EnumDefinition` |
| Field / method | `StructFieldDefinition` / `MethodDefinition` |
| Associated constant / variant | `ConstantDefinition` / `EnumVariant` |
| Inline enum type parameter | Parameter `Identifier` in `GenericTypeDeclaration` |
| Method receiver (`self`) | `WholeSelfParameter` or `PartialSelfParameter` |
| Module | Its existing `SourceFile` root |
| Annotated type parameter / constructor | `GenericTypeDeclaration` |
| Feature requirement signature | `FunctionHeaderDefinition` / `MethodHeaderDefinition` |

Tuple names receive separate symbols pointing to the same variable declaration.
`Program::declared_symbols` exposes those reverse links.

## Usage resolution

For each lexical usage, lookup searches its current scope and then parents up to
the module boundary.
The result is stored as `NodeId -> SymbolId` in `ResolutionTable`.

For a simple `NameExpression`, the expression, path, path segment and identifier
IDs all map to the same selected symbol. Therefore `ResolutionTable::len()` is a
count of stored bindings, not a count of distinct source-name occurrences.

Assignment places and `with` bindings resolve their base/target identifier and
store a link for the containing place/binding as well. A projected assignment
such as `value.field[index] = other` links the place to the base variable,
not to a field declaration. Index expressions are visited normally.

Field/member labels and partial-field paths are not looked up as local names.
The receiver/base is resolved now; member resolution requires later type
information. Ordinary named-type syntax binds to struct, enum or type-parameter
symbols as described in [Named-type resolution](16-named-types.md). `SelfType`
binds to its enclosing struct/enum, or to the constrained parameter while inside
a feature block. Nested feature blocks restore the previous Self owner afterward.
Type arguments are traversed independently, including
those attached to expression paths and field accesses.
Generic annotations register declarations and bind references to preceding
signature arguments as described in [Generics](13-generics.md). Other annotation
value expressions and ownership targets are visited for lexical usages.

`Program::symbol_of(usage)` reads an established binding.
`resolved_declaration(usage)` follows usage → symbol → AST declaration directly.
Neither API repeats lookup through scopes.

### Qualified paths

The first segment uses lexical lookup, or the current Self owner for `Self`.
Each subsequent segment uses `lookup_local` in the preceding symbol's member
namespace. A missing member never falls back to enclosing lexical scopes.
Prefix segment/identifier IDs bind to their own symbols; the full path and name
expression bind to the final symbol. Supported examples include `Choice::Some`,
`Foo::get` and `Self::LIMIT` in a type's constants or methods.

Qualified variant patterns bind to the final variant and reject non-variant
members. Unqualified variant patterns remain deferred to type-based lookup.
`Self` outside both a type and a feature block is unknown. Binding Self to a
constrained parameter does not introduce a merged feature-member namespace;
generic member lookup remains type-analysis work. A method's `self` value binds to its explicit
receiver; a static local method cannot accidentally capture an outer receiver.
Generic substitution, receiver-dependent dot access and callable checks remain
separate from this namespace traversal.

## Errors and supported boundary

`ResolutionError` contains `node_id`, `span` and a structured kind:

| Kind | Data/meaning |
| --- | --- |
| `UnknownName` | Name absent from accessible lexical scopes |
| `DuplicateDeclaration` | Duplicate name and previous declaration's `NodeId` |
| `Unsupported` | Reserved diagnostic variant; no current resolver branch emits it |
| `UnknownMember` | Missing member and the owner's declaration node |
| `NotNamespace` | An intermediate symbol has no member namespace |
| `ExpectedVariant` | A qualified pattern points to a non-variant member |
| `UnresolvedImport` | Missing import path or cycle with no defining target |
| `NotType` | A type-position name or generic annotation argument refers to a non-type symbol |
| `UseBeforeDeclaration` | A generic annotation argument is not declared above its use |
| `MissingTarget` | A conditional section needs an explicit compilation target |
| `PrivateSymbol` | Inaccessible declaration or private import binding |

Diagnostics use existing AST source locations. Duplicate diagnostics retain the
previous AST node ID rather than a draft `SymbolId` that would not be published
after a failed pass. Errors accumulate across the pass. Their order follows the
declaration prepass and subsequent traversal, not a global span sort.

[Imports and modules](12-modules.md) are resolved from prebuilt AST resources.
[Conditional sections](14-conditional-compilation.md) are selected before module
declaration collection and in statement order inside executable code. Excluded
AST nodes remain available with an explicit inactive state.

Receiver-dependent member lookup and method overloads remain unimplemented.
A bare variant name outside its member scope is
not automatically imported into the enclosing scope.

No expression types, call arity, move availability, ownership contracts or
control-flow legality are validated here. For example, a known parameter can
resolve as a call target; a later type check must establish that it is callable.

## Tests

[resolver/tests.rs](../../src/resolver/tests.rs) exercises forward/recursive
calls, parameters, tuple bindings, declaration order, shadowing, closure captures,
loop/condition/pattern scopes, assignment and ownership targets, diagnostics,
transactional failure and deterministic reruns.

[tests/declarations.rs](../../src/resolver/tests/declarations.rs) covers struct
and enum registration, member isolation, enum parameters, local type shadowing,
method lexical scopes and receivers, associated constants, duplicate diagnostics,
declaration identity and repeatable member-scope links.

Additional tests cover [qualified paths](../../src/resolver/tests/paths.rs),
[top-level constants](../../src/resolver/tests/constants.rs),
[modules/imports](../../src/resolver/tests/imports.rs),
[generic annotations](../../src/resolver/tests/generics.rs),
[target selection](../../src/resolver/tests/conditional.rs) and
[visibility](../../src/resolver/tests/visibility.rs).
[Named-type tests](../../src/resolver/tests/named_types.rs) cover type-position
bindings, recursive types, nested arguments, Self, local order, visibility,
transactional failure and retained source origins.

Multi-parameter cases use AST components built from narrower CST productions to
avoid the current full-source header parser stall. They test resolver behavior
over the actual typed AST, without substituting a separate resolver model.

```sh
cargo test resolver::tests
```

## Deferred generic value namespaces

A value path rooted in a declared parameter, such as `T::make`, binds its lexical
root and records `ResolutionTable::dependent_path(node)` with the source name,
owner symbol and tail segment IDs. It does not invent a member or merge feature
alternatives. Concrete [body typing](29-instantiated-bodies.md) supplies the
namespace, checks visibility and stores actual symbols in its StaticResolution
records. Ordinary/type/import path lookup keeps its existing strict rules.

## Opened-scope metadata for later passes

Alongside the containing node scope, resolution publishes
`Program::introduced_scopes(node)`: callable and closure parameter scopes, block
scopes, for binding scopes, let-condition binding scopes and match-arm scopes.
Empty blocks have entries too. This records the actual scopes allocated by this
pass; ownership lowering can navigate them without scanning children for an
inferred scope or building another lexical hierarchy. Failed resolution publishes
none of the draft map; a new successful resolution replaces it.
