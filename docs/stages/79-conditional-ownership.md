# Conditional ownership facts and shared acquisitions

> Historical representation and measurements. Normal flow now uses the evolving
> state and saved field proofs in [Stage 80](80-evolving-scope-state.md). Concrete
> path/checkpoint helpers described here survive only as finite test oracles;
> their failed hex measurements are not the current compiler result.

## Contract

`CanBe<T>` records exact conditional facts in the ordinary ownership stage. It
reduces equal arms and shares immutable graph nodes. It does **not** reduce
`CanBe(Available, Transferred)` to `Transferred`, and it never independently unions
ownership origins. The constant policy remains provisional, to be challenged.

This changes compiler proof storage, not Corbo values, references, addresses,
assignment contracts, layouts or runtime APIs. The ordinary driver pipeline and
primitive engine remain responsible for validation. No memory/backend promise is
inferred from a mixed availability cache.

## Representation

[can_be.rs](../../src/ownership/can_be.rs) implements a reduced ordered decision
graph with known, choice and unreachable nodes. `ChoiceDomain` gives all columns
of a joined state the same compiler-only decision variables. Non-power-of-two
input counts have unreachable arms; three inputs cannot produce a fourth outcome.
`map`, correlated `zip`, condition selection and universal queries retain those
variables. Combining unrelated domains is rejected. Choice IDs are not storage,
owner, source-node or runtime identities.

[conditional.rs](../../src/ownership/conditional.rs) saves:

```text
ConditionalStates
  domain                         shared decision variables and reachable cases
  scopes / labels / owner stacks conditional scope-local facts
  positions[Place]                availability, initialization, position, bounds,
                                 stored-read restriction and acquisition index
  acquisitions[index]            conditional holder + exact predecessor target
  effects / evidence             separate conditional effects and witnesses
```

A position's acquisition index selects one conditional restitution record.
Availability is derived from the exact active owner, masks and outstanding links;
it is a saved query cache, never an independent mutable ownership rule. Missing
or consumed positions are unavailable, not eligible uninitialized destinations.
Owner IDs, activation IDs, paths, bounds and targets are retained without physical
result-buffer merging or a synthetic owner.

For `x = choose(g, a, b)` and `y = choose(h, c, d)`, the four outcomes can have:

```text
x.predecessor = G ? a : b      (three graph nodes)
y.predecessor = H ? c : d      (three graph nodes)
x.available = Known(Available)
a.available = G ? Transferred : Available
```

Both target columns use the same domain. All four `(a,c)`, `(a,d)`, `(b,c)`, `(b,d)`
combinations remain reachable. A correlated query never invents `(a,a)` or loses
which origin must be restored. Ending x restores the selected a/b; both become
available when nothing else restricts them. The y choice and its obligation remain.
Writes/read requirements and construction/cleanup witnesses do not disappear when
an outstanding acquisition ends.

## Shared transitions and proof publication

The current interpreter lifts the existing transition kernel **pointwise** over
reachable conditional cases. It does not duplicate the ownership rules. Each
case view shares immutable copy-on-write metadata; the kernel edits only its own
branch. Failure rolls back fresh identities and publishes no result. Restricting
a domain preserves its existing decision IDs and correlations.

Normal flow groups adjacent work items at the same CFG coordinate. Contract replay
also factors multiple current states before a primitive. `LifetimeEvidence` saves
`ConditionalFlowProof` records alongside indexed concrete rows, convergence maps,
source coordinates, invocation contexts and suspension/destruction proofs. Graph
coordinates and contract-replay ordinals remain explicitly distinct. Cleanup
exploration uses the ordinary FlowRunner transaction machinery; the standalone
conditional primitive adapter explicitly rejects a cleanup context it cannot
explore. Speculative cancellation observations stay separate from normal flow.

Scope columns are authoritative for a conditional packet: no opaque
`CanBe<PathState>` preserves another whole scope-map alternative for each
combination. The ownership interpreter materializes one selected kernel view as
needed from the shared columns, retaining owner entries/trees, empty overlays,
activation IDs and the saved next-activation counter. Other saved fact resources
use their immutable COW representation. Concrete before/after rows remain the
planner/backend compatibility format; those consumers read saved proof resources
and never rerun ownership. Conditional summaries do not replace required
construction, return or cleanup evidence.

This first integration still enumerates reachable cases for transitions and
canonical convergence. The unchanged 4,096-entry guard counts **all canonical
case visits**, not factored packets. It therefore does not eliminate the
combinatorial work/state-budget limitation. A future transition interpreter that
operates directly on fact dependencies would need separate implementation and
verification; it must not claim several cases cost one by hiding this count.

## Predicate correlation

Source branches save the common `RestrictBoolean` metadata primitive. Without it,
a returning call witness can lose the condition connecting its selected origin
to the caller's flag. During replay, contradictory predicates eliminate only
proved-unreachable arms. Backend execution still uses the original source CFG.

Scalar boolean copies have distinct storage, with saved equality of their current
values in `BooleanSnapshots`. Copy/Write actions carry their actual source address;
the value observer runs once at the primitive boundary. A write detaches the
changed value, direct primitive destruction removes its member, and surviving
snapshots keep their value equality. Scope-exit caches can retain dead members;
canonicalization ignores nonlive entries (OWN-014). Unknown/native effects invalidate predicates conservatively.
Completed call histories are not executed again to recover value facts: callers
receive the saved final facts. Canonicalization uses live address correspondences,
not raw allocation IDs or dead snapshot members.

This is boolean equality/branch evidence, not a new scalar acquisition rule, source
reference or general numeric analysis. OWN-011's length-comparison problem remains
separate. With an unchanged false flag, a recursive call cannot reach a true-only
base return. Both that nonreturning case and a changed-flag two-origin recursion
are retained in regressions; no recursive-depth cutoff was added.

## Outcome precision does not reduce required storage

A known boolean can eliminate one possible returned binding from an invocation.
It does not specialize the generic callee's executable ABI or remove a value
constructed before that branch. Existing async reservation machinery still
supplies both slots for two co-live return candidates, even when only one can
be selected at this call. Reservation is not initialization or an active owner.
Two prior tests counted reachable outputs as though they counted supplied slots;
those assertions are now separated. Both original known-false cases remain,
unknown-flag variants still require both outcomes, and every variant checks both
distinct supplied reservations. Native nested-await checks cover true, false and
factory-forwarded descriptors without relocating their results.

## Ordered evidence sharing

Replay reuses existing immutable ProofLog prefix nodes for its ordered requirement
witnesses while still executing each required primitive and saving every resulting
action. Nested call bodies, source identities and indexed rows are retained.
Reflexive EffectTrace/EffectWitness equality may recognize identical shared tails;
generic ProofLog equality keeps its previous element semantics (including NaN).
This avoids reconstructing an identical witness prefix; it does not replace actual
caller state with a symbolic callee postcondition.

## Verification

- Decision-graph tests cover independent/correlated choices, equal-arm reduction,
  three-case reachability and foreign-domain rejection.
- Primitive tests compare exact case views, four target pairs, restitution of one
  holder without disturbing another, unconditional rejection, condition-proved
  access, retained effects, immutable predecessors and allocator rollback.
- Source-built ownership tests cover shared targets, guarded sibling access,
  changed-flag rejection, completed-call facts and recursive reachability.
- The normal package driver checks, emits C++, builds and runs a source program
  for all four independent runtime flag combinations. It mutates both selected
  holders and verifies the exact restituted sources through a weighted result.
- Existing cleanup, partial/bounds, recursive contract, async cancellation, sequence
  and four-callee-construction/two-caller-outcome regressions remain required.

The larger guarded native verification fixture is preserved at
[expanded-guards.crb](../reproducers/ownership-canbe/expanded-guards.crb). Its analysis
was interrupted during development after several minutes, not accepted or claimed
fixed. The active native test uses the same four ownership combinations with a
checksum asserted by the Rust harness, avoiding extra numeric validation branches.
See OWN-013 in [the issue ledger](../ISSUES.md).

The final `cargo test` run passed 1,205 library, 115 backend, 27 package,
3 runtime and 2 documentation tests: **1,352 active tests**, with the two existing
full-native std expectations explicitly ignored (STD-012/MEM-006 and OWN-011).
The final shared-column form also passed the focused 273-test ownership run.
Scoped Rust formatting, changed local documentation links and diff whitespace
checks pass. Native execution was verified on macOS ARM64; this is not a claim
of other-platform execution. No guard increase, dropped proof or native hex
substitute is permitted.

## Unchanged hex-client measurement

The freshly built debug executable is measured serially with the saved Stage 78
executable on the same host. Both use the complete client, isolated module, hex
candidate and Result source whose hashes match Stages 77–78. No compiler tests
run during measurement. Each compiler process is reaped with wait4 for its own
peak RSS and CPU use. This is one observation per binary/input, not a
representative speedup or complexity claim. The new compiler also preserves
boolean predicates omitted by the old one; this is not a storage-only A/B test.


[The measurement record](../measurements/79-canbe-ownership-hex.json) contains
commands, diagnostics, per-process rusage, fixture/compiler/source hashes, serial
run order and verification counts.

| Compiler | Input | Elapsed | Peak RSS | Result |
| --- | --- | ---: | ---: | --- |
| CanBe | Full client, build | 28.57 s | 356.70 MiB | Ownership budget exceeded; no binary |
| Saved Stage 78 | Full client, build | 27.43 s | 298.00 MiB | Ownership budget exceeded; no binary |
| CanBe | Isolated decoder, check | 11.42 s | 103.23 MiB | Memory planning RepeatedEscape(AddressId(1528)) |
| Saved Stage 78 | Isolated decoder, check | 11.09 s | 100.84 MiB | Same placement diagnostic |

This observation shows **no hex performance gain**: full-client time was about
4.2% higher and peak RSS about 19.7% higher. Do not treat one run as a statistical
speed-regression estimate or attribute every difference to one structure. The
shared representation and new predicate evidence coexist with indexed concrete
rows and pointwise transitions, so sharing facts alone has not removed case
expansion. STD-012 remains open; a dependency-aware conditional transition
interpreter and more compact proof consumption are further work, not implemented
by this batch. The isolated placement proof remains the separate MEM-006 blocker.
No state-limit increase, incomplete success or missing-proof acceptance was used.
