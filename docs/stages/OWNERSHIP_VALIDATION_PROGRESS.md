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
gaps: constant read/materialization integration, recursive storage/effect summaries, concurrent/intrinsic effects. The assignment amendment and composite indexed
replacement are integrated in [Stage 36](36-assignment-operators.md). These produce errors; no partial proof is published.
A completed architecture is not a claim that every future language intrinsic or
currently ambiguous grammar form is accepted.

The constant design is now agreed in process section 6.6: immutable values,
permanent read access without an ownership position, explicit materialization,
and preserved constant origin through calls/returns. Direct static-string
initialization/assignment is forbidden. This is a recorded design decision;
the compiler still reports the constant implementation gap.

The recursive-call approach is agreed in process section 10.4: detect direct or
indirect cycles; analyze each body symbolically once; apply full contracts at
recursive calls without expanding their bodies; validate caller continuations
and all reachable exits; then resolve and discharge the cyclic constraints,
including returned ownership origins. No fixed expansion depth, termination
proof or new ownership rule is required. Implementation remains pending.

Recursive finalization is also agreed in process section 10.5: validate generated
finalizer effects through the same recursive contracts, preserve all recorded
obligations, and execute cleanup/restoration/destruction on the actual runtime
structure. Opaque storage requires a proved contract rather than implicit empty
contents or unbounded expansion. Implementation remains pending.

Validation: `cargo test` passes 778 unit tests and 2 doctests, including 125
ownership tests. Changed Rust modules pass targeted rustfmt checks; tracked
changes pass `git diff --check`.

Assignment revision integration now spans grammar, AST, saved type metadata and
shared ownership transitions. It includes explicit destination initialization,
= versus := effects for scalars/composites, fresh-source rejection, produced
return obligations, partial construction and indexed replacement. The generated
operator nodes preserve CST/spans and use ordinary Program indexing.
