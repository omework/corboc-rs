# Ownership-validation implementation ledger

The objective is to complete the remaining layers of
[OWNERSHIP_VALIDATION_PROCESS.md](../../OWNERSHIP_VALIDATION_PROCESS.md).
Checked entries describe implemented, tested layers, not a claim that later
integration or the entire ownership stage is complete.

- [x] Stage A: scope-local state representation and stable identities.
- [x] Stage B: shared transactional access, copy, acquisition, retain,
  composition, selection, restoration and recursive finalization primitives.
- [x] Stage C: shared boundary settlement, outgoing relationship rebasing,
  scope effects, cleanup/destruction and explicit possession lifetimes.
- [x] Stage D: reachable-path graph execution, all-exit checking, joins and
  sound loop convergence.
- [x] Stage E: complete semantic shapes, typed AST lowering, reusable callable
  ownership effects, concrete generic contexts and Program publication/invalidation.

The transition and boundary unit tests are independent of source parsing.
Integration must reuse the primitive engine; additional behavior must extend
the common representation rather than add syntax-specific validation.

The four requested implementation layers (B–E) are present. Stage E validates
supported active concrete bodies and publishes immutable resources in Program.
See [Stage 35](35-ownership-analysis.md) for supported lowering and explicit proof
gaps: constant storage policy, recursive storage/effect summaries, concurrent/intrinsic effects and root
composite indexed replacement. These produce errors; no partial proof is published.
A completed architecture is not a claim that every future language intrinsic or
currently ambiguous grammar form is accepted.

Validation: `cargo test` passes 748 unit tests and 2 doctests, including 97
ownership tests. Changed Rust modules pass targeted rustfmt checks; tracked
changes pass `git diff --check`.
