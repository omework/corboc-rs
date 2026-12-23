# Shared coverage of read-only scalar prefixes

## Inputs and publication

Ownership contract formation consumes CallableEffects, the successful FlowResult,
OwnershipIdentities and TypeTable already built in the same pass. It does not
parse syntax, repeat type analysis or run another validator. EffectContract saves
an optional ScalarPrefixCoverage fact containing the reachable CFG blocks and
concrete return type. Accessors read that saved fact.

The full body must validate before this fact can be established. Program
publication remains transactional; the contract equation fixed point, finalizer
checks and final body validation remain required. This is an analysis optimization,
not a source qualifier or new ownership rule.

## Eligibility proof

The initial class is deliberately narrow:

- Synchronous, without captures or descriptor parameters. Every input and the
  return type is a builtin scalar; str and native addresses are excluded.
- The reachable primitive CFG is acyclic. Every reachable leaf is a normal exit
  carrying a value. Forward joins are allowed; missing edges, reachable halt,
  nonreturning paths and cycles decline the proof.
- Inputs are used through value reads, scalar copies and computation. Moves and
  acquisitions are limited to local slots: the whitelist can initialize those
  only from fresh/copy scalar values or other such locals. This preserves the
  owned local positions even when a caller supplies a constant operand.
- Temporary assignment, CheckTemporarySource, expansion and legacy position-only
  writes decline the proof. Calls, native effects, addresses, suspension,
  sequences, aggregate construction, selection and unknown instructions also
  decline it. Only whole scalar places participate. Local definitive assignments,
  finalization and scope entry/exit retain ordinary validation.
- Saved proof rows must belong to this activation, with no nested invocation
  path or foreign body context, including implicit finalization callbacks.
- Saved states contain scalar leaf owners, no input writes, and no constant,
  capture or selection resources. Inspecting all before/after/prefix/exit states
  prevents an input mutation through an intermediate scalar acquisition from
  being classified as a harmless local assignment.
- Every returned root is available, initialized, definitive, independent of all
  inputs and bound to its own storage identity. Borrowed returns and retained
  input returns do not qualify. Constants remain outside this proof class while
  the constant policy is provisional and to be challenged.

The shared transition engine still validates all operations. Eligibility does
not make an invalid read or aliasing argument valid. A callable outside this
class continues through ordinary prefix/return contract analysis.

## Prefix coverage

Once the class is proved, entry acquisition establishes all caller-visible
permissions needed by its scalar-only prefixes. Local scalar values carry no
contained acquisitions or user cleanup, and the graph cannot write an input,
call foreign effects or suspend. The contract can omit separately replaying
those redundant prefixes.

All complete return traces remain in the existing returning-outcome table, with
their construction, boundary and return provenance. No replacement result,
source-level scalar return copy, result-buffer merge or new calling convention
implements this optimization. Replay of a completed witness still validates its
actual argument positions and restrictions. Checked arithmetic remains in the
executable graph; prefix coverage is not a proof of arithmetic success.

Functions outside the class retain ordinary exact-prefix analysis. Complete
caller traces continue to contain the original helper witnesses. This initial
optimization does not join their result identities or change how callers retain
and replay completed branches.

The existing contract resource bound still applies. No fixed recursion count,
iteration cap, hidden native helper or skipped stage is introduced.

## Validation and limits

[Source-driven ownership tests](../../src/ownership/scalar_coverage_tests.rs)
compare optimized and ordinary complete return tables and effects. The nibble
helper retains four return witnesses and drops its 24 redundant checked prefixes.
Tests reject input writes, borrowed/retained input returns, calls, loops,
aggregates, constants, async, native effects, descriptor inputs and incomplete
proof/CFG evidence. Invalid body accesses, repeated argument acquisitions and
read violations still fail without publication. A joined-branch constant
regression preserves ConstantAssignment when a temporary acquisition occurs
on only one path; owned prototypes alone cannot discharge that precondition. A caller regression keeps the ordinary two caller return witnesses and all
four distinct helper witnesses in its saved proof. A generic-body regression
instantiates the same retained-parameter function for i64 and a struct: only the
independent scalar-copy result receives coverage. The fact belongs to the exact
concrete BodyKey, not to the source template as a whole.

The real hex candidate remains under [its reproducer directory](../reproducers/std-hex/README.md).
Its isolated module still stops at the independent repeated-result placement
proof (MEM-006). The first complete-client retry after scalar-helper prefix
coverage still grew to approximately 5 GiB RSS in 33 seconds and was stopped.
That measurement shows that removing those prefixes alone does not close
STD-012. Subsequent diagnostics and full-suite results are recorded
in [the issue ledger](../ISSUES.md); no hex native completion is implied by
eligibility tests or an isolated module check.

The proposed next representation change is
[shared immutable proof snapshots](../design/shared-proof-snapshots.md). It is
awaiting separate validation; the scalar-prefix implementation does not introduce
copy-on-write snapshots or joined result identities.

Validation: the full cargo suite passed 1,181 library, 115 backend, 25 package,
3 runtime and 2 documentation tests (1,326 total), with the complete hex client
explicitly ignored for STD-012/MEM-006. Seven new source/proof regressions cover
the class and its boundaries. After adding the final activation-locality guard,
all 249 ownership tests passed again, including those seven. Scoped formatting,
local documentation links and diff checks pass. Native evidence is macOS ARM64;
no full hex native execution or other-platform execution is claimed.
