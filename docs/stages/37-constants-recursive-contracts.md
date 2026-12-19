# Constants and recursive ownership contracts

## Input and publication

This extends `OwnershipAnalyzer` with three completed layers: immutable constant
operands, cyclic callable-effect contracts, and generated recursive finalization.
It consumes completed type/name resources, saved concrete contexts and indexed
AST components. Lowering runs once per `BodyKey`; subsequent constraint solving
uses the saved primitive graphs, symbols, types and shapes. It invokes no earlier
compiler pass and never rereads a callee AST at a call site.

`Program::ownership()` publishes the resulting immutable `OwnershipInfo` only
after every callable equation and finalizer dependency has been checked.
`EffectTable::contract(key)` exposes `EffectContract`; `finalizer(ty)` exposes
`FinalizationContract`. Both carry a `proved` flag. Provisional hypotheses remain
local to analysis and cannot escape through a partially published certificate.
Existing generation invalidation and transactional failure behavior are retained.

## Constants — provisional policy, to be challenged

**The constant decisions are implemented but remain provisional and explicitly
to be challenged.** This includes permanent read access, the distinction between
constant values and ownership positions, direct static-string assignment
rejection, scalar materialization via `=`, and origin preservation through calls.
Tests describe the current policy; they do not make it irrevocable.

```rust
pub enum ConstantOrigin {
    Symbol(SymbolId),
    SpecializedSymbol { symbol: SymbolId, owner: TypeId },
    TypeLayout(TypeLayoutQuery),
}
pub struct ConstantValue {
    pub origin: ConstantOrigin,
    pub ty: TypeId,
}
pub enum Operand {
    Constant(ConstantValue),
    Owned(Region),
}
```

The origin and type come from existing semantic resolution. Compiler-provided
SIZE/ALIGN use a saved type-layout query rather than a fictitious declaration;
[Stage 50](50-type-layout-constants.md) describes numeric publication. Constant operands
have no label, address, owner stack or restitution link. `AccessOperand` permits
unlimited read accesses without changing ownership state. Writes and retain
requests reject with `ConstantReadOnly`. `Materialize` is the shared primitive
that reads constant data and creates an independent definitive value with a new
address, using the explicit result shape of the materializing effect. Its
`Materialize` action retains the source `ConstantValue` in `Action::constant`,
so later stages need no fictitious source address or reconstructed expression.

`FlowState::constants` stores immutable operands by evaluation slot and binding
depth. This is a value environment, not another mutable obligation table.
Acquisition/relocation of a constant operand forwards its identity without
creating ownership. Scope exits drop aliases, and a carried result preserves the
same origin/type. Invoke binds constant actuals directly to formal slots and
returns the same operand if the body forwards it. A helper receiving an
unannotated argument still cannot mutate a constant actual; operations observe
the forwarded source mode. Retain remains forbidden even with `read`.

Scalar `=` uses `Materialize` followed by the ordinary assignment primitive.
The same acquired-index destination handling applies as for owned scalar
sources. `:=` rejects constants: there is no restitution origin. Runtime `str`
remains noncopyable. A static `str` cannot initialize or replace owned storage
directly, including through `identity(TEXT)`. Scalar expression evaluation may
produce independent results. An explicit constructor can read a constant and
produce an independent value under its existing saved effect program; no new
standard-library string constructor, implicit clone, grammar or annotation is
introduced here.

[Stage 51](51-constant-evaluation.md) now evaluates constant initializers,
dependencies and cycles after layout publication. Ownership analysis neither
executes constant definitions nor pretends their symbols are runtime storage
addresses. SpecializedSymbol preserves a concrete generic owner through calls
and materialization; the common Engine validates its namespace. The constant
policy above remains provisional, to be challenged.

## Recursive callable equations

The dependency graph uses resolved `BodyKey` identities from `Invoke`
instructions. Reachability back to a root identifies direct and indirect cycles.
Every compiled callable receives an equation, including helpers outside cycles,
so mutually dependent effects can propagate through the same mechanism.

`EffectContract` contains:

- Returning outcomes, keyed by canonical ownership state and result slot.
- Prefix requirements, including operations on paths without returning exits.
- Accumulated input reads/writes, recursive membership and proof completion.
- Finite `EffectTrace` witnesses for each outcome and requirement.

The initial contract has no known returning outcome. A recursive call with this
assumption has no returning successor; it does not fabricate a unit result.
Reachable base exits add outcomes. Applying current contracts to the saved graph
propagates new outcomes and checks continuations. Equations are reevaluated until
no ownership outcome, prefix requirement or finalizer mutation fact changes.
This is metadata constraint propagation, without AST reconstruction or bounded
call expansion. Stable equations are then checked with their complete assumed
contracts before publication. Nonreturning cycles are allowed; this pass does
not prove termination.

Return-state equivalence uses the existing complete canonical graph: root and
component origins, exact restitution edges, availability/initialization, owner
stacks, read restrictions, constants, input facts and mutations are retained.
For example, swapping two inputs before a recursive call can add a second
return origin. These remain separate outcomes and are checked independently at
the caller. An invalid caller/callee continuation on either outcome fails the
whole proof. No return obligation is inferred from the signature alone.

Prefixes retain input reads/writes and a finite set of primitive requirement
sites. Requirements are checked even when an invocation or cleanup never
returns. This prevents a read-only caller from bypassing a mutation merely
because a recursive cycle has no base case. Repeated visits to an unchanged
requirement set do not require deeper witnesses.

## Applying a contract

`EffectTrace` contains located primitive instructions, explicit scope exit steps,
and calls with an already resolved finite callee witness. Those nested witnesses
reference previously discovered outcomes and are acyclic. They are evidence for
a semantic outcome, rather than a recursion-depth limit.

At invocation, formal slots are connected to the actual acquired arguments.
`FlowRunner::replay` reapplies the witness through the same transactional engine,
boundary resolver and cleanup dispatcher used for normal flow. It never installs
a symbolic callee snapshot into caller state. Actual contained loans and inherited
read restrictions therefore survive instantiation. Return values retain their
exact effective predecessor; ending argument receipts are settled normally.
Read/materialization restrictions on constant actuals are also enforced here.

Witness replay conservatively includes discovered boolean alternatives rather
than using a symbolic witness to prove a new caller-specific boolean predicate.
Enum restrictions needed for payload safety remain explicit instructions;
impossible actual alternatives are discarded. This may lose precision, while
preserving all discovered ownership effects. Ordinary graph execution still
uses its saved boolean facts. No skipped branch is accepted as harmless.

Flow state carries its current trace for contract construction; traces and action
histories are excluded from canonical ownership equivalence. Symbolic snapshot
IDs are analysis-local, while replay allocates fresh IDs and reuses actual
relationships. Missing compiled contracts for a manually supplied recursive
effect table reject instead of recursively entering bodies forever.

## Recursive finalization equations

Each concrete semantic shape supplies a finite `FinalizationContract`:

```rust
pub struct FinalizationContract {
    pub ty: TypeId,
    pub shape: ValueShape,
    pub children: BTreeMap<Component, TypeId>,
    pub cleanup: Option<BodyKey>,
    pub mutates: bool,
    pub proved: bool,
}
```

A type may refer to itself or another type through `children`. The equations
reuse the existing finite schemas with explicit opaque recursive boundaries.
Clean bodies use the callable contract solver. Mutation requirements propagate
from clean contracts through contained-type dependencies to a fixed point.
Every generated type equation is discharged by finalizing a symbolic instance
through the shared engine, checking its cleanup and all child dependencies.
No new destruction or restitution rules are introduced.

For a sum with an unknown active alternative, the same transactional boundary
explorer chooses each possible tag and applies RestrictAlternatives before child
callbacks. Guarded actions retain their tag conditions. Temporary whole sums
restore without selecting or cleaning their contents. [Stage 57](57-enum-backend.md)
executes these finite effects and passes validated incoming cleanup dispositions
through native calls; opaque recursive callback emission remains explicit further
backend work.

The common finalizer first handles temporary possession by restoring it; an
opaque temporary needs no definitive-finalization contract. A known definitive
node runs clean, rereads the resulting mirror, finalizes its children and releases
its storage. At an unexpanded opaque child, `FinalizeRecursive` records invocation
of its generated contract over the actual runtime structure. The action includes
the type and exact ownership position. It replaces that node's ordinary
clean/children/destroy sequence, preventing duplicate scheduling. A mutating
contract cannot run through an inherited `read` region.

An opaque node with concrete mirrored children or debts is reified by expanding
one schema layer while preserving those children. The ordinary finalizer then
executes clean-before-children on this mirror. Concrete restitution targets are
never replaced by a type-only contract or hidden in another obligation table.
Missing recursive/intrinsic contracts reject atomically. The backend must later
execute the recorded finalization actions over actual runtime storage; this
frontend pass does not supply a C++ emitter or prove termination.

## Limits and failure behavior

The existing 4096 reachable-state/effect-compilation limit remains. Schema
generation and each callable's combined return/prefix contract also have an
explicit 4096-fact limit. Failure to converge within resource bounds rejects
publication; it is never evidence that a truncated recursive execution is safe.
Recursive programs generating indefinitely many distinguishable ownership
outcomes can therefore be rejected conservatively. Async validation is implemented in [Stage 39](39-async-validation.md). Runtime
lock/smart-pointer effects and explicit trusted unsafe effects still require
their own saved contracts. Thread creation belongs to the std contract requiring
`send` captures initialized with `retain`; its runtime API remains future
work. Parameter qualifiers and send marker validation are implemented in
[Stage 38](38-parameter-qualifiers-send.md). Branch/join annotations are removed
from the grammar and AST, as described in [Stage 35](35-ownership-analysis.md).

## Tests

- [Constant primitive tests](../../src/ownership/validation_tests/constants.rs):
  owner-free repeated reads, mutation rejection/rollback, independent explicit
  materializations, invalid symbols, recorded scalar index destinations, and
  forgetting stale boolean facts when a constant has not been evaluated.
- [Finalizer primitive tests](../../src/ownership/validation_tests/finalizers.rs):
  missing-contract rollback, exactly one recursive action, ordinary temporary
  restoration, reification of actual loans and inherited read restrictions.
- [Flow tests](../../src/ownership/validation_tests.rs): contract replay preserves
  actual nested loans rather than substituting a debt-free symbolic snapshot.
- [Integration tests](../../src/ownership/integration_tests.rs): constant forwarding,
  scalar materialization, static-string/mutation/retain rejection, direct and
  indirect recursion, multiple return origins, invalid continuations,
  nonreturning read requirements, recursive schemas, mutually recursive types,
  enum payloads, clean callbacks, recursive clean calls and invalid clean effects.

Some fixtures assemble existing parsed AST components because full-file constant
references and some `self` forms have preexisting grammar ambiguities, and combined
parser alternatives can become expensive. Symbol/type resolution and ownership
analysis still run on the resulting indexed AST; the ownership implementation
does not reconstruct or modify any earlier representation.

## Exact prefix coverage

A complete returning witness already checks each exact execution prefix that it
contains. EffectContract therefore avoids separately replaying those prefixes,
including a prefix ending inside a nested Call witness. Matching preserves the
instruction order, branch constraints, invocation identities and nested trace;
matching a set of similar operations is insufficient. Prefixes not covered by a
return remain required, including divergent and recursive computations. Input
read/write facts are accumulated before witness pruning.

This prevents repeated nested prefix replay from multiplying the same validation
work through std clock/timer calls. It does not impose a recursion-depth cutoff
or replace common transition checks with a callee state snapshot. The ownership
integration test completed_contract_witnesses_cover_exact_nested_prefixes_without_losing_effects
checks a terminating helper chain and rejection of a read violation on a
non-returning path. The whole constant model remains provisional.
