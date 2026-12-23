# Coverage of read-only scalar prefixes

Status: approved by the user and implemented. The technical contract is
[Stage 76](../stages/76-scalar-prefix-coverage.md). Full hex integration remains
blocked independently and is not a completion claim for this optimization.

## Observed problem

The migrated hex nibble helper has four complete return witnesses and 24 checked
prefix witnesses. Decode calls it in loops. Recursive expansion of those prefixes
is expensive even though the helper only reads a scalar and returns an independent
scalar. A combined source client consumed several gigabytes during ownership
replay and was stopped. Parsing had finished; profiling identified ownership
invoke_trace/replay, state cloning and proof expansion.

Do not change the hex algorithm, replace it with native code, erase obligations,
accept a fixed number of loop iterations or skip the ownership stage.

## Approved shared coverage rule

After validating the entire saved primitive graph, a finite read-only scalar
activation can establish prefix coverage through its entry acquisitions and
complete returning witnesses. Its additional checked prefixes need not be
replayed separately at every caller.

Conservative eligibility:

- Synchronous, acyclic primitive CFG; every reachable path reaches a normal exit.
- Parameters, constructed locals and returned value are builtin copy scalars.
  Exclude str, aggregates, partials, closures, futures and native address operations.
- No invocation, native/opaque effect, suspension, sequence operation, capture,
  user cleanup or externally visible ownership operation.
- The complete saved proof has no input writes; each input access is an ordinary
  read through an already validated parameter acquisition.
- Every returned root is an independent definitive scalar, with no restitution
  link to an input or a local that has ended. Constant-policy-dependent returns
  are excluded from this initial proof class.

The caller still validates each argument acquisition with the declared contract,
including exclusivity, availability, retain, read and send requirements. The
callee's complete body is still validated; entry readability does not excuse an
invalid local ownership transition.

With these preconditions, every prefix's only caller-visible permission
requirement is scalar readability already established at entry. Scalar locals
have no contained acquisitions, user cleanup or escaping storage dependencies.
No external write, call or suspension can invalidate that requirement within the
activation. Prefix coverage concerns ownership requirements, not arithmetic
success: generated checked arithmetic and fatal failures remain unchanged.

Keep all complete return witnesses and their construction/return provenance.
Do not synthesize a replacement result address, merge co-live result slots or
change how caller result storage is reserved. The executable graph, C++ emission,
cleanup and storage plans continue through the existing pipeline.

Save the established coverage fact on EffectContract. Functions outside the
proved class retain the existing exact-prefix behavior. No source pure annotation
or alternate compiler/backend path is introduced.

## Required validation

- Scalar helper with several branches and short-circuit conditions: full body
  validates; returning witnesses remain; redundant prefix replay disappears.
- Input writes, borrowed returns, aggregates, native effects, calls, loops,
  captures and suspension do not qualify.
- Read restrictions, repeated acquisitions and invalid ownership in any branch
  still reject. Returned construction addresses/provenance remain available to
  memory planning.
- Preserve the complete hex client as a source-driven regression, including its
  error cases and unchanged-output guarantee. Report stage support separately
  from native execution and measurements.

The initial class is implemented. Its complete-client retry still expanded to
about 5 GiB RSS and was stopped, so this optimization alone does not solve all
remaining caller combinations. MEM-006's earlier-reservation proof is a separate
blocker and remains enforced. Complete caller witnesses remain unchanged;
joining result identities or factoring their replay is outside this initial proof.
See Stage 76.
