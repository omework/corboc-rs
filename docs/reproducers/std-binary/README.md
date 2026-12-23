# Guarded byte access on known empty input

Status: blocked std migration candidate, OWN-011. Not an installed std API.

[binary.crb](binary.crb) ports byte and canonical boolean reads/writes from the
reference binary module using ordinary Corbo sequence primitives. It needs no
native implementation or compiler-recognized type. Wider formats remain pending.

[empty.crb](empty.crb) is the minimal failing client. The read_u8 implementation
returns BufferTooSmall when len is zero, before its read of index zero. Applying
its saved contract to a known empty input nevertheless attempts the indexed path
and reports ownership Bounds(OutOfBounds). The module itself checks successfully.

The saved ordinary binary-expression primitive model currently treats this
length comparison as an unknown boolean. Its requirement witnesses also do not
carry a numeric length predicate controlling that access. This is a conservative
proof gap; it is not evidence that the checked source must access an empty buffer
at runtime. Neither a type-name special case nor weakening the static bounds
rule is an authorized fix. A shared solution must carry guarded access
requirements and saved length/comparison relationships, preserving unconditional
invalid-index rejection and executable bounds checks. This further data-flow
precision has not been implemented in the compact-storage batch.

[client.crb](client.crb) preserves the complete attempted native regression:
byte and bool round trips, trailing-byte preservation, caller input restitution,
narrowed ranges, invalid boolean errors, empty reads/writes and unchanged output
on errors. It first failed at ownership before emission. It has not been reduced
to a smaller positive combination to claim migration completion.

The default package regression checks the candidate module and confirms that the
minimal client's normal build fails at ownership without publishing an artifact.
The full native expectation remains explicitly ignored under OWN-011. Staging a
temporary std with Result and this candidate uses the ordinary package driver;
no alternate parser, checker or C++ lowering is provided.

See [the issue ledger](../../ISSUES.md) and
[Stage 78](../../stages/78-compact-ownership-evidence.md). This blocker was observed
when std resumed after the full hex measurement; it does not invalidate the
successful existing ownership/backend/runtime regression suite or establish that
the full hex state-budget and placement blockers are repaired.
