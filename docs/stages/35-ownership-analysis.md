# 35 — Ownership analysis and callable effects

Implementation: [analysis.rs](../../src/ownership/analysis.rs),
[lowering.rs](../../src/ownership/lowering.rs),
[control.rs](../../src/ownership/lowering/control.rs),
[protocols.rs](../../src/ownership/lowering/protocols.rs),
[effects.rs](../../src/ownership/effects.rs),
[cleanup.rs](../../src/ownership/cleanup.rs), and
[shapes.rs](../../src/ownership/shapes.rs).

The assignment conventions in this page are amended by
[Stage 36](36-assignment-operators.md): = is definitive transfer/scalar copy,
while := explicitly acquires temporarily into an eligible uninitialized position.

## Pass contract

```rust
OwnershipAnalyzer::new().resolve(&mut program)?;
let info = program.ownership().unwrap();
assert!(program.has_ownership_validation());
```

Input must have `Program::has_type_resolution() == true`. The analyzer reads the
indexed AST, existing symbols/scopes, saved type tables, contextual member/call
links and concrete `BodyTyping` resources. It never invokes a parser, AST builder,
resolver, inference session or earlier analysis pass. Missing data is a failed
proof, not a request to reconstruct that data.

Before allocating draft shapes or compiling bodies, the analyzer checks existing
active AST components for unsupported synchronization annotations. Both
`LockAnnotation` and `LockOnAnnotation` require an explicit runtime effect
contract. The check covers struct declarations, method headers and block AST
metadata, including annotations on unused generic declarations. This is a
feature-support check, not an analysis of an uninstantiated generic body.
Target-excluded components use the resolver's saved inactive IDs and are ignored.
Each rejection points to the original annotation NodeId/span and its enclosing
callable or struct declaration. No annotation payload is silently discarded.

The pass owns draft type/shape tables, one ownership identity allocator, compiled
callable effects and body proofs. Publication is transactional: any compile,
transition, boundary or path error leaves Program unchanged. Successful analysis
installs one immutable `Arc<OwnershipInfo>` resource. It contains:

| Resource | Meaning |
| --- | --- |
| `identities()` | One session's label/address/owner/selection identities and origins. |
| `shapes()` | Cached complete finite ownership schemas generated from semantic types. |
| `effects()` | Reusable callable primitive graphs and resolved clean implementations. |
| `body(&BodyKey)` / `bodies()` | Effects plus symbolic entry/all-reachable-exit proof per concrete callable context. |
| `is_complete()` | Successful validation of the supported active concrete program; never a partial publication. |

`OwnershipError` preserves the declaration, failing source `NodeId` when known,
its existing span and the structured primitive validation error. Failed proofs
have no published mutable ownership state. Raw temporary IDs in an error belong
to the failed analysis; use its source origin for diagnostics/navigation.

## Semantic shapes and scope identities

`ShapeBuilder` reads existing field symbols/types, specialized members, enum
variant signatures, tuple types, partial field selections and resolved captures.
Substitution is a pure operation on saved semantic types. It may append canonical
concrete/subgroup types to a draft `TypeTable`; existing IDs and entries are
preserved. Successful publication appends those types without rerunning typing.

A sum's children use `Component::Alternative(variant_symbol, payload_index)`.
They are guarded by the actual variant. An acquisition group uses fields for
captured variables or selected fields. Tuples use static index components.
Recursive nominal graphs stop at a finite boundary marked `ValueShape::opaque`.
That marker survives in the ownership mirror and participates in canonicalization;
it is not a known empty value. `Expand` can materialize the next statically known
layer when selected. Whole temporary acquisition/restitution does not need to
finalize opaque contents. Definitive recursive finalization without a proved
recursive/intrinsic contract rejects the proof. Existing sibling loans do not
prevent an existing schema lookup. Expansion never grants an unselected field of
a partial view.

The resolver now publishes `Program::introduced_scopes(node)`. This distinguishes
a node's containing `scope_of(node)` from scopes it opens, including empty blocks,
callable headers, closure headers, for bindings, let bindings and match arms.
Ownership lowering consumes these saved IDs; it creates no lexical scope tree.

Each invocation has an `ActivationId`. Invoking the same lexical scope recursively
or from a same-scope caller does not make the caller's possessions callee locals.
Normal block entry checks the lexical parent. Effect entry opens an invocation
frame for an existing semantic scope without asserting a lexical caller/callee
parent relationship.

## Lowering and shared primitives

Only lowering dispatches on AST syntax. Every availability, exclusivity, read,
retain, restitution and integrity decision uses the shared engine/boundary
resolver. The graphs contain existing semantic/source IDs and primitive templates,
not callbacks into AST analysis.

- Names/self/fields become places. Existing static member symbols identify fields.
- Fresh literals establish storage. Scalar = initialization copies; non-copy = retains an eligible whole source
  or transports a produced expression result under its existing contract. :=
  acquires temporarily, including scalars, after the common initialization and
  restitution-origin checks.
- Scalar writes preserve the target's current identity and restitution debt.
  Compound builtin writes read operands and produce a value of the saved result
  type. Composite definitive replacement ends the previous possession. `Relocate` keeps
  a parent binding's new possession in its original activation across nested
  evaluation scopes. Field replacement uses the same finalization machinery.
- Tuple/enum construction and closure descriptors compose existing possessions.
  Enum payload construction copies scalar initialization values and preserves
  composite loans. Empty variants construct a fresh value without an argument call.
- `Unpack` atomically consumes a definitive structural wrapper, moving selected
  components with their existing debt/read state and finalizing remaining active
  components. If the wrapper is temporary, selection acquires components and
  preserves the wrapper's restitution obligation. This is consumption of the
  whole wrapper, not retain of a selected field.
- `AcquireView` constructs one partial acquisition group from a saved partial
  type. Nested selected leaves acquire exact source positions. It never permits
  partial retain or converts unselected fields to accessible fields.
- If/while/loop/for/match, let conditions, `?`, return, break and continue become
  primitive blocks and edges with unwind counts. All exits share the same scope
  settlement. Pattern tests precede binding acquisitions. Enum branches refine
  the saved variant domain before accessing a payload.
- Range iteration conservatively models zero or more iterations. Nominal
  iter/next/index operations use saved selected method symbols and contracts,
  then invoke their compiled effect graphs. They are not assumed ownership-neutral.
- Whole and partial `with` scopes acquire positions under their declared
  contracts. Partial selections are supplied by the value-typing pass.

No constant execution or general match exhaustiveness pass is introduced here.
Boolean contents have a two-bit abstract domain; copies/writes/call results carry
that domain by storage identity. Boolean tests and enum tests prune impossible
edges. Numeric/character/string pattern comparisons remain conservative unknown
conditions; every potentially reachable successor is checked. Arithmetic values
are not evaluated by the ownership pass.

## Callable effect programs

Current cutover status is in [Stage 90](90-normal-mutation-cutover.md).
OwnershipAnalyzer::resolve now uses the main-first mutation scheduler. The
dependency-first orchestration described by the earlier state-function and
recursive-equation sections below is retained as a test-only oracle; it is not
a rescue path for an unsupported normal call. Full general mapping/proof-consumer
integration and the complete regression boundary remain unfinished.

`CallableEffects` stores a `BodyKey`, the existing parameter scope, typed parameter
slots/contracts, return type, graph, source origins and captured symbol IDs.
Graphs are compiled once. [Stage 81](81-callable-state-functions.md) derives
initial empty-body/direct-forwarding state-function candidates before checking
bodies. A private validated pair retains the successful local proof; qualified
calls apply its mapping through shared boundary primitives without walking the
callee graph. Other calls still interpret their saved graphs against actual
ownership metadata. Both preserve operation order, field replacement, exact
return destinations and conditional behavior beyond read/write name sets.

Arguments are evaluated and acquired immediately from left to right. The receiver
or callable descriptor is acquired before later arguments. Arguments and returns
use temporary acquisition even for scalars. At invocation, the dispatcher moves
already acquired receipts into a fresh callee activation. It does not recopy them
or consult the callee AST. Actual inherited `read` restrictions are therefore
checked through every nested operation, including an unannotated helper.

Return fields retain their correlated guards without enumerating complete
ownership environments. Header/body
intermediates disappear through common boundary rebasing. Non-returned parameters
are restored or cleaned according to their existing contract. Outgoing debt keeps
its exact caller destination. The receiving scalar assignment may subsequently
copy and end the returned acquisition; the return itself does not copy.

A closure captures at descriptor initialization. Scalars copy then; composites
acquire then. Its body accesses those stored capture positions. Invocation borrows
the descriptor and does not recreate or recopy captures. Bound methods use the
same descriptor model for their stored receiver. Acquisitions remain stored between
calls until their descriptor ends. A surviving value can bypass an ending stored
capture/view position using that position's existing predecessor; an independent
stored definitive capture may be carried by a permitted outgoing value. This does
not allow retaining an arbitrary subfield of a user aggregate.

Concrete generic bodies use saved `BodyTyping` contexts and normalized `BodyKey`s.
Only formal bindings visible at the declaration are retained in a key. Uninstantiated
templates get no fictitious proof. New concrete upstream contexts invalidate the
saved result and must be validated before compilation can use it again.

## Effectful cleanup and transaction exploration

A clean implementation is selected from saved struct members/signatures and stored
by concrete receiver `TypeId`. Its contract must take only temporary self and
return Unit. Default clean is a no-op.

The shared finalizer emits Clean, applies the compiled clean effect program to a
temporary receiver, then rereads the resulting ownership mirror before finalizing
its components. A replaced old field and its replacement are finalized exactly
once at their respective lifetimes. Clean never implicitly discards an external
debt, bypasses `read`, or runs on a temporary possession being restituted.

Clean may branch. Normal flow uses the one evolving ledger and conditional owner
stacks, with touched-field primitive transactions. Ordered actions retain their
guards, actual source coordinates, invocation boundaries and exact predecessors;
there is no production choice-tape replay or instruction snapshot. A cleanup with
no reachable return contributes no continuation. Mutually exclusive cleanup paths
cannot become an unconditional destruction list. Cyclic component equations and
generated finalizers must discharge before publication. See Stages 34, 80 and 81.

## Invalidation

`TypeInfo` owns an immutable generation token. Every successful upstream
invalidation/publication affecting analysis changes that token. Ownership storage
captures it. `Program::ownership()` returns a result only when type resolution is
still complete and token identity matches. Interning an existing type does not
invalidate a proof; failed upstream edits do not invalidate it either.

Cloned Programs may share an immutable ownership result. An upstream change in
one clone replaces that clone's token without invalidating the other clone's
self-contained resource. Analysis-owned type extensions preserve all previous
TypeIds and keep completion, then stamp the result with the extended generation.

## Standard-library threads and memory planning

Thread creation is a std API contract: thread captures must satisfy
`send` and are initialized with `retain`. Initialization establishes
definitive possession without restitution to the source; the thread entry
also takes its closure descriptor with `retain`. The std runtime API remains future work. The compiler now supplies the
`send` parameter qualifier and marker checking in
[Stage 38](38-parameter-qualifiers-send.md).
Ordinary closures keep their current default capture behavior.

Ownership validation uses the ordinary shared primitives for these contracts;
it does not require a separate concurrent ownership graph or scheduling/join
proof. See process [section 10.6](../../OWNERSHIP_VALIDATION_PROCESS.md#106-standard-library-threads-and-memory-planning).

Branch/join annotations are removed from the grammar, AST model, builders and
expression traversal. The former spellings `#(branch)`,
`#(branch:join=call())` and `#(branch:join=result.await)` are rejected.
Memory planning uses validated ownership effects and ordinary std call contracts.
No annotation payload or separate hint resource is stored in Program.

Parser regressions reject all three forms on functions, methods and blocks.
Ordinary closure capture/restitution remains covered independently of annotations.

Dedicated struct constructors are covered by [Stage 40](40-constructors.md).
They reserve implicit self and use shared initialization completion before ordinary
return settlement. [Stage 41](41-type-read.md) adds intrinsic type read and explicit
initialization phases. [Stages 42–45](42-memory-layouts.md) consume saved proofs
for physical layout, storage planning, scope reclamation and final placement.

## Explicit proof gaps and limits

The pass never treats an unknown effect as harmless. These cases currently fail
with a source-linked `ImplementationGap` instead of publishing a certificate.

Constants, recursive callable contracts and recursive finalization are implemented
in [Stage 37](37-constants-recursive-contracts.md). The constant policy remains
**provisional and to be challenged**. Static `str` assignment is a language-policy
rejection, rather than a missing-implementation diagnostic.

- Runtime lock annotations still need explicit effect/intrinsic contracts.
  Active lock annotations reject at the support check before body selection.
  `unchecked` does not supply a missing synchronization contract.

Async functions/methods, lazy input capture, consuming await and suspension
state/destruction proofs are implemented in [Stage 39](39-async-validation.md).
These proofs use the shared engine; runtime polling, scheduling, physical state
storage and code generation remain later work.
- Missing concrete type/implementation/capture metadata or exploration exceeding
  the explicit state/schema/contract convergence bounds.

Composite indexed replacement is implemented by [Stage 36](36-assignment-operators.md).
Computed and read-only index results reject assignment as invalid destinations.

`unchecked` currently retains ownership accounting and validates the primitives
this frontend can express. It does not turn unknown unsafe operations into an
assumed no-op; an opaque unsafe effect needs an explicit representation/contract.
Runtime smart-pointer intrinsics and backend runtime guards are not supplied by
this pass. A successful ownership proof is not a C++ memory-layout/codegen proof.

## Tests

[validation_tests.rs](../../src/ownership/validation_tests.rs) tests primitive
transactions, boundaries, dynamic destinations, loops, effect application,
read propagation, scalar return acquisitions, wrapper unpacking, cleanup field
replacement and cleanup branching without parsing source.

[integration_tests.rs](../../src/ownership/integration_tests.rs) additionally
covers semantic shapes, saved opened scopes, calls, captures/descriptors, partial
contracts, constructors, let/question extraction, matching, range iteration,
parent rebinding, concrete generic contexts and Program publication/invalidation.
Some fixtures compose parsed AST components to isolate ownership from existing
grammar ambiguities; they still run the normal resolver and full type-analysis
pipeline before ownership. The analyzer itself never runs those earlier stages.

Support-boundary regressions cover locked structs (including unused generic
declarations), instance/static method lock contracts, `through_result`, block
metadata and target exclusion. Failed checks preserve
the existing AST/type resources and publish no ownership certificate. Source
locations identify the unsupported annotation rather than only its callable.

Run `cargo test ownership`, then `cargo test` for the whole compiler.
