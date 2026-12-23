# Compact current ownership, effects and lifetime evidence

> Historical representation and measurements. Normal flow now uses the evolving
> state and saved field proofs in [Stage 80](80-evolving-scope-state.md). Concrete
> path/checkpoint helpers described here survive only as finite test oracles;
> their failed hex measurements are not the current compiler result.

## Stage contract

This implements the approved reduction of ownership facts, using the existing
primitive engine and the normal pipeline. Declaration, origin and type metadata
remain in Program and OwnershipIdentities. A position records its current
initialization, restrictions, bounds, contents and outstanding relationships;
it does not accumulate declared/typed/initialized/transferred/restored events.
Initialized storage already has its registered identity and type. Ended storage
and consumed bindings do not become eligible uninitialized positions.

A temporary acquisition followed by restitution leaves the original position
available and no outstanding acquisition. This does not imply absence of writes,
input requirements, cleanup or construction. Those are different resources.
The constant policy remains provisional and to be challenged.

## Representation

[compact.rs](../../src/ownership/compact.rs) defines:

- CurrentOwnership: current scope-local PathState, slot/label bindings, immutable
  operands, frozen selections/projections/receiver identities, input identities,
  value predicates and currently opened capture descriptors.
- AccessEffects: reduced sets of input regions read or written. Restitution does
  not erase a write. Repeating an identical access adds no duplicate set member.
- OwnershipCheckpoint: directly readable current facts plus AccessEffects, with
  no cumulative TraceStep or Action history.
- EffectWitness: ordered requirement/semantic paths and action evidence, separate
  from current facts. Existing immutable ProofLog prefixes remain shared.
- ProofOperation: the saved instruction, invocation boundary, unwind or exit
  needed at one proof row. Consumers no longer obtain it by scanning history.

FlowState is a working item containing facts, summarized effects and evidence
as separate fields. FlowStep before/after, convergence and suspension/destruction
states are OwnershipCheckpoints. EffectPrefix saves a checkpoint and requirement
path, without an accumulated Action history. FlowExit saves its final checkpoint
and its separate complete witness.

LifetimeEvidence owns indexed FlowStep rows, convergence correspondences and
suspension proofs. Existing proof/action indices and original CFG/source,
invocation and activation identities are preserved. No linear instruction-number
interval replaces branch/loop liveness, coexisting constructions, storage bounds
dependencies, cancellation or cleanup order. Planner and backend consumers read
these saved records without running ownership analysis again.

Each ReturningEffect saves its symbolic postcondition, returned slot and exact
requirement/construction path. The current contract keeps all distinct canonical
outcomes and checked prerequisites, including nonreturning paths and operations
requiring an owned origin. Invocation still applies saved primitives against the
actual caller through the shared engine. It never installs a symbolic callee
snapshot over the caller or interprets a net-zero effect as an unrestricted call.
This representation does not claim that every primitive path can be reduced to
an unordered pre/post set: internal construction and observable operations remain
ordered whenever their removal has not been proved safe.

At a call boundary FlowStep::call_requirements preserves the exact selected
callee path independently of current facts. This is necessary even when several
callee constructions converge to one caller outcome. It is not a cumulative
caller trace or a second execution of the callee. Memory and backend consumers
use ProofOperation directly and keep the ordinary finalization/invocation rules.

## Sharing and mutation

Shared<T> shares immutable compiler metadata. Scope vectors, scope ownership
maps, owner-stack entries, current-fact maps/sets, PositionFacts and child maps
use copy-on-write. A primitive edits its own branch through the existing mutation
accessors. Unchanged subtrees remain shared; successful changes and failed
transactions cannot modify a saved predecessor or sibling. There is no chain of
old PositionFacts inside a current position and no history replay on a read.

OwnershipTree wraps one current PositionFacts. Its cached ancestor availability
is maintained by the existing structural transitions. Initialization, the reserved
construction phase and active/suspended access remain distinct; combining them
would lose restrictions. Restitution targets have one authoritative representation.
Empty interval obligations, stored-child obligations, enum conditions, unknown
extents and fixed storage identities remain intact.

Open capture pins are now a current node-to-Place mapping. OpenCapture adds its
entry; the matching call removes it. Callee entry resets the callee-local map.
Memory planning reads this mapping for live pins and async descriptor identity;
it no longer scans the complete preceding trace. The mapping participates in
canonical current-state comparison. Closing it does not erase the ordered call
witness or its effects.

Sharing concerns Rust compiler records only. Corbo values, runtime addresses,
capacities, ownership rules and storage placement do not change. Analysis budgets
remain unchanged; no branch, result identity or required witness is dropped.

## Verification and measurement

Primitive regressions in
[compact.rs](../../src/ownership/validation_tests/compact.rs) cover acquire/restore
reduction, consumed-source rejection, writes surviving restitution, immutable
snapshots, partial masks, read/bounds/opaque edits, rollback and capture-pin
closure. The source-built
[evidence regression](../../src/ownership/history_tests.rs) verifies immutable
facts, separately shared ordered witnesses and nested call provenance.

The existing scalar-prefix regression continues to require all four callee
construction witnesses even when only two caller outcomes remain. During this
migration it caught their loss when only final exit traces were retained;
call_requirements restores the complete call-boundary evidence. See OWN-010 in
[the issue ledger](../ISSUES.md). Existing source-to-native tests remain required
for enums, partials, cleanup, restitution, sequences, async cancellation and
repeated-site placement. Hand-built tests alone do not establish native support.

## Full hex-client measurement

The normal build command used freshly built debug-profile Corboc on macOS ARM64,
with the complete client, isolated module, hex candidate and Result source matching
Stage 77's hashes byte for byte. The compiler was reaped with wait4; peak RSS and
CPU usage belong to that compiler process, not setup or the other measurement.
No compiler tests ran concurrently. Raw diagnostics and commands, compiler/source
hashes, host and limits are in
[the record](../measurements/78-compact-ownership-hex.json).

| Input | Elapsed | Peak RSS | Result |
| --- | ---: | ---: | --- |
| Full client, build | 28.63 s | 298.05 MiB | Ownership state budget exceeded; no binary |
| Isolated decoder, check | 11.37 s | 103.25 MiB | Memory planning RepeatedEscape(AddressId(1528)) |

For context, Stage 77 recorded 38.20 seconds / 5.98 GiB for the full client and
11.41 seconds / 192.28 MiB for the isolated module. These are individual runs of
byte-identical fixtures, not a controlled paired benchmark; the previous binary
was not rerun here. Do not infer a representative speedup or general complexity
bound. The measured current representation uses substantially less peak memory
on this reproduction, while the independent ownership-state budget remains.

The 4,096-entry worklist limit is unchanged. No state was discarded, result
identity merged, native hex implementation substituted or incomplete proof
published. STD-012 and MEM-006 remain distinct open blockers. The full hex native
regression stays explicitly ignored and the candidate remains outside installed
std. Std migration resumes independently after these measurements.

Validation: the full suite passed 1,191 library, 115 backend, 25 package,
3 runtime and 2 documentation tests (1,336 total), with the full hex native
expectation explicitly ignored for STD-012/MEM-006. The final sharing-identity
assertions also passed a fresh focused run of all four compact primitive tests.
Native evidence is macOS ARM64.

Std migration then resumed with binary byte/bool operations and exposed OWN-011: a
known empty actual input loses its guarding length predicate when the callee's
indexed path is checked. The module and full failed client are preserved outside
installed std; a new normal-driver diagnostic regression passes. Retaining numeric
length guards is further shared data-flow work, not an authorized bounds relaxation
or a native implementation shortcut. See the issue ledger and Stage 64.

The final package rerun passed all 26 active tests, with 2 explicitly ignored
full-native migration expectations (hex and the new binary candidate). Together
with the unchanged full-run library/backend/runtime/doc groups, 1,337 distinct
active tests have passed. The added default guard regression checks a failed
boundary, not successful binary API execution. Scoped Rust formatting, changed
local Markdown links and git diff --check pass.
