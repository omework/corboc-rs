# Compiler and std issue ledger

Statuses distinguish verified fixes, open implementation gaps and deliberately
deferred design. A passing frontend check is not a native execution claim. Each
entry records the affected shared stage; no feature-specific compiler path is a fix.

## MEM-001 — Repeated call results rejected as unbounded escapes

**Status: fixed for call results with a successful shared finite reuse proof.**

Reproducer: Timer::wait calls deadline.remaining()? inside its retry loop.
The failure payload can survive in the outgoing Result, keeping the original
call-result reservation alive. Memory planning rejected the repeated source site
with RepeatedEscape before distinguishing completed success iterations from an
exiting failure. A loop's iteration count is not the required storage bound.

The fix reads saved invocation outcomes, cyclic entry edges and canonical address
correspondences. It proves previous storage dependencies dead before another
construction and records RepeatReuseProof in BodyMemoryPlan. Other creation forms
and missing proofs remain rejected. Existing caller-supplied bounded storage and
unchanged semantic cleanup/restitution implement the selected placement.

Coverage: primitive reuse tests, retained-replacement rejection, real Timer/sleep
check/build/run, injected clock failure inside wait, and multi-iteration retry
with owned failure/cleanup/restitution. See [Stage 70](stages/70-repeated-placement.md).

## MEM-002 — Canonical convergence could hide allocation provenance

**Status: fixed.**

A loop replacing a stored field can converge by renaming its new object to the
previous object's identity. Checking only observed counts or edges into the
construction block incorrectly accepted the existing unbounded-replacement
regression. A forward join can hide the generation before the loop back edge too.

Ownership now saves the incoming-to-representative address correspondence produced
by its existing canonical equality. The planner propagates storage origins through
those links to a fixed point before checking liveness. The ownership rules and
convergence equivalence are unchanged; later stages do not rerun ownership.

Coverage: the original replacement rejection and the forward-join primitive
regression; missing successor/construction evidence also declines reuse.

## MEM-003 — Mixed placements for generations of one repeated result

**Status: fixed.**

The address-observing retry test reached a backend schedule conflict. One proof
outcome used caller-supplied storage while another generation of the same call
used a local reservation. Their source scope-entry schedules differed.

After the finite reuse proof, the planner selects an existing surviving caller
slot for compatible outcomes of that same site/call path. Complete layout,
bounds/alignment/tail compatibility and pairwise co-liveness remain required.
Address maps and placement witnesses are updated before construction; no live
payload moves. Backend schedule validation remains enabled.

Coverage: the retry application records actual object addresses in unchecked
native code before wrapping/return, verifies them in clean, counts exactly-once
cleanup, and checks restitution after both successful and failed retries.

## MEM-004 — An ended inner wrapper hid a valid enclosing call destination

**Status: fixed.**

A propagated payload had several historical parent wrappers. The selector chose
an inner invocation ancestor absent from the current reservation set and failed
with UnresolvedEscape in sleep. Selection now requires a represented invocation
ancestor and retains the existing provenance/layout/occupation checks.

Coverage: forwarded failure memory regression and actual Timer/sleep integration.
See [Stage 49](stages/49-linked-placement.md).

## PARSE-001 — Unrelated primitive inputs multiplied syntax continuations

**Status: fixed on the recorded reproductions.**

A generic function with longer parameter names exceeded 5 GiB during parsing;
the IPv4 source exceeded 6 GiB before its test was stopped. Raw characters were
sent to syntax branches awaiting named productions; nullable/completed paths
kept unnecessary lookahead histories.

Matcher::accepts_primitive now filters nonlexical primitive scheduling while
preserving nullable successors, lexical stopping and genuine alternatives.
The exact generic source and complete IPv4 module parse and retain their text;
normal package tests build/run IPv4. There is no arbitrary compiler timeout or
claim of linear behavior for arbitrary EBNF. See [Stage 69](stages/69-parser-growth-blocker.md).

## OWN-001 — Nested owned enum-payload finalization diagnostic

**Status: open; not repaired by the placement proof.**

An initial retry fixture constructed a Token acquiring a caller counter, then
returned either Result::Ok(token) or Result::Err(Code::Failed(token)), where
Code is an ordinary enum containing Token. Ownership validation reported
`alternative presence requires a control-flow proof` before memory planning.
The Token has clean that updates/restores the acquired counter. The current
diagnostic falls back to the source root rather than identifying the exact
failing payload access; source provenance must also be retained in its eventual fix.

The [source reproducer](reproducers/ownership-nested-error.crb) is covered by a
normal-driver regression that verifies the ownership diagnostic and absence of a
binary. The failed combination needs isolation in the shared variant/finalization
representation. No access check was weakened, no variant guessed, and no partial
ownership proof published. The placement regressions separately exercise ordinary
structured errors carrying the same cleanup/restitution obligation; they do not
claim this nested enum combination is fixed.

## TYPE-001 — Generic inference from a matched payload

**Status: open observation from the explicit-conversion migration.**

An ordinary generic method call OuterError::from(error) inside a Result::Err(error)
match arm reported CannotInfer during call typing. Explicitly supplying
OuterError::from<InnerError>(error) passes the native generic-body test. That is
supported explicit syntax, not a fix for inference. This concerns an explicit
ordinary method call; implicit from conversion remains deferred. A reduced
inference regression and the dependency between pattern typing and call inference
still need isolation before changing the shared inference worklist.

## PARSE-002 — Reserved control words and quoted platform terminals

**Status: fixed on the recorded source regressions.**

return (a,b) competed with a call named return; return/break/continue are now
excluded at identifier uses while preserving lexical NAME. Explicit unit type
and value syntax also close the Result<(),E> std interface gap through the normal
pipeline. Separately, exact terminals containing quotes such as "linux" were
lost when word seeding stopped inside strings. A word begun at its opening quote
now continues without seeding keywords inside literal/native content.

Uppercase constant paths also overlapped STRUCT_NAME/CONST_NAME; disjoint
UNDERSCORED_CONST_NAME segments preserve one expression chain for flags such as
FileMode::READ_ONLY. Parser, AST and native std regressions cover these cases.
See [Stage 66](stages/66-unit-and-propagation.md) and
[Stage 07](stages/07-parser.md).

## STD-001 — Sequence source interface for collections

**Status: append contract approved; other proposed API contracts pending.**

[T] has its descriptor/region plans and finalization; source length/capacity,
element initialization/growth and ordinary indexing are needed for Vector/String,
text parsing, encodings and I/O buffers. The proposed len/capacity/push/pop/index
interface has not been approved as a whole. `push(self, item: retain T)` is now
approved, including preservation of obligations carried inside the retained item.
The len/capacity queries and pop extraction are separate pending decisions.
Collection algorithms must remain visible in std
and use the shared ownership/bounded storage primitives. No container stub or
compiler type-name implementation is installed to bypass this dependency.

## STD-002 — Append needs saved inserted possessions

**Status: ownership representation and source frontend implemented; executable append pending.**

The approved push contract cannot be implemented by incrementing length and
writing bytes alone. For example, an item may own a component that temporarily
acquires a caller's value. Retaining the item does not cancel that component's
restitution obligation. Previously the sequence mirror recorded initialized
extent and an element finalization schema without inserted-item ownership.
A symbolic element type alone cannot supply actual origins and obligations.

AppendSequence now uses ordinary retain validation and attaches the initialized item
tree to the sequence. Scalar initialization uses the existing Copy primitive;
composite items keep their original tree. SequenceContents/StoredElement record insertion order,
instance identity and child selectors; possessions are stored only in the common
tree. Transfers, boundary settlement, liveness and canonical equality preserve
them. A runtime-indexed stored child uses Component::Element, so temporary-view
pruning cannot erase it; dynamic acquisition conservatively masks the sequence.

Primitive tests cover independent scalar initialization copies, nested debts,
distinct targets, sequence transfers, scope lifetime rejection, exactly-once
finalization, dynamic masking, read/partial/derived rejection, identity reuse and
length overflow. Failures preserve state and the identity allocator.
The supplementary source-built cleanup test confirms that ordinary cleanup
effects run once and restore the captured value after stored-item finalization;
it does not claim that a source push call is implemented.
See [Stage 71](stages/71-stored-sequence-items.md).

Source selection, generic call typing and ownership lowering now use saved
SequencePushMember/CallTable records and FlowInstruction::AppendSequence. The
normal source tests cover argument contracts, constraints, consumed-name reuse,
read receivers, nested obligations, returned sequences and user-defined cleanup.
CallTable::is_primitive keeps primitive interfaces out of user-body discovery;
otherwise a FieldAccess declaration was incorrectly requested as an executable
function. The interface does not synthesize a user function or SymbolId.

Finite link-cell prefixes pass the normal driver check through memory and constants.
Build/emit-cpp report unsupported executable lowering and publish no output.
Finite repeated-insertion summaries and executable/native integration remain
pending. Stage 73 now proves finite link-cell item placement, including returned
containers. Raw-byte placement is STD-008 below. No payload relocation or
source-to-binary append support is claimed.

## STD-003 — Finalizing exact insertions and an unknown incoming prefix

**Status: exact tracked contents handled; incoming-prefix range remains pending.**

Naively running the generic whole-sequence finalizer after finalizing inserted
child trees would finalize those items twice. A known-empty sequence containing
only tracked insertions now runs the common child finalizer once per item in
reverse insertion order, without the second whole-sequence callback.

An incoming sequence may already contain an unknown number of items. Its saved
prefix remains distinct from exact new insertions. Ending that whole value needs
an instantiated prefix finalization range; this is not supplied by an element
type or current total length alone. The shared primitive currently reports an
explicit implementation gap transactionally for that ending state. Temporary
sequence acquisition/restoration preserves the prefix and new insertions.

The prefix regression checks preservation, identity, view pruning and explicit
rejection without partial publication. The frontend push interface is available;
whole-value ending with an unrepresented prefix stops ownership validation, and
the executable backend rejects append until physical integration is complete.

## STD-004 — Exact inserted-item mirrors grow at persistent loop sites

**Status: finite repeated-contents representation pending; explicit unsupported diagnostic.**

Reproducer: fn run(values:[i64]) { loop { values.push(1); } }, including an
equivalent loop calling a helper that performs push. Expanding one exact child
tree per dynamic insertion cannot converge for a growing persistent sequence.
A source/creation site cannot stand in for all its co-live runtime instances.

The shared flow worklist detects increasing inserted prefixes for the same live
sequence identity at cyclic construction/call points and reports that a finite
contents summary is missing. This declines a proof; it does not declare the
program an ownership violation, accept a fixed number of iterations or erase
obligations to force convergence. This admission check is conservative while the
summary is unfinished. The existing generic analysis resource bound still applies
to other unproved growth patterns.

Source regressions cover direct/helper-mediated repeated growth, distinct finite
helper calls, a statically terminating one-shot loop, and a fresh sequence created
and finalized per iteration. Fresh per-iteration storage is a different identity;
it must not be confused with persistent growth. A parametric contents effect
remains necessary for general repeated push.

## STD-005 — Native empty backing binding cannot authorize growth

**Status: fixed in validated native runtime ABI 3; executable source append remains separate.**

Native initialize_bytes previously saved only an empty view for an empty descriptor.
That view has zero length. Deriving it cannot produce a positive-sized next cell:
doing so would widen its bounds. The original full usable reservation still
existed in the memory plan but was not carried as explicit native growth authority.

The numeric model already distinguishes capacity from initialized bounds. The
[validated native extension](design/native-growing-bounds.md) now preserves those
two facts in shared compiler-managed address metadata, with growth authority only
for the original owner. It changes no language descriptor words and grants no
growth to derived ranges. CorboPositionBinding uses the existing current-binding
table and separate optional limit metadata; ordinary rebind/clear/release removes
the latter. Prepare/commit reuse bounded views and leave commitment independent.

Native kernel, C ABI, helper and source-generated constructor/relay/range tests
verify transport, no derived authority, exact bounds, invalid/stale operations,
stable addresses and sparse commitment. See [Stage 72](stages/72-native-growing-bounds.md).

The [source reproducer](reproducers/sequence-push.crb) passes check. A driver
regression verifies that build/emit-cpp stop explicitly at backend lowering and
leave no binary/C++ output. No widening, runtime stub or raw byte-writing shortcut
is installed to make this example execute.

## STD-006 — Initialization lowering discarded the saved backing capacity

**Status: fixed.**

The source-backed bounds test initially observed a zero-sized growth limit even
after the new native representation was installed. InitializeBytes received a
Location explicitly narrowed to size zero by backend lowering. Preserving that
binding could not recover the planner's full usable reservation.

Lowering now consumes the saved AddressSize: a fixed usable span is preserved
exactly, and caller-sized backing uses the already-bounded supplied reservation.
Only the separate initialized view is empty. No tail bytes, surrounding parent
storage or raw pointer are used to reconstruct capacity.

The source-generated constructor/temporary relay/two empty ranges regression
checks a 4 KiB original limit and absent derived limits. Existing caller-region
cleanup regressions cover configured/inherited backing. This fixes capacity
transport; it does not authorize relocation of inserted values.

## STD-007 — Inserted item escapes through a returned sequence

**Status: fixed for finite link-cell insertions at memory planning; native append pending.**

Reproducer: [sequence-push-retained.crb](reproducers/sequence-push-retained.crb).
An Item temporarily acquires a caller's counter, is retained by a Store's sequence,
and survives the pack function by returning that Store. Ownership validation
succeeded, but memory planning rejected the item with UnresolvedEscape.

The linked fallback assumed a structural parent must have a static descriptor
field. A sequence's Index/Element cell instead belongs to separate backing.
Planning now reuses the ordinary reservation-retention proof and caller Attached
requirements. It preserves the original item allocation, contained debts and
exact invocation identity; it does not place bytes in the descriptor or relocate
an item on push. Saved SequenceInsertion witnesses publish the cell and identity
correspondence for subsequent executable lowering.

Source-driven memory tests cover returned/nested scopes, caller/result forwarding,
distinct co-live items and restitution origins, runtime selectors and preserved
growing-field capacities/guards. Input-rooted helpers and stored async frames
also retain their items through the same proof, with saved-holder liveness over
all dependent uses; input forwarding is exercised numerically and frame
requirements are instantiated before lazy creation. A numeric test checks stable bounded address and
reservation token across child reset with no commitment during forwarding. The
driver check succeeds; build/emit-cpp still reject unsupported append and publish
no binary/C++ output. Arbitrary repeated insertion and prefix finalization remain
STD-004/STD-003, not fixed by this placement proof.
See [Stage 73](stages/73-sequence-item-placement.md).

## STD-008 — Scalar cell initialization was incorrectly treated as storage retention

**Status: fixed through ownership and memory; source append emission remains pending.**

Reproducer:

```corbo
fn append(bytes:[u8], item:retain u8) { bytes.push(item); }
```

The earlier implementation retained a scalar item's identity as if it were a
composite. The following placement change therefore incorrectly rejected raw
bytes: their cells have no link capable of selecting the incoming scalar's old
address. That was a misapplication of the existing automatic scalar-initialization
copy rule, not a missing language decision.

AppendSequence now composes ordinary retain acquisition, Copy and Finalize. The
stored scalar has an independent identity; the retained input ends after the copy.
The argument contract remains retain, so a consumed named argument is not
reactivated. User composites retain their storage and contained obligations.
The raw `[u8]` ABI stays contiguous and unchanged.

Memory planning saves the copied value's checked component-initialization
destination and source identity. The runtime binding at that CFG point supplies
the prepared bounded payload span, without a second scalar reservation, widening
or payload relocation. Primitive tests check fresh identity, argument consumption
and exactly-once finalization. Source memory tests cover every builtin scalar
kind and numeric byte-cell bounds/commitment; driver check passes and build/
emit-cpp now stop at the pending backend integration, without output.

## STD-009 — Sequence coverage omitted independently stored inserted payloads

**Status: fixed for represented inserted items.**

Reproducer: construct a Store with items:[i64], then call items.push(11) and
items.push(22). Inspect its saved post-insertion coverage. It previously described
only initialized cell backing, omitting actual payloads residing in separate
stable reservations.

Coverage now walks the saved inserted child trees through the ordinary flattening
primitive. It retains each actual bounded address and Index/Element path rather
than granting an enclosing byte span. A source-driven regression verifies both
independent payload records and the 32-byte initialized cell extent. Existing
hole/selection handling remains in force. Unknown incoming runtime contents are
not enumerated, and this fix does not implement their missing prefix finalizer.

## STD-010 — Stored-item cleanup reported a missing static component layout

**Status: unsupported boundary diagnosed explicitly; executable access remains pending.**

Reproducer: build/emit-cpp on
[sequence-push-retained.crb](reproducers/sequence-push-retained.crb).
After memory planning succeeded, backend traversal could first encounter cleanup
through a sequence's stored Index component in main, before lowering pack's
AppendSequence. It reported InconsistentEvidence("missing component layout")
because it attempted a static descriptor-field lookup for an element in backing.

Typed place lowering now reports unsupported sequence-item physical access
explicitly. It emits no code and does not fabricate a descriptor field. The
driver regression separately checks that diagnostic for the retained-item case
and unsupported AppendSequence for a simple scalar append, with no output in
either case. Supporting dynamic cell access and stored-item finalization belongs
to the subsequent executable integration, not this placement-proof change.

## OWN-002 — Element selection masked the whole array

**Status: fixed for distinguishable regions; dynamic checks remain open.**

Reproducer:

```corbo
fn inspect(data: [u8]) {
    let first := data[0];
    let middle := data[1..3];
    let copied = data[3];
}
```

Affected stages: saved index typing, ownership lowering/transitions and physical
coverage. Generic index protocol resolution previously had no builtin `[T]`
projection. The dynamic selector guard also marked its parent directly
unavailable, blocking every sibling. Separate selector IDs did not encode whether
indices actually differed.

Fix: save Element/Bytes coordinates, capture receiver identity before operand
evaluation, reuse stored child mirrors for known indices, and run overlap checks
from the shared path resolver and selection primitives. Scalar copies leave no
continuing acquisition; disjoint held regions make the parent Partial, and exact
Restore/pruning recovers only the returned region. Whole-value operations remain
blocked. Bounds and all failure transitions are transactional.

Coverage: eight primitive tests in validation_tests/regions.rs; source integration
includes assignments, loops, mutable indices, read contracts, composite fields and
inserted debts. Driver check covers the same pipeline through memory/constants.
Known overlaps and uncertain competing indices reject without a published
ownership result. Executable element selection remains unsupported.

## OWN-003 — Ambiguous composite selection could lose stored obligations

**Status: unsafe placeholder substitution prevented; conditional identity open.**

Reproducer: insert two Items carrying different temporary counter fields, then
acquire `store.items[i]` with runtime i. The selected item must be the existing
stored subtree with its actual debt target. A fresh default-shaped projection is
not an adequate substitute. This also applies when an unresolved insertion index
could equal a subsequent known selector.

The shared element primitive now rejects those ambiguous stored-composite
selections explicitly. Known indices reuse the exact child and preserve addresses,
contained debts and cleanup. Primitive and source regressions cover both paths.
Supporting dynamic selection requires saved conditional item identity together
with executable coordinate checks; neither is claimed implemented here. Generic
sequence range construction and prefix-finalization partitions remain open rather
than inventing an alternate ownership or storage path.

## MEM-005 — Known selected elements disappeared from coverage as whole-array masks

**Status: fixed for saved known coordinates.**

Reproducer: hold `data[0]` and `data[2..4]` while reading `data[4]`. The physical
coverage must retain `[1,2)` and `[4,len)`. Selected IDs previously had no known
coordinate, so coverage discarded the whole complement. Nested interval holes
also subtracted the absolute view start from already-relative endpoints.

Fix: consume immutable selection facts and saved padded cell layouts. Subtract
known element/interval spans, retain separate holes and use relative endpoints
inside each derived binding. Partial cells are excluded conservatively while
actual stored child payload paths remain structural coverage. Projection address
recipes retain their checked-bounds requirement and create no payload reservation.

Coverage: three source-driven memory regressions check byte holes/restoration,
non-byte cell strides, narrowed nested intervals and projection checks. Unknown
coordinates still publish no invented numeric complement. No native selection
execution or page commitment is established by these numeric tests. See
[Stage 74](stages/74-array-partial-availability.md).

## NATIVE-001 — Unfinished native execution forms

**Status: open.**

C++ scalar/address operands and addrof have native coverage. C emission, assembly
emission, valueof execution and direct aggregate operands still require their
saved ABI/ownership lowering. Unsupported forms stop the pipeline explicitly.
See [Stage 65](stages/65-native-blocks.md).

## ERROR-DESIGN-001 — Cumulative errors and unpublished-result promotion

**Status: deferred by user decision.**

Automatic absorption, implicit from selection, cumulative Error::new/with/of and
promotion are not current language features. The inline generated-enum/sequence,
caller placement and publication ideas remain in
[the design record](design/error-absorption.md). Errors use ordinary explicit
contracts and compatible question propagation under [ERROR_HANDLING.md](../ERROR_HANDLING.md).
The provisional constant policy remains explicitly to be challenged.

## Validation notes

The array-partial batch passed the complete cargo suite: 1,171 library,
107 backend, 23 package/driver, 3 runtime and 2 documentation tests (1,306 total).
Eight primitive regressions, source ownership scenarios and three physical
coverage tests cover the supported static regions. The driver accepts the valid
source through memory/constants, rejects overlap and preserves unsupported
reachable backend diagnostics without artifacts. Dynamic conditional item
identity remains open in OWN-003. See [Stage 74](stages/74-array-partial-availability.md).

The scalar cell-initialization correction passed the complete cargo suite:
1,158 library tests, 107 backend tests, 22 package tests, 3 runtime tests and
2 documentation tests (1,292 total). All 14 sequence primitives and 10 placement
regressions passed. The scalar-kind test was strengthened with branch-dependent
indices and passed a focused final rerun. Raw-byte source check succeeds through
memory/constants and retains the explicit unsupported backend boundary. No
executable source-push support is claimed. Stage 73 records the corrected contract.

The retained-item placement batch passed the complete cargo suite: 1,157 library
tests, 107 backend tests, 22 package tests, 3 runtime tests and 2 documentation
tests (1,291 total). Nine source-driven placement regressions cover saved facts,
caller/input forwarding, frame-held storage, nested obligations and bounds.
Driver regressions verify successful check for the linked-item reproducer and
explicit unsupported memory/backend boundaries without output. This is placement
and diagnostic coverage, not native source-push execution. See
[Stage 73](stages/73-sequence-item-placement.md).

The native growing-bounds batch passed the complete cargo suite: 1,148 library
tests, 107 backend tests, 21 package tests, 3 runtime tests and 2 documentation
tests (1,281 total). Final focused reruns passed the source-driven bounds regression
and expanded isolated runtime failures. The standalone native CMake/CTest build
passed its C++ runtime and C ABI tests (2/2). See
[Stage 72](stages/72-native-growing-bounds.md) for the verified representation and
the remaining executable source-append boundary.

The stored-item/source-push batch passed the complete cargo test suite:
1,148 library tests, 106 backend tests, 21 package tests, 3 runtime tests and
2 documentation tests (1,280 total). The sequence-push driver regression was
rerun successfully with its extracted source reproducer. Stage 71 records which
parts are implemented and which still stop at explicit unsupported boundaries;
this test count is not a native append execution claim.

The Timer/repeated-placement batch passed the complete `cargo test` suite:
1,128 library tests, 106 backend tests, 20 package tests, 3 runtime tests and
2 documentation tests (1,259 total). The final placement refinement also passed
all 130 memory tests and a fresh run of the address-observing retry regression.
Native execution was verified on macOS ARM64; this does not establish other
platforms' execution support.

Focused source-to-binary regressions are in [tests/packages.rs](../tests/packages.rs):

- `migrated_std_timer_wait_and_sleep_use_shared_planned_storage` covers the
  installed Timer constructors, repeated waits and sleep.
- `migrated_std_timer_propagates_clock_failure_and_restores_its_receiver`
  injects failure through an ordinary clock provider while retaining real Timer
  sources.
- `repeated_call_results_preserve_cleanup_and_restitution_on_success_and_propagation`
  observes stable addresses and counts cleanup across successful and failing
  retries.
- `known_nested_error_payload_gap_stops_at_ownership_without_publishing_a_binary`
  preserves OWN-001 as an explicitly unsupported combination, not a fixed case.
- `migrated_std_darwin_descriptor_metadata_seek_close_and_errors_run_natively`
  verifies the resumed, partial Darwin file-module port.

The shared proof regressions live in
[reuse.rs](../src/memory/planner/reuse.rs). Run the focused groups with
`cargo test memory::` and `cargo test --test packages`; run `cargo test` for
the whole suite.

A fixed status above describes the stated regression and supported boundary, not
completion of the entire std migration. The std file inventory is maintained in
[the migration ledger](../stdlib/MIGRATION.md); stage contracts describe the saved
representations and tests. New findings must be added here with their reproducer,
stage, evidence and remaining limits rather than silently removed from coverage.
