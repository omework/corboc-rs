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
[OWNERSHIP.md](../../OWNERSHIP.md), [RULES.md](../../RULES.md),
[RULES_IMPLICATIONS.md](../../RULES_IMPLICATIONS.md) and
[ERROR_HANDLING.md](../../ERROR_HANDLING.md).

Checks must account for exclusive ownership, transfers, initialization,
restitution, `retain`, `read`, partial transfers, destruction and control-flow
paths. `retain` means no restitution; partial contracts prohibit it.
The language model does not use the removed reference/`mut` permission model.

The AST and typed body contexts preserve these constructs and CST origins.
There is no implemented move-state analysis, flow graph, ownership proof,
destruction schedule, match exhaustiveness/reachability, constant execution or
cumulative Error-composition analysis yet. Name resolution alone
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
