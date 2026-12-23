# 85 — Local ownership tracking and conditional owner stacks

## Objective and current state

Ownership validation tracks the callable's variables in one evolving local state.
Each primitive checks and updates the affected bindings, position facts and
conditional owner stacks. Branches share predicate identities; no combinations
of complete states are enumerated. The production callable schedule remains
sequential and dependency-first. This change does not claim the unfinished
main-first contract-only scheduler or production body parallelism.

The former publication path eagerly saved derived `active`, `available`, `read`,
initialization and predecessor columns. Scope changes refreshed all known
positions, slots and operands. On the unchanged full hex fixture, that recorder
took 60.592 seconds inside 80.279 seconds of ownership analysis (measurement 89).
It duplicated information already represented by current facts and owner stacks.

The production recorder now saves committed local field changes and immutable
identity/provenance indexes. The existing column interface is a typed read view,
not another versioned representation of derived state.

## Working representation

The existing `EvolvingScopeState` remains the single authority. Its scope ledgers
contain maps of encountered bindings, slots, position fields and structural
fields. Owner origins and value predicates retain their existing identities.

```rust
// Shape of the existing representation; abbreviated types for illustration.
bindings: HashMap<LabelId, ConditionalFact<EncounteredBinding>>
positions: HashMap<OwnershipPosition, EvolvingPositionFacts>
stacks: HashMap<StackRegion, StackId>
```

A binding distinguishes `Position`, `Ended`, `Consumed` and `Absent`. A slot is
owned, constant or vacant. Position facts record initialization, explicit read
restriction, construction phase and bounds. Type/origin metadata is not repeated
as declaration/status events.

`ConditionalStacks` stores shared `Empty`, `Input`, `Push { owner, below }` and
`Choice { predicate, yes, no }` nodes. The selected top determines active access;
there is no independently updated masked flag. The selected predecessor supplies
the exact restitution destination, including parametric input destinations.

For example, acquisitions from `a` under `p` and from `b` under `!p` keep the same
predicate `p` in both stacks and in the receiving binding. Reading the facts must
not form an independent union of destinations or invent an unrelated choice.
Restitution updates the selected stack and cancels that outstanding debt. Input
requirements, observable effects and lifetime/construction witnesses survive.

Primitive transactions still journal only touched entries, roll back identities
and edits on failure, and publish dirty resource keys only after commit. Scope
entry/settlement/resumption retains its existing shared operations. Ordinary
instructions save no environment, state-map root or before/after state.

## Saved evolution and read views

`local_evolution::LocalEvolution` journals individual committed fields keyed by
resource identity. Slots and evaluated operands retain their callable namespace
and declaration activation. At a committed dirty key, the recorder reads the
working state's already-current field once. Saved readers then perform a direct
resource/timeline lookup; they do not search old scope overlays. Position, binding,
stack and operand entries explicitly record disappearance when a scope removes
them. A field version stores its conditional value or stack-field transition. It does not store a whole frame/map or a complete
instruction state. No record eagerly saves a second availability/read/masking/
predecessor answer. Scope rows contain lexical parent, entry and settled guards;
a point contains only its actual frame identity and existing source coordinate.
Stack transitions refer to the same immutable conditional graph, moved into the
successful body resource when validation finishes.

A read view selects one requested current-field version at one saved point.
Lexical overlay selection was already resolved when that field changed. It does not replay instructions, acquisitions, validation or a callable
body. `position_queries.rs` supplies the **same** presence, active, descendant
availability and read equations for working state and saved readers. Requests
retain field membership guards separately from caller query guards. Pure answers
may be memoized after a reader asks for them. The disposable cache keeps only
nonfalse answers and evicts at 65,536 entries; this is not an ownership-analysis
budget and evicts no proof resource. Immutable lexical ancestry is indexed per
activation, not snapshotted at instructions. Proven-false membership short-circuits
field resolution and derived flags; mixed/unknown membership is never collapsed.
Instructions do not populate a
second derived history. Field discovery coordinates prevent values from appearing
before their first update or on unrelated positions.

Slots resolve their saved labels with the saved binding at that point. Scope
liveness and explicit slot exports determine visibility, including partially
settled scopes and paused caller namespaces. Frozen receiver identities and
projections preserve their lexical evaluation and original position/storage.
Static indexes contain identity candidates only; they grant no permission without
the guarded field query.
Each query retains the former column canonical form: equal values of one field
coalesce under the OR of their guards; distinct values must have disjoint guards.
For example, Position@g plus Position@!g becomes Position@true, while separate
value/predecessor fields still distinguish A@g from B@!g. This is not a union of
different ownership targets or a convergence of physical results. Coalescing
uses the same Boolean arena and preserves original predicate identities. Original birth sites and owner origins remain available
for relational cycle equations.

### Boolean query isolation

Some requested conjunctions were never needed by the working validator. Saved
readers derive them with the common `GuardArena` Boolean operations in a private
query arena containing the immutable predicate equations. This is Boolean
metadata, not a copied ownership state. Exported derived guards occupy a disjoint
ID range and preserve the original predicate domain. A saved proof rejects
foreign domains and variables beyond its published predicate prefix. Later live
nodes cannot collide with previously derived query nodes.

When a loop boundary borrows the current stack graph, its query caches are
isolated and restored before validation resumes. A scratch node must never enter
the live stack cache. Relational equations explicitly import derived equations
into the live Boolean arena with the same predicates; the equation's established
left-side renaming remains distinct.

## Checks and stage boundary

The common primitive engine, transaction checks and finalizer are unchanged.
Changed-region link coherence remains checked. Loop equations compare all
candidate fields, including inherited scope liveness, rather than overlooking a
field whose derived value changed without a direct write. Cursor repetition is
still insufficient to close a loop. Relational identity families, original birth
coordinates and `CycleClosed` certificates remain required.

Ordered semantic events, return and construction choices, native read/write
requirements, recursion certificates, cleanup invocation origins, empty-loan
restitution and suspension/cancellation evidence remain saved. No guard/budget,
fixture or failure assertion is weakened. Memory still prepares its own executable
consumer resources after successful ownership, as defined in Stage 84. Memory
and backend use these saved read views; neither reruns ownership validation.

## Code map

- `ownership/evolving.rs`: working state and local scope/transaction operations.
- `ownership/conditional_stack.rs`: shared conditional stack operations.
- `ownership/evolving/publication.rs`: record dirty fields and identity indexes.
- `ownership/evolving/local_evolution.rs`: committed local field journal.
- `ownership/evolving/local_evolution/query.rs`: saved read context and queries.
- `ownership/evolving/local_evolution/fields.rs`: typed field readers.
- `ownership/evolving/local_evolution/columns.rs`: existing consumer query protocol.
- `ownership/evolving/local_evolution/publication.rs`: seal or temporarily borrow
  the proof for consumers and cycle certification.
- `ownership/evolving/position_queries.rs`: shared working/saved read equations.
- `ownership/guard_query.rs`: isolated Boolean query derivation.

## Verification and measurement

The former derived-column publisher exists only under `cfg(test)` as a finite
oracle. A differential test compares every column, in both implication directions,
across correlated acquisitions, nested read acquisition, restitution, scope entry,
constant export and scope exit. It clears query answers between reads to exercise
cache-independent derivation. It compares canonical value counts and conditions, not numeric
query-node IDs. The production binary has no fallback to this publisher.

Existing primitive/source tests retain conditional predecessor correlation,
failed transaction isolation, frozen receivers, partial scopes, empty intervals,
loop closure, recursive contracts, native access requirements and cancellation.
Guard tests cover domain/predicate boundaries, shared conditionals and live/query
ID separation. Source-driven memory and native tests check normal integration.

Final verification: 1,533 library tests pass, including the 191 evolving-state
cases, the all-column differential oracle, the old-region link-coherence
regression and isolated Boolean query tests. The 26 normal pipeline tests and
two driver/native/dump tests pass. The final full native run passes 124 cases and
keeps the same two pre-existing OWN-063 return-selector-contract failures. It runs
after the direct journal, coherence checks and query corrections. No failure was
ignored or fixture shortened.
Inspection dumps now include the actual local journal and conditional graph once,
rather than only typed-view counters. Their Boolean evidence includes derived
equations; query caches are not serialized as ownership state.

The initial serial profile (90) demonstrated a saved-reader regression and was
stopped after ten minutes in memory planning. Its ownership and consumer-preparation
spans are complete, but it is not a completed native compilation. PERF-005 records
the cause and lookup correction. Measurement 91 improved preparation to 97.858 seconds but still regressed during
memory planning; it was also stopped, without a native-success claim. The recorder
now saves each committed visible field directly, including disappearance and
declaration origins, so readers do not repeatedly resolve scope overlays. Measurement 92 was also stopped: the strengthened oracle then exposed missing
equal-value canonicalization (PERF-006). That existing invariant is restored in
saved queries, without adding derived histories. The complete comparison uses
`docs/measurements/93-*` verification and profile. Measurement 89 is the baseline. Debug Rust
compiler, sequential ownership producer, native build settings and complete
fixture stay unchanged. Ownership, consumer preparation, physical planning and
whole-pipeline times are reported separately; recording work moved to an on-demand
consumer must not be presented as an end-to-end speedup without measuring it.


## Completed full-client result

The unchanged full hex client completes through native compilation and execution,
returning 42 with the **same native binary SHA-256** as baseline 89. All 43
body/finalizer rows retain the same 18,098 observations. The producer is still
sequential and dependency-first, and the Rust compiler remains a debug build.

| Work | Baseline 89 | Final 93 |
| --- | ---: | ---: |
| Ownership validation | 80.279 s | 23.697 s |
| Committed evolution recording, inside ownership | 60.592 s | 1.352 s |
| Ordered witness recording, inside ownership | 0.587 s | 0.584 s |
| Memory consumer preparation, inside memory | 14.072 s | 90.271 s |
| Complete memory stage | 219.104 s | 777.109 s |
| Complete compilation | 326.253 s | 827.496 s |
| Peak RSS | 260.22 MiB | 308.41 MiB |

**This is an ownership-stage improvement and an end-to-end regression.** The
redundant derived recording is removed, with tests and saved witnesses preserved,
but later consumers repeatedly derive historical presence/initialization facts.
The physical-lifetime sample identifies `record_iter -> live_at -> is_live ->
storage_conditions -> LocalColumn::at -> present -> initialization predicate`.
PERF-007 remains open; memory query/consumer work needs separate attention. Do
not describe this result as an overall compiler optimization success.

See the [complete profile](../measurements/93-local-state-profile.md),
[machine-readable comparison](../measurements/93-local-state-summary.json), and
[verification logs](../measurements/93-local-state-verification.json).
