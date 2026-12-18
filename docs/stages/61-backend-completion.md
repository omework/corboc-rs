# Backend completion work ledger

Status: the completion checklist and four reproduced execution gaps are implemented.
This ledger records tested contracts and integration boundaries; see
[Stage 62](62-backend-execution-gaps.md) for the final four fixes and verification.

The shared source/CST/AST/symbol/type/ownership/memory/constant/IR/C++/native
pipeline remains mandatory. Std Vector/String/Pool APIs and external dependency
integration are outside this backend completion loop.

## Callable execution

Closed function values use the saved code-address descriptor. Closures use the
same code header plus the captured component cells already present in the
compiler ABI. Generated entry adapters use the saved concrete signatures and
ordinary restricted/non-null acquisitions. Native metadata remains separate
from language layouts. Source generic direct calls keep their saved concrete
specialization and do not materialize an unused callee descriptor.

Implemented native regressions cover named aliases, captured closures, repeated
capture mutation, generic callable parameters/results and composite capture
restitution. A normal CLI check/build/run regression covers a captured closure.
Validated decision: open generic aliases (`let f = identity`) preserve the known
compile-time callable identity. Each invocation consumes its saved concrete
specialization. Ownership validation still applies to the binding, its transfers
and its acquisitions. No runtime generic dispatch or single forced specialization
is introduced. Closed values and captured closures retain executable descriptors.

Lowercase qualified paths now accept explicit type arguments, including
`f<u8>(3)` and `module::identity<u8>(3)`, using the existing located PathSegment
model. Specialized future layout queries use that same named-path representation;
their formerly separate grammar alternative was removed to prevent ambiguous
CSTs. Named-type resolution preserves enclosing generic substitutions. Native
coverage uses one alias with both inferred i64 and explicit u8 invocations.

Repetition now propagates alternatives of its current matcher before committing
an occurrence boundary. This preserves a complete prefix alongside an optional
tail, including qualified generic path segments. A continuation must consume
input; nullable bodies cannot manufacture another zero-width occurrence.
Primitive tests cover these partitions and AST tests preserve qualified calls,
comparisons, constructors and source locations.

## Partial descriptors and storage identity

Link-only partial layouts are consumed from saved memory plans. Nested partial
construction uses the ownership proof's resulting tree to bind each descriptor
to the original selected components, without copying their content. Native tests
cover partial parameters, nested sibling selections and with blocks.
Runtime index-method regressions select either original scalar component through
the saved ordinary call and copy it using the established scalar assignment rule.

Construction site paths now include the saved structural path inside the
instruction's result. Several child descriptors created by one primitive at one
source point remain distinct if simultaneously live. Alternative proof outcomes
may share storage only when they are not co-live. This fixes two sibling nested
partial descriptors incorrectly collapsing onto one backend resource.

## Literal storage

Validated decision: literal bytes are immutable program-lifetime data, exposed
through the existing bounded str descriptor. std String construction remains
separate. **The entire constant ownership/materialization policy is provisional
and to be challenged.** This implementation does not settle it permanently.

Runtime static registration uses the shared bounded-address views and checks.
Read access does not commit datastack payload or create a datastack reservation.
Mutable access to static bytes rejects; derivation cannot widen their bounds.
Generated literals consume the AST's already-decoded values, and declared
constants consume ConstantEvaluator's saved String payloads. Runtime string
patterns compare bounded bytes, including UTF-8 bytes and embedded zero bytes.

Native tests cover decoded literals, static constants, bounded derivation,
static import/export, no datastack charge and rejection of writes/widening.

## Finalization and workspace metadata

Executable finalization equations consume the saved
FinalizationContract and compiler ABI, including element stride and padding.
Logical finalization remains separate from reservation release. Empty ordinary
and recursively typed sequences have native source regressions. Supplemental
native ABI fixtures populate nonempty cells using those saved layouts: owned
elements clean once, temporary elements are restituted, and multiple recursive
levels visit each owned descendant once. These fixtures do not implement a std
sequence-growth API or claim a source append operation exists.

Definitive/temporary component dispositions are transported as native metadata
alongside bounded component bindings, not embedded in language value layouts.
The metadata records proved facts; it does not rerun ownership validation.
Uninitialized positions must not be inspected as initialized runtime values.
Cross-workspace bindings carry their actual storage context, preserving bounded
identity and access checks. These contracts support async frame execution and
runtime-sized finalization without inventing source-language references.

Path-dependent dispositions remain executable facts. Incoming parameters carry
their existing parametric bits; returned values and aliases transport their actual
selected metadata. Scope exits can rebase a contained possession onto a local
whose ownership differs by path. Lowering may reuse that local's bit only when
it agrees with every saved proof row. Metadata updates snapshot all right-hand
sides before writing their destinations, avoiding update-order dependencies.
Missing witnesses reject explicitly. Ordered enum guards precede disposition
and payload inspection. Cleanup operations merge their saved order constraints;
storage release still belongs to the memory plan. Native source coverage checks
a returned wrapper containing either a new owned value or a temporary acquisition.

Callback allocation requirements retain their saved fixed sizes or inherited
capacity templates. Memory planning publishes `finalization_contexts` from the
active saved scopes at each original CFG boundary. Block overrides and definition
fallbacks remain distinct, allowing the active caller context to pass through
ordinary calls, cleanup calls and callable adapters. A callee's active block
override takes precedence. The emitter transports these saved bindings; it does
not inspect annotations or choose an allocation strategy. A cleanup's own fixed
requirement stays fixed. An inherited
requirement uses the supplied context, then its saved fallback, and fails if
neither exists. All callback reservations use the ordinary bounded allocator,
with their saved alignment and forbidden tails, and release after child cleanup.

Forwarding an inherited requirement uses the remaining checked extent of its
already supplied capability. It does not invent a numeric size, narrow the
capacity or commit payload pages. Native callback coverage overrides a 4 KiB
fallback with an 8 KiB context while preserving cleanup order and reservation
release. Std growth remains outside this work.

## Caller-reserved outputs and async execution

Validated: the caller reserves result storage before the call, separately from
the future state. See
[the memory specification](../../MEMORY_ALLOCATION.md#caller-reserved-result-storage).
The future carries only a compiler binding to that storage. Taking its output
must not perform a partial definitive move from a state field. Source ownership
remains with the callee until the validated transfer; physical caller reservation
does not change it. One returned binding selects the actual existing storage.

Memory planning, shared IR, generated state-machine callbacks and native result
transport are implemented for the source regressions below. Std executor bindings
remain outside this backend loop. Unsupported finite-placement proofs reject
explicitly rather than relocating a live value.

`BodyMemoryPlan::deferred_results` publishes each finite activation's body,
concrete output type, descriptor witnesses and separate optional caller-supplied output
reservation. `created` distinguishes actual creation from later forwarded
bindings. Unit has no fabricated output value/reservation. Creation reserves
virtual bytes without initializing a value, executing the body or committing
payload pages. The output is separate auxiliary storage; the future's SIZE remains the
saved finite descriptor/frame layout.

`origins` preserves original creation sites/call paths before return witnesses are
normalized. Saved `deferred_invocations` associate opened descriptors with actual
output identities and distinguish fresh results from existing acquisitions.
Fresh outputs and their saved structural children use the producing activation's
output capability. Acquired outputs keep their original storage and obligations.
When an outer activation forwards an inner result, the innermost producer keeps
responsibility for its actual bytes.

A reservation's `holder` is its creation-time binding location. Its optional
`retainer` records a later result boundary that must cover the resource's physical
lifetime. These are separate: returning a completed value must not erase the link
needed to activate the original descriptor. Creation dependencies record which
root requires an independent output resource; they do not make releasing that
root release its output. Finite local auxiliary output reservations are brought
forward to their proved scope entry and reclaimed at that scope's end. This
conservative virtual reservation avoids tying storage release to the consumed
descriptor's shorter lifetime. No payload construction is brought forward.

Ordinary result forwarding and stored-activation schema expansion share the same
attached-reservation mechanism. A factory returning a future forwards its existing
result reservation; it does not reserve a second one. Expansion preserves lexical
source provenance, creation capacity, checked layout and finite-schema limits.
`AddressBindings::forward_deferred` supplies the already reserved frame and
output roots together, then binds their linked requirements transactionally.
A result can retain a requirement whose creation link belongs to the frame.
This binding operation allocates, commits and moves no payload.

The native ABI is now version 2. `take`, `join` and `block_on` return
`CorboTaskResult { stack, address }`, native bounded-binding metadata rather than
a caller-supplied language result buffer. Generated typed plans still own
restitution, cleanup and physical release. The runtime rejects returning storage
from its soon-closed task workspace or a frame it is about to release. Ordinary
compiler-managed frames can remain reserved under their saved physical plans;
logical future consumption does not by itself release live subregions.

Source-driven memory tests cover unstarted output reservation, unit, factories,
factory-await forwarding, fresh versus acquired results, output escaping a
consumed descriptor, and combined frame/result binding without page commitment.
The numeric model verifies that a result reservation remains accessible after
frame release. Native kernel tests independently verify stable result binding
after frame cleanup, scratch reservations and runtime shutdown. The source pipeline now emits lazy creation, captured input initialization,
yield/resume and child-await callbacks. Native ABI fixtures drive those generated
callbacks until the std executor source API is available.

## Remaining acceptance work

- [x] Resolve and implement open generic callable aliases with the user's decision.
- [ ] Broaden callable/drop/partial and runtime metadata regressions.
- [x] Exercise nonempty element and recursive finalization callbacks and loans.
- [ ] Complete async capture, poll/resume, await, take and cancellation emission.
- [ ] Complete runtime-selected paths and path-dependent CFG/resource schedules.
- [ ] Run the full Rust, native, CLI/package and documentation regression suites.
- [ ] Update the main checklist only for verified feature coverage.

## Generated deferred machines

`Function::deferred` saves the finite frame layout, capture cells, return type,
checkpoint destruction instructions and persistent operand locations. The shared
IR includes CaptureDeferred, Checkpoint and AwaitDeferred. Normal calls, component
operations, branches, cleanup and evidence use the same instruction emitter as
synchronous functions. No source parsing or ownership validation runs at emission.

Generated native control stores the PC, status, bounded handles, disposition bits
and initialization flags. Language payload stays in saved bounded storage. Earlier
scalar operands needed after await are saved in their typed frame fields and
restored only when initialized; native control does not become a heap payload
store. Resume labels use original executable CFG instruction coordinates.

Capture initializes stored inputs and registers a lazy native task. Opening a
capture transfers inputs into execution and ends the descriptor shell; its pinned
task survives until the following consuming invocation completes. Await polls a
local child and resumes the same invocation when pending, preserving scopes and
without reevaluating prior operands. Ready transfers the actual bounded result
binding and already proved root disposition, preserving temporary obligations.

Typed deferred finalization dispatches according to actual activation state.
Unstarted destruction finalizes retained captures in saved reverse order. A
suspended activation uses its saved checkpoint destruction outcomes through the
common cleanup-boundary builder. A nested future runs its own current destruction
plan rather than replaying unstarted capture cleanup. Consumed bodies already
performed their successful exit cleanup. An untaken ready output uses the saved
typed finalization contract before control is destroyed. Physical reservation
release remains the memory plan's responsibility; generated tasks request no
implicit frame release.

ABI 2 transports bounded results, existing immediate operands and root disposition
metadata. Static capabilities normalize to their program-lifetime storage context,
so closing a task workspace cannot invalidate a static result. **The entire
constant model remains provisional and to be challenged.**

Source-driven native tests cover lazy creation/drop, loop visits, retained capture
cleanup, generic async methods, receiver mutation and non-send local captures.
Native ABI fixtures drive generated yield/resume, nested await, saved left operands
across a mutating awaited call, parent/child cancellation and constant results.
Those fixtures supplement normal source compilation; they do not define std APIs.

Integer `for` ranges now publish executable cursor/comparison/advance computations
upstream. The ordinary IR consumes them, including suspension inventory and scope
unwind provenance. See [Stage 62](62-backend-execution-gaps.md).

## Reserved boolean words

Validated: `true` and `false` are globally reserved in identifier positions.
NAME remains lexical spelling. Identifier uses exclude the shared RESERVED_NAME
set (new/true/false); this preserves existing NAME nodes and their locations.
Literal words now select one boolean CST. Longer names such as true_value remain
valid. Parser/AST tests cover literals, rejected declarations/fields and prefixes;
a normal full-source native test exercises boolean arguments and conditions.

## Multiple result destinations and scope lifetime normalization

A returned binding can select between constructions that coexist. The planner
colors saved interference states: nonoverlapping witnesses may share Result;
coexisting values receive separate ordinary Attached requirements. This changes
physical placement only. The callee still owns each value until transfer.

`CallStorage` saves original invocation coordinates, concrete callee, inputs,
selected output witnesses, active scopes and a separate supplied destination.
The destination is available before invocation; it is not reconstructed from the
value selected after the call. Creation origins and lexical invocation paths
connect callee requirements to caller storage. `Returned` identifies a reused
logical construction; extra supplied links do not replace its existing lifetime
holder. A caller alias is split when the callee's saved facts require independent
storage. Descendants and equivalent creation witnesses follow that same bounded
resource. No initialized bytes are relocated.

When a callee still needs a default output slot but that slot is not the selected
return, `CallDestination` represents uninitialized compiler storage. It creates
no source owner and performs no construction or finalization. Native entry uses
the ordinary attachment ABI to supply finite additional result reservations.
`Instruction::Call::result` saves the supplied location separately from the
returned Ref; C++ never derives the former from a later branch selection.

For differing physical release schedules at one original CFG point, the planner
uses the existing lexical baseline: keep the affected finite local reservation
and its owned dependencies until the already proved scope exit. Reserve on scope
entry, release before its reset. Only storage lifetime changes; validated
construction, cleanup, restitution and observable expression evaluation keep their
original positions. This avoids executing proof rows or speculating about which
branch ran. Runtime-selected assignment and async captured-input requirements use the saved
selection/binding resources described in [Stage 62](62-backend-execution-gaps.md).
Unsupported finite-storage policies still reject explicitly.

Source-driven numeric tests verify disjoint supplied slots before invocation,
unchanged forwarded addresses and zero committed bytes. Native source tests
exercise both choices, forwarding through another function, mixed fresh/acquired
scalar returns, and multiple entry result slots. Earlier memory tests continue to
check rejection of overlapping supplied buffers and transactional binding errors.

Await forwarding preserves each concrete result slot, including choices returned
through a synchronous future factory. `DeferredInvocation` saves the actual invoke
node: output proof provenance uses that invocation path, whereas attached storage
requirements use the original future creation path. Those paths must remain
distinct. Per-output source families and structural descendants keep alternate
results separate; factory forwarding binds existing requirements without creating
another output reservation. Numeric tests cover both forms, and generated native
callbacks verify direct await of the selected child binding after frame release.

Closed async callable adapters initialize their saved captured-input cells from
the validated argument list before registering the lazy activation. They preserve
the concrete future's saved send status rather than unconditionally downgrading
it to non-send. Their factory destination is the caller-reserved frame with its
separate output binding already installed; no result buffer is allocated by the
adapter. Native coverage calls a source-generated adapter, verifies lazy creation
and checks the taken result in the original caller reservation. Non-send parent
coverage also checks the saved status remains non-send.
