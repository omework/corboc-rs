# 62 — Closing confirmed backend execution gaps

Status: all four reproduced execution gaps are implemented, with targeted
source/native tests and shared primitive coverage. Final regression results are
recorded below; no blocker remains for these four work items.

| Work item | Status |
| --- | --- |
| Integer range execution | Implemented; primitive and source/native tests. |
| Runtime-selected assignment destinations | Implemented; primitive and source/native tests. |
| Async storage requirements rooted in captured inputs | Implemented; primitive and source/native tests. |
| Immutable constant operands in async captures | Implemented; primitive and source/native tests. |

Source-driven integration tests follow the ordinary parser/CST, AST,
symbol/type, ownership, memory, constants, IR, C++ and native toolchain stages.
Native callback harnesses additionally drive emitted async code while std executor
source APIs remain separate work. Hand-built IR does not establish source support.

## Integer ranges

Ownership lowering publishes explicit scalar computations rather than an abstract
unknown branch. `ScalarComputation` saves the operator, prepared operands, input
types and result shape. Compute applies ordinary read checks and Create; cursor
initialization, content mutation and destruction use existing Copy, Write and
Finalize. The backend consumes these facts as `Rvalue::ComputedBinary`, reusing the
same checked scalar arithmetic implementation as other expressions. It does not
reconstruct a loop from the AST or rerun typing.

The start is evaluated and copied before evaluating/copying the end. Body writes
to the original endpoints or the visible loop variable do not change this cursor
or limit. Exclusive ranges use `<`; inclusive ranges use `<=` and test equality
before advancing. Empty/descending intervals execute no body. The last inclusive
item is not incremented, so the integer maximum is valid. Continue reaches the
ordinary iteration-scope exit and advance; break bypasses advance. Return uses the
common boundary resolver. Cleanup remains before physical storage reclamation.

Future storage inventory records hidden cursor/limit types under stable original
source identities. Suspension preserves their bounded locations and the current
visible binding. Uninitialized inventory fields reserve no source owner. Generic
substitutions use the existing concrete body context.

Implicit scope-unwind traces retain their original CFG block, including contract
replay. Memory planning consumes that saved boundary provenance; it never searches
for an invented AST LeaveScope instruction with a dummy node ID.

Native tests cover both endpoint forms, empty and descending intervals, signed
bounds, integer maxima, endpoint effects/order, copied bounds, nested ranges,
mutated loop variables, break/continue/return, cleanup at iteration exits, and
cursor/limit persistence across repeated suspension. Primitive tests check read
restrictions, unchanged input obligations, independent result identity, rejection
of masked inputs and rejection of composite result shapes.

## Runtime-selected assignment

`Assign` retains its existing `acquired` flag. For an acquired destination,
backend lowering reads its temporary receipt and exact predecessor owner from
all saved before-states. `AssignmentCandidate` stores each resulting executable
place and its ordered variant-tag guards. It matches owner ID, scope, label and
storage identity; an unrelated label with the same spelling/storage is not a
predecessor.

`AssignSelected` snapshots the already evaluated getter result. At execution it
compares that result's stable storage identity with the guarded candidates and
chooses the original binding cell. Root binding positions and structural link
cells have distinct native identities. Repeated witnesses for one cell are
harmless; different matching cells or a missing candidate are internal consistency
failures. Selection neither evaluates the getter again nor copies aggregate
payload. The selected case uses the ordinary Alias/Write instruction and saved
replacement cleanup. Ordinary parameter rebinding keeps its established contract;
it does not become an assignment into its caller's binding.

Cleanup presence can itself depend on which predecessor was selected. Lowering
accepts a `Disposition::Selected` witness only when callback presence agrees with
the receipt/predecessor relationship on every saved path. It combines that witness
with the existing definitive/temporary disposition, before ordinary cleanup.
Disposition updates retain ordered tag guards on their target paths, so an
inactive enum payload is never interpreted using another variant's layout.

The shared boundary resolver also retargets incoming child obligations when it
rebases an ending partial owner. Exact links to positions in that owner follow
the surviving predecessor; links already redirected to a survivor stay there.
This preserves both available children and outgoing partial acquisitions. It is
a boundary transition, not an assignment-only validation rule.

[Native source tests](../../tests/support/backend_partials.rs) cover both scalar
and composite candidates, exactly-once getter effects, nested enum payloads with
different layouts, and exactly-once replacement/end-of-scope cleanup with contained
restitution obligations. The ownership primitive regression checks outgoing and
available children together, followed by full restoration and finalization.

## Captured-input storage requirements

`DeferredResult::inputs` preserves captured ownership AddressIds by parameter
index, including proof alternatives. The data comes from the saved descriptor
ownership trees, inventoried once per body. The physical single-parent map is insufficient: a predecessor mirror can
replace a descriptor edge there. Immutable operands contribute no ownership
address. Repeated witnesses extend this inventory instead of losing alternatives.

Stored activation schema instantiation now maps the required `Input(index)` roots
in addition to `StateFrame` and `Result`. It uses the captured value's existing
physical place and the common attached-reservation machinery. Creation-site and
lexical invocation provenance still identify requirements. Supplied reservations
remain distinct from mutable holder links. A requirement attached to an input is
anchored to that input's reservation/lifetime, not to the shorter-lived future
frame. A receiver selected from several components keeps a physical component
recipe:
`StorageBase::Component(parent_place, parent_type, component)`. Unlike an
ownership-witness projection, its parent remaps across body boundaries. The
replacement reservation follows the common saved enclosing lifetime, while its
mutable target binding stays selected at runtime. No descriptor is inspected
before it exists. If there is no supported common finite lifetime, planning
rejects explicitly rather than hiding an allocation or relocation.

`AddressBindings::forward_deferred` publishes the captured input bindings together
with the frame, result and linked requirements. Publication remains transactional.
An input physically stored inside its own frame retains that saved containment;
it is not an independent overlapping result buffer. Numerical alternatives use
the recorded selected component binding, and reject a selection outside the
saved alternatives. Forwarding uses bounded derivation and commits no payload
pages. Native emission
uses the existing attachment ABI; callbacks do not allocate a replacement resource
or reinterpret proof witnesses as executable instructions.

The [numeric regression](../../src/memory/deferred_tests.rs) checks the lifetime
anchor, bound identity, zero commitment on forwarding and access after frame
release. [Source/native tests](../../tests/support/backend_async.rs) cover a child
async replacement awaited by another generated body, further suspension and use,
and separate completion, suspended cancellation and lazy drop with the captured
input surviving frame destruction. The combined indexed-receiver regression
chooses each sibling and checks that only its nested leaf changes. Projection
primitive tests check remapping without foreign owner IDs, containment and
transactional missing-binding errors.

## Immutable captured operands

`CorboOperand` names the existing native bounded-or-immediate transport record.
`CorboTaskResult` remains an ABI-compatible alias; ABI version 2's record layout is
unchanged. Component metadata now uses this same representation through
`corbo_component_operand_set`/`corbo_component_operand`. Existing bounded binding
entry points remain available and use it too.

An immediate capture stores its already evaluated bits as native metadata, with
no ownership address, definitive disposition or payload reservation. `component`
returns that immediate operand before consulting an inline payload cell. Forwarding,
return and await therefore preserve constant identity/read semantics instead of
creating a pointer into an ending state frame. Ordinary bounded components still
retain exact source stack, bounds, alignment and disposition. Static text keeps
its immutable program-lifetime bounded descriptor/bytes.

Setting, replacing, clearing and releasing components use the same metadata
lifecycle for bounded and immediate operands. The runtime validates capability
integrity but performs no language ownership analysis or typed cleanup. Metadata
registration alone commits no payload pages; emitted link writes remain checked
actual accesses. Generated finalization uses the saved ownership facts.

**The entire constant policy remains provisional and to be challenged.** This
change implements transport under the currently selected policy, not a new
language-level copying rule.

Native primitive tests check constant/bounded replacement, clearing, release and
zero commitment. Source/native tests pass integer (including u8 maximum), boolean,
floating-point and text constants through a yielded child and a parent await,
then inspect results after state/workspace cleanup. The same source also compiles
and executes ordinary future creation/drop through its generated entry point.

## Verification boundary

The four reproduced gaps are covered through the shared compiler pipeline, with
native execution and primitive regressions. Native tests use the installed C++17
toolchain, including optimized callback drivers. They do not establish execution
on every target OS/architecture. Std executor/thread interfaces, Vector/String
initialization/growth APIs, Pool/A policies and external dependency contracts
remain separate library/integration work; the tests do not fabricate source APIs
for them. Unsupported storage policies still reject explicitly at the responsible
stage. Source-driven callbacks plus a native executor harness prove generated
async execution, not a source-level std executor binding.

## Final regression evidence

Verified on macOS/arm64 with the installed C++17 toolchain:

| Check | Result |
| --- | --- |
| Library suite | 1,069 passed; the subsequently added selected-capture forwarding regression also passed. |
| Source/native backend suite | 93 passed. |
| Package/CLI/watch suite | 8 passed. |
| Native runtime suite | 3 passed, including fatal-path isolation and numeric-model correspondence. |
| Rust documentation examples | 2 passed. |
| C ABI compile/link/run smoke test | Passed with the runtime's existing C caller. |
| Patch whitespace checks | Passed. |

The native backend suite includes the four work items above and the existing
callable, aggregate, enum, sequence, finalization, bounds, optimization and async
regressions. Callback harnesses compile with optimization enabled. The ordinary
source entry points also execute creation/drop and synchronous code. These results
close this backend checklist on the tested platform; they are not cross-platform
execution evidence or a claim that deferred std/foreign interfaces exist.
