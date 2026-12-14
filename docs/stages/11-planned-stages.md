# Remaining stages — implementation boundary

The following analysis passes are planned. Supporting representations already
implemented include the [semantic type model and storage](17-semantic-types.md).
The [declaration type resolver](18-declaration-types.md) now produces semantic
declaration types and callable/variant signature records from saved name bindings.
[Generic resolution](19-generics.md) validates known applications and caches
substitutions and specialized nominal members/signatures.
[Partial field resolution](20-partial-fields.md) completes selections on known
structs and records their contextual field types and declaration links.
[Feature checking](21-feature-constraints.md) checks known signature promises
within type resolution and retains explicit dependent obligations.
[Basic expression typing](22-expression-types.md) now produces types for saved
names, literals and tuples, inferring local bindings and retaining pending expressions.
[Operator typing](23-operator-types.md) resumes saved constraints for builtin
unary/binary operations and refines numeric defaults.
The inputs below describe data available to build on; the remaining passes do
not have implemented public execution APIs yet.

[Symbol resolution](10-symbol-resolution.md) now registers declarations, binds
lexical and qualified value paths, links imports from prebuilt module ASTs,
registers generic annotations, selects conditional sections and enforces module
visibility for resolved paths. [Named-type lookup](16-named-types.md) also binds
type syntax and Self to declarations in the same resolution table.
Filesystem module discovery/loading remains a
caller responsibility; the resolver consumes completed AST resources.

Declaration links do not yet resolve receiver-dependent dot access and
unqualified variant patterns.
Receiver-dependent application inference, deferred feature obligations, builtin
capability metadata and higher-kinded feature proofs remain type-analysis work.

## Semantic types and generic resolution

Available input is the typed AST, lexical scopes, declaration symbols and stored
value/type usage bindings in `Program`.

Named, specialized and qualified type syntax now links to declarations, including
generic parameters and Self. A canonical type table and node-to-type map now
exist, and declaration/signature typing populates them. Remaining work includes
discharging dependent/constructor feature obligations, resolving deferred method applications and
specializing applications newly produced by later expression inference.
Member lookup needs receiver-type information, so its final resolution will
interact with expression type analysis.

The current AST models type syntax, including builtins, named types, tuples,
`Self` and partial types. `types::Type` represents builtin, unit, nominal, generic,
tuple and partial types with canonical `TypeId`s stored in `Program`. The
declaration pass fills ordinary types and signatures; partial parameters/receivers
are completed by partial field resolution where the base types are known.
Dependent generic selections remain deferred. Substitution
environments and known specializations are now stored. Callable type representations
and call/member/index expression types remain future work. Basic expression and local
binding types are now recorded by the expression typer.

## Expression type inference and checking

The implemented basic pass types names/literals/tuples, propagates existing
annotation/return expectations, checks supported type/tuple-shape compatibility,
and infers local bindings. Numeric defaults are i64 and f64 after context
propagation; the operator pass extends these constraints for builtin unary/binary
operations. Remaining passes must infer calls/member/index expressions and check
non-builtin operator capabilities, assignments, call arguments and full
return/control-flow behavior.
They reuse stored lexical bindings without repeating lexical lookup.

Integer digits and float spellings are preserved in the AST, allowing numeric
range/precision decisions after a target type is known. Neither AST conversion
nor the basic expression typer validates numeric magnitudes or runtime precision.

Compile-time constant/annotation evaluation and control-flow validation are also
pending. Their exact pass boundaries and result types have not been implemented.

## Ownership and control-flow analysis

The authoritative language model is described by
[OWNERSHIP.md](../../OWNERSHIP.md), [RULES.md](../../RULES.md),
[RULES_IMPLICATIONS.md](../../RULES_IMPLICATIONS.md) and
[ERROR_HANDLING.md](../../ERROR_HANDLING.md).

Checks must account for exclusive ownership, transfers, initialization,
restitution, `retain`, `read`, partial transfers, destruction and control-flow
paths. `retain` means no restitution; partial contracts prohibit it.
The language model does not use the removed reference/`mut` permission model.

The AST currently preserves these syntactic constructs and their CST origins.
There is no implemented move-state analysis, flow graph, ownership proof,
destruction schedule or error-composition analysis yet. Name resolution alone
does not prove a value is available for use.

## Backend preparation and C++ generation

The compiler targets C++, as stated in the [project roadmap](../../README.md).
Backend work requires validated type/name information and explicit decisions
about ownership transfers, cleanup and supported runtime constructs.

There is no lowering IR or C++ emitter in the current implementation. The backend
must consume the completed frontend's representations and analysis resources;
it must not call earlier stages to rebuild missing information.

## Data contract for every future pass

Each pass must specify its accepted input state, produced resources, mutation
and error-publication behavior, ID ownership, source-origin retention and tests.
That contract should be documented alongside the implementation when it exists.
Proposed future resources should be distinguished from fields actually present
on `Program`.
