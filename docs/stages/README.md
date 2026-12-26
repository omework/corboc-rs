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
| Parser orchestration | Grammar and source | One complete CST | [07 — Parser](07-parser.md), [97 — Transition network](97-transition-network.md) |
| AST builder | Complete CST | Typed AST components | [08 — AST](08-ast.md) |
| Program construction | Main and prebuilt module ASTs | Owned AST forest, node index and resource tables | [09 — Program](09-program.md) |
| Symbol resolver | Indexed `Program`, optional explicit target | Scopes, declarations, imports, value/type usage bindings and active nodes | [10 — Symbol resolution](10-symbol-resolution.md) |
| Semantic type storage | Type descriptions and existing IDs | Canonical types and analysis resources in `Program::typing()` / `TypeInfo` | [17 — Semantic types](17-semantic-types.md) |
| Declaration type resolver | Name-resolved `Program` | Declaration types, symbol types and signatures | [18 — Declaration types](18-declaration-types.md) |
| Generic resolver | Declaration-typed `Program` | Validated applications, substitutions and specialized members/signatures | [19 — Generics](19-generics.md) |
| Partial field resolver | Generic-resolved `Program` | Canonical partial types, contextual field links and completed signatures | [20 — Partial fields](20-partial-fields.md) |
| Allowed-type constraints | Existing generic declarations, saved type alternatives and substitutions | Exact membership and conjunction with method requirements, including annotated enums | [58 — Type alternatives](58-type-alternatives.md) |
| Feature checker (type-resolution pass) | Partial-resolved `Program` | Feature witnesses and explicit dependent obligations | [21 — Features](21-feature-constraints.md) |
| Basic expression typer (type-resolution pass) | Feature-checked `Program` | Name/literal/tuple types, inferred local bindings and pending expressions | [22 — Expressions](22-expression-types.md) |
| Operator typer (type-resolution pass) | Basic expression types and saved constraints | Builtin unary/binary types, refined numeric context and pending operators | [23 — Operators](23-operator-types.md) |
| Member resolver | Operator-typed Program | Contextual field/method declarations and expression refinements | [24 — Members](24-member-resolution.md) |
| Callable resolver | Member-typed Program | Callable item interfaces and source identities | [25 — Callable values](25-callable-values.md) |
| Call typer | Callable-typed Program | Call substitutions, closure interfaces and type constraints | [26 — Calls](26-call-types.md) |
| Value typer | Call-typed Program | Index/iteration protocols, pattern bindings and body consistency | [27 — Value protocols](27-value-protocols.md) |
| Numeric validator | Value-typed Program | Literal range checks and target obligations | [28 — Numeric values](28-numeric-validation.md) |
| Instantiated body typer | Saved prototypes and concrete substitutions | Contextual types, implementation links and body checks | [29 — Generic bodies](29-instantiated-bodies.md) |
| Type-analysis orchestrator | Name-resolved Program | Transactional complete type-resolution resources | [30 — Completion](30-type-analysis.md) |
| Parameter qualifiers and send markers | Completed body types and saved contracts/captures | Send eligibility, contextual marker obligations and immutable capture facts | [38 — Qualifiers and send](38-parameter-qualifiers-send.md) |
| Compact ownership proof resources | Successful shared primitives and saved identities | Reduced current facts, summarized effects and separate CFG-indexed lifetime/execution evidence | [78 — Compact evidence](78-compact-ownership-evidence.md) |
| Ownership state primitives | Existing semantic IDs and explicit complete value shapes | Scope-local maps, ownership mirrors, stable links and independent path states | [31 — Ownership state](31-ownership-state.md) |
| Ownership transition engine | Path state and primitive operations | Validated transactional state edits and ordered actions | [32 — Ownership transitions](32-ownership-transitions.md) |
| Ownership boundary resolver | Ending positions and outgoing possessions | Restitution, rebased relationships, cleanup/destruction and parent effects | [33 — Ownership boundaries](33-ownership-boundaries.md) |
| Ownership reachable paths | Primitive flow graph and initial ownership state | Validated reachable states, boundary effects, mutation facts and exits | [34 — Ownership flow](34-ownership-flow.md) |
| Assignment operators | Parsed = / :=, type links and ownership positions | Explicit initialization state and shared definitive/temporary assignment validation | [36 — Assignment operators](36-assignment-operators.md) |
| Constant operands and recursive contracts | Saved symbols, types, ownership graphs and shapes | Immutable constant operands, cyclic callable contracts and generated recursive finalizers | [37 — Constants and recursive contracts](37-constants-recursive-contracts.md) |
| Ownership analyzer | Completed typed Program and saved concrete contexts | Immutable callable effects, all-reachable-exit proofs and transactional Program publication | [35 — Ownership analysis](35-ownership-analysis.md) |
| Type-level read | Saved nominal qualifiers, ownership regions and initialization phases | Transitive effective read, qualification on completion and ordinary cleanup restrictions | [41 — Type read](41-type-read.md) |
| Dedicated constructors | Saved type/layout/contracts and indexed constructor bodies | Implicit reserved self, shared initialization completion and all-successful-exit ownership proofs | [40 — Constructors](40-constructors.md) |
| Async validation | Saved callable, await, send and concrete body types | Lazy captured operands, consuming await, and suspension/resumption plus destruction proofs | [39 — Async validation](39-async-validation.md) |
| Physical layouts | Saved concrete types, shapes and future-state facts | Compiler ABI LayoutTable | [42 — Memory layouts](42-memory-layouts.md) |
| Baseline storage planning | Typed flow, committed binding changes and layouts | Static sites, witness reservations and Program::memory() | [43 — Storage](43-memory-storage.md) |
| Scope reclamation | Saved scope exits, finalization and storage lifetimes | Release/reset plans and numeric CursorModel | [44 — Reclamation](44-memory-reclamation.md) |
| Final-destination placement | Baseline storage and proved destinations | Direct result/inline placement and enclosing reservations | [45 — Placement](45-memory-placement.md) |
| Sequence backing regions | Unsized types, saved initialization/finalization and compile-time policies | Separate per-field backing plans, caller destinations and bounds contract | [46 — Sequences and regions](46-sequence-regions.md) |
| Bounded addresses | Saved symbols, flow bindings, layouts and ordinary reservations | Compiler address tables, checked virtual bindings and owned storage requirements | [47 — Bounded addresses](47-bounded-addresses.md) |
| Numeric virtual memory | Bounded live reservations and explicit numeric page size | Sparse on-demand backing, guard preservation and dead-suffix page reclamation | [48 — Virtual memory model](48-virtual-memory-model.md) |
| Linked placement fallback | Saved trajectories, source sites and invocation paths | Ordinary owner dependencies and bounded caller requirements for separate stable buffers | [49 — Linked placement](49-linked-placement.md) |
| Type layout constants | Saved type queries, concrete contexts and target ABI layouts | Immutable usize SIZE/ALIGN values and exact body-context lookups | [50 — Type layout constants](50-type-layout-constants.md) |
| Compile-time constant evaluation | Saved typed expressions, parsed literals, namespaces, concrete contexts and layouts | Checked scalar values, canonical instances, dependencies, cycles and operand bindings | [51 — Constant evaluation](51-constant-evaluation.md) |
| Native runtime | Explicit ABI configuration, bounded reservations and generated task callbacks | Real OS backing, local/worker execution, wake/completion, cleanup and replaceable scheduling | [52 — Native runtime](52-native-runtime.md) |
| Scalar backend | Saved source CFG, scalar types/payloads, constants and memory evidence | Executable IR in Program and bounded C++17 emission for reachable synchronous scalar code | [53 — Scalar backend](53-scalar-backend.md) |
| Package and command driver | Physical files, strict manifests, pinned dependency graph and existing frontend resources | Module/source origins, explicit entry, check/build/emission, atomic artifacts and debounced check/watch | [54 — Package driver](54-package-driver.md) |
| Backend guarantees and profiles | Saved ownership acquisitions and executable IR | Systematic restricted/non-null payloads independent of backing, exception boundaries and semantic-preserving toolchain flags | [55 — Backend optimizations](55-backend-optimizations.md) |
| Composite backend | Saved constructor/component graphs, layouts and lifetime plans | Executable structs/tuples, bounded component links, destination passing and cleanup | [56 — Composite execution](56-composite-backend.md) |
| Enum backend | Saved sum layouts, selection graphs, ownership dispositions and memory plans | Tagged construction, match/let/question branches, bounded payloads and guarded finalization | [57 — Enum execution](57-enum-backend.md) |
| Bracket range access | Range CST and saved call/type/ownership resources | Integer-argument range dispatch through shared calls, storage plans and C++ emission | [59 — Range access](59-range-access.md) |
| Byte interval selection | Saved byte interfaces, owner positions and bounded reservations | Same-type ranges, label-bound extents, exact restitution and native byte descriptors | [60 — Byte intervals](60-byte-intervals.md) |
| Backend completion ledger | Saved representations of the same compiler pipeline | Tested callable, partial, literal, finalization and async execution | [61 — Backend completion](61-backend-completion.md) |
| Backend execution closure | Saved computations, selected predecessors, capture roots and immutable operands | Executable integer ranges, selected writes, input-rooted async reservations and constant captures | [62 — Backend execution gaps](62-backend-execution-gaps.md) |
| Exact position requests | Execution visits, saved bindings and bounded addresses | Selected field and interval lookups with instance-safe narrowing | [63 — Bounded access](63-flat-coverage.md) |
| Standard library migration | Ordinary Corbo modules loaded through the existing driver | Verified initial source APIs, full reference inventory and explicit native boundary blockers | [64 — Standard library](64-standard-library.md) |
| Native interoperation | Opaque CST bodies, resolved operands and saved ownership/address facts | Constant C++ pointer bindings with explicit unchecked execution contracts | [65 — Native blocks](65-native-blocks.md) |

[Module resources and imports](12-modules.md) documents the prebuilt module AST
registry and absolute import lookup. [Generic annotations](13-generics.md)
specifies declaration order, constructor parameters and feature signatures.
[Conditional compilation](14-conditional-compilation.md) describes explicit
targets and retained inactive nodes. [Visibility](15-visibility.md) specifies
module privacy and accessibility diagnostics.
[Named-type resolution](16-named-types.md) documents bindings from type syntax
to the existing declarations, using the same resolution table and traversal.

The parser reads character and word alternatives, follows the compiled
transition network and builds named trees. Standalone matcher and tree
consumer APIs share its predicates and constructors.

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
    OperatorTypes --> Members[Member resolver]
    Members --> Callables[Callable interfaces]
    Callables --> Calls[Call and closure inference]
    Calls --> Values[Protocols and body consistency]
    Values --> Numbers[Numeric validation]
    Numbers --> Bodies[Concrete generic bodies]
    Bodies --> Send[Send marker validation]
    Send --> Complete[Type-resolution completion]
    Complete --> Ownership[Ownership validation]
    Ownership --> Flow[Validated execution flow and binding changes]
    Flow --> Layouts[Physical layouts]
    Layouts --> Storage[Storage planning and placement]
    Storage --> Memory[Program with memory plan]
```

Each completed representation carries the data needed by later stages. Later
stages may read earlier representations retained as data. They do not invoke an
earlier parser, builder, or resolver to reconstruct missing information.

- The CST owns recognized values, production names, children and locations.
- The AST owns typed values, spans and originating CST nodes.
- `Program` owns the AST, SymbolTable, ResolutionTable and TypeInfo, using IDs to link records.
- `TypeInfo` owns semantic types, typed bindings, per-pass results and their invalidation; Program retains AST/symbol validation.
- Successful resolution publishes its tables and scope assignments together.
- `Program::memory()` retains layouts, storage plans and the exact saved ownership
  resource used to prove lifetimes; it never runs an earlier pass.

Accessor calls such as `syntax()`, `children()` and `span()` read existing data;
they do not execute an earlier compiler stage.

## End-to-end library entry point

This example uses only public APIs. It converts diagnostics to strings at the
application boundary; individual stage APIs retain their structured errors.

```rust
use corboc_rs::{ast, grammar, Program, program::Target};
use corboc_rs::cst::consumer::{Parser, Source};
use corboc_rs::resolver::Resolver;
use corboc_rs::type_analysis::TypeAnalyzer;

pub fn compile_frontend(
    grammar_text: &str, text: &str, target: Option<Target>,
) -> Result<Program, String> {
    let mut grammar_parser = grammar::Parser::new(grammar_text);
    grammar_parser.parse().map_err(|error| format!("{error:?}"))?;
    let mut source = Source::new(text);
    let cst = Parser::new(grammar_parser.grammar, &mut source)
        .parse().map_err(|error| error.to_string())?;
    let ast = ast::Builder::new().source_file(&cst)
        .map_err(|error| error.to_string())?;
    let mut program = Program::new(ast);
    if let Some(target) = target { program.set_target(target); }
    Resolver::new().resolve(&mut program).map_err(|errors| {
        errors.into_iter().map(|error| error.to_string())
            .collect::<Vec<_>>().join("\n")
    })?;
    TypeAnalyzer::new().resolve(&mut program).map_err(|errors| {
        errors.into_iter().map(|error| error.to_string())
            .collect::<Vec<_>>().join("\n")
    })?;
    Ok(program)
}
```

The grammar text normally comes from [corbo.ebnf](../../src/corbo.ebnf). This
function supports the resolver's current subset; successful parsing alone does
not imply successful semantic analysis.
The resulting Program has completed the type-resolution passes and completion
checks. Concrete generic bodies have separate contexts; uninstantiated templates
retain their source obligations. The explicit target is required when checking
pointer-sized literal ranges or target conditions. See the
[completion contract](30-type-analysis.md) for supported capabilities and the
[remaining stages](11-planned-stages.md) for ownership, flow and backend work.

The current [CLI](../../src/main.rs) invokes the shared driver pipeline for
check, C++ emission and native builds. It also provides packages and check/watch;
see [Stage 54](54-package-driver.md). The snippet above illustrates type analysis
only and is not an alternate executable pipeline.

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
describe the code, while [RULES_REVISION.md](../../RULES_REVISION.md),
[RULES_REVISION_IMPLICATIONS.md](../../RULES_REVISION_IMPLICATIONS.md), and
[ERROR_HANDLING.md](../../ERROR_HANDLING.md) describe language behavior that later
checks must enforce. The [ownership process](../../OWNERSHIP_VALIDATION_PROCESS.md)
defines the validation architecture; state storage alone is not a proof.

## Additional stage contracts

| Component | Input | Output | Documentation |
| --- | --- | --- | --- |
| Explicit unit and propagation integration | Contextual unit CSTs, saved inference and question typing | Existing unit resources and obligation-preserving specialized error wrappers | [66 — Unit and propagation](66-unit-and-propagation.md) |
| Experimental error equation resources | Explicit equations over saved types | Tested normalized sets and transactional storage; automatic source inference deferred | [67 — Error inference](67-error-inference.md) |
| Explicit error handling | Ordinary calls/questions and declared error types | Compatible propagation and explicit mapping; implicit from/absorption deferred | [68 — Error conversions](68-error-conversions.md) |
| Repeated call-result placement | Saved CFG edges, convergence address correspondences and validated states | Finite caller reservations, saved reuse witnesses and native Timer integration | [70 — Repeated placement](70-repeated-placement.md) |
| Stored sequence item ownership | Typed source calls, existing item trees, sequence state and insertion identities | Retained child mirrors and exact-prefix source check; repeated contents and native integration pending | [71 — Stored items](71-stored-sequence-items.md) |
| Native growing bounds | Saved usable reservations and bounded initialization/range locations | ABI 3 current/optional growth bindings, checked prepare/commit and source-backed transport | [72 — Native growing bounds](72-native-growing-bounds.md) |
| Sequence item placement | Saved append/copy witnesses, item trajectories, compiler cell layouts and invocation identities | Stable composite reservations, fresh scalar component destinations, caller requirements and typed item bindings | [73 — Sequence item placement](73-sequence-item-placement.md) |
| Array partial availability | Saved index typing, captured coordinates, existing position trees and cell layouts | Shared overlap validation, scalar copy, exact restitution and physical holes | [74 — Array partial availability](74-array-partial-availability.md) |
| Sequence execution and queries | Saved primitive calls, cell layouts, selected identities and insertion placement | Finite checked append/index execution, read len/capacity and source-to-native byte comparison | [75 — Sequence execution](75-sequence-execution.md) |
| Scalar-prefix proof coverage | Successful primitive graph/proof, scalar types and immutable requirements | Saved coverage facts and reduced redundant prefix replay, preserving complete returns | [76 — Scalar prefix coverage](76-scalar-prefix-coverage.md) |
| Shared proof histories | Saved ordered primitive events and nested trace provenance | Immutable shared-prefix trace/action logs with complete independent path snapshots | [77 — Shared proof histories](77-shared-proof-histories.md) |
| Compact current ownership/evidence | Saved primitive effects and lifetime witnesses | COW facts/checkpoints, separate effects, exact indexed call/return evidence | [78 — Compact ownership evidence](78-compact-ownership-evidence.md) |
| Conditional ownership | Shared current facts and reachable branch/call outcomes | CanBe decision graphs, correlated acquisition targets and complete case witnesses | [79 — Conditional ownership](79-conditional-ownership.md) |
| Evolving scope state | Existing ownership identities, value predicates and validated primitive contracts | Normal evolving flow, conditional stacks, recursive field equations, saved proof consumers and touched-entry rollback; no production case enumeration or instruction snapshots | [80 — Evolving scope state](80-evolving-scope-state.md) |
| Callable state functions | Saved typed primitive graphs and formal parameter positions | Initial restitution/retain/direct-forwarding maps, separate body proofs, saved call receipts and dependency-first checking; general mappings deferred | [81 — Callable state functions](81-callable-state-functions.md) |
| Callable level analysis | Saved boundary candidates and typed callable graphs | Main-first frontiers, deferred proof dependencies, fresh invocation-local construction entries and strict no-callee-walk draft; production cutover blocked on general proof composition | [82 — Callable levels](82-callable-levels.md) |
| Provisional return relationships | Signature/annotation and saved guarded body proof | Resolved input relationships through callable/call types, common conformance certificates and native execution; field and independent-path details pending | [83 — Return annotations](83-return-annotations.md) |

- [84 — Semantic ownership and physical consumer preparation](84-semantic-ownership-boundary.md)

- [85 — Local ownership tracking and conditional owner stacks](85-local-ownership-tracking.md)

- [86 — Field, predicate and return-origin call bindings](86-call-boundary-proof-bindings.md)

- [87 — Context-free AST ownership mutation producers](87-ast-ownership-mutations.md)

- [88 — Local ownership state without recorded instruction proofs](88-state-only-ownership.md)

- [89 — Saved RHS facts connected to ownership mutations](89-rhs-mutation-completion.md)

- [90 — Normal pipeline mutation cutover (in progress)](90-normal-mutation-cutover.md)

- [91 — Recursive proofs and ownership state after a call](91-recursion-and-call-state.md)

- [92 — Definitive ownership of struct fields](92-definitive-fields.md)
- [93 — AST memory mutations](93-ast-memory-mutations.md)
- [94 — Scope planning and conditional return storage](94-memory-flow-planning.md)
- [95 — Physical lifetimes and storage across calls](95-memory-planning.md)
- [96 — Memory planning from execution flow](96-flow-memory-state.md)
- [98 — Callable memory plans and execution locations](98-callable-memory-flow.md)
- [99 — Planning with execution flow, state and mutations](99-independent-memory-flow.md)
- [100 — Direct binding and component lookups](100-direct-bindings.md)
- [101 — Direct resolution across the compiler](101-direct-resolution.md)
- [102 — Direct lookups at ownership scope exits](102-ownership-exit-indexes.md)
- [103 — Original storage of temporary holders](103-mask-origins.md)
- [104 — Exact binding queries](104-exact-bindings.md)
- [105 — Placement queries and lifetime intersections](105-placement-queries.md)
- [106 — Direct physical storage mutations](106-storage-mutations.md)
- [107 — Standard library migration with the compiler frozen](107-stdlib-migration.md)
- [108 — Scoped addresses, dereference and std::Handle](108-scoped-handles.md)
- [109 — Buffered streams with scoped handles](109-buffered-streams.md)
- [110 — Iterator chains, streaming compression and certificate keys](110-stdlib-streams-and-keys.md)
- [111 — Stream records, certificate verification and target instructions](111-stdlib-records-and-verification.md)
- [112 — HTTP/1 streams and bounded byte acquisitions](112-http-streams.md)
