# Work after type resolution

The library now implements [complete type-resolution orchestration](30-type-analysis.md):
declarations, generic kinds/substitution, partial fields, feature contracts,
expressions/operators, members/callables, calls/closures, indexing/iteration,
pattern/control bindings, question extraction, assignments/returns, numeric
ranges and concrete generic bodies. Nominal operators are rejected. Generic
bodies are checked per concrete instantiation, with results stored by BodyKey.

These passes consume indexed ASTs, saved symbols and existing semantic data;
none invokes a previous parser/builder/resolver to rebuild missing work. The
caller still supplies prebuilt module ASTs and an explicit compilation target
when needed. Earlier per-pass deferred tables remain snapshots; final consumers
use TypeInfo's completion status and the concrete body context.

The following work is separate from type resolution. Successful typing does not
establish ownership, restitution, reachability or an all-path return proof.

## Ownership and control-flow analysis

The authoritative language model is described by
[RULES_REVISION.md](../../RULES_REVISION.md),
[RULES_REVISION_IMPLICATIONS.md](../../RULES_REVISION_IMPLICATIONS.md) and
[ERROR_HANDLING.md](../../ERROR_HANDLING.md).
The implementation architecture is defined by
[OWNERSHIP_VALIDATION_PROCESS.md](../../OWNERSHIP_VALIDATION_PROCESS.md).

Checks must account for exclusive ownership, transfers, initialization,
restitution, `retain`, `read`, partial transfers, destruction and control-flow
paths. `retain` means no restitution; partial contracts prohibit it.
The language model does not use the removed reference/`mut` permission model.

The [ownership analyzer](35-ownership-analysis.md) now lowers typed constructs to
shared transactional primitives and validates reachable exits. It stores semantic
shapes, callable effect programs, boundary/cleanup actions and body proofs in
Program, with upstream invalidation. The [flow worklist](34-ownership-flow.md)
preserves distinct paths and checks loops modulo live identity renaming.

Async lifecycle validation is implemented in [Stage 39](39-async-validation.md),
using stored operand descriptors and shared suspension/destruction primitives.
Explicit remaining proof gaps include runtime lock and trusted intrinsic contracts. Thread creation belongs to std, with `send`
captures initialized using `retain` and a retained closure descriptor. That std
runtime API remains to be implemented. The `send` marker/parameter contract
is checked by [Stage 38](38-parameter-qualifiers-send.md); ownership uses ordinary
contract validation rather than a dedicated concurrency/join analysis.
Branch/join annotations are removed from the grammar and AST. Memory planning
uses validated ownership effects and ordinary std contracts.
Assignment operators and composite indexed replacement are implemented in
[Stage 36](36-assignment-operators.md). Constants, recursive callable effects and
recursive finalization are implemented in [Stage 37](37-constants-recursive-contracts.md);
the constant policy is provisional and to be challenged. Unsupported effects
fail validation rather than receive a partial certificate. General match
exhaustiveness, constant execution and cumulative Error composition
remain separate work. See the analyzer page for its exact supported contract.

Dedicated struct construction is implemented in [Stage 40](40-constructors.md).
Type-level read and initialization qualification are implemented in
[Stage 41](41-type-read.md). Physical layouts and constructor placement are covered by Stages 42–45.

## Physical memory planning

The four initial layers are implemented: [type layouts](42-memory-layouts.md),
[baseline reservations and lifetimes](43-memory-storage.md),
[scope reclamation](44-memory-reclamation.md) and
[final-destination construction](45-memory-placement.md).
`MemoryPlanner` consumes current successful ownership validation and publishes an
immutable resource through `Program::memory()`. A numeric cursor model tests the
storage primitive contract; it is not the runtime allocator.

[Stage 46](46-sequence-regions.md) implements the structural contract: `[T]` fields imply growing sequence
storage in an exclusive fixed-capacity backing region, without a `growing`
qualifier or name-based container recognition. See the
[specification](../../MEMORY_ALLOCATION.md#unsized-sequence-fields-implicit-growing-storage).
Grammar/type/ownership integration, global/block byte-capacity configuration and
backing-region planning are implemented. [Stage 47](47-bounded-addresses.md) adds the compiler-owned bounded-address
resource and ordinary owner-attached reservations for async frames.
[Stage 48](48-virtual-memory-model.md) separates virtual slots and page backing.
[Stage 49](49-linked-placement.md) supplies finite linked-storage fallbacks for
replacements and surviving components. [Stage 50](50-type-layout-constants.md) computes target SIZE/ALIGN constants.
Pool internals and unbounded/unproved physical escapes remain separate.
Stage 52 supplies native execution of the memory contract. Stage 53 emits
its bounded memory calls for synchronous scalar programs.
Unspecified legacy memory policies and pool annotations fail explicitly. The planner does
not infer runtime facilities from nominal type names or silently move live values.

## Compile-time constants

[Stage 51](51-constant-evaluation.md) evaluates existing typed constant
expressions after physical layout publication. Parsed literal payloads and saved
SIZE/ALIGN values feed checked scalar operations, declaration dependencies and
cycle detection per concrete generic context. Program::constants() exposes the
immutable results. Const functions, configurable overrides and runtime folding
remain separate work.

## Minimal native runtime

[Stage 52](52-native-runtime.md) implements a standalone C++17/C ABI library:
real virtual reservation and sparse commitment, guarded bounded access,
release/reset/reclamation, lazy task execution, local non-send driving,
configurable polling workers, isolated blocking work and startup scheduler
replacement. It uses caller-supplied frames and ordinary storage primitives.
Source-level async bindings/state-machine emission, OS I/O providers and std
Pool/A remain subsequent work.

## Backend preparation and C++ generation

The compiler targets C++, as stated in the [project roadmap](../../README.md).
Backend work requires validated type/name information and explicit decisions
about ownership transfers, cleanup and supported runtime constructs.

[Stage 53](53-scalar-backend.md) now publishes executable scalar IR in
`Program::backend()` and emits C++17 for synchronous scalar entry points, direct
calls, arithmetic, constants and boolean control flow. It consumes saved source
graphs and validated type/ownership/memory/constant resources, with no earlier
stage reentry. [Stage 56](56-composite-backend.md) adds fixed-size structs/tuples, constructors,
component and linked storage, retain parameters and user cleanup. [Stage 57](57-enum-backend.md)
adds tagged enums, match/let/question control flow and guarded payload finalization.
Sequences/strings, partial descriptors, indirect callables and async callbacks
remain further executable backend work.

## Data contract for every future pass

Each pass must specify its accepted input state, produced resources, mutation
and error-publication behavior, ID ownership, source-origin retention and tests.
That contract should be documented alongside the implementation when it exists.
Proposed future resources should be distinguished from fields actually present
on `Program`.
