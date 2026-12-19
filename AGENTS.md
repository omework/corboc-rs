# Agent instructions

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
