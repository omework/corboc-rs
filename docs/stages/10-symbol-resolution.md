# 10 — Lexical symbol resolution

Implementation: [resolver.rs](../../src/resolver.rs).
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
three resource tables. Every indexed component then has a containing scope.
AST values, node IDs, spans and CST origins remain intact.

When analysis fails, the diagnostic vector is returned and `Program` remains
unchanged, including any previously installed resources. There is no partially
published symbol table. Re-running a successful pass deterministically replaces
its previous results; hash-map iteration order itself is unspecified.

## Declaration collection and source-order behavior

File-level function declarations are registered before any bodies are visited.
This permits forward calls, recursion and mutual recursion.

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

## Scope assignment

`scope_id` means the scope containing a node. A node that introduces a scope
does not automatically belong to the scope it introduces.

| AST component | Containing/introduced scope behavior |
| --- | --- |
| Source file | Root scope |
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

Tuple names receive separate symbols pointing to the same variable declaration.
`Program::declared_symbols` exposes those reverse links.

## Usage resolution

For each lexical usage, lookup searches its current scope and then parents.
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
information. Named types and generic type/feature annotations are scoped but
left for type resolution. Other annotation value expressions and ownership
targets are visited for lexical usages.

`Program::symbol_of(usage)` reads an established binding.
`resolved_declaration(usage)` follows usage → symbol → AST declaration directly.
Neither API repeats lookup through scopes.

## Errors and supported boundary

`ResolutionError` contains `node_id`, `span` and a structured kind:

| Kind | Data/meaning |
| --- | --- |
| `UnknownName` | Name absent from accessible lexical scopes |
| `DuplicateDeclaration` | Duplicate name and previous declaration's `NodeId` |
| `Unsupported` | A declaration/lookup form not implemented by this pass |

Diagnostics use existing AST source locations. Duplicate diagnostics retain the
previous AST node ID rather than a draft `SymbolId` that would not be published
after a failed pass. Errors accumulate across the pass. Their order follows the
declaration prepass and subsequent traversal, not a global span sort.

Imports, constant declarations, struct/enum declarations, local type declarations,
conditional-compilation sections and qualified value paths produce explicit
unsupported diagnostics. Methods/`self` have no implemented declaration context
yet. The broader `SymbolKind` enum does not imply support for all these forms.

No expression types, call arity, move availability, ownership contracts or
control-flow legality are validated here. For example, a known parameter can
resolve as a call target; a later type check must establish that it is callable.

## Tests

[resolver/tests.rs](../../src/resolver/tests.rs) exercises forward/recursive
calls, parameters, tuple bindings, declaration order, shadowing, closure captures,
loop/condition/pattern scopes, assignment and ownership targets, diagnostics,
unsupported forms, transactional failure and deterministic reruns.

Multi-parameter cases use AST components built from narrower CST productions to
avoid the current full-source header parser stall. They test resolver behavior
over the actual typed AST, without substituting a separate resolver model.

```sh
cargo test resolver::tests
```
