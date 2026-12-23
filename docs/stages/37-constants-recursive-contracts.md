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

`SlotValue::Constant` stores immutable operands in the evolving callable/lexical
slot namespace. This is a value environment, not another mutable obligation table.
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

[Stage 81](81-callable-state-functions.md) orders dependency components before
their callers. Acyclic independent entries are checked once; only cyclic
components repeat. Implicit clean dependencies participate conservatively.
Model generations remain monotonic and fixed-point/finalizer discharge stays
mandatory. Initial empty-body/direct-forwarding contracts pair a separate local
proof with an ownership mapping; their calls use common boundary primitives
without walking the called CFG. Other callable effects retain complete graph
application. Symbolic input-dependent length/bounds expressions are deferred. The
user subsequently specified main-first levels instead of dependency-first checking.
The strict level draft and the remaining contract-coverage blocker are described
in [Stage 82](82-callable-levels.md); Stage 81 is the interim production boundary.

`EffectContract` saves its full GuardedBodyProof, summarized read/write
requirements, recursive membership, immutable model dependencies and a discharged
ContractFixedPoint certificate. It contains no production canonical-state keys or
complete returning-case/trace lists. Those old representations are test-only
finite oracles. [Stage 80](80-evolving-scope-state.md) specifies the normal model.

Entry resources preserve input storage/shadow identities and formal disposition
fields for existing contained possessions. The primitive runner binds actual
arguments, applies the saved model graph to the same evolving state and preserves
its current read restrictions and restitution relationships. A recursive edge
uses a prior immutable equation hypothesis; bottom has no returning successor.
It checks acquisitions and prefixes without fabricating cleanup or a unit return.

The least fixed point includes complete returning-field relationships and prefix
requirements, not only read/write unions or result types. It compares both
simulation directions with consistent formal input predicates and jointly bound
internal variables. Independent resource factors are projected using the common
Boolean solver. Output origins, storage identity, exact predecessor links,
initialization, read, bounds, structural memberships and value predicates remain
correlated. Distinct live identities never merge physically. Nonreturning cycles
still check every reachable input requirement.

Each closed equation saves its field keys, factors, variable bindings and
projection obligations. The original source/primitive witnesses remain attached
through the immutable model DAG. Arbitrary recursion depth is justified by the
closed equation, not by the number of generations used to find it. Missing or
incomplete models reject publication. Program consumers read saved resources;
they neither reconstruct current ownership environments nor run ownership again.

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

For a sum with an unknown active alternative, the same evolving primitive
cursors apply the tag guards before child callbacks, without complete-state
case enumeration. Guarded actions retain their tag conditions. Temporary whole sums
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
generation and callable equation convergence also retain explicit resource
limits. Failure to converge within resource bounds rejects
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

## Historical prefix coverage

The old concrete witness-prefix oracle remains in test-only code. Scalar prefix
coverage is still a saved successful proof resource; normal guarded execution
preserves the full primitive graph and field witnesses without enumerating
complete traces or keeping instruction ownership checkpoints.
