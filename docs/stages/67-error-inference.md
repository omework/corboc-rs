# Cumulative error inference — equation resources

## Current boundary

Automatic cumulative Error inference is deferred. TypeAnalyzer no longer calls
source error inference, and the resolver synthesizes no ErrorValue declaration.
The equation solver and explicit Program publication API remain experimental
resources tested independently. They do not establish source-language support.
See [the current error contract](../../ERROR_HANDLING.md) and
[the deferred design record](../design/error-absorption.md).

## Inputs and identities

ErrorVariable identifies an error-valued position using its saved NodeId and
exact BodyKey, including concrete generic arguments. ErrorVariableId indexes one
ErrorEquations graph. A graph may include domains for inputs, local values and
outputs; they are not flattened into a single global set for the compilation.

The equations use existing TypeIds, preserving nominal declaration/package identity
and concrete generic arguments. There is no matching by the spelling Error, no
source parsing, no type construction and no conversion lookup in the solver.

Three terms express the current inference primitives:

| Term | Effect on possible error types |
| --- | --- |
| Concrete(origin, type) | Introduces the concrete error type at this position |
| Forward(origin, source) | Includes the source domain without introducing a cause node |
| Context(origin, reason, source) | Includes the new reason and its source's possible types when a source error exists |

A caught and discarded error contributes no edge to an escaping output. The
solver does not infer that merely calling a fallible function propagates it.
Semantic lowering must supply the actual value-flow equations. Source extraction and escaping-output/causal flow are deferred. Context records a causal relationship for type
inference only; it performs no runtime construction, transfer or finalization.

## Fixed point and normalization

The solver validates all referenced type facts before publishing a result.
It then uses a worklist and reverse dependencies to compute the least fixed point
of finite type sets. Cycles with no concrete error seed stay empty. Direct or
indirect recursion propagates seeds until the sets stop changing; there is no
recursion-depth cutoff and no generation of additional types during solving.

Equal type sets share an ErrorSetId. This normalization does not merge equations,
origins or Context/Forward edges. Repeated occurrences of a type in a causal
chain must not disappear merely because its membership is recorded once.
The saved graph describes potential causal relationships; it is not the runtime
causal chain or a selected physical layout.

GeneratedErrorEnum takes the union of absorbed domains for the compilation.
ErrorCaseId is distinct from TypeId, SymbolId and a runtime chain index. Concrete
payload types share a case only when their existing TypeIds are equal. Source
and concrete generic/package identities remain separate. Repeated runtime causes
are not deduplicated. Declaration/case SymbolId fields remain unbound in this experimental model.
The source pipeline neither registers nor generates these symbols.

## Program publication

ErrorInference::resolve receives a Program with completed current type analysis
and explicit, already-lowered equations. It checks active source nodes, body
contexts, contextual type arguments and error type facts. No preceding stage is
invoked. Invalid inputs leave existing type and dependent proof resources intact.

Success publishes the self-contained ErrorSets resource through
Program::error_sets() and Program::typing().error_sets(). The resource retains
the complete equations and canonical sets. Getters only read it.

Publication changes the type-resource generation and invalidates ownership,
memory, constants and executable backend resources. Upstream declaration,
expression, numeric or concrete-body publication clears obsolete error facts.
Appending implementation-only types to an unchanged semantic program does not
reinterpret existing error type IDs.

The source pipeline creates no canonical generated interface and does not publish
these cases. The representation model retains TypeId-based case identities for
future work. Ordinary declared enum layout tests remain separate from this model.

## Verification

Eight primitive tests in src/types/error_sets/tests.rs cover union normalization,
source-site preservation, indirect and seedless cycles, handled local errors,
context/cause propagation, repeated causal types, concrete generic contexts,
nominal identity and transactional failure.

Four resource tests in src/error_inference/tests.rs cover publication with saved
Program identities, read-only getters, prerequisites/body contexts, invalid
facts, dependency invalidation and preservation of existing proofs on failure.
Their equations are supplied explicitly: these tests do not claim that Corbo
source already supports the cumulative std::Error type.
