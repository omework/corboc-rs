# 81 — Callable state functions and independent body validation

**Status: initial ownership-only contracts integrated.** The user selected the
simplest contracts first. Generalized symbolic length/bounds expressions are
deferred. More complicated bodies retain the existing complete primitive
analysis; this stage does not claim that every nested graph walk is removed.

## Sequential production analysis

The user requested reverting parallelism in `OwnershipAnalyzer` after the paired
worker profile. The production analyzer again uses sequential dependency-first
components and one identity arena. `resolve()` directly runs the ordinary body
checker; there is no production worker dispatch, worker-count API or
`CORBO_OWNERSHIP_WORKERS` configuration. Acyclic components validate once; cyclic
and cleanup components retain their existing fixed-point solver, budgets and
finalizer discharge. Return, construction, call, cleanup, convergence and
cancellation evidence still use the same successful evolving proofs.

The earlier production worker experiment and its
[paired full hex measurement](../measurements/88-parallel-ownership-profile.md)
remain historical evidence, not the current execution path. The separate strict
main-first draft retains its approved isolated worker infrastructure, but is not
called by `OwnershipAnalyzer`. Reverting the production workers does not complete
or select that draft. See [Stage 82](82-callable-levels.md).

**Scheduling correction:** the user subsequently specified main-first levels,
with collected callees checked only after the parent level finishes. This
supersedes the dependency-first description below. Stage 81 remains the interim
production implementation, not the approved final order. The strict level draft,
deferred proof dependencies and contract-coverage blocker are documented in
[Stage 82](82-callable-levels.md).

## Boundary and supported mappings

A concrete callable has a mapping from formal parameter positions to output
ownership states. Resolved types and qualifiers come from preceding stages. This
initial implementation supported empty bodies and directly returning one whole
parameter, including methods and concrete generic instances with those forms:


```corbo
fn observe(value: read Data) {}
fn consume(value: retain Data) {}
fn identity(value: Data) Data { return value; }
```

The mapping records Restituted, Retained or CarriedByResult for each input.
Retained means **no restitution**, not an optional restitution. CarriedByResult
transports the input's existing possession and exact outstanding obligations; it
never converts a temporary into a definitive possession. Other parameters still
settle according to their contracts. Constants remain value operands without
fabricated ownership addresses. Read restrictions and existing narrowed bounds
are transported through the normal primitives.

The subsequent fresh-entry extension in [Stage 82](82-callable-levels.md) also
supports finite construction mappings: newly reserved/initialized entries,
scalar/tuple results and constructors/variants with carried payload obligations.
No symbolic count arithmetic is introduced. Async bodies, capture descriptors,
branching result choices, general mutation and calls still do not qualify. Nested cleanup
callbacks still execute through the common finalizer and their own validated
application machinery. A rejected or unsupported earlier stage still stops the
shared pipeline; absence of this optional simple mapping does not bypass a check.

## Separate candidate, body validation and call application

After typed primitive lowering, before any body checks, construct each simple
candidate from the saved primitive graph. It contains input metadata, output
mapping and a restricted source-coordinate recipe. It contains no FlowGraph.

The existing shared engine validates each local body. Only a successful complete
returning proof can pair privately with a candidate as ValidatedStateFunction:

```rust
struct SimpleStateFunction {
    key: BodyKey,
    inputs: Vec<EffectParameter>,
    parameters: Vec<ParameterExit>,
    return_type: TypeId,
    result_parameter: Option<usize>,
    created_result: Option<SlotId>,
    entries: Vec<StateEntry>,
    // Restricted original-coordinate boundary/construction transitions.
}
struct ValidatedStateFunction {
    function: Arc<SimpleStateFunction>,
    proof: Arc<GuardedBodyProof>,
}
```

At a qualified call, the runner binds actual arguments through the existing call
entry operation, then applies the state function without entering the callee CFG
worklist. A restricted recipe preserves original boundary operations: empty scope
settlement, returned-input acquisition, or the Stage 82 construction transitions. No
arbitrary instruction, branch, computation or call can be inserted into that
recipe. Ordinary return carrying, scope settlement, cleanup and restitution use
the common engine and the same finish_call_return helper as full graph execution.
Thus no prototype state overwrites the caller and no instruction snapshot is
introduced. The existing per-body work guard still applies.

A GuardedCallResource keeps the shared ValidatedStateFunction, actual call-entry
and return event indices, activation, source and invocation path. Its local body
proof is retained once through Arc. The actual boundary operations also publish
their ordinary original-coordinate action/resource witnesses. Memory planning,
coverage and executable lowering consume these saved resources unchanged. No
callee getter invokes an earlier compiler pass. A retained wrapper's contained
loans and actual cleanup callbacks remain represented and checked.

Candidate construction and local conformance are ownership-stage operations
after completed type analysis; they do not rerun type resolution. Publication
still requires every finalizer and recursive fixed point to discharge. A candidate
alone is not a successful contract. Failed local checks publish no OwnershipInfo.

## Dependency scheduling

contract_schedule.rs computes dependency-first strongly connected components from
saved concrete BodyKeys and primitive Invoke edges. Cleanup dependencies are
conservative: every callable depends on registered clean implementations because
scope settlement can invoke them implicitly. This can combine otherwise
independent cleanup functions, but never omits a callback dependency. The graph
algorithm is iterative and does not recurse on the native stack with call depth.

Acyclic singleton bodies are checked once after their dependencies. Cyclic
components repeat their existing complete interface/effect equations until they
settle. The 4,096 convergence guard remains per solving component. Immutable model
generations are monotonic across components, preserving strictly earlier equation
hypotheses. No recursion-depth cutoff, missing outcome or access-only fixed point
is introduced. Unchanged successful proofs are reused for Program publication.

EffectContract::body_validations counts independent entry checks. It is not a
count of nested graph walks for bodies outside initial contract coverage.
Independent ready bodies could later be checked in parallel; this implementation
does not share the mutable identity allocator across workers or implement parallel
body checks.

## Deferred representation

A fixed unknown prototype length is not an expression for input.length + 1.
Likewise, an input view's nonzero bound cannot be overwritten by a prototype
starting at zero. Symbolic input-dependent length/bounds expressions were
proposed, then deferred by the user's decision to begin with simple contracts.
Do not introduce them implicitly, erase actual facts, or widen bounds to extend
coverage. Unchanged bounds in direct forwarding need no new expression: existing
move/carry/restitution primitives transport the actual facts themselves.

The general target remains a validated boundary mapping plus shared body proof
and exact invocation substitution, without traversing arbitrary called bodies.
Current limited coverage and full graph application are explicit, not completion
of that broader target. There is no universal constant-time performance claim.

## Verification and measurement

Two scheduler tests cover diamond dependencies, mutually recursive components
and a 4,096-callable acyclic chain without native-stack recursion. Normal source
regressions verify single acyclic entry checks, recursive component isolation,
shared proof identity, conditional origins, constant returns, unchanged narrowed
bounds, contained restitution and rejection of read/consumption/constant misuse.
A CLI timing regression proves that a direct identity call produces one
ownership.apply_state_function observation and **zero ownership.call_graph
observations**, while a body outside coverage retains the latter. Native tests
execute retained cleanup, forwarding, exact restitution and constant returns
through the normal grammar-to-binary pipeline.

The ownership primitive/source suite passes; complete current verification and
unchanged-fixture timing results are recorded below after the serial run. The
optional timers distinguish ownership.apply_state_function from
ownership.call_graph. No fixture or analysis guard is changed for measurement.
