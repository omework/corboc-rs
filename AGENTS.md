# Agent instructions

## Required reading

At the start of each session, before discussing the project, proposing changes
or editing files, list and read every Markdown file in the repository root in
full, including this file. Discover the files from the working tree so new
documents are included. During the session, read any new or updated root
Markdown files before relying on them.

Check which revisions and amendments supersede older examples. Distinguish
approved rules from provisional proposals and current implementation limits.
Consult the documents before asking the user to revisit a decision.

## Project direction and design authority

Corbo is a Zero Ref language with its own ownership and restitution model.
Preserve that model throughout the compiler. Rust is a comparison point, not
an implicit specification: do not introduce source-language references,
borrowing/lifetime machinery or Rust ownership rules to fill a design gap.
Compiler-managed addresses and backend pointers remain implementation resources
subject to Corbo's validated contracts; they do not introduce source references.

The ambition is to achieve memory safety comparable to Rust while exceeding its
performance. Treat that as a goal to establish through explicit invariants,
correctness tests and reproducible measurements, not an already demonstrated
property. Never weaken safety, bounds, initialization, restitution or cleanup
requirements to obtain a benchmark result or make an example compile.

The user owns language and architecture decisions and is learning through this
project. Make the reasoning understandable: explain the concrete problem, show
small examples, distinguish established facts from assumptions, and describe
tradeoffs in plain language. Challenge an unsound proposal with evidence and
alternatives; do not silently substitute a different design.

- Before changing language syntax/semantics, ownership rules, representations,
  storage strategies or runtime/API contracts beyond an already validated
  decision, explain the proposed change and obtain the user's validation.
- If the agreed model cannot represent or safely execute a construct, surface
  the gap and discuss it. Do not invent a local exception, implicit indirection,
  copy, hidden allocation or alternate execution path as a solitary workaround.
- Apply previously validated decisions consistently. Routine implementation and
  fixes within those decisions can proceed without asking for approval again.
  A design change is not a routine implementation detail.
- Record validated decisions in the authoritative specification and technical
  documentation, then implement and test them through the shared pipeline and
  primitives. Keep unresolved decisions explicit.
- Sibling projects, Rust, C++ and other implementations may inform a discussion;
  they do not override the user's decisions or this repository's specifications.
  Do not import their semantics or workarounds without explicit agreement.

## Shared compiler pipeline — mandatory

Every language feature and every part of its implementation must follow the
same compiler pipeline. Extend the existing stages and representations; do not
introduce a separate compiler path for a particular feature.

```text
Grammar -> parser / CST -> AST -> Program
  -> symbol resolution -> named/declaration type resolution
  -> remaining type analysis (generics, constraints, expressions, calls, bodies)
  -> ownership validation -> memory planning -> constant evaluation
  -> executable backend IR -> C++ emission -> native compilation and linking
```

The driver orchestrates these stages in order. `check` and `emit-cpp` stop at
their documented boundaries in this same pipeline; they are not alternate
implementations. A stage may have no work for a construct, but its prerequisites
and output contract still apply. A feature using existing syntax must reuse its
existing grammar/CST/AST representation rather than invent a shortcut.

- Each stage consumes the saved, successful representations and resources of
  preceding stages. Keep those resources self-contained, including identities,
  values, source locations and facts needed by later consumers.
- Getters and later passes must not invoke earlier passes, reparse source,
  rebuild earlier representations or repeat their semantic work. Reading saved
  AST components or resources for structure, identity and provenance is allowed.
- Lower syntax into the shared representation and primitives of the responsible
  stage. Reuse common validation, ownership, memory and backend machinery; do not
  duplicate their rules in feature-specific handlers.
- Backend emission consumes validated saved facts and executable IR. Do not emit
  a feature directly from source/CST or use raw C++ as a shortcut around missing
  type, ownership, memory or constant analysis. Native/std boundaries require
  explicit contracts represented and checked by the existing stages.
- A failed or unsupported stage must report the affected construct and stop
  dependent compilation. Never bypass it, publish partial success, silently
  change semantics or pretend a later stage supports the feature.
- Track implementation status by stage in the checklist and technical
  documentation. Frontend validation, backend lowering, C++ emission and native
  execution are distinct completion claims. A feature is complete through binary
  generation only when that complete path is implemented and verified.
- Test shared primitives and stage contracts directly. Add source-driven
  integration coverage through the normal pipeline, including native build/run
  coverage when executable support is implemented. Hand-built AST/IR fixtures
  and native harnesses may supplement tests; they do not prove source-to-binary
  support by themselves.

Surface any blocker that prevents correct progress. When it needs a language or
architecture decision, discuss it with the user before implementing dependent
work. Identify the affected feature and stage, the missing representation/contract or conflicting invariant, and the
concrete options. Continue independent authorized work where possible. Do not
resolve a blocker by inventing semantics, adding a parallel pipeline or silently
copying the sibling compiler's approach. Preserve this process consistently as
new features and backend support are added.

See [the stage contracts](docs/stages/README.md),
[the driver pipeline](docs/stages/54-package-driver.md), and
[the implementation checklist](README.md).

## Ownership validation

Read `OWNERSHIP_VALIDATION_PROCESS.md`, `RULES_REVISION.md` and
`RULES_REVISION_IMPLICATIONS.md` before implementing ownership analysis.
Read `ASSIGNMENT_OPERATORS_REVISION.md` as the authoritative assignment
amendment: `=` is definitive assignment/scalar copy; `:=` is temporary
initialization into an eligible uninitialized position. It supersedes earlier
assignment examples and conventions.
CORE-07 supersedes examples that give a struct field a temporary possession.
Require definitive contents on installation, replacement and restitution.
A temporary acquisition from a field still owes the field its value. Keep
tuple, variant and capture obligations outside structs intact. See
[Stage 92](docs/stages/92-definitive-fields.md).
The constant policy in process section 6.6 is implemented but provisional and
explicitly to be challenged; keep that status visible in technical documentation.
Parameter qualifiers follow the colon in fixed `retain read send` order.
Use `value: retain read send T`, `self: read send`, and `|value: read send|`;
`with(retain value)` keeps its existing acquisition syntax. Types are send by
default. The declaration opt-out is `struct Local: !send {}` or
`enum Local: !send { Value }`, replacing `#(thread:transfer=false)`.
The old annotation is rejected. Stored fields, payloads and captures propagate
non-send automatically and transitively, even on unqualified outer declarations;
unused generic arguments do not.
Thread creation belongs to std: its contract requires `send` captures
initialized with `retain`. Branch/join annotations have been removed from the
language and AST; do not reintroduce them as ownership effects or memory-planning
hints. Thread contracts use the ordinary parameter qualifiers.
Async calls acquire arguments at future creation; execution is lazy. Await
consumes the future and restitutes only acquisitions not carried by the result.
Yield/await preserve live scopes, owners, read restrictions and restitution links;
validate destruction at every reachable suspension with the shared finalizer.
Async bodies may call synchronous helpers; blocking offload is the programmer's
runtime choice. Ordinary closures are synchronous boundaries. Futures inherit
send from captured inputs and stored suspension state; async alone requires no
send marker. See process section 10.7 and docs/stages/39-async-validation.md.
Result storage is reserved in the caller's planned datastack scope before the
call, including before a future is created. Keep the output payload separate from
the future state; the future stores only an internal compiler binding. Completion
must not perform a partial definitive move out of a future field. A single return
binding selects existing storage, preserving addresses; source ownership remains
with the callee until transfer. Placement must cover the selected value's full
lifetime. Preserve existing acquisitions and leave unused storage uninitialized.
No executor-provided replacement buffer or relocation at await/take is permitted.
See MEMORY_ALLOCATION.md section 6.5 and docs/stages/61-backend-completion.md.
Boolean words `true` and `false` and control words `return`, `break`, `continue`
are reserved throughout identifier positions.
Keep NAME as lexical spelling and exclude RESERVED_NAME at identifier uses;
booleans must have a unique literal CST rather than compete with names.
Constructors use dedicated `new(...) { ... }` syntax without `fn`, an explicit
receiver or return annotation. `new` is reserved; invocation is `Type::new(...)`.
Reserve implicit self and use the shared initialization-completion operation at
each successful exit. Preserve ordinary assignment/restitution contracts.
Type-level `read` is transitive down through completed struct/enum instances.
Use `: read` or `: read !send`. BeginInitialization postpones only the reserved
self region's intrinsic restriction; CompleteInitialization closes that phase.
Do not export construction privilege or bypass external/stored read restrictions.
Clean has no additional mutation privilege. See docs/stages/40-constructors.md
and docs/stages/41-type-read.md.
The process specification defines the shared ownership representation and
validation architecture; the revised rules define the language semantics.

Ownership validation operates on primitives and the shared representation,
not on a catalogue of language cases:

- Build the representation defined in the specification and run the common
  validation process over it.
- Syntax-specific lowering may translate AST constructs into primitives.
  Exclusivity, restitution, cleanup and destruction checks belong to the
  shared validation machinery, not to individual AST constructs.
- Express behavior through existing primitives and their composition first.
  If a previously unhandled situation cannot be represented, introduce a
  general primitive and define its representation, transitions and validation
  semantics. Do not patch the gap with case-specific validation.
- Update the technical specification and test the primitive's state effects
  and invariants. End-to-end examples verify integration; they must not become
  independent implementations of ownership rules.

Apply this architecture to every language construct, including assignments,
calls, returns, closures, iteration and control-flow exits.

Read-only scalar prefix coverage is approved. Establish it only from a successful
saved primitive proof with an acyclic scalar-only graph, no input writes and
independent definitive scalar returns. Keep input operations value-based: real
arguments may be constants, so temporary acquisition/source-position checks are
not covered by entry readability. Local ownership operations require slots
established by fresh/copy scalar initialization. Preserve all complete return/construction
witnesses and ordinary argument checks; unknown effects, calls, loops, aggregates,
native/address operations and provisional constant operands do not qualify.
Callers outside the class retain ordinary analysis. No return-buffer merge,
result-identity join or synthetic scalar return is authorized. See Stage 76 and STD-012;
this optimization alone is not proof that the full hex client scales.

The following Stages 77–79 descriptions record the historical intermediate
representations. Their proof-preservation requirements still apply, but their
ownership snapshots and pointwise interpretation are replaced by Stage 80 below;
do not restore them in production.

Compact current ownership, effects and lifetime evidence were approved and
implemented using the shared primitives. CurrentOwnership/PositionFacts contain
current initialization, restrictions, bounds, contents and outstanding links;
registered origin/type metadata is not repeated as status events. Acquire/restore
cancels the outstanding debt, not input requirements or write/cleanup effects.
OwnershipCheckpoint contains current facts and summarized AccessEffects, never
cumulative action/trace histories. Keep ordered requirements and complete
return/construction witnesses separately, including each selected callee witness
at its call boundary even when caller outcomes converge. LifetimeEvidence retains
original CFG edges, activations, invocation paths, all construction/return choices,
convergence correspondences and cancellation/finalization proofs. Later stages
read saved checkpoints, ProofOperation and current capture pins directly; they
must not recover them by scanning histories or rerunning ownership analysis.
Scope/owner/tree facts use immutable copy-on-write compiler metadata. Branch edits
and failed transactions cannot modify predecessors or siblings. ProofLog still
shares necessary ordered evidence and releases unique chains iteratively. Keep
all analysis budgets unchanged; never drop states or required evidence to claim
hex success. See Stages 77–78 and STD-012 / OWN-010.

CanBe with shared conditional acquisition relationships is approved. Preserve
mixed availability and correlate each holder with its exact predecessor under
one decision domain; do not reduce mixed to unavailable, union targets independently
or merge physical results. Derived availability is a query cache. All reachable
cases must pass the common primitive engine, with transactional identity rollback.
Keep conditional boolean value snapshots separate from ownership: copies have
independent storage, writes detach equality, and unknown effects invalidate it.
Retain branch predicates in saved contracts, all indexed witnesses and nested
cleanup/cancellation provenance. Current transition interpretation is pointwise;
every canonical case still counts against the unchanged guard. Do not equate
shared packet count with state count or claim hex scales without measurement.
See docs/stages/79-conditional-ownership.md.

The user subsequently approved the Stage 80 evolving-state replacement: one
working scope state, per-resource conditional owner stacks and guard updates,
masking derived from their selected top, and no global combination enumeration.
Save full parent entry context only at child-scope suspension/resumption points;
ordinary instructions must not save before/after ownership snapshots or fact-map
roots. Preserve ended/consumed binding distinctions. Primitive transactions may
journal touched entries temporarily. Publish resolved guarded resource/lifetime
witnesses for memory/backend consumers; they must not replay validation or expand
all cases to regain snapshots. The Stage 79 pointwise description above is
historical, not authorization to retain that execution path. Preserve all
construction, return, cleanup, convergence and cancellation evidence, the ordinary
pipeline and existing analysis guards. The evolving kernel now has a common
Operation dispatcher, dependency-driven settlement, saved value predicates,
committed dirty-resource keys and discriminated owned/constant/vacant slots.
Reuse these operations during the normal cutover; do not add another ownership
validator or publish dirty stack roots as instruction checkpoints. Preserve frozen
receiver region/position/storage identity across index evaluation. Kernel-only
coverage alone is not integration evidence. Stage 80 now records the normal
flow/call/cleanup/proof verification and unchanged-fixture measurement; preserve
that complete boundary when changing the kernel or its consumers. See
docs/stages/80-evolving-scope-state.md.

The evolving instruction cursor uses explicit call and suspension requests.
Drive their saved bodies through the normal dispatcher before resuming; do not
acknowledge a clean request without executing it. Preserve pre-entry argument
ending memberships, isolated callable slots and explicit caller result bindings.
Only an actual suspension/cancellation proof may use `SuspendedContext`; its
private ledger clones are not authorization for ordinary instruction snapshots.
The control frontier stores activation/cursor/guard only and does not itself
prove loop convergence. Saved guarded columns preserve their field and query
guards separately; never turn compatible memberships into independent unions of
restitution targets. These components do not establish normal cutover or hex
scalability by themselves. See Stage 80.

Stage 80 now runs normal primitive flow and publishes GuardedBodyProof resources.
The concrete worklist/canonical-world/checkpoint helpers described in historical
Stages 77–79 are test-only oracles, not a production fallback. Read current Stage
34/80 before editing flow or consumers. Preserve explicit CycleClosed equations,
construction component paths, guarded insertion membership, guaranteed frame
ancestry, exact native access requirements and actual cleanup invocation origins.
A converged successful proof is reused for Program publication. Recursive callable
contracts use saved parametric input modes, guarded return fields and prefix
requirements with bidirectional factored simulation certificates. Preserve the
immutable model/witness dependencies, including explicit bottom assumptions;
publication requires the complete fixed point and finalizer discharge. Never
replace it with access-only unions, independent field possibilities, a recursion
depth limit or fabricated return. Normalize evaluated selection roles from saved
coordinates, not raw instance ordinals; never conflate coexisting identities.
See OWN-041/053/054 and Stage 80 for verification and paired hex measurements.
Preserve each action's original observation coordinate; a grouped opcode's first
point is not every action's scope/reach. Prove conditional lifetime containment
with live-resource/pin guards and exact activations, not unconditional unions of
optional frames. Nonreturn proof-context settlement is explicitly nonphysical:
keep the last live frontier and its certificate, but never interpret bookkeeping
Scope/Terminated rows as runtime exits or cursor resets. Literal and dynamic
projection creation must register lexical evaluation; prune only after all loans,
including empty acquisitions, have been restituted. Retained formal roots require definitive entry. Stored struct fields are
definitive under CORE-07. Other permitted payload dispositions stay parametric.


The user clarified that callable analysis is scheduled by levels, starting from
main: check the current body/frontier through callee contracts, collect callees
without entering their CFGs, complete the level, then check those bodies in the
next frontier. This supersedes the earlier dependency-first per-callable account.
Candidates may be assumed in private caller drafts, with explicit saved proof
dependencies; public success requires later local conformance, all call references,
recursive certificates and finalizer discharge. A drained queue is not proof.
Keep current input/output/source/activation/invocation relationships and every
call witness even when BodyKeys are deduplicated. Missing contracts must stop the
new level worker; it must never secretly walk a callee graph or fabricate outputs.
The user approved contract-created state entries. Finite construction candidates
now reserve/initialize fresh invocation-local entries, including constructor and
variant roots with temporary component obligations. They preserve original
construction/exit coordinates and require later local conformance. Do not revert
to treating fresh results as an unapproved scope question. The level draft is
still not the production driver: general calls, guarded return choices and loop
proof composition are not represented by its restricted construction recipe.
Do not claim cutover or profile the interim scheduler as the new approach. The
remaining output-role proposal is in docs/design/callable-output-roles.md and
requires review before replacing that representation. Symbolic input-dependent
length/bounds expressions remain deferred. See
Stage 81 and docs/stages/82-callable-levels.md.

## Provisional return contracts

The user approved isolated per-body proof/identity tables and explicit per-call
input/result bindings resolved after the callee is checked. Implement independent
bodies of one level with bounded workers over frozen semantic resources, private
evolving states/guard domains/identity arenas and a real level barrier. Namespace
local IDs; never clone the global allocator into workers, equate local indices
across bodies, lock the complete validator and call that parallelism, or drop call
occurrences when deduplicating BodyKeys. Publish completed tables immutably and
retain each invocation's exact input/result/construction/lifetime provenance.
See docs/design/level-proof-composition-and-workers.md. The draft now has isolated
workers and saved call links; this is not production cutover or complete physical
proof substitution. Keep those claims separate.

The user subsequently redirected work to profiling the parallelized current
ownership validator and clarified: a retained value cannot be assigned to an
element that must be restituted. The earlier modified-parameter example and
annotation proposal are parked in docs/design/parameter-poststate-contracts.md;
do not reopen that question or introduce its syntax to complete a benchmark.
That production worker experiment was profiled and then explicitly reverted at
the user's request. `OwnershipAnalyzer` must currently run sequential dependency
components with its ordinary checker and complete recursive/finalizer proofs;
do not restore production worker dispatch or worker-count configuration. Preserve
the historical profile and the separate strict draft's approved representation.
The draft is not the production pipeline or an authorized replacement for it.

The user approved implementing provisional `#(return: ...)` suffix annotations.
Place them after the return type, immediately before the body; formatter style is
one new line with the opening brace after the annotation. Methods include self;
constructors have an implicit result. `value`, `a | b`, `(a, b)` describe identity/
containment relationships with inputs. Preserve acquisitions and restitution.
Keep syntax and semantics provisional, discuss concrete new cases, and never
force a construct into the current notation to finish a test or benchmark.

Declared contracts come from signatures and annotations. Body analysis checks
conformance and retains actual construction/lifetime evidence separately; it
must not secretly infer a richer public contract before main-first checking.
An omitted relationship denotes an independent named result. Internal/inferred
callable interfaces without a declared relationship must not be interpreted as
that independent default. Keep position-based contracts in saved type/callable/
call resources, including receiver provenance and generic specialization.

Return annotations are definition-level sets of permitted source paths and may
overapproximate the body. Do not require every declared alternative to occur or
diagnose a valid `a | b` contract as incomplete because it lacks a flag mapping.
The user removed conditional `when` clauses from return annotations. Keep only
source paths, alternatives and joint groups; reject the former guard syntax.
A known Boolean input alone cannot correlate a declared source with that value.
While the result lives, neither a nor b can be accessed unconditionally under a
broad a | b contract. Runtime masking remains the actual selected owner stack;
do not mark both as actually acquired. This deliberately
restrictive caller policy encourages clear ownership flows. Saved syntax/type
metadata and body conformance are implemented; enforcement through signature-only
call application still belongs to the unfinished level cutover.

Independent paths are approved under explicit return annotations: a source is
permitted, not required on every path. Together `(a,b)` still requires both when
inputs are carried; fully independent paths are permitted. Exact field paths
are approved, including `self.value`, `a.left | b.right` and `(a.left,b.right)`.
Save formal positions and resolved field declaration identities, never reduce a
field to its parent or a group to independent per-input possibilities. Use
`partial data` for a proper descendant, including a sequence item or an
active enum payload. `in scope(i: unique)` requires a verified selection
key and disjointness from every conflicting live acquisition. Reuse normal
region checks and owner stacks through restitution. Preserve frozen keys,
guarded projection witnesses and exact input bindings. Direct array-path,
variant-path and capture syntax remain unselected.
Return conformance reads saved guarded storage and current predecessor links,
with one reachability guard per position; it must not enumerate state combinations
or scan action histories. Preserve original predicate bindings and exact successful
body-proof identity. See RETURN_CONTRACTS.md and docs/stages/83-return-annotations.md.
Main-first cutover and a successful new full-hex profile remain pending.

## Physical memory planning

Every concrete stored type must have a finite compile-time layout. Never break
a recursive stored-field or future-state cycle by silently replacing a field
with a pointer/link or removing its inline representation. Reject such cycles
with RecursiveLayout. Indirection must follow an explicit source storage form or
an explicitly defined finite type representation; names such as A, Mow or Handle
grant no special layout. Ordinary ownership/placement links do not make an
otherwise infinitely sized type valid.

Read `MEMORY_ALLOCATION.md` before changing allocation strategy. Memory planning
consumes saved successful type/ownership resources; never rerun earlier stages
inside the planner. Use shared AddressId trajectories and structural relationships,
not AST-case ownership checks. Keep reserve, construct, transfer/restitution,
clean/destroy and release distinct. A static allocation site is not a runtime
instance. Proof rows are witnesses, not a linear executable instruction list.

Preserve stable live storage and prove every cursor reset safe. Ordinary interior
holes are never indexed/reused; pools alone may eventually manage such holes.
Reserve parent/result/frame storage before child construction and scope entry
where required. Decline unsafe placement and report unresolved escape planning
when no valid baseline exists. Never silently relocate live values or infer a
std resource contract from a type's spelling. Current layouts use an explicit
compiler ABI, not Rust/native C++ layout. See docs/stages/42-memory-layouts.md
through docs/stages/45-memory-placement.md.

Unsized sequence types `[T]` imply growing storage.
For `data: [u8]` or `elements: [T]`, the sequence descriptor belongs to the
struct's fixed-size representation and its elements occupy a separate exclusive
fixed-capacity region. Initialized length can grow within that capacity. Do not
introduce a `growing` qualifier or require container annotations/name recognition
for this behavior. Global datastack region_size is the default; the nearest active
block stack_region max_size overrides it. Each field keeps its own region and
creation-time capacity across transfers/scope exits. Capacity is allocation data,
not a fixed-array type argument. Use shared sequence initialization and element
finalization contracts, with whole-region reclamation. See memory specification
section 4.4.1 and docs/stages/46-sequence-regions.md for implementation boundaries.

Bounded addresses are compiler resources exposed through Program::addresses().
Keep symbolic ownership AddressIds separate from physical-plan MemoryAddressIds;
resolve names using saved symbol/owner facts, never by rerunning earlier passes.
Every memory access uses size/bounds/alignment and checked arithmetic. Derived
byte views can narrow, never widen. Region limits belong to address bounds;
sequence descriptors contain backing address and initialized length only.
Regions use ordinary Reservation records/events, including owner-attached async
storage. Preserve forbidden tails outside usable bounds and charge them through
the same datastack cursor. Overflow is a fatal runtime failure, not a recoverable
source Result. The numeric model tests the contract; do not claim OS protection
or generated C++ exists. See docs/stages/47-bounded-addresses.md.

Flat coverage is published by Program::addresses() from saved ownership witnesses.
Use PositionCoverage/BoundedRegion with typed paths and existing MemoryAddressIds;
never replace disjoint permissions with their enclosing byte span. Keep holes,
zero-sized identities and enum conditions. Runtime-sized coverage uses saved
initialized-backing recipes, not fabricated numeric bounds or payload capacity.
Resolved coverage preserves existing reservation tokens across numerical address
reuse. This is physical coverage, not another ownership/restitution validator or
source reference type. See docs/stages/63-flat-coverage.md.

Datastacks first reserve virtual address capacity. Slot reservation, address
derivation and frame/result binding must not commit payload pages. In the numeric
model, checked access commits only the sparse pages touched by its full span,
never the prefix across unused payload or tails. Keep commitment independent of
construction and initialized extent. Whole guard pages stay uncommitted; subpage
tail bytes remain inaccessible through bounds even when payload shares their
page. Release/reset and whole-dead-suffix page reclamation are separate. Preserve
virtual capacity, stable addresses and live boundary pages. See
docs/stages/48-virtual-memory-model.md; physical OS integration remains backend work.

Use the shared linked-reservation fallback for occupied inline destinations.
Keep Attached(ReservationId) identities separate from mutable holder links;
match saved source sites and lexical invocation paths across caller boundaries.
Preserve call-boundary proof rows during contract replay. Read saved graphs for
source coordinates; never compare a replay ordinal or another body's point to
the current CFG when proving a hoist. Reserve dependencies before construction,
preserve creation capacities and existing action order, and reject unbounded
repeated sites without a finite storage proof. See docs/stages/49-linked-placement.md.

Type layout properties `T::SIZE` and `T::ALIGN` are compiler-owned usize constants
for each concrete type. Preserve symbolic query origins through type/ownership
passes; physical layouts publish their numeric values. Reuse the compiler ABI,
never host/native sizeof. Exclude sequence backing capacity and forbidden tails
from SIZE. Use exact BodyKey context for generic values. See
docs/stages/50-type-layout-constants.md.

Compile-time constant evaluation is a separate pass after current memory planning.
Consume saved typed expressions, NumericLiteralValue payloads and numeric layout
queries; never reparse literals or invoke previous stages. Preserve canonical
constant keys and concrete generic owner identity through immutable operands.
Struct body-typing contexts are data contexts, not runtime ownership programs.
Keep checked arithmetic, dependency/cycle diagnostics, transactional publication
and memory-generation invalidation. The ownership constant policy remains
provisional, to be challenged. See docs/stages/51-constant-evaluation.md.

The minimal native runtime is in stdlib/native/runtime/ (C++17 with a versioned C ABI).
Keep native ABI metadata separate from language value layouts. Use shared bounded
reservations for ordinary values and regions; Pool/A remain std facilities.
Generated callbacks perform typed construction, result transfer, restitution and
finalization; the runtime handles storage leases, OS backing and task execution.
Preserve lazy creation, local non-send execution, stable per-task workspaces,
poll exclusion, remembered wakes and cleanup before storage release. Scheduler
replacement is a startup operation; runtime owns registered worker lifetimes.
Read docs/stages/52-native-runtime.md and stdlib/native/runtime/README.md before changing it.
Do not claim source bindings/emission or untested platform execution exists.

Native runtime ABI 3 preserves initialized bounds and optional original growth
authority in shared position-binding metadata. Range-derived bindings have no
growth authority; never recover it from a containing reservation or raw address.
Keep the language sequence descriptor unchanged. Read
docs/stages/72-native-growing-bounds.md before changing native growing bounds.

Finite sequence append/index execution consumes saved SequenceInsertion and
LayoutTable::sequence_cell resources. Do not recalculate cell ABI in the backend.
Capture selected receiver identity before index evaluation, freeze the selected
binding, and preserve invocation provenance. Read len/capacity contracts are
approved: initialized count and authorized capacity in items; derived ranges
report only their narrowed extent. Queries use ordinary read acquisition, without
a metadata exception for partial whole values. Preserve typed incoming-prefix
finalization alongside exact guarded insertion identities. General repeated
contents, initial extents across opaque results and dynamic composite identity
remain explicit gaps. See docs/stages/75-sequence-execution.md and Stage 91.

## Backend guarantees

Read BACKEND_OPTIMIZATIONS.md before changing backend access promises or native
build profiles. Consume saved ownership facts; preserve pointer derivation,
bounded lifetimes, sparse page commitment and required semantic operations.
Expose restricted/non-null access systematically from validated ordinary
acquisitions, independently of page commitment. Resolve virtual pointers without
committing payload and request backing only at actual checked accesses. Do not
introduce checked/exclusive function dispatch or re-prove aliasing/nullness.
Generated code is exception-free; runtime handlers remain enabled behind
non-throwing C ABI boundaries. See docs/stages/55-backend-optimizations.md.
Composite execution uses saved component-cell layouts, bounded places and original
source CFGs; never copy native C++ structs to implement Corbo aggregates. Keep
address-sized links separate from native capability metadata. Normalize proof
witnesses to dense static resource slots while allocating fresh runtime instances.
Retain cleanup invocation provenance through traversal and replay; execute each
saved clean body once, preserving child finalization and storage release order.
See docs/stages/56-composite-backend.md.
Enum execution uses saved declaration-order discriminants and original selection
edges. Proof narrowing never writes a runtime tag. Preserve ordered variant
guards and parametric incoming finalization dispositions: retaining a wrapper
does not convert its temporary payloads into definitive possessions. Keep
callback evidence through contract-replay exits and use exact owner identities.
See docs/stages/57-enum-backend.md.

## Native and std implementation boundaries

Native @c, @c++ and @asm blocks require an enclosing unchecked block.
Use addrof, never the legacy addr spelling. addrof and valueof<T> are
unchecked-only operations on actual storage; valueof does not allocate or
implicitly duplicate the value. C++ address inputs are constant pointer bindings
(void* const), while writes through a valid pointer remain possible under the
applicable contract. Constness of the pointer does not make arbitrary native code
safe: unchecked explicitly places responsibility for invalid accesses, casts and
contract violations on its author and can cause undefined behavior.

Keep std and runtime implementations, including native code, visible in std source.
The compiler retains semantic validation and automatically generated code (ABI
adaptation, finalization and state machines), not hidden collection algorithms or
native implementations selected by type names. Native code cannot silently erase
ownership obligations or manufacture a restitution origin. Reuse shared primitives
and saved address/layout facts; unsupported native stages must stop compilation.
See docs/stages/65-native-blocks.md for current boundaries and tests.

## Generic constraints

Use `#(type:T is A | B with {...})`: optional `is` precedes optional `with`;
allowed types and method requirements are conjoined. Functions, methods, structs
and enums share annotation registration. Keep resolved restrictions in signatures
and consume them through shared constraint operations for explicit/inferred and
concrete generic arguments. Do not re-resolve annotation syntax in later stages.
See docs/stages/58-type-alternatives.md.

## Bracket range access

`data[x..y]` passes two integer arguments to the instance `range` method.
RangeAccessExpression contains its AST-built ordinary call; later stages consume
saved call/type/ownership resources and never reconstruct it. Keep index(i)
separate. No Bound/Range wrapper or type-name-based storage contract is implied.
Actual interval storage and bounds semantics belong to the implementation/API;
use shared resources and primitives when extending interval selection.
See docs/stages/59-range-access.md.

Byte interval selection uses saved primitive interfaces for actual `[u8]`, not
String/Vector name recognition. Keep label-to-position mapping in the existing
scope maps, fixed storage identity, mutable initialized bounds and same-type
partial transfers. Derived bounds may narrow, never widen; original growing
bounds advance within fixed capacity. Empty intervals mask no bytes but have
distinct live restitution links. Reuse shared transitions and physical backing;
selecting a range creates no backing copy or payload commitment. See
PARTIAL_RESOURCES.md and docs/stages/60-byte-intervals.md.

## Project articles

`articles/` is tracked project content. Include its additions and edits when
committing all project changes; do not exclude it as unrelated untracked content.
Preserve user-authored articles unless edits are requested.

Explicit `()` types/values reuse semantic Unit, with no inferred function result.
Functions with no returned value retain `fn main() {}` syntax. QuestionTyping saves
the propagation target; when success specializations differ, rebuild only the
failure wrapper using shared Unpack/Aggregate/Finish primitives, preserving payload
storage and obligations. See docs/stages/66-unit-and-propagation.md.

## Current error policy and deferred design

Errors are ordinary explicitly declared types. Functions return their declared
error type. Ordinary `?` requires compatible failure payloads and never chooses
`from` or absorbs an error automatically. A programmer may call an ordinary
conversion method explicitly; no from method is mandatory. Do not synthesize
ErrorValue or special-case a std::Error declaration in symbol resolution.

Automatic cumulative absorption, Error::new/with/of and unpublished-result
promotion are deferred. Preserve the discussed ideas in
[the design record](docs/design/error-absorption.md); they are not permission to
implement relocation or to change stable-address rules. Physical placement,
callee ownership and caller identifier association are separate. Existing caller
result reservations remain the implementation baseline. Resume std using ordinary
declared error types through the complete shared pipeline. See ERROR_HANDLING.md
and docs/stages/68-error-conversions.md.

## Issue tracking

Record every discovered compiler/std issue and its fix or unresolved status in
`docs/ISSUES.md`. Include a reproducer, affected stage, cause when known, fix,
coverage and limits. Keep open issues and deferred design distinct from verified
fixes. Add source-driven regressions; never delete a failing combination from
the record merely because another supported example passes.

## Current profiling priority

The user explicitly prioritized profiling the unchanged full hex client to
optimize the pipeline. Record further questions unrelated to obtaining that
profile in docs/design/deferred-contract-questions.md for later discussion rather
than interrupting profiling. The approved prohibition on escaping local read-
restricted results is recorded there with implementation deferred. Do not invent
new return syntax. Label measurements with the actual current producer; do not
claim signature-only caller enforcement or main-first cutover is complete.

## Semantic ownership / memory consumer boundary

Apply resolved memory mutations to evolving state during the execution-flow
walk. Use saved ownership facts directly and produce executable operands and
physical memberships at their original coordinates. Do not restore separate
ownership-consumer preparation or lifetime projection passes. Physical placement
and linking may need all symbolic plans first. Preserve guarded interference,
activation-specific holds and every cleanup, cancellation and reset obligation.
See [Stage 96](docs/stages/96-flow-memory-state.md).

The user subsequently requested removing memory-planning information gathering
from ownership analysis and profiling only its state/validation work. Preserve
semantic guarded evolution, original events/identities and all return, recursive,
cleanup and cancellation checks. Executable operands, metadata/callback recipes
and physical lifetime/capture inventories are now prepared in the memory stage
from the successful saved semantic proof. `MemoryOwnership` owns these derived
views without mutating semantic proofs or their certificate links. Backend and
physical capture/reuse consumers must read those prepared views. This supersedes
the earlier requirement that ownership precompute those consumer-only resources;
it does not authorize rerunning ownership, snapshots, omitted checks or a second
compiler path. See docs/stages/84-semantic-ownership-boundary.md.

## AST ownership mutation interface

Write authorization belongs to a separate Permission pass, as clarified by the
user. Do not add RequireWritable to the ownership mutation stream or make that
future pass a prerequisite for implementing state-only ownership validation.
A scalar content write such as `value += 1` can have no ownership-record delta.
Ownership still checks active owners, availability, initialization, restitution
and valid scope exits. Preserve qualifier metadata for its responsible consumer;
this separation does not make read restrictions disappear from the language.
The Permission pass itself is separate work, not part of this ownership task.

The user selected inherent `scope_mutation(&self) ->
Option<OwnershipScopeMutation>` methods on AST components/enums, with no context
object and no ownership method added to `Component` or another trait. Return
direct binding/value/owner-stack field updates, not an Assign/Transfer opcode
for OwnershipState to interpret. Include the source expression's NodeId on
value-targeted stack updates; the state maps it to the current scoped value and
exact position. Keep repeated evaluations/invocations distinct.

Use AST facts that are already known. Copy versus transfer follows the resolved
right-operand type, not a runtime condition. Where the source AST does not hold
that fact, mark the concrete input to be resolved by the upper stage from saved
resources. Do not blindly defer known syntax effects or introduce a generic
resolution framework. Missing prerequisites are not None and cannot be applied
as successful no-ops. No partial batch may be applied. None describes no direct
record change and does not waive access, initialization or finalization checks.

The initial producer API and the concrete checked batch applier are implemented;
the RHS type/disposition connection is now consumed by the normal dispatcher.
AST RHS requests carry exact operand IDs; typed lowering completes them once
from saved concrete facts. Require the saved batch at every production source
assignment, and preserve the common destination/finalization/install ordering.
Do not restore an unprepared RHS fallback in the compiler. See
[Stage 89](docs/stages/89-rhs-mutation-completion.md).
The original Stage 88 endpoint reuses the prepared flow adapter and evolving kernel,
applies saved signatures main-first and checks bodies at subsequent levels. It
returns counts, not OwnershipInfo or physical construction/lifetime evidence.
It must stop on unrepresented interface/loop mappings, with no body-walk or
legacy-validator fallback. This endpoint is not complete AST-batch integration
or normal-driver cutover; see [Stage 88](docs/stages/88-state-only-ownership.md).
Its count-only result cannot replace the saved proof required by later stages.
See [Stage 87](docs/stages/87-ast-ownership-mutations.md).

The subsequent normal cutover is now in progress: OwnershipAnalyzer::resolve
uses analysis/mutations.rs; resolve_equations is test-only. Do not restore a
production fallback. The full hex client builds and exits 42, but the broader
regression suite still exposes unsupported contract mappings and proof-consumer
connections. Do not mark the cutover complete or treat a drained queue as a
recursive certificate. Stage 91 connects the existing recursive equations,
guarded continuation bindings and finalizer discharge to this producer. Keep
the induction tied to the exact successful body and frozen hypotheses. Preserve
tag guards and outstanding memberships when a mutable call changes contents.
See [Stage 91](docs/stages/91-recursion-and-call-state.md).
The user approved result-resource memberships. The live kernel and signature
adapter now attach evaluated resources without choosing result fields; preserve
all member guards, original stacks/bounds, lifetime pins and exact later call
proof links. Saved member edges are not physical child coverage. The complete
source/native regression boundary remains unfinished. See [Stage 90](docs/stages/90-normal-mutation-cutover.md). Returning
a scalar constant materializes a new owned scalar using the existing primitive;
ordinary owned scalar returns preserve their obligations. The broader constant
policy remains provisional and to be challenged.

## Local ownership tracking and saved queries

The user approved removing the redundant derived evolution representation.
Production ownership keeps its one evolving local state and conditional owner
stacks. Save committed changes to individual source fields and exact original
witnesses, not eager histories of derived availability, read/masking flags or
predecessor relationships. Typed saved-resource columns are now read views over
that journal and the same conditional stack graph. Reuse the common position
query equations; do not introduce a second validator, replay instructions or
reconstruct whole environments for consumers. Lazy query caches are not an
instruction recording path. Scope/control metadata and identity candidate indexes
are not access permissions. Preserve exact guards, ended/consumed distinctions,
exports, frozen receivers, link coherence, cycle/recursive certificates and all
native/cleanup/cancellation checks. Keep query Boolean IDs and caches isolated
from the live arena; restoring a borrowed stack graph must restore its live query
caches. The old derived publisher is a finite test-only oracle. See
[Stage 85](docs/stages/85-local-ownership-tracking.md).

Saved-query caches may evict disposable answers, never facts or proof evidence.
Short-circuit only when presence/query reach is proven false; mixed CanBe paths
still require the exact shared equations. Validate domains and point identities
before a false-query shortcut. Activation ancestry is immutable identity metadata,
not an instruction state snapshot. See PERF-005 and Stage 85.

The local journal records the already-current visible value once per committed
field change, with explicit disappearance and original declaration/namespace
identities. Later reads use direct resource/timeline lookup; do not make consumers
resolve scope overlays again. Keep the live kernel's transactional scope behavior
and every conditional fact/link unchanged. This normalizes individual field
updates, not a map or per-instruction state snapshot. See Stage 85 / PERF-005.

Saved field readers must retain canonical equal-value coalescing: OR guards only
for exactly equal values of the same field, and reject overlapping distinct
values. Do not combine different owners/addresses/input predecessors, independent
fields or observable witnesses. Preserve source/query guard separation. The
finite oracle must check canonical counts as well as logical equivalence. See
PERF-006 and Stage 85.
