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
| Semantic type storage | Type descriptions and existing IDs | Canonical `TypeId`s and node bindings in `Program` | [17 — Semantic types](17-semantic-types.md) |
| Declaration type resolver | Name-resolved `Program` | Declaration types, symbol types and signatures | [18 — Declaration types](18-declaration-types.md) |
| Generic resolver | Declaration-typed `Program` | Validated applications, substitutions and specialized members/signatures | [19 — Generics](19-generics.md) |
| Partial field resolver | Generic-resolved `Program` | Canonical partial types, contextual field links and completed signatures | [20 — Partial fields](20-partial-fields.md) |
| Feature checker (type-resolution pass) | Partial-resolved `Program` | Feature witnesses and explicit dependent obligations | [21 — Features](21-feature-constraints.md) |
| Basic expression typer (type-resolution pass) | Feature-checked `Program` | Name/literal/tuple types, inferred local bindings and pending expressions | [22 — Expressions](22-expression-types.md) |
| Operator typer (type-resolution pass) | Basic expression types and saved constraints | Builtin unary/binary types, refined numeric context and pending operators | [23 — Operators](23-operator-types.md) |

[Module resources and imports](12-modules.md) documents the prebuilt module AST
registry and absolute import lookup. [Generic annotations](13-generics.md)
specifies declaration order, constructor parameters and feature signatures.
[Conditional compilation](14-conditional-compilation.md) describes explicit
targets and retained inactive nodes. [Visibility](15-visibility.md) specifies
module privacy and accessibility diagnostics.
[Named-type resolution](16-named-types.md) documents bindings from type syntax
to the existing declarations, using the same resolution table and traversal.

Matchers, `Program` and semantic type storage are supporting abstractions, rather than separate source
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
    Resolved --> TypeResolver[Declaration type resolver]
    TypeResolver --> Typed[Program with declaration types and signatures]
    Typed --> Generics[Generic resolver]
    Generics --> Specialized[Program with generic specializations]
    Specialized --> PartialFields[Partial field resolver]
    PartialFields --> Selections[Program with resolved selections]
    Selections --> Features[Feature checker]
    Features --> Constrained[Program with feature proofs and obligations]
    Constrained --> Expressions[Basic expression typer]
    Expressions --> ExpressionTypes[Program with expression types and pending work]
    ExpressionTypes --> Operators[Unary and binary typer]
    Operators --> OperatorTypes[Program with refined expression and operator types]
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
use corboc_rs::type_resolver::TypeResolver;
use corboc_rs::generic_resolver::GenericResolver;
use corboc_rs::partial_resolver::PartialFieldResolver;
use corboc_rs::feature_checker::FeatureChecker;
use corboc_rs::expression_typer::ExpressionTyper;
use corboc_rs::operator_typer::OperatorTyper;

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
    TypeResolver::new().resolve(&mut program).map_err(|errors| {
        errors.into_iter().map(|error| error.to_string())
            .collect::<Vec<_>>().join("\n")
    })?;
    GenericResolver::new().resolve(&mut program).map_err(|errors| {
        errors.into_iter().map(|error| error.to_string())
            .collect::<Vec<_>>().join("\n")
    })?;
    PartialFieldResolver::new().resolve(&mut program).map_err(|errors| {
        errors.into_iter().map(|error| error.to_string())
            .collect::<Vec<_>>().join("\n")
    })?;
    FeatureChecker::new().check(&mut program).map_err(|errors| {
        errors.into_iter().map(|error| error.to_string())
            .collect::<Vec<_>>().join("\n")
    })?;
    ExpressionTyper::new().resolve(&mut program).map_err(|errors| {
        errors.into_iter().map(|error| error.to_string())
            .collect::<Vec<_>>().join("\n")
    })?;
    OperatorTyper::new().resolve(&mut program).map_err(|errors| {
        errors.into_iter().map(|error| error.to_string())
            .collect::<Vec<_>>().join("\n")
    })?;
    Ok(program)
}
```

The grammar text normally comes from [corbo.ebnf](../../src/corbo.ebnf). This
function supports the resolver's current subset; successful parsing alone does
not imply successful semantic analysis.
Its resulting program has completed name lookup, declaration/signature typing,
validation/specialization of known generic applications, known partial-field
selection resolution, feature checking for known applications, and basic
name/literal/tuple and builtin unary/binary expression typing. Dependent
generic selections/constraints, receiver-dependent applications and absent return
annotations remain explicit. Builtin capability signatures and higher-kinded
feature proofs and non-builtin operator capabilities remain pending. Member/index
and call inference, numeric value validation and full body checking remain later
work. Unconstrained integer and floating literals default to i64 and f64 after the currently supported contexts propagate.

The current [CLI](../../src/main.rs) only loads the grammar and prints a
production count. It does not yet invoke this complete library sequence.

## Shared locations and IDs

`source::Span`, re-exported as `ast::Span`, contains absolute character offsets
`start` and exclusive `end`, plus the stored starting `line` and `column`.
Offsets count Unicode scalar values, not UTF-8 bytes. They cannot be used
directly as Rust string slice indices. A span currently has no file identifier.

`NodeId`, `ScopeId`, `SymbolId` and `TypeId` are distinct numeric wrappers. They are local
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
