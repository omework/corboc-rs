# Proposed sharing of compiler proof snapshots

Status: historical sharing proposal, superseded by the subsequently approved
compact current-facts/effects/lifetime representation implemented in
[Stage 78](../stages/78-compact-ownership-evidence.md). Shared histories were the
first implemented step (Stage 77). The proposal and measurements below describe
that earlier boundary; they do not imply that current scope/owner/tree facts
remain deep copies.

## Evidence and remaining blocker

Before history sharing, a complete-client attempt was stopped around 5 GiB RSS
at 33 seconds. With shared histories, the unchanged complete client ran for
38.20 seconds, peaked at 5.98 GiB and exited at the existing ownership worklist
budget. The isolated candidate reached MEM-006 in 11.41 seconds at 192.28 MiB.
[The measurement record](../measurements/77-shared-histories-hex.json) retains the
configuration, hashes, diagnostics and comparison limits. No successful full
ownership proof or hex binary was produced. Snapshot sharing alone would not
remove the independent state-budget guard; that guard remains unchanged.

The earlier sample of this same reproducer identifies invoke_trace/replay and
PathState/OwnershipTree cloning. Source inspection confirms that FlowStep stores
before/after FlowStates and each clone duplicates scope maps, owner stacks,
component trees, trace vectors and action histories. Long histories are copied
into many later snapshots. The exact byte share of each structure has not been
isolated; eliminating these copies is not yet a demonstrated complete hex fix.

## Representation: histories implemented, snapshots proposed

Share immutable snapshot data inside the Rust compiler. A branch initially shares
unchanged structures with its predecessor; an existing primitive obtains a unique
copy of the structures on its edited path before mutating them. Logical ownership
states remain independent. For example, schematically:

```rust
struct Owner {
    // Existing identities and scope/activation facts remain unchanged.
    tree: Arc<OwnershipTree>,
}
struct OwnershipTree {
    // Existing bounds, possession, availability and type facts remain unchanged.
    children: Arc<BTreeMap<Component, Arc<OwnershipTree>>>,
}
struct ProofLog<T> {
    tail: Option<Arc<LogEntry<T>>>,
    len: usize,
}
struct LogEntry<T> {
    previous: Option<Arc<LogEntry<T>>>,
    value: T,
}
```

The proposed copy-on-write boundary could cover scope maps and owner stacks;
this has not been implemented. Primitive mutation would use unique mutable
access so an already saved snapshot could never change. Each snapshot remains
a complete readable state. It is not reconstructed by
replaying history, and later stages do not rerun ownership transitions to read it.
Append-only trace/history logs share their preceding entries. Reads preserve
chronological iteration and the existing last-step/source-coordinate contract.
Long log destruction must avoid recursive-drop stack overflow.

This shares compiler metadata, not language values or runtime storage. Every
AddressId, owner, restitution link, guard, binding, invocation path and complete
return/construction witness remains represented. State equality and convergence
retain their current meaning. No branch or result identity is merged, no missing
proof is accepted, and no new source ownership rule is introduced.

## Implementation boundary

Apply this incrementally to the shared representation and existing mutation
accessors; retain the current transition engine and stage order. Later passes
read the saved snapshots and logs. They do not reconstruct an earlier analysis.
Do not add hex-specific summaries, a native hex replacement or a special compiler
path. Keep the finite reuse and earlier-reservation proofs independent and leave
MEM-006 enforced.

## Acceptance

- Branch isolation: editing bounds, availability, possession, read flags, stored
  items and restitution destinations in one branch leaves saved predecessors and
  siblings unchanged. Failure rollback still restores the original state.
- Snapshot identity and canonical equality: saved source/activation identities,
  aliases, holes, zero-sized targets and enum conditions remain exact.
- Logs: sharing, append ordering, prefixes, nested calls, cloning, iteration and
  deep destruction preserve every event without copying all prior entries.
- Existing source-to-native regression suite passes. Retain the full hex client
  and report actual memory/time and reached stage after the change. Do not mark
  hex complete unless its full native path passes.

A different next step is to redesign contracts into factored effect summaries
with separate construction alternatives. That is a larger proof/representation
change and is not authorized by either this proposal or scalar-prefix coverage.
The proposed snapshot sharing first preserves the current proof contents.

## Subsequent validated reduction

The user clarified that merging means reducing a sequence to its current meaning:
initialized implies registered declaration/type information; acquire then restore
leaves no outstanding debt. Effects and necessary storage evidence remain separate.
Stage 78 implements this separation and copy-on-write current facts. Ordered input
requirements, observable operations and every return/construction witness remain;
no net-zero shortcut authorizes erasing them. Its measurement supersedes the older
representation status above. No budget increase or result-identity join is implied.

## Subsequent conditional representation

CanBe with shared conditional acquisition relationships was separately approved
and is implemented in [Stage 79](../stages/79-conditional-ownership.md). It retains
mixed availability and exact correlated predecessors. Per-resource scope columns
share common facts; the common engine still validates exact cases and all budgets
remain in force. Complete ordered requirements and storage witnesses are retained.
This approval does not authorize symbolic result-identity merging, relocation,
dropping branches or claiming that packet count replaces canonical case count.
