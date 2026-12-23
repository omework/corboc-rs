# Persisted compiler stage artifacts

**Status: reload/resume implementation deferred by the user's subsequent scope
decision.** The compatible-prerequisite reuse contract was approved, then the
user requested inspection-only stage files first so profiling could proceed.
The unfinished reload/codec scaffolding was removed from the compiler. This
document preserves the future design; it does not claim reusable checkpoints.
Requested purpose: execute an existing compiler stage from the
saved successful output of its prerequisites, without replaying those stages.
First use: profile ownership directly from a saved fully typed Program.

## Execution contract

The normal driver and explicit stage execution must call the same stage
implementation. Stage execution loads saved resources, validates their structural
integrity/compatibility, executes the selected stage and atomically saves its
successful result. It never falls back to parsing or reanalysis. Missing,
incompatible, incomplete or corrupt prerequisites are errors.

Proposed CLI:

```sh
corboc-rs build client.crb --save-stages /tmp/hex-stages -o hex-client

CORBO_TIMINGS=1 corboc-rs stage ownership \
  --input /tmp/hex-stages/types.stage \
  --output /tmp/hex-stages/ownership.stage

corboc-rs stage memory \
  --input /tmp/hex-stages/ownership.stage \
  --output /tmp/hex-stages/memory.stage
```

Each explicit command executes only its named stage. Timings distinguish loading,
the actual stage computation and writing. The frozen input includes diagnostic
source text and source coordinates: source files need not remain on disk.
This is explicit stage execution; automatic incremental/watch-cache reuse is
not part of this proposal.

## Saved outputs

| Boundary | Actual saved resources |
| --- | --- |
| Grammar | Compiled productions and recognition indexes |
| CST | Per-source parsed trees, text, paths and spans |
| AST | Per-source typed syntax components, originating CSTs and source provenance |
| Program | Selected source/module/package context, indexed ASTs, node/scope identities and source maps |
| Symbols | Program plus successful symbols, scopes, declaration/usage and named-path bindings |
| Type subpasses | The existing type-analysis draft after each successful subpass, with its exact completion boundary |
| Complete types | Program plus completed signatures, types, concrete contexts, expression/call/body resources and completion marker |
| Ownership | Program plus identities, shapes, primitive programs, contracts, complete guarded proofs, recursive certificates and all shared evidence |
| Memory | Program plus layouts, bounded addresses, reservations, placements, lifetime/reuse witnesses and layout constants |
| Constants | Program plus evaluated constants, dependencies and saved bindings |
| Executable IR | Successful executable IR and its required saved resources/provenance |
| C++ | Emitted source and the saved target/native-build inputs |
| Native | The existing executable output |

Source discovery currently alternates per-file CST and AST construction to find
imports. Preserve that behavior: record the actual per-source results and the
selected module manifest. Do not parse every indexed std file or change import
selection to manufacture a global earlier-stage output. Program assembly resumes
from the saved selected AST/module bundle and retains the original indexing order.

Incomplete type drafts remain explicitly incomplete: an ownership invocation
requires the final successful type boundary. Persisting a completed subpass does
not publish a completed type-analysis result after a later subpass fails.

## On-disk representation

Files carry typed data rather than Debug strings or process-memory images.
Required metadata:

- artifact kind and completed stage;
- format/schema compatibility information;
- the target and relevant build configuration;
- frozen input/source identity and predecessor artifact identity;
- producer compiler identity for reproducibility;
- structural/integrity information for detecting malformed/truncated files.

The first representation is self-contained per artifact. Encode shared objects
once within the file and refer to them by file-local object IDs. Restoring those
objects must preserve aliasing of compiler resources; content equality cannot
merge distinct resource identities. In particular:

- Program type-generation tokens and ownership/memory/constant/backend links
  must remain connected to the same restored generation;
- shared CSTs, conditional value/proof graphs and recursive-model dependencies
  must remain shared, without tree expansion;
- retain all bounds, guards, construction/lifetime/cleanup/restitution/cancellation
  and invocation evidence;
- restore guard/arena namespaces consistently into fresh process-local domains
  so unrelated loaded artifacts cannot accidentally pass foreign-domain checks;
- do not store raw pointers, allocator layout or executable Rust addresses.

Mechanical reconstruction of object tables and indexes is decoding. It must not
rerun symbol/type/ownership/memory/constant analysis or infer missing facts.
Only successful stage boundaries are persisted; ordinary instruction execution
and the evolving ownership state remain unchanged.

## Validated compatibility decision

Permit reuse across compiler rebuilds when the artifact schema and
the prerequisite stages' semantic/resource contracts are compatible. Record the
producer executable hash, but do not invalidate a typed artifact solely because
ownership implementation code changed. Otherwise development of a downstream
stage would unnecessarily require replaying its unchanged predecessors.

Reject changed/incompatible prerequisite contracts or schemas. Keep explicit
stage/contract revisions and structural schema checks; do not silently accept a
previous ownership proof after its validating rules or required evidence change.
The precise codec remains an implementation choice under these constraints.

The exact-executable-only alternative was not selected: changing downstream code
must not alone invalidate saved successful upstream resources.

## Verification

1. Round-trip shared graphs and distinct-but-equal identity tokens; reject bad
   IDs, wrong stages, incompatible versions and truncated/corrupt input.
2. Save/load in separate processes, remove the original sources and run the
   selected stage with no source/stdlib discovery. Earlier stage timings must
   be absent, rather than merely hidden from the report.
3. Resume through memory/constants/IR/C++/native using saved outputs. Compare
   normal/resumed C++ and native behavior, retaining all original proof checks.
4. Verify generation identity checks, independent loaded guard domains,
   recursive proof sharing and transactional failure publication.
5. On the unchanged full hex fixture, save a fully typed artifact once; execute
   ownership directly and profile preparation, primitive lowering, contract
   rounds/bodies, finalizer discharge and publication. Keep load/save costs
   separate from analysis. Do not optimize algorithms during this measurement.
