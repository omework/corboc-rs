# 88 — Local ownership state without recorded instruction proofs

Status: an explicit ownership-stage endpoint is implemented and source-tested.
It is not the normal-driver cutover. It returns validation counts, not
`OwnershipInfo`, a construction/lifetime proof or a memory plan. Full-hex
measurement and remaining integration limitations are recorded separately.

## Responsibility

Ownership checks active possession, availability, initialization, restitution
and scope finalization. Write authorization belongs to a separate Permission
pass. In particular, changing a scalar's contents need not change its ownership
records. The new endpoint preserves qualifier metadata but does not check whether
`read` authorizes a write. The existing driver retains its current combined checks
until the separate passes and their output boundaries are integrated.

`OwnershipAnalyzer::check_mutations(&Program)` consumes the successful saved
symbol/type/call resources. It uses the same ownership input preparation, lowered
flow, evolving ledger, conditional owner stacks and primitive dispatcher as the
ordinary analyzer. It never invokes a previous compiler stage, invokes `resolve`
as a fallback, or rechecks a user callee's body at a call site.

The direct AST batch consumer is described in [Stage 87](87-ast-ownership-mutations.md).
Its source-NodeId aliases refer to current invocation-local slots and positions.
The whole controller still uses the shared prepared FlowInstruction adapter:
this endpoint does **not** establish that every AST upper-stage marker has been
resolved into OwnershipScopeMutation or that the ordinary driver consumes those
AST batches. Those remain explicit integration work.

## Live state and transactions

`EvolvingScopeState::for_mutations` turns off resource-change recording from
entry onward. Current facts, guarded structural fields, exact predecessor links,
Boolean value predicates and ended/consumed distinctions remain in the same
ledger. Atomic operations retain only touched entries until commit or rollback.
Ordinary instructions save no whole-state snapshots, field-map roots, action
histories or memory-consumer resource columns. Ephemeral primitive actions still
drive required cleanup and settlement; they are discarded rather than published.

The controller's observer and descriptor/resource publisher are bypassed in this
mode. A cleanup request still invokes its ordinary declared interface and
collects its body for later checking. No request is acknowledged as completed
without the corresponding scope/ownership transition.

## Main-first contract application

The level scheduler begins with main. Each body executes against signatures of
its callees and collects their concrete BodyKeys. The whole frontier completes
before the next frontier is checked. Remaining concrete bodies are checked after
the reachable frontiers, so an unused invalid function is not silently accepted.
Each body has private identity tables and an evolving state. Production workers
or parallelism are not introduced.

At a call, the shared entry operation applies actual argument contracts. The
saved return relationship selects either a permitted exact input path or an
independent invocation-local result. Independent alternatives remain possible
under explicit source annotations. A broad `a | b` contract does not acquire both
at runtime and does not correlate either with a Boolean input. A caller access
must be valid for all permitted selections. Existing source storage, predecessors
and obligations are preserved; an assumed fresh result is not published as a
physical construction witness.

Generated enum variant construction uses a finite mapping built from its saved
variant signature. Ordinary user bodies never provide an inferred public
contract. Mutable scalar sequence inputs lose unpromised length facts; existing
ownership/debt links and growth authority are retained. The implementation does
not invent symbolic length/bounds expressions or infer empty backing from a
constructor's body.

Actual body returns are checked directly from current guarded outgoing positions
and predecessor links. Both this endpoint and the ordinary proof verifier use
the same return source-set policy. Input-exit checks require restitution unless
the exact source is carried by the result. No action history or combination of
whole states is scanned to recover those relationships.

Recursive calls use the declared interface without entering the active body.
The endpoint checks each local body; it does not claim to publish the complete
recursive physical/lifetime certificate required by later stages.

## Scope entry and loops

Only a genuine cyclic child-scope spawn may retain its parent's entry condition.
No ordinary instruction or arbitrary basic-block entry saves state. The first
implemented convergence clause compares exact surviving ownership identities,
slots, structural fields, selected stack tops/predecessors, bounds and predicates.
Dead temporary evaluations are not live survivors.

Mixed conditional fields decline this exact clause. They are never reduced to
one choice, expanded into global worlds or discarded. The normal guarded
worklist continues under the existing 4,096-state guard. Failure to close the
equation stops validation; this is not a general factored loop-convergence proof
or an authorization to increase the guard.

## Scalar incoming sequence prefixes

A signature may leave the incoming initialized count unknown before a push.
Scalar incoming items have no contained possessions, restitution links or user
cleanup; their count adds no ownership transition. Explicit inserted cells still
run the shared child finalizer. A state-only check therefore needs no physical
prefix-finalization range for that scalar prefix.

The proof-producing endpoint retains its existing requirement for that range.
Non-scalar incoming contents remain explicitly unsupported here when their
stored ownership obligations cannot be represented. This distinction removes a
physical consumer requirement from state validation; it does not skip user clean,
drop a debt or publish a missing memory witness.

## Explicit remaining boundaries

The endpoint stops instead of entering a callee body or fabricating metadata when
it needs an unimplemented interface mapping. These currently include:

- Joint/contained return sources needing result-component placement mappings.
- Inferred callable interfaces without a declared relationship.
- Awaited async execution needing its saved future/capture return mapping. Future
  creation uses the existing capture primitive; awaiting it must not be replaced
  by an ordinary synchronous signature return without that mapping.
- Immutable constant argument/result modes not represented by the owned entry
  conformance model. The constant policy remains provisional, to be challenged.
- Mutable enum/callable/future poststates and non-scalar sequence content effects.
- Loop relationships beyond the exact scope-entry clause above.

These are implementation limitations, not new language bans. The ordinary driver
continues using its existing analyzer and saved proof outputs. Do not feed the
counts returned here to memory planning, run both validators secretly, or label
this a completed AST-mutation/driver/backend cutover.

## Verification and measurement

Source-driven tests use the shared parser/CST/AST, symbol and type stages before
this endpoint. They cover separate call levels, recursive signature application,
false return declarations, conservative alternatives, unused invalid bodies,
loop reentry/repeated consumption, scalar sequence finalization and the Permission
boundary. Primitive AST-batch tests cover atomic rollback, exact field
acquisition/restitution, scope-entry rollback and rejection of unprepared batches.

`examples/profile_ownership_state.rs FILE STDLIB_DIR state|legacy` runs the same
ordinary frontend prerequisites and stops at ownership. Its external timers
include all preparation and report failures as failures. No memory/backend work
is included. Use unchanged full hex fixtures and the same Rust build profile for
both endpoints; a failed early run is not an ownership speedup measurement.

The final unchanged-fixture pair measured **23.753 s** for the existing
proof-producing endpoint and **2.445 s** for this state-only endpoint. Main takes
2.236 s. All 12 bodies and 31 finalizers completed. The output contracts differ;
this is not a normal-driver or full-pipeline speedup. See [measurement 95](../measurements/95-state-only-ownership-profile.md)
for raw logs, hashes, tests and the two earlier failed runs/fixes.
