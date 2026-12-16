# 32 — Validated ownership transitions

Implementation: [ownership/engine.rs](../../src/ownership/engine.rs).
Input is the [state representation](31-ownership-state.md), existing semantic
types and the existing symbol/scope table. No operation recognizes AST syntax.

`Engine::new(&mut identities, symbols, types).apply(&mut path, &operation)`
returns `Transition { value, actions }` or a structured `ValidationError`.
It clones the path and checkpoints the identity resource. State, identity
allocation and emitted actions commit together; errors publish none of them.

## Primitive vocabulary

`Region { label, path }` selects a complete value or nested resolved components.
Every access uses the same lookup: label association, authoritative nearest
address stack, active owner, ancestor-aware availability, and effective `read`
when writing. Effective read combines saved intrinsic type properties with stored
value/input restrictions; an active initialization phase postpones only its own
region's intrinsic property. Whole-value use rejects an unpublished phase. Partial ancestors permit available siblings; transferred ancestors
block their descendants. No rule dispatches on the originating AST construction.

| Operation | Validation and effect |
| --- | --- |
| `BeginInitialization` | Opens a phase only on whole, active, uninitialized, definitive storage; never reopens a completed value or clears an input restriction. |
| `CompleteInitialization` | Checks required components/availability, closes the phase transactionally and applies the ordinary intrinsic type restriction. |
| `Create` | Requires a fresh label and existing semantic types; instantiates the supplied complete shape. |
| `Access` | Requires active ownership and a complete selected region; writing additionally rejects effective `read`. |
| `Copy` | Applies read access, accepts only builtin integer/float/bool/char types and creates independent storage without source restrictions or debt. |
| `Transfer` | Acquires an available region under the existing `ParameterContract`; preserves region identity, records its predecessor, masks the source and propagates `read`. |
| `Compose` | Moves available root possessions into an aggregate, preserving their identities, relations and restrictions, and retargeting the recorded links. |
| `Select` | Records a saved runtime selection and its explicit complete element shape; actual acquisition is a subsequent Transfer. |
| `Restore` | Validates the exact recorded link and type, restores the predecessor's possession contract, moves contained relations back and removes the ending possession. |
| `Destroy` | Requires a complete definitive possession, schedules clean, recursively finalizes children and schedules destruction. |
| `Finalize` | Uses the same relation-based decision: restore temporary possessions; clean/destroy definitive ones. |
| `EnterScope` | Uses the existing semantic scope hierarchy. |

`retain` is the retain mode of the same Transfer primitive. It rejects a partial
source or a root with an existing restitution obligation. The recipient becomes
definitive while the previous position stays explicitly unavailable. Ending the
recipient cannot resurrect the consumed predecessor. Nested obligations carried
by a definitive aggregate remain attached to its components.

Creation shape completeness/type correspondence remains the producer's contract
as documented in Stage 31; this engine does not derive nominal fields from syntax.
AST integration must supply shapes from already resolved semantic data.

Construction qualification and type-level read are documented in
[Stage 41](41-type-read.md), including transitive acquisitions, wrapper extraction
and cleanup without added mutation privilege.

## Recorded relations and dynamic selections

Temporary transfers record exact source and receiver positions. Contained
temporary relationships are retargeted when a whole aggregate is acquired,
composed, restored or moved across a boundary. This keeps the actual holder
recorded rather than rediscovering it from syntax later.

A selected region has its own direct transfer link. A conservative unavailable
mark additionally covers its containing region. The direct exact link and the
coarse mark have different roles: several outgoing subregions can preserve
their own restitution links while their indistinguishable container remains
unavailable. On restitution, coarse guards are recomputed from selected mirrors.
Completed selection views without remaining nested obligations are removed;
the recorded Restore action still retains the saved destination for the backend.

No selection event is reevaluated at restitution. Distinct event IDs are not
treated as proof of disjoint runtime indices.

## Finalization output

`Action` stores its kind, ownership position, related position where applicable,
and the existing semantic `TypeId`. Actions describe reads, mutations, creation,
copy, acquisition, retain, moves, restoration, cleanup and destruction.

Cleanup is scheduled before recursive field finalization. Temporary components
are restored; definitive components are cleaned/destroyed. Returning a temporary
wrapper as a whole does not finalize the wrapper's stored components. Removing
an already finalized owner prevents a second cleanup at a later boundary.
The [effect integration](35-ownership-analysis.md) interprets the validated clean
effect program on ownership metadata before visiting children. It does not execute
user code or calculate runtime contents. Code generation consumes the Clean call
and its compiled effect graph; the finalizer rereads metadata changed by cleanup.

## Tests and boundary

[validation_tests.rs](../../src/ownership/validation_tests.rs) checks positive and
negative primitive transitions, exact state changes, rollback of identities,
partial siblings, nested restrictions, retain, composition, dynamic selection,
and recursive finalization. Run `cargo test ownership::validation_tests`.

The [boundary resolver](33-ownership-boundaries.md) uses these same operations to
settle dependent ending possessions and preserve valid outgoing relationships.
Reachable-path analysis and callable effect integration are separate layers.

## Additional structural primitives

`AcquireView` creates one selected-field acquisition group from a saved partial
schema; its leaf loans retain exact predecessor links and inherited read flags.
`Unpack` either consumes a definitive structural wrapper atomically, preserving
selected child identities/contracts, or acquires its components when restitution
is due for the wrapper. Unselected active components use the same finalizer.
Neither primitive permits retaining a subfield of a live user aggregate.

`Relocate` moves a complete possession to an existing ancestor activation and
retargets its recorded links. Root rebinding uses it to keep a binding's lifetime
when evaluation happens in a nested scope. `Expand` materializes missing finite
schema layers only when available; existing sibling loans remain accessible,
and a partial view never expands into its omitted fields.

## Assignment amendment

[Stage 36](36-assignment-operators.md) adds explicit Reserve and shared Assign
operations. = copies scalars or definitively transfers an eligible non-copy
source; := requires an accessible uninitialized destination and existing
restitution origin. Produced results retain their contract during transport.
The checks operate identically on bindings, fields and indexed places. Partial
construction is tracked and settled recursively; ending uninitialized storage
emits Release without treating it as a complete initialized value.

## Constant operands and recursive finalization

[Stage 37](37-constants-recursive-contracts.md) adds `AccessOperand` for owned
regions or immutable constant values, and `Materialize` for explicit independent
owned results. Constant reads perform no ownership mutation; writes/retain reject.
The constant policy is provisional and to be challenged.

`FinalizeRecursive` records the generated finalization contract for an unexpanded
recursive region. Temporary possession still restores normally. Concrete mirrored
children are reified and finalized through the ordinary engine so their exact
relationships and clean-before-children ordering are preserved.
