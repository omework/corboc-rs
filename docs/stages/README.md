# Compiler stage contracts

This directory documents the current Rust implementation. Each page describes
the input representation, output representation, execution model, invariants,
failure behavior, and relevant tests. Planned work is identified explicitly.

## Stage inventory

| Component | Input | Output | Documentation |
| --- | --- | --- | --- |
| Grammar preparation | EBNF text | `grammar::Grammar` | [01 — Grammar](01-grammar.md) |
| Source reader | Source text | Located, buffered `cst::Char` values | [02 — Source](02-source.md) |
| Character consumer | `cst::Node::Char` | Named character views | [03 — Characters](03-characters.md) |
| Word consumer | Character nodes | Fixed terminal words and replayable input | [04 — Words](04-words.md) |
| Grammar matchers | Existing CST nodes | Candidate CST fragments | [05 — Matchers](05-matchers.md) |
| Tree consumer | Existing CST nodes | Named production trees | [06 — Trees](06-trees.md) |
| Parser orchestration | Grammar and source | One complete CST | [07 — Parser](07-parser.md) |
| AST builder | Complete CST | Typed AST components | [08 — AST](08-ast.md) |
| Program construction | Main and prebuilt module ASTs | Owned AST forest, node index and resource tables | [09 — Program](09-program.md) |
| Symbol resolver | Indexed `Program`, optional explicit target | Scopes, declarations, imports, value/type usage bindings and active nodes | [10 — Symbol resolution](10-symbol-resolution.md) |

[Module resources and imports](12-modules.md) documents the prebuilt module AST
registry and absolute import lookup. [Generic annotations](13-generics.md)
specifies declaration order, constructor parameters and feature signatures.
[Conditional compilation](14-conditional-compilation.md) describes explicit
targets and retained inactive nodes. [Visibility](15-visibility.md) specifies
module privacy and accessibility diagnostics.
[Named-type resolution](16-named-types.md) documents bindings from type syntax
to the existing declarations, using the same resolution table and traversal.

Matchers and `Program` are supporting abstractions, rather than separate source
recognition passes. Character, word and tree consumers are coordinated by the
parser; the table is not a description of a greedy token pipeline.

[Remaining stages](11-planned-stages.md) describes the work after lexical
resolution without presenting proposed APIs as implemented ones.

## Dependency and ownership contract

```mermaid
flowchart LR
    EBNF --> Grammar
    Text --> Source
    Grammar --> Parser
    Source --> Parser
    Parser --> CST
    CST --> Builder[AST builder]
    Builder --> AST
    AST --> Program
    Program --> Resolver[Lexical resolver]
    Resolver --> Resolved[Program with resolution resources]
```

Each completed representation carries the data needed by later stages. Later
stages may read earlier representations retained as data. They do not invoke an
earlier parser, builder, or resolver to reconstruct missing information.

- The CST owns recognized values, production names, children and locations.
- The AST owns typed values, spans and originating CST nodes.
- `Program` owns the AST and compilation resources, using IDs to link records.
- Successful resolution publishes its tables and scope assignments together.

Accessor calls such as `syntax()`, `children()` and `span()` read existing data;
they do not execute an earlier compiler stage.

## End-to-end library entry point

This example uses only public APIs. It converts diagnostics to strings at the
application boundary; individual stage APIs retain their structured errors.

```rust
use corboc_rs::{ast, grammar, Program};
use corboc_rs::cst::consumer::{Parser, Source};
use corboc_rs::resolver::Resolver;

pub fn compile_frontend(grammar_text: &str, text: &str) -> Result<Program, String> {
    let mut grammar_parser = grammar::Parser::new(grammar_text);
    grammar_parser.parse().map_err(|error| format!("{error:?}"))?;

    let mut source = Source::new(text);
    let cst = Parser::new(grammar_parser.grammar, &mut source)
        .parse()
        .map_err(|error| error.to_string())?;

    let ast = ast::Builder::new()
        .source_file(&cst)
        .map_err(|error| error.to_string())?;
    let mut program = Program::new(ast);

    Resolver::new().resolve(&mut program).map_err(|errors| {
        errors.into_iter().map(|error| error.to_string())
            .collect::<Vec<_>>().join("\n")
    })?;
    Ok(program)
}
```

The grammar text normally comes from [corbo.ebnf](../../src/corbo.ebnf). This
function supports the resolver's current subset; successful parsing alone does
not imply successful semantic analysis.

The current [CLI](../../src/main.rs) only loads the grammar and prints a
production count. It does not yet invoke this complete library sequence.

## Shared locations and IDs

`source::Span`, re-exported as `ast::Span`, contains absolute character offsets
`start` and exclusive `end`, plus the stored starting `line` and `column`.
Offsets count Unicode scalar values, not UTF-8 bytes. They cannot be used
directly as Rust string slice indices. A span currently has no file identifier.

`NodeId`, `ScopeId` and `SymbolId` are distinct numeric wrappers. They are local
to their owning compilation/table and do not encode tree paths. An ID from one
`Program` must not be interpreted using another program's tables.

See [Source](02-source.md) for the existing newline-location convention and
[Program](09-program.md) for ID assignment and indexed access costs.

## Validation

Run the existing implementation tests with:

```sh
cargo test
```

Each stage page links to the relevant test modules. The technical contracts here
describe the code, while [OWNERSHIP.md](../../OWNERSHIP.md),
[ERROR_HANDLING.md](../../ERROR_HANDLING.md), and [RULES.md](../../RULES.md)
describe language behavior that later checks must enforce.
