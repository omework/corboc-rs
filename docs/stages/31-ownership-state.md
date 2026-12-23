# 31 — Ownership state primitives

Implementation: [ownership/mod.rs](../../src/ownership/mod.rs),
[identities.rs](../../src/ownership/identities.rs),
[tree.rs](../../src/ownership/tree.rs), and
[state.rs](../../src/ownership/state.rs).

This implements **Stage A: state representation** of
[OWNERSHIP_VALIDATION_PROCESS.md](../../OWNERSHIP_VALIDATION_PROCESS.md).
The normative language rules are
[RULES_REVISION.md](../../RULES_REVISION.md) and
[RULES_REVISION_IMPLICATIONS.md](../../RULES_REVISION_IMPLICATIONS.md).

## Boundary and inputs

The module constructs and inspects ownership state. It consumes existing
`ScopeId`, `SymbolId`, `NodeId` and `TypeId` values, plus an explicit finite
`ValueShape` describing all statically distinguishable components. No operation
invokes the parser, AST builder, resolver or type analysis.

`PathState::new(program.symbols())` starts at the existing semantic root scope.
`enter_scope(program.symbols(), scope)` verifies that the requested scope exists
and is a direct child of the active scope. There is no second lexical scope tree.
The same API accepts an independently constructed `SymbolTable` in state tests.

The standalone state API leaves identities and path states with its caller.
The [analysis pass](35-ownership-analysis.md) owns and publishes them in Program
when validation succeeds. Successful state construction alone establishes no proof.

The shared tree also records an explicit initialization phase, independent of
component initialization and availability. `is_initializing()` distinguishes
unpublished reserved storage even after all fields have been initialized. Stored
read flags describe value/input restrictions; the engine's effective-read query
also reads saved intrinsic type properties. See [Stage 41](41-type-read.md).

## Identity resource

Use **one `OwnershipIdentities` allocator per analysis session**, across every
path fork. It owns identity/origin metadata, not global ownership maps. It is not
`Clone`; clone `PathState` to fork mutable analysis state instead.

| Identity | Meaning |
| --- | --- |
| `LabelId` | One binding/temporary instance. `LabelOrigin` links it to an existing symbol or AST node. |
| `AddressId` | Abstract storage identity, with its existing semantic `TypeId`. |
| `OwnerId` | One logical owner record, stable across local overlays and stack compaction. |
| `SelectionId` | One saved dynamic selection event, linked to its originating AST node. |

IDs are opaque numeric wrappers with `index()` for diagnostics. They belong to
their allocating session; semantic IDs supplied by callers must belong to the
same compilation. They do not encode source names, physical pointers or paths.
As with existing compiler table IDs, numeric equality is meaningful only within
the owning session; cross-session misuse is not automatically detected.

`fresh_label` always allocates a new instance, even for the same symbol. This
distinguishes rebinding and repeated execution. `fresh_address` always allocates
new storage, even for the same type. Scalar copies and fresh values can therefore
have independent identities; temporary acquisitions reuse an existing region.
These are representation capabilities, not implementations of copy/transfer.

`Component` identifies a resolved field (`Field(SymbolId)`), a statically
identified element (`Index(u64)`) an enum payload (`Alternative(SymbolId, u64)`) or a saved selection (`Selected(SelectionId)`).
`project(parent, component, ty)` canonicalizes each component of that storage
instance. Repeating the lookup returns the same address; requesting a conflicting
type fails without modifying the allocator.

Different selection events do **not** prove disjoint runtime elements. A
`SelectionId` records which evaluation supplies the destination; this stage does
not execute or store the runtime index value. Later lowering must preserve that
value rather than reevaluate its source expression.

## Complete structural mirrors and composition

`ValueShape` contains a `TypeId` and a `BTreeMap<Component, ValueShape>`.
`OwnershipIdentities::tree` builds every supplied component, initially available
and definitively possessed. A shape must include every statically known
distinguishable component. Leaves represent scalars, opaque/runtime-sized values
and indirect boundaries; they do not enumerate unknown elements or recursively
expand indirect object graphs.

Shape completeness and semantic field/type correspondence are caller
preconditions. Automatic shape extraction from resolved types is not implemented
in Stage A. The module does not claim that a leaf supplied for a known aggregate
is a valid complete type shape.

`compose(ty, children)` assembles existing component mirrors under a fresh
aggregate root. It preserves their storage identities, availability marks,
effective restrictions and restitution relationships. It registers the new
aggregate's component projections to those existing addresses. This primitive
supports composition without rebuilding/copying the underlying values.

An address's `parent` records its original storage projection. It is not a
mutable ownership-containment edge: an existing region composed into a wrapper
keeps its identity and original metadata. Current containment is represented by
the owner's tree; component lookup uses the canonical projection table.

Every `OwnershipTree` node stores:

- Its address and complete child mirrors.
- Cached `Availability`: `Available`, `Partial` or `Transferred`.
- A direct unavailable mark and optional recipient `OwnershipPosition`.
- Its authoritative `Possession`: `Definitive` or `Temporary(RestitutionTarget)`.
- Its local `read` restriction.

`mark_unavailable(path, recipient)` and `clear_unavailable(path)` edit a direct
mark and update cached states along the ancestor path. A parent is `Partial`
while any child remains unavailable. Clearing one mark does not clear unrelated
missing components; a direct parent mark continues to dominate its children.
`None` as recipient can represent consumed/destroyed storage without making the
entry disappear.

`effective_availability(path)` accounts for every traversed ancestor: a
`Transferred` ancestor blocks its descendants even when their local marks are
`Available`; `Partial` ancestors permit available siblings. `effective_read(path)`
combines ancestor restrictions. An independent newly built tree inherits neither
the source's restriction nor its restitution relation.

`set_possession` and `set_read` record per-region facts. These setters, the mark
operations and stack edits are low-level state primitives. They do not authorize
mutations, acquisitions, destruction, retain or erasure of an existing debt. The
shared transition engine must validate those operations before editing state.

## Scope-local maps and effective lookup

```text
PathState
  scopes: [ScopeFrame, ...]
    scope: existing ScopeId
    ownership: ScopeOwnership
      labels: LabelId -> AddressId
      owners: AddressId -> OwnerStack
        address: AddressId
        entries: [oldest suspended owner, ..., active owner]
          Owner { id, origin scope, label, full tree }
```

`bind` installs a fresh label association; it never silently overwrites one.
Suspending a label does not remove its address association. `OwnerStack` checks
address consistency and duplicate owner IDs, including when its entries are
empty. Its top is the current owner. Removal and lookup use `OwnerId`, not a
stored offset into its vector.

`PathState::lookup(label)` resolves the nearest label association and then the
nearest authoritative address stack. It returns both view scopes and the
original address. It deliberately does not assert that the label is active;
the shared access validator will compare its owner against the active record.
An empty stack is an explicit unavailable view. Neither empty stacks nor
transferred marks cause lookup to fall back to an available ancestor.

`materialize_stack(address)` clones the complete effective inherited stack into
the current frame only when no local entry exists. It preserves owner IDs,
partial marks, restrictions and nested targets. Subsequent edits do not mutate
the parent frame. A transferred component's containing mirror must also be
materialized and marked by the transition engine, so aggregate lookup sees the
effective restriction. The state model does not infer a transfer from an AST
field expression.

`PathState::clone()` preserves an independent logical state while sharing immutable
scope/map/stack/PositionFacts subresources. Existing primitive mutation accessors
copy only edited branches; a saved predecessor cannot change. See
[Stage 78](78-compact-ownership-evidence.md).
`ScopeFrame` records only the lexical scope identity, not a copied scope tree.
The allocator remains shared by the analysis driver so different live events in
different branches/iterations cannot accidentally reuse IDs. Loop convergence
and abstraction of repeated events remain work for the reachable-path pass.

## Stable restitution links and obligations

`OwnershipPosition { scope, owner, address, path }` identifies an owner and region
using stable IDs and component keys. `address` is the owner's stack/root address;
`path` traverses its mirror. The scope is the owner's origin scope, unchanged by
a local overlay of that same logical owner.

`RestitutionTarget` wraps this exact predecessor position. The target may cross
scopes, stacks and containment boundaries. The source's conservative unavailable
mark can cover an entire container while the target retains a more precise saved
selection. Moving/removing unrelated stack entries does not change a target.

`PathState::position` locates a recorded static position, including a suspended
ancestor predecessor hidden from ordinary access lookup. It searches by stack
address and owner identity, never by names, types or the AST. This is target
navigation, not an access permission check. `None` means no static mirror node
was found: it can mean a missing position **or** a runtime selection outside the
static mirror. Later validation must distinguish these using the recorded path
and selection metadata, rather than treating every `None` as a dead destination.

Temporary relations live on the tree nodes as the single authoritative debt
representation. `PathState::obligations()` returns borrowed
`RestitutionObligation { holder, target }` views; it does not create another
mutable contract table. It includes nested components and suspended predecessor
debts. Closest overlays of the same `OwnerId` contribute once; a different local
recipient does not erase the debt of its ancestor predecessor. A suspended owner
retains its root obligation; contained obligations are enumerated through the
active receiving mirror. Likewise, a directly transferred node retains its own
predecessor relation but its descendants' relations are carried by the receiving
mirror. Suspended structural snapshots must not duplicate those contained debts.
Enumeration order is unspecified and is not a finalization schedule.

## Failures and inspection

`StateError` reports malformed construction: invalid scope ancestry, unknown
paths/IDs, conflicting projection types, duplicate bindings/owners, missing
inherited stacks and mismatched stack addresses. Checked operations validate
before mutation and leave the affected resource unchanged on failure.

All path state records implement `Clone`, `Debug`, `PartialEq` and `Eq`.
Debug output includes complete local maps, mirrors, links and restrictions;
hash-map iteration order is unspecified. `OwnershipIdentities` implements
`Debug` but cannot be cloned. No completed proof or diagnostics are published on
`Program`, and no scope can be popped through an unvalidated exit API.

## Tests and next boundary

[ownership/tests.rs](../../src/ownership/tests.rs) tests primitive state effects
without parsing source or running control flow: identity freshness, canonical
projections, complete mirrors, composition, cached availability, restrictions,
scope overlays, explicit unavailable views, fork isolation, stack compaction,
precise targets, nested relations and transactional failures. The module's
doctest compiles construction against the existing `Program` API.

```sh
cargo test ownership::tests
cargo test --doc ownership
```

Stage B now implements [shared validated transitions](32-ownership-transitions.md)
over these records, followed by [boundary resolution](33-ownership-boundaries.md).
All-path validation, callable effect summaries and AST lowering remain subsequent
work. Any new unsupported
behavior must extend the shared primitive model; it must not introduce a
syntax-specific validator.

## Dynamic activations

Owner records additionally identify their `ActivationId`. Scope IDs remain lexical;
activation IDs distinguish live invocation frames and repeated scope entries. A
boundary ends possessions belonging to its actual frame, including when a callee
uses a lexical scope ID already present in the caller's path. Snapshots on separate
paths are independent; activation counters are not cross-path identity facts.

Recursive schema boundaries carry an explicit `opaque` marker in ValueShape and
OwnershipTree. It differs from an empty known leaf. Transfers preserve it,
finite expansion can replace a represented layer, and definitive finalization
without a recursive/intrinsic contract rejects a proof instead of silently
omitting contained cleanup. Generated recursive contracts and concrete-child
reification are implemented in [Stage 37](37-constants-recursive-contracts.md).
Builtin/known leaves remain non-opaque.

Constants use a separate immutable operand environment with existing SymbolId
and TypeId; they create no labels, owner stacks or restitution relationships.
The constant policy is provisional and to be challenged; see Stage 37.

## Explicit initialization state

`Initialization` records Uninitialized, Initialized or Ended independently of
availability. `PositionState` additionally reports partial construction,
suspension and inaccessibility. `Reserve` establishes eligible empty storage;
missing or consumed positions never become empty by fallback. These states are
included in convergence keys. See [Stage 36](36-assignment-operators.md).

## Conditional current facts

Stage 79's indexed conditional environments are now only a finite test oracle.
[Stage 80](80-evolving-scope-state.md) defines the validated replacement: one
evolving scope ledger, per-field predicate graphs, and conditional owner stacks
whose selected tops derive masking. Ended and consumed bindings remain distinct
from eligible uninitialized positions. Structural child presence and storage
bindings are independent guarded fields, not complete conditional object trees.
The state container and its queries have direct tests; normal flow still uses a
concrete path worklist and has not completed this replacement.

Normal instruction proofs already use streamed resource columns instead of
before/after environments. Later stages consume those saved resources directly;
none may request ownership replay or reconstruct an ownership checkpoint. Kernel
rollback journals edited entries and scope changes. Conditional sharing never
authorizes merging distinct physical results or dropping a reachable proof.
