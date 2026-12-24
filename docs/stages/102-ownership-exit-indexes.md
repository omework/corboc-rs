# Stage 102 — Direct lookups at ownership scope exits

When a scope ends, the validator needs to find its remaining owners, the
possessions that owe them a value and the selections evaluated there.
Previously it repeatedly walked the visible bindings and owner stacks of
the caller as well. A small child scope could pay for the caller's entire
history of conditional bindings each time it finished one local.

The [evolving state](../../src/ownership/evolving.rs) now maintains these
[reverse lookups](../../src/ownership/evolving/exit_index.rs) with the
ordinary mutations. They supply candidates. The current binding, reach,
structural facts and conditional stack still decide each answer.

| Starting point | Candidates | When it changes |
| --- | --- | --- |
| Activation | Owners created there | Owner registration or rollback |
| Owner | Labels with a possible position for that owner | Binding write, removal, export or rollback in a frame |
| Owner | Regions containing that owner anywhere on a stack | Change of visible stack root |
| Owner | Regions where a push can sit above that owner | Same stack update, restricted to possible predecessors |
| Selected element or interval | Exact parent positions | Structural child write, export or rollback in a frame |

For example, after a conditional acquisition the same label can designate
storage from either of two inputs. A query for one input finds the relevant
region and evaluates its predecessor under the live guard. A hit does not
make both inputs due for restitution. A child can shadow an earlier label.
Looking up the visible binding after collecting candidates prevents a hidden
parent binding from becoming active.

## Settlement and cleanup

- [Settlement](../../src/ownership/evolving/settlement.rs) refreshes the
  ending activation after cleanup effects, which can create owners. It
  checks presence and readiness under the actual ending guards and keeps
  the existing reverse owner order. Pending owners still prevent exit.
- [Boundary checks](../../src/ownership/evolving/boundary.rs) look up
  possible targets for survivor rebasing and dangling debts. An external
  transfer that must also examine contained holders queries all memberships.
  The stack walk visits each shared node once per role (top or covered),
  without expanding combinations of decisions.
- The previous full walk also checked for mismatched structural regions
  anywhere. On a stack or region change the index marks affected regions
  dirty. At the next relationship query, it checks that membership implies
  the correct region for every arm. A region without that guarantee stays
  in every candidate set for the ordinary live check. An invalid link on a
  dead path can therefore be rejected later if that path becomes live.
- [Selection cleanup](../../src/ownership/evolving/projections.rs) uses
  the complete component key, including interval bounds and selection
  identity. It rechecks the visible root, address, path, active ancestors
  and child guard before testing whether a projection is free. Parent and
  sibling traversal order is preserved. An empty interval with a live debt
  still cannot be discarded.

Frame-local maps follow their ledger. Exports update the receiving frame.
Undo restores the reverse edges through the same write operations. The
suspension context saves the mutable stack index with its frames for the
cancellation branch. Ordinary instructions save no additional snapshots.
The work now depends on changed stacks, frame depth and candidate fan-out.
A single lookup can still have multiple guarded answers.

## Verification

[Focused tests](../../src/ownership/evolving/exit_index_tests.rs) cover
conditional targets, nested rollback, a bad link on an unrelated stack and
selection identity across overlays. Unit-test builds also compare activation
and surviving owner sets against full scans, check candidate coverage for
labels and parents, and inspect omitted stacks for relevant links or
integrity errors. These scans are absent from production builds.

[Measurement 107](../measurements/107-ownership-exits.md) compares the full
hex client through the native backend and records visits separately from
ordinary stage timings.
