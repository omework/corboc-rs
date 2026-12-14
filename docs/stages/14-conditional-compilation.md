# Conditional compilation during resolution

Implementation: [program/target.rs](../../src/program/target.rs) and
[resolver/conditional.rs](../../src/resolver/conditional.rs).

## Input and target

The resolver reads existing `ConditionalPackageSection`, `ConditionalSection`
and typed `SystemCondition` AST components. It evaluates no source text and does
not invoke the parser or builder.

The caller supplies the compilation target explicitly:

```rust
use corboc_rs::{Program, program::{Architecture, OperatingSystem, Target}};

pub fn select_linux(program: &mut Program) {
    program.set_target(Target {
        os: OperatingSystem::Linux,
        arch: Architecture::X86_64,
    });
}
```

`Program::target()` initially returns `None`. A program with no conditional
sections can resolve without a target. Encountering a condition without a target
reports `MissingTarget` and prevents publication. The compiler does not infer a
target from the host running it.

`Target::matches` evaluates typed equality/inequality comparisons and recursive
AND/OR operations. Supported operating systems are Windows, macOS and Linux;
architectures are x86_64 and AArch64. Linux and macOS have Unix family; Windows
has Windows family. The AST builder/grammar controls which comparisons are
syntactically available.

## Selection and scope

At module level, active conditional items are selected recursively before
declaration hoisting, member preparation and import resolution. Excluded names
therefore cannot cause duplicates, satisfy usages or introduce imports. Unknown
names inside excluded items do not produce resolution diagnostics.

Inside executable code, selection happens in statement order. Active statements
use the surrounding scope; a conditional section introduces no runtime block
scope. A local declared in an active section is available to subsequent
statements in that scope. Ordinary nested blocks retain their own scopes.

All AST nodes and their CST origins remain stored, including excluded sections.
Excluded descendants receive containing-scope metadata, but introduce no symbols
or usage bindings. Nested conditions inside an excluded section are not evaluated.

## Published state and invalidation

Successful resolution publishes the inactive-node set together with scopes,
symbols and usage bindings. `Program::is_resolved()` then returns `true`.
`is_active(node)` returns `Some(false)` for excluded nodes and `Some(true)` for
other valid nodes. Before successful resolution, after invalidation, or for an
unknown ID it returns `None`. Later passes must consult this state when traversing
the retained AST.

Changing the target or adding a module clears previous analysis resources while
preserving existing node IDs, values, spans and CST origins. Manual scope/symbol
mutations also mark the analysis incomplete. Failed resolution leaves the state
present at pass entry unchanged; it does not publish a partial selection.
These changes also clear [semantic types and node bindings](17-semantic-types.md).
Successful manual scope/symbol mutations and resolver publication clear those
downstream resources as well; failed operations preserve them.

## Tests

[conditional.rs](../../src/resolver/tests/conditional.rs) covers selection before
hoisting, excluded diagnostics/imports, statement scope, missing targets,
invalidation, stable IDs and typed target comparisons. These tests construct
typed condition fixtures to isolate resolution from existing quoted-target CST
recognition limitations.

```sh
cargo test resolver::tests::conditional
```
