# 34 — Reachable ownership paths

Implementation: [ownership/flow.rs](../../src/ownership/flow.rs) and
[canonical.rs](../../src/ownership/canonical.rs).

Input is a `FlowGraph` of ownership primitives, an initial `FlowState`, the
existing symbol/type tables and the shared identity allocator. The runner does
not inspect syntax or invoke any earlier compiler pass. AST-to-graph lowering
is a separate producer of this representation.

## Graph and data model

`FlowGraph` contains an entry `BlockId` and indexed `FlowBlock`s. Instructions
retain the originating `NodeId`. `FlowInstruction` describes binding/rebinding,
access, scalar content writes, finalization, saved selection, scope entry and
scope exit; execution translates them into the common engine and boundary APIs.
`ValueInit` explicitly distinguishes fresh values, scalar copies, acquisitions
under an existing parameter contract, and composition of existing possessions.
Arguments and returns use acquisition initialization even for scalar types.

`SlotId` is a graph-local register/binding position, not an ownership identity.
Each executed Bind allocates a fresh `LabelId`. Rebinding explicitly ends the
previous possession first. This distinguishes repeated allocation/binding events
without losing graph-level references. Scope exit removes expired slot bindings.

`Place { slot, path }` resolves through the path's current slot bindings and
saved selection events. Each runtime selection event receives a fresh ID from
the shared allocator; a saved projection never reevaluates its AST expression.

Terminators route states through Jump, Branch, Choice, Exit or Halt. Edges state
how many existing scopes end and optionally carry a value. Break/continue/return
lowering supplies these destinations and unwind counts; they do not introduce
different ownership validators. Every ending scope uses `Engine::exit_scope`.

## Worklist and joins

`FlowRunner::run` processes reachable `(block, instruction index, ownership state)` triples. Unknown
conditions enqueue both successors. Only a proven True/False control-flow fact
selects a single successor; an unexplored path is never presumed unreachable.
Choice routes every supplied alternative. Halt has no normal successor.

Different incoming states remain distinct at a join. An operation is checked on
every reachable state; one invalid incoming state fails the entire run. Aliases
and returned restitution destinations remain correlated rather than being
unioned into a falsely available value.

The runner returns `FlowResult` with reachable exits, before/after state snapshots
and located action traces. Edge finalization actions are retained per edge.
Reading these records performs no analysis. A failed run publishes no result and
rolls identity allocation back to its checkpoint. The supplied seed is owned by
the runner, so callers can retain an independent seed without partial mutation.

## Loop convergence

The worklist deduplicates alpha-equivalent live ownership graphs at a program
point. Canonicalization assigns local ranks to fresh labels, addresses, owners
and saved selections while preserving:

- Resolved binding origins, semantic types and active semantic scopes.
- Effective stacks, owner order and active/suspended relationships.
- Complete mirrors, availability and inherited restriction data.
- Address aliases, transfer edges and exact restitution targets.
- Input storage origins and accumulated input mutation facts.

Transient allocation counters and unreachable empty/consumed storage records are
not live ownership facts. Fresh loop-local allocations that are finalized before
the back edge therefore converge without conflating simultaneously live values.
Two live instances receive distinct canonical ranks. A second iteration whose
input became unavailable produces a different state and is checked normally.

Exact exploration can require too many abstract states. `max_states` defaults to
4096. Exceeding it returns an explicit ImplementationGap and no proof; it does
not validate only the first iteration, truncate reachable alternatives, or assume
convergence. This is a conservative resource bound, not a language restriction.

## Mutation effects

`Action` additionally records the selected region address. The runner maps Mutate
actions back to initial input storage origins through existing identity metadata,
including components moved into aggregates. `FlowState::writes` is a finite set
of `InputRegion { parameter, path }` facts. Dynamic selections conservatively
report their containing input region. Facts participate in state convergence;
action history itself does not grow the abstract state on every back edge.

These records supply callable effect construction. No function is treated as
read-only merely because its effects are not known.

## Tests and integration boundary

The flow tests in
[validation_tests.rs](../../src/ownership/validation_tests.rs) cover joins with
one invalid path, proven unreachable branches, correlated returned origins,
second-iteration violations, repeated fresh allocations, edge unwinding,
invalid accesses in non-exiting scopes, mutation-fact convergence and explicit
resource-limit failure.

```sh
cargo test ownership::validation_tests::flow
```

Typed AST lowering, reusable callable summaries, generic body contexts and
Program publication/invalidation are the next integration layer. The primitive
flow engine does not claim that those producers already cover every language
construct.

## Integrated execution

Instructions now also include typed invocation, aggregate unpacking, partial-view
initialization and explicit possession finishing. A callee's saved graph can fork
at an invocation instruction; each returned state resumes at the next instruction.
Enum tag tests refine alternative domains before accessing payloads. Boolean
content facts are indexed by storage address and propagate through copies, writes
and calls. Both domains participate in canonical equivalence.
`TestEqual` preserves a source place and immutable typed operand identity for
scalar patterns. The runner explores both successors; later emission reads saved
numeric/character payloads rather than reconstructing a runtime predicate from
syntax. See [Stage 57](57-enum-backend.md).

`FlowState::history` retains one path's ordered actions. History is excluded from
convergence: repeating equivalent live state does not create a new state merely
because another iteration ran. Nested calls return their selected path history;
cleanup histories from mutually exclusive outcomes are never concatenated as if
they ran in one execution. The explicit worklist bounds apply to program points
and cleanup outcome exploration.

Declaration lowering now emits Reserve followed by Assign. The graph saves the
explicit operator effect, while the engine validates the destination's actual
initialization/accessibility state. Existing Bind/Move/Acquire remain available
for internal construction and callable contracts; they are not implicit source
assignment operators. Initialization state participates in canonicalization.

## Contract constraints and replay

[Stage 37](37-constants-recursive-contracts.md) records finite primitive witnesses
in `FlowState::trace` and reachable requirements in `FlowResult::prefixes`.
Neither traces nor action histories participate in live-graph equivalence.
The contract solver propagates returning states and prefix requirements through
saved effect equations; nonreturning paths still validate their operations.
Replay uses the same engine on actual caller state and preserves nested loans,
read restrictions and constant origins. `FlowState::constants` contains immutable
operands and their binding depth, outside the mutable ownership maps.

Replay now saves an explicit FlowStep for each invocation outcome, with its
before/after state and existing ordered actions, matching ordinary traversal.
FlowStep.calls retains the lexical invocation path as NodeIds. It distinguishes
uses of the same helper without representing runtime allocation instances or
changing ownership transitions. [Stage 49](49-linked-placement.md) consumes these
saved origins for caller-supplied storage; it never requests another flow run.
Cleanup observations are also retained when replay crosses an Exit, including
callbacks invoked during retained-input destruction.

## Executable scalar and boundary facts

Compute saves typed scalar operands and an operator while using common read and
Create operations for ownership. Its result has independent storage; input
restrictions and restitution links stay on their original positions. Compiler
control state can use this vocabulary without inventing AST expressions.
`TraceStep::Unwind` retains the source block of an implicit scope exit across
contract replay, so later memory planning uses original coordinates. See
[Stage 62](62-backend-execution-gaps.md) for executable integer range composition
and its primitive/source/native coverage.
