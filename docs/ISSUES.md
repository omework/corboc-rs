# Compiler and std issue ledger

Statuses distinguish verified fixes, open implementation gaps and deliberately
deferred design. A passing frontend check is not a native execution claim. Each
entry records the affected shared stage; no feature-specific compiler path is a fix.

## OWN-015 — Conditional storage still executes complete ownership cases

**Status: fixed by the normal evolving-state integration, including recursive
contracts and physical proof consumers.**

Current resolution: the normal compiler runs the mutable scope ledger and
conditional owner stacks directly. SCC scheduling retains cursors and guards;
calls, cleanup and cancellation use the same primitive engine. Independently
changed resource columns and ordered witnesses replace complete-case rows and
per-instruction ownership snapshots. Recursive contracts retain saved fixed-point
certificates and original construction/invocation evidence. Memory and backend
consumers read those resources, including actual lifetime coordinates. Legacy
enumerating flow, canonicalization and snapshot projections are test-only oracles,
not an alternate execution path. The unchanged full hex package regression
builds and executes with exit 42. See [Stage 80](stages/80-evolving-scope-state.md)
for the final verification and serial measurement.

### Historical foundation checkpoint before normal-flow integration

The following paragraphs record the earlier incomplete implementation and its
failed measurements; they do not describe the current normal compiler.

Reproducer: the unchanged [full hex client](reproducers/std-hex/client.crb),
[module](reproducers/std-hex/hex.crb) and
[isolated client](reproducers/std-hex/isolated.crb), with std Result. The full
client still reaches the 4,096 ownership convergence guard under Stage 79.
The independent G/H acquisition example in
[ownership-canbe](reproducers/ownership-canbe/expanded-guards.crb) also exposes the
four concrete case rows retained by the existing interpreter.

Affected stages: ownership flow, callable/cleanup effect application, saved
lifetime evidence and its memory/backend consumers. Stage 79 factors storage but
the previous ConditionalQueue and contract replay instantiated complete cases,
and every FlowStep retained whole before/after current facts. Those exports and
the queue's indexed-case wrapper are now removed. The ordinary worklist, return
outcomes and cleanup tapes still expand concrete paths; that remains combination
enumeration and is not the approved evolving-state interpreter.

The current boundary still clones the input FlowState for each primitive via
cleanup exploration. FlowRunner also keeps complete canonical description
strings at visited instruction positions for convergence. Neither should be
mistaken for the approved single guarded working state merely because FlowStep
no longer saves before/after ownership maps. Replacing the normal kernel,
scheduler and convergence representation remains required.

The approved replacement is one evolving scope object, value-predicate guards,
per-resource conditional owner stacks and direct resource-oriented witnesses.
The foundation supplies these data operations, guarded structural fields and
touched-field transactions, but is not yet normal flow's working state. Normal
flow now streams resource-only lifetime, coverage, metadata, callback and
restitution proofs. Memory/backend consumers query them directly. Identity and
common-kernel rollback use entry journals instead of whole-environment drafts. Nested
commit/rollback, replaced component restoration and existing transactional
ownership regressions cover that change.

New stack tests found that popping/bypassing an entry can reveal an earlier
predicate hidden in its tail. Normalizing the exposed root fixes duplicated
tests of the same predicate and preserves the exact external predecessor.
Read-only identity transactions also leave all allocator facts unchanged;
deterministic diagnostics disregard only hash-bucket order, retaining every
logical field and transaction journal entry.

Limits: primitive tests do not establish guarded normal-flow integration. The
remaining concrete path/call/cleanup execution must still be replaced, and all
construction, lifetime, cancellation, restitution and invocation witnesses
preserved. No guard was raised, alternative dropped or std fixture replaced.
See [Stage 80](stages/80-evolving-scope-state.md).

Verification of the foundation: the full suite and the final library rerun cover
1,374 distinct active tests (1,227 library, 115 backend, 27 package, 3 runtime and
2 documentation). The two existing blocked std native expectations remain
ignored. Twenty-two new primitive regressions check guard/stack operations,
scope evolution and touched-entry rollback; they do not prove integration of
the replacement into normal flow. Whole-ledger completion explicitly rejects
an unsettled other branch instead of dropping its facts.

The partial-implementation [measurement](measurements/80-identity-journal-hex.json)
is not an evolving-state benchmark: full hex still fails the unchanged ownership
guard at 28.897 s / 358.84 MiB, versus 29.098 s / 358.27 MiB for the preserved
Stage 79 executable rerun on the same host. Isolated decode still fails MEM-006
at 11.594 s / 103.62 MiB, versus 11.409 s / 105.75 MiB. No binary was generated;
no speedup is established by this single comparison.

## OWN-016 — Sparse native metadata must exclude raw scalar cells

**Status: fixed for the source-driven native regression.**

Reproducer: [constructor-populated variant](reproducers/evolving-state/raw-cell-variant.crb).
The ordinary pipeline constructs byte storage in a constructor, returns it inside
an enum, selects the variant and reads its first byte. Region capacity is supplied
by the ordinary global annotation; the constructor retains its original push.

Affected stage: executable metadata lowering and C++ emission. Sparse metadata
updates could name a raw byte cell although raw scalar cells have no ownership
metadata bits. This produced unused evidence arrays under -Werror and could skip
closing a surrounding guarded emission. The shared lowering now excludes physical
raw-cell targets before emitting metadata instructions. Entry/formal ownership
modes and all composite metadata updates remain represented.

Coverage: backend regression
sparse_metadata_updates_skip_raw_cells_inside_variant_guards builds and runs
through the normal pipeline, returning 42. The earlier full 115-test native run
also passes after the raw-target filter. That local fix alone did not establish
OWN-015's flow replacement; the final normal integration is recorded in Stage 80.

## MEM-030 — Memory planning still required the semantic proof object

**Resolved in [Stage 99](stages/99-independent-memory-flow.md).** After
validation of a two-exit function and its caller, dropping the semantic
result previously made an otherwise complete flow impossible to plan.
Constructors, loop reuse, guarded coverage and callback preparation were
still indexing the validator's private witnesses. Changing the public lookup
key alone left that dependency in place.

The live dispatcher now publishes execution visits alongside committed state
changes. Memory applies the mutations during traversal, checks physical
liveness at the actual exits and keys reuse by flow location. Executable
metadata is prepared in backend IR. No validation limit changed.

Run `cargo test --lib memory_needs_only_the_published_flow_after_validation`
to drop all semantic body proofs and their resource views and compare body
plans and every slot's physical coverage on both sides of each location.
The normal pipeline still requires successful validation. See
[the full hex comparison](measurements/103-independent-memory-flow.md).

## MEM-007 — A callee-local scalar copy source need not escape into its caller

**Status: fixed for the constructor-populated variant regression.**

Reproducer: the same [constructor-populated variant](reproducers/evolving-state/raw-cell-variant.crb).
The preserved Stage 79 compiler also rejects the equivalent source with
MissingEvidence("append has no stable physical storage binding").

Affected stage: memory planning of nested insertion witnesses. A constructor
copies a local scalar into its returned sequence. The caller retains the
sequence and copied item destinations, but the original scalar belongs only to
the callee's workspace. The caller's append check incorrectly required a physical
binding for that non-escaping source.

The insertion planner still requires sequence and destination bindings in every
plan. A local insertion also requires its source; a retained item always requires
its source and exact storage identity. Only a copied source in a nested callee
witness is checked by the callee's own successful plan instead of being required
to escape. No witness is removed, no payload is relocated and no source type is
recognized by its spelling. The source-to-native regression above covers this
composition and observes the copied byte. Region capacity remains required by
the existing allocation contract.

## MEM-008 — Placement searches repeatedly rebuilt physical observation maps

**Status: direct-query and interval-index fixes verified.**

Reproducer: package tests
migrated_std_native_time_uses_constant_pointer_bindings_and_ordinary_results,
the Timer tests and repeated_call_results_preserve_cleanup_and_restitution_on_success_and_propagation.
Their source is retained in tests/packages.rs. During the streamed-resource
migration the first full suite passed its library/native groups but several
package compiler children remained CPU-bound for minutes. That superseded run
was explicitly interrupted, not recorded as successful.

Affected stage: memory placement. A one-second compiler sample located all its
main-thread samples in Pass::fallback/observations/physical_snapshot. Nested
candidate searches repeatedly assembled live, initialized and parent maps from
the resource index, multiplying traversal cost by candidate count.

Fallback, retention, payload and scope-lifetime queries now use only the relevant
address memberships and saved parent/scope relationships. Held capture addresses
index their active invocation frames directly. Reservation membership is derived
from the current physical bindings after any recursive placement changes. A
common-scope intersection may stop once empty because no continuation can add a
scope back. No liveness witness is dropped, no safety check is weakened, and no
instruction map cache or earlier ownership replay is introduced.

Coverage: all 145 memory tests passed after the direct-query change; the added
finite oracle passes over nested calls, opened-future pins and suspension.
The real native time package regression then passed in 54.55 seconds with both
check and native build/run. A fresh full suite then passed all 1,248 library,
116 native backend, 27 active package, 3 runtime and 2 documentation tests.

Read-only interval indexes now also cover the remaining physical projections'
live, initialized, pin, dependency and parent membership queries. They are built
once by the ownership publisher from saved membership spans. Getters visit
active spans; they do not scan all historical addresses or restore instruction
snapshots. The two independent interval oracles and all 146 memory tests pass.
The native time regression passes with the index in 51.99 seconds. These are
verification timings, not a general performance claim. The integrated-model
hex benchmark at that checkpoint still required replacing the concrete path
interpreter. Stage 80 records the completed replacement and final measurement.

## OWN-017 — Entry-journal rollback must restore definitive binding replacement

**Status: fixed during the kernel journal migration.**

Affected stage: common ownership primitive transaction. Definitive initialization
can replace an uninitialized target's root address. Its old install_binding code
wrote the label map directly, so the new entry journal would not restore that
mapping after an outer failure. The common replace_label operation now journals
that edit; no assignment-specific validator was added.

Coverage: definitive_initialization_rebinding_rolls_back_the_previous_label_mapping
executes the real Assign primitive in a nested transaction, verifies the changed
root identity, then rolls back both position and identity resources and compares
them with the original context. Other journal tests cover one edited stack among
128 variables, inner failure, inner commit and child-scope settlement/pop. This
was found and corrected before publishing a completed migration claim.

## OWN-018 — Proof completion required simultaneous before/after environments

**Status: fixed; normal flow and consumers verified in Stage 80.**

Reproducer: construct two `Data` values with a `clean` method and end their
scope. At completion both original owners have ended, but their sources, modes
and order must still be available to executable finalization. The original
proof completion API borrowed complete before and after ownership environments
at once, coupling evidence publication to preserving a predecessor context.

Affected stage: ownership flow/replay evidence and callback publication.
`PreparedStep` now saves the input operands and resource point before mutation;
completion consumes the saved inputs and current output only. Callback sources
come from saved root operands and the existing per-place disposition columns.
Their ordered lists belong to each
proof row, so distinct outcomes sharing an input point cannot overwrite one
another. No owner tree or fact-map root is retained by this input resource.

Coverage: source-driven
`ended_cleanup_positions_keep_saved_callable_sources_after_the_transition`
checks both original callable sources after their storage is no longer live.
`shared_input_point_keeps_each_variant_outcomes_own_cleanup_witness` checks two
outcomes sharing one input point and preserving distinct guarded payload lists.
Existing acquired-assignment, native read, return restitution, cancellation,
construction-witness and native cleanup tests exercise the common consumers.
This input-boundary fix alone did not eliminate concrete execution. The later
normal integration removes those paths and cleanup tapes; see OWN-015 / Stage 80.

## OWN-019 — Callback proof input collection repeated a full structural inventory

**Status: redundant inventory removed and normal integration verified; remaining
compile latency tracked in PERF-001.**

The following measurements record the earlier resource-only checkpoint.

Reproducer: the unchanged full hex fixture in OWN-015. The first
[streamed-resource measurement](measurements/80-streamed-resources-hex.json)
failed at the unchanged convergence guard in 61.802 seconds / 297.75 MiB, versus
28.354 seconds / 358.11 MiB for the preserved compiler. This is a regression,
not completion of the requested guarded model.

Affected stage: ownership proof production. The new callback input table walked
every structural position again and saved its storage/disposition/source beside
the existing eligibility/disposition walk. A large proof therefore performed
redundant path cloning, membership indexing and value interning.

Callback inputs now save only root-to-callable-operand bindings and reuse the
existing per-place eligibility columns for exact storage and own temporary
status. Ancestor temporary status remains separate. An action's saved typed path
extends the root operand without constructing an ownership tree or guessing a
source. Ordered callback lists remain per proof row, including outcomes sharing
one input point. Scope/cancellation context rules are unchanged.

Coverage so far: all 318 ownership tests pass, including ended cleanup sources,
shared input points with distinct variant cleanup witnesses, return debts,
native restrictions and cancellation. The first regression measurement is kept;
new measurements must not overwrite it. Resource-query optimization does not
remove concrete execution paths, instruction input clones or canonical state
keys. The new [paired run](measurements/80-shared-callback-inputs-hex.json) still
fails at the same guard in 61.187 seconds / 290.72 MiB, versus 28.416 seconds /
357.33 MiB. Removing this inventory did not recover the runtime. A separate
[diagnostic sample](measurements/80-proof-observation-profile.json) finds 620 of
738 samples inside resource observation during concrete replay, particularly
storage/obligation scans. This is a local sample, not a whole-program percentage.
The main guarded-state integration was still open at that checkpoint. Stage 80
now verifies it through native execution. No full-state cache or reduced proof
guard was introduced to mask the regression; final latency remains PERF-001.

## OWN-026 — Ending membership must keep its guard

**Status: fixed in the common kernel and normal flow; Stage 80 verified.**

Reproducer: the same intermediate holder ends under G and survives under !G,
while another surviving holder has it as predecessor. An unguarded set of ending
OwnerIds incorrectly rebases/finalizes the !G relationship as well. A masked
slot must still contribute its ending owner; requiring active access would omit
precisely the predecessor being bypassed.

Affected stage: common ownership boundary settlement and Finish instruction
marshalling. Ending membership is now OwnerId -> GuardId. Rebase, readiness,
dangling-target checks and slot clearing intersect that membership and the
actual live continuation. The surviving holder's own ending guard is subtracted
before rebasing. This does not select a representative environment or lose an
empty acquisition's restitution link.

Coverage: `the_same_holder_can_end_on_one_guard_and_survive_its_predecessor_on_another`
in `evolving/settlement_tests.rs`; masked-slot and partial-guard Finish regressions
in `evolving/ending_instruction_tests.rs`. Foreign domains reject transactionally.
The final normal runner uses these same guarded operations, with source/native
coverage and the complete suite recorded in Stage 80.

## OWN-027 — A newly named replacement must survive validated rehome

**Status: fixed in shared movement and normal flow; Stage 80 verified.**

Reproducer (saved flow vocabulary): Bind outer slot 0; EnterScope; Rebind slot 0
with a fresh value; LeaveScope. Rebind gives the new value a fresh label and uses
Relocate to keep the outer activation. Previously only the child overlay held
that label, so settlement rejected it as LocalStillLive even though its actual
owner belonged to the parent.

Affected stage: common movement and scope resumption. Validated Relocate now
records its receiving binding in the destination activation's ledger as well as
the current overlay. Both touched entries participate in primitive rollback.
No owner origin is rewritten, payload relocated, debt erased or lexical local
implicitly exported. Carry continues to require its explicit boundary export.

Coverage: `rebinding_an_inherited_slot_keeps_its_original_activation_after_cleanup`
in `evolving/instruction_cursor_tests.rs`, plus the existing guarded relocation,
read preservation, restitution and child-settlement regressions. Stage 80 now
records normal-flow verification and the final unchanged-fixture measurement.

## OWN-028 — Saved field queries need a common guard witness

**Status: fixed in normal guarded proof consumers; Stage 80 verified.**

Reproducer: a source point has guard G, a slot has guard H and a saved selection
has guard G xor H. All pairs intersect, but the three conditions have no common
execution. Pairwise filtering would fabricate a selectable physical position.
Affected stage: saved ownership resources and their memory/backend consumers.

The saved-only reader retains all relevant conditions and uses exact conjunction
queries over the immutable predicate DAG. Coverage queries check the whole premise
against the union of saved conclusions. No ownership environment is reconstructed.
Tests include the source-point/slot/selection reproducer and independent finite
truth-table checks for conjunction/implication. Unknown and foreign proof domains
remain errors. The final normal pipeline uses this reader; source/native tests
and the complete client verify the integrated consumer (Stage 80).

## OWN-029 — Dirty publication must follow structural and lexical dependencies

**Status: fixed in the normal evolving publisher; Stage 80 verified.**

Reproducers: acquiring a child must remove whole-parent availability; returning
from only one branch must remove a local constant slot only on that guard; an
explicitly carried constant must survive there; an inherited slot updated in a
child must remain visible after resumption. A frozen indexing receiver must retain
its actual storage even when the source slot is subsequently rebound.

Affected stage: dirty ownership-resource publication. Structural changes refresh
relevant ancestors/descendants. Lexical declaration, call namespace and explicit
exports gate slot membership independently. Receiver region/position/storage and
saved selection tokens have independent versioned columns. Cancellation narrowing
and context restoration explicitly invalidate affected resource keys. No stack or
current-map root is retained as an instruction checkpoint.

Coverage: `evolving/publication_tests.rs` covers guarded restitution, parent/sibling
availability, unchanged-read spans, lexical constant exports, frozen receiver
consumption, exact saved selection queries and physical coexistence. Masked bytes
remain physically live even though unavailable to the prior holder. The normal
runner now uses this guarded publisher, as verified in Stage 80.

## OWN-030 — Opened descriptors need an execution lifetime witness

**Status: fixed in the normal recorder and memory reader; Stage 80 verified.**

Reproducer: `async fn value(a:i64)i64{yield;return a;}` called by an async
function using `let future=value(base); return future.await;`. OpenCapture
unpacks the future and ends its ordinary descriptor position before Invoke runs
the saved body. Treating the ended position as permission to reuse descriptor
storage would lose the code descriptor while its execution is still in progress.

Affected stage: saved ownership operation witnesses and physical lifetime queries.
The recorder freezes the actual descriptor storage before opening, then records
its creator/call namespace, opening point, remaining guarded lifetime and ordered
call-end releases. The memory reader includes this explicit pin plus saved creator
scope membership. Guard-specific/nonreturning continuations do not get a fake
release. Cancellation uses its saved context mode; resumption keeps the normal pin.
Only the matching saved Invoke/callee boundary closes the execution pin; a clean
callback that runs while OpenCapture is unpacking must not release it early.
No payload, hidden owner, language reference or restitution target is introduced.

Coverage: `an_await_keeps_its_opened_descriptor_until_the_saved_call_finishes`
starts from source through normal frontend/lowering, includes child yield,
cancellation/resumption, proves ordinary storage membership has ended after
OpenCapture, and proves physical liveness through the call but not after release.
The existing kernel OpenCapture tests retain constant/owned capture and nested-debt
coverage. A parameterized synchronous closure passes its descriptor as an ordinary
operand and does not emit OpenCapture. A saved-primitive cleanup-during-open test
checks that the pin ends at the intended Invoke, rather than the intervening clean
call; both primitives retain their original common invocation NodeId. PARSE-003
tracks the separate empty-closure
issue. The final native suite verifies the integrated path; see Stage 80.

## OWN-024 — A nonreturning clean is not a returning scope exit

**Status: fixed in shared guarded settlement and normal flow; Stage 80 verified.**

Reproducer: `a_nonreturning_clean_removes_only_its_guard_from_boundary_resumption`
in `src/ownership/evolving/settlement_tests.rs`. A clean callback returns on G
and continues indefinitely on not-G. The guarded finalizer correctly emitted no
destruction on not-G, but completion bookkeeping required the still-running local
to be ended there and reported `LocalStillLive`.

Affected stage: evolving scope settlement. Local exit checks now apply to the
returning guard. Nonreturning paths have no exit; their values are neither
restituted nor destroyed or released. The boundary resumes only G, preserving
its ordered cleanup actions and the terminated guard separately. Coverage also
checks partial scope settlement and the finalizer's suspended activation check.
Those direct regressions established the primitive fix. The final normal runner
and cancellation publication are additionally verified by Stage 80's full suites.

## OWN-025 — Projected writes must freeze evaluated boolean source contents

**Status: fixed and directly covered in the evolving kernel.**

Reproducer: `a_projected_write_freezes_the_source_value_before_invalidating_may_alias_facts`
in `src/ownership/evolving/values_tests.rs`. An unknown sequence index receives
the known value read from index zero. Invalidating potentially overlapping
coordinate facts before saving that read would lose the evaluated source's
predicate and incorrectly type the new destination value as unknown.

Affected stage: guarded current-value facts. Read source contents before mutable
access invalidates aliases, then install the saved expression at the selected
destination. Overlap uses the existing region primitive, not address-ID inequality.
Coverage includes disjoint writes, unknown aliases, copied independent values,
conditional writes, loan restitution and nested rollback. New predicate provenance
also rolls back. The normal runner now uses these value facts; Stage 80 records
the additional source-to-native and complete hex verification.

## OWN-023 — An abstract restitution endpoint cannot erase concrete child links

**Status: fixed; actual caller instantiation is required and integrated.**

Reproducer: `an_uninstantiated_external_endpoint_cannot_erase_a_live_empty_child_loan`
in `src/ownership/evolving/transitions_tests.rs`. A sequence root has an abstract
Input predecessor and an active loan of an empty interval. Whole-byte availability
permits using the root, but does not permit ending the root while its child loan
still names that root as a restitution destination.

Affected stage: guarded restitution. Returning only an external Input action could
end the holder without rebasing its concrete child links. The kernel now requires
those links to be instantiated before external restitution. Its check includes
empty loans and contained debts; it never equates whole-byte availability with
permission to forget them. Failure preserves the holder and exact predecessor.
Ordinary concrete-target restitution keeps its existing behavior.

This does not define a new source rule or invent an external receiving address.
The normal caller/input instantiation must supply the actual symbolic receiving
positions, as the existing pipeline does. Primitive support for a bare abstract
endpoint is not evidence that arbitrary uninstantiated partial exits are covered.
The final normal flow and recursive contract applications retain these actual
receiving positions and empty debts; see Stage 80's integrated verification.

## OWN-022 — Parent resumption must keep a rebound inherited owner's new facts

**Status: fixed in the guarded state and normal flow; Stage 80 verified.**

Reproducer: `scope_resumption_keeps_new_owners_of_inherited_bindings_without_an_export_exception`
in `src/ownership/evolving/transitions_tests.rs`. A child conditionally rehomes an
inherited binding to its existing parent activation. Resuming the parent without
an explicit local export must retain the new owner on G and the old owner on
not-G, with their storage, structure and exact stack relationships.

Affected stage: evolving scope settlement. Binding propagation already retained
inherited rebinding, but the owner filter only considered pre-entry parent
bindings and explicit child exports. It could propagate the new binding while
discarding the new owner's current position/structural facts. Settlement now
includes the current owners of inherited bindings in the surviving-owner set.
It does not grant escape permission to an owner whose creator activation dies;
relocation still records the active parent origin before the child is settled.

Coverage: the regression resolves the inherited binding after resumption and
checks both guarded owner identities, without an export exception. The final
source/native suites additionally verify the normal integration in Stage 80.

## OWN-021 — Guarded destination freshness must inspect the reachable guard

**Status: fixed in the guarded kernel and normal flow; Stage 80 verified.**

Reproducer: `one_label_can_be_born_on_disjoint_guards_without_redeclaring_an_ended_binding`
in `src/ownership/evolving/transitions_tests.rs`. Declare the same label on G and
not-G, acquire it after the join and restitute that acquisition. Both original
storage/owner identities and their exact predecessor guards must survive.

Affected stage: evolving ownership declaration and destination validation. The
initial port used dictionary membership as freshness, rejecting a label that was
explicitly Absent on the reachable arm because another arm had encountered it.
Checking Absent under the current guard and retaining the other arm fixes this.
Ended and Consumed still count as encountered: neither can be redeclared as fresh
storage, even after restitution. The regression checks both the legal disjoint
birth and the rejected redeclaration of an ended acquisition.

Coverage began with 43 targeted guarded-kernel tests. Stage 80 now verifies that
same kernel through normal flow and the unchanged full hex native build.
No witness or existing analysis guard was removed.

## OWN-020 — A guarded binding must still designate its label's actual owner

**Status: fixed in shared operand resolution and normal flow; Stage 80 verified.**

Reproducer: the direct guarded-kernel test
`guarded_kernel_rejects_a_second_label_without_an_acquisition` declares a second
label pointing to an existing top position without performing a transfer.
The data container's top query alone says that position is active. It is not
permission for a second label to acquire the value.

Affected stage: guarded common primitive operand resolution. The new resolver
checks `OwnershipIdentities::owner_label` as the existing concrete resolver does,
then validates active ancestors and the selected region. It rejects the alias
instead of turning a data-map edit into a second active possession. No
source-language reference or alias feature is introduced.

Other kernel-port regressions distinguish uninitialized/unmasked storage from
readable storage, inherit guarded read, retain conditional receiver origins and
require a unique enum tag even when another alternative has no payload.
These tests call the shared Engine against the evolving ledger. The final normal
source-to-native integration is separately verified in Stage 80.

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

**Status: ownership diagnostic resolved by Stage 80; nested returned-payload placement remains open.**

An initial retry fixture constructed a Token acquiring a caller counter, then
returned either Result::Ok(token) or Result::Err(Code::Failed(token)), where
Code is an ordinary enum containing Token. Ownership validation reported
`alternative presence requires a control-flow proof` before memory planning.
The Token has clean that updates/restores the acquired counter. That earlier
diagnostic fell back to the source root rather than identifying the exact
failing payload access. Stage 80 reports the remaining memory boundary at step.

The [source reproducer](reproducers/ownership-nested-error.crb) is covered by a
normal-driver regression that verifies the ownership diagnostic and absence of a
binary. The failed combination needs isolation in the shared variant/finalization
representation. No access check was weakened, no variant guessed, and no partial
ownership proof published. The placement regressions separately exercise ordinary
structured errors carrying the same cleanup/restitution obligation; they do not
claim this nested enum combination is fixed.

Stage 80 advancement: the unchanged source now completes ownership validation
with guarded nested variants and finalization witnesses. It stops during memory
planning in `step` with `UnresolvedEscape`, before C++/binary publication. The
normal-driver regression now checks this actual remaining boundary and absence
of both artifacts. It does not claim nested-error native execution. A bounded
result reservation covering the escaping nested payload's full lifetime must be
proved through the shared placement primitives; no hidden allocation, relocation
or relaxed cleanup rule has been introduced.


## TYPE-001 — Generic inference from a matched payload

**Status: open observation from the explicit-conversion migration.**

An ordinary generic method call OuterError::from(error) inside a Result::Err(error)
match arm reported CannotInfer during call typing. Explicitly supplying
OuterError::from<InnerError>(error) passes the native generic-body test. That is
supported explicit syntax, not a fix for inference. This concerns an explicit
ordinary method call; implicit from conversion remains deferred. A reduced
inference regression and the dependency between pattern typing and call inference
still need isolation before changing the shared inference worklist.

## PARSE-003 — Empty closure has more than one CST

**Status: open; exposed by source-driven evolving-proof integration.**

Reproducer: [empty-closure.cb](reproducers/evolving-state/empty-closure.cb).
`fn run()i64{let base=41;let f=||{return base+1;};return f();}` fails
with `Ambiguous { production: "source_file", start: 0, end: 61 }` before AST
construction. The grammar currently has both DOUBLE_PIPE_OPERATOR and
PIPE, optional parameters, PIPE alternatives for closure_parameters; that is a
candidate source of duplicate empty closures. The exact parser/grammar correction
has not been verified yet. No language rule or parser priority is changed here.

The opened-descriptor lifetime regression instead uses the existing await
lowering (which actually emits OpenCapture). A parameterized closure's descriptor
is passed as an ordinary call operand and does not use this open/unpack operation.
Neither observation removes or resolves the empty-closure reproduction. The gap
is independent of the normal evolving-flow cutover and its final hex measurement.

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

**Status: push, len and capacity approved; finite execution implemented; pop pending.**

The approved queries are len(self: read) usize for initialized item count and
capacity(self: read) usize for authorized capacity in items. Original bindings
use their growth grant; a derived range reports only its narrowed extent.
Queries use ordinary read acquisition, so they cannot acquire a partially
unavailable whole sequence. push(self, item: retain T) preserves contained debts.
Finite push/index/query paths now execute through native code (Stage 75).
General repeated contents, incoming-prefix finalization and pop remain unfinished.
Collection algorithms remain visible in std using shared primitives; no container
stub or compiler type-name implementation bypasses these dependencies.

## STD-002 — Append needs saved inserted possessions

**Status: finite tracked append implemented through native execution; repeated contents open.**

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
Build/emit-cpp/native execution now consume saved finite insertion witnesses.
Finite repeated-insertion summaries remain pending. Stage 73 now proves finite link-cell item placement, including returned
containers. Raw-byte placement is STD-008 below. No payload relocation or
general repeated-insertion support is claimed.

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
whole-value ending with an unrepresented prefix stops ownership validation.
Finite represented append executes natively without this missing prefix case.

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

**Status: fixed for finite link-cell insertions through native execution.**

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
driver check, emission, native build and run now succeed, preserving cleanup
and the captured counter's restitution. Arbitrary repeated insertion and prefix finalization remain
STD-004/STD-003, not fixed by this placement proof.
See [Stage 73](stages/73-sequence-item-placement.md).

## STD-008 — Scalar cell initialization was incorrectly treated as storage retention

**Status: fixed through ownership, memory and native execution.**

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
kind and numeric byte-cell bounds/commitment. Source-native regressions now
execute raw-byte and padded i64 cell copies plus fatal capacity failures.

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

**Status: finite executable access and stored-item finalization implemented.**

Reproducer: build/emit-cpp on
[sequence-push-retained.crb](reproducers/sequence-push-retained.crb).
After memory planning succeeded, backend traversal could first encounter cleanup
through a sequence's stored Index component in main, before lowering pack's
AppendSequence. It reported InconsistentEvidence("missing component layout")
because it attempted a static descriptor-field lookup for an element in backing.

Typed place lowering first diagnosed this unsupported boundary explicitly. It now
uses the saved sequence cell ABI and bounded backing, with links selecting the
original composite payload. Frozen local selections keep evaluated indices;
foreign/recursive NodeIds require actual local production provenance. No static
descriptor field is fabricated. Driver and backend regressions execute retained
items with stable native addresses, exactly-once cleanup and counter restitution.
General repeated contents and incoming-prefix finalization remain STD-004/003.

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
ownership result. Finite executable selection is now verified in Stage 75.

## OWN-003 — Ambiguous composite selection could lose stored obligations

**Status: unsafe placeholder substitution prevented; conditional identity open.**

Reproducer: insert two Items carrying different temporary counter fields, then
acquire `store.items[i]` with runtime i. The selected item must be the existing
stored subtree with its actual debt target. A fresh default-shaped projection is
not an adequate substitute. This also applies when an unresolved insertion index
could equal a subsequent known selector.

The shared element primitive now rejects dynamic stored-composite selections
explicitly, including an unrepresented incoming prefix: missing tracked children
are not proof that a default-shaped selected item has no contained debts. Known indices reuse the exact child and preserve addresses,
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

## STD-011 — Imported primitive queries failed namespace discovery

**Status: fixed through actual-source native integration.**

Reproducer: import std::bytes::content_eq whose read [u8] parameters call len().
Standalone query programs passed but the imported module reported NotNamespace
for [u8]. MemberResolver's independent worklist did not recognize the newly saved
query interface as a completed primitive, though contextual typing did.

Fix: MemberTable::is_primitive is the common saved-interface predicate used by
namespace/member discovery and contextual worklist completion. Ownership and
backend consume the saved query record. Coverage includes query arity/detached
method negatives and the actual std byte comparison check/emit/build/run test.

## OWN-004 — Dynamic bounds were rejected on a skipped empty path

**Status: fixed; runtime bounds remain mandatory.**

Reproducer: content_eq(empty, empty) with a loop guarded by i < input.len().
Ownership rejected the dynamic body index when an abstract caller extent was
empty, without proving the numeric loop guard. A runtime index requires the
saved checked selection; an empty abstract extent is not proof the access runs.

Known coordinates still reject statically when out of bounds. Dynamic selection
always retains the checked-address operation, which fails before payload access
if executed out of bounds. Native tests cover actual empty access, derived empty
access and index beyond initialized length; the real guarded byte-comparison
program accepts empty inputs and executes safely. No scalar guard proof is faked.

## OWN-005 — Read projections accumulated or lost empty restitution targets

**Status: fixed in shared restoration and boundary transitions.**

Reproducer: repeatedly call a read byte helper that indexes its input; separately,
return its read acquisition while an empty descendant interval remains live.
Free metadata introduced by a read call accumulated across iterations. Treating
an available root as free could also prune a descendant whose empty view masks no
bytes but still has a restitution obligation. An ending owner's outgoing target
could remain aimed at its dead holder.

Fix: prune only new fully free Selected/Interval metadata, preserving predecessor
receipts and stored children. Every descendant must be definitive, available and
untransferred. Reuse shared outgoing-target rebasing on Restore, then reload the
modified holder mirror before replacement. Primitive tests check pruning versus
saved receipts and empty descendant pins; native byte comparison exercises loops
and empty ranges. Bounds, identities and payload addresses are preserved.

## OWN-006 — Scalar write receipts prevented convergence or erased caller facts

**Status: fixed with shared projection completion and region fact invalidation.**

Reproducers: a loop writing output[i]; bytes[0] = helper(bytes) where helper writes
bytes[0]; and bits[0]=true followed by bits[i]=false and a read of bits[0].
Completed scalar lvalue views accumulated. Pruning during Assign itself was too
early: RHS/target intermediates and enclosing predecessor receipts could still
need that selected path. Boolean facts for possibly overlapping siblings could
also retain an obsolete value.

FinishProjection runs after assignment intermediates finish and removes only
free scalar Selected metadata absent from enclosing predecessor mirrors. It does
not delete Index/Element stored children or bypass finalization. Writes invalidate
possibly overlapping sibling facts through the common region checker. The native
write-loop/helper/bool regression verifies actual results. Recursive scalar index
returns preserve ordinary temporary acquisition: returning a loan into a dying
local array rejects; assigning the returned scalar first makes an explicit copy.

## OWN-007 — A captured field path could select replacement storage

**Status: fixed transactionally in receiver capture.**

Reproducer: parent.child.data[replace(parent)], where replace assigns a new Child
to parent.child. The root owner address/path remains unchanged but the selected
sequence value has a different identity. CaptureRegion now retains the value's
AddressId in addition to its owner position, and selection checks both after
operand evaluation. The source regression rejects without publishing ownership;
valid frozen-index native programs continue to execute normally.

## STD-012 — Hex client expands ownership replay to several gigabytes

**Status: fixed by the normal evolving-state integration; paired measurement recorded in Stage 80.**

Reproducer: [the complete hex client](reproducers/std-hex/client.crb), retained
with [the candidate](reproducers/std-hex/hex.crb).
It checks round trips, short buffers, invalid/odd input, unchanged output on errors
and empty input. Parsing completes. Profiling identifies ownership invoke_trace,
replay, path-state cloning and proof expansion. A stopped run reached roughly
4.3 GiB RSS after 3m21s; this is an observation, not an accepted resource bound.
The nibble helper saves four complete returns and 24 checked prefixes; decode
expands to eight returns and 161 prefixes (6,274 isolated proof steps).

[The proposal](design/scalar-prefix-coverage.md) would prove redundant prefix
coverage for a narrow read-only builtin-scalar class while retaining all complete
return/construction witnesses. It is approved and implemented in [Stage 76](stages/76-scalar-prefix-coverage.md);
full body and argument validation remain mandatory. No special hex compiler path, native rewrite or fixed replay count is
used. Passing byte comparison does not fix this failing combination.

The scalar-helper proof retains all four nibble return witnesses and removes its
24 redundant checked prefixes, with equal complete return traces and read/write
effects in direct comparison tests. Its first complete-client retry still reached
about 5 GiB RSS in 33 seconds and was stopped. This is an unresolved scaling
combination, not a native hex success. The isolated candidate still reaches the
separate MEM-006 placement diagnostic. The ordinary caller regression preserves all helper witnesses; this proof does
not join result identities or factor completed caller traces.
Shared histories were implemented first (Stage 77), with a complete-client
ownership-budget failure at 5.98 GiB. The user subsequently approved reduction
into current facts, summarized effects and separate lifetime/requirement evidence.
[Stage 78](stages/78-compact-ownership-evidence.md) implements this separation and
immutable copy-on-write current snapshots. It preserves all construction witnesses
and the existing analysis limits. The new full-client measurement is recorded
there; this representation change is not by itself a successful native hex claim.
[Stage 79](stages/79-conditional-ownership.md) adds CanBe with shared conditional
acquisition relationships and preserves boolean guard/copy correlations. Its
same-host serial comparison still fails the unchanged 4,096-case guard: 28.57 s /
356.70 MiB versus the saved Stage 78 binary at 27.43 s / 298.00 MiB. No performance
gain is established. At that historical checkpoint, the kernel still enumerated exact cases and retained
indexed concrete evidence; fact sharing is not a completed solution to this issue.
The isolated module still fails MEM-006. See
[the record](measurements/79-canbe-ownership-hex.json).




Current resolution: normal flow, calls, cleanup and consumers now use the
approved evolving ledger, conditional stacks and independently saved proof
columns. The original complete hex client builds through every normal stage
and its executable returns 42. The full native package regression is active;
no fixture, guard or failure case was removed. Stage 80 records final verification
and the paired unchanged-fixture measurement. Earlier failed timings above remain
historical observations, not current compiler results.

The [final serial pair](measurements/80-evolving-flow-hex.json) records the full
debug build succeeding in 441.19 s / 304.88 MiB and its actual binary exiting 42.
The preserved compiler rejects ownership after 28.41 s / 357.56 MiB. This closes
the enumeration/budget blocker; the remaining latency is tracked separately as
PERF-001. It is not a successful-workload speedup claim.

## MEM-006 — Hex decoder needs an earlier repeated-result reservation

**Status: fixed using guarded cycle/lifetime proofs and the shared linked-reservation placement.**

Reproducer: load [the isolated candidate](reproducers/std-hex/isolated.crb) with
the temporary std tree described in [its README](reproducers/std-hex/README.md).
Ownership completes, but memory planning reports RepeatedEscape for a scalar
CallResult used in decode's loop. The shared reuse proof succeeds: the previous
generation is dead before reentry. Its reservation still needs an enclosing
scope, and the independent can_hoist proof fails because construction is not at
that scope's permitted entry prefix. Reuse and earlier reservation are separate
requirements. No condition is removed merely because reuse succeeds.

Keep the original candidate and complete client. The driver must stop without
C++/binary output until a valid shared reservation placement is proved. There is
no payload relocation, hidden heap allocation, scalar return copy or dropped
cleanup workaround. Timer's existing proved repeated-result cases remain covered.

Current resolution: the evolving proof keeps actual cyclic entry/reentry and
incoming-edge coordinates, construction paths and call provenance. Shared
placement consumes those successful lifetimes/relations rather than a replay
ordinal or reconstructed instruction snapshot. Source-to-physical point reuse
preserves every distinct observation. The unchanged isolated module and complete
client now pass normal memory planning; the isolated build regression expects
native success and the full client returns 42. No reset/hoist check is bypassed.

The same [final pair](measurements/80-evolving-flow-hex.json) records the unchanged
isolated `check`: baseline RepeatedEscape after 11.38 s / 104.03 MiB; current
successful check after 14.34 s / 111.42 MiB. Its separate active package test also
builds and executes the isolated source through the ordinary native pipeline.


## OWN-008 — Scalar coverage must preserve position-dependent constant checks

**Status: fixed during scalar-prefix implementation; source regression passes.**

Reproducer:

```corbo
const VALUE:i64=3;
fn helper(flag:i64,value:read i64)i64 {
    if flag>0 { let alias:=value; }
    return value+1;
}
fn caller(flag:i64) { let result=helper(flag,VALUE); }
```

The owned symbolic helper prototype validates, but an actual constant has no
ownership position for the temporary acquisition. Both branches eventually read
value, so convergence can keep the returning witness without that acquisition.
The ordinary prefix contains its required CheckTemporarySource. The initial
scalar admission whitelist was too broad and omitted that check on calls.

Fix: restrict input operations to value reads/copies/computation. Temporary
assignment, source-position checks, expansion and legacy position writes retain
ordinary analysis. Moves/acquisitions can use only local slots established by
fresh/copy scalar initialization, whose owned positions also exist when inputs
are constants. The helper is valid for owned inputs but receives no scalar
coverage fact; its constant caller rejects with ConstantAssignment and publishes
no ownership resource. No special constant-case validator or language rule was
introduced. The existing constant policy remains provisional and to be challenged.

Coverage also preserves concrete generic scalar local-return coverage, ordinary
argument exclusivity/read checks and all complete construction/return witnesses.

## OWN-009 — Snapshots duplicated their entire proof-history prefixes

**Status: shared histories verified; normal integration completed in Stage 80;
remaining compilation latency tracked in PERF-001.**

The following records the historical Stage 77 snapshot-based checkpoint, not
the current normal execution representation.

Reproducer: clone a proof state repeatedly while appending trace/action events;
each Vec clone copied all earlier events. FlowStep before/after states, prefixes
and nested-call replay retained many such copies. The same issue is exercised by
[the complete hex client](reproducers/std-hex/client.crb).

ProofLog now shares immutable Arc-linked prefixes and appends one new entry.
Chronological/equality/debug semantics and nested call coordinates remain intact.
Clear and long-chain release are iterative. Action publication explicitly clones
selected events into the existing output vector; old prefixes are not copied on
each snapshot clone. PathState/scope/owner/tree storage remains unchanged.

Four container regressions verify sharing without payload Clone, branch isolation,
zero old-payload copies across 100 forks, exact event ordering/release and 200,000
entries dropped on a 64 KiB stack. Source-generated nested proofs verify shared
history entries alongside separate complete path snapshots. A nested prefix test
preserves ordered matching and the special final partial-call rule. All 255
ownership tests pass; [Stage 77](stages/77-shared-proof-histories.md) records limits.

The full client completed its attempted build in 38.20 seconds with 5.98 GiB peak
RSS, exiting at the existing 4,096-entry worklist-state budget. The key is (block,
instruction, canonical state), not a loop-iteration counter. No ownership proof
or binary was published. The isolated module took 11.41 seconds / 192.28 MiB and
still failed with MEM-006. [Raw measurement data](measurements/77-shared-histories-hex.json)
includes command, hashes and diagnostics. The earlier approximately 5 GiB / 33 s
run was manually stopped, so no complete paired performance improvement is
established. Snapshot sharing and state-budget handling remain separate questions;
no guard, ownership state or witness was discarded to force completion.

## OWN-010 — Compact checkpoints must preserve every selected callee witness

**Status: fixed during the compact-representation migration.**

Reproducer: the source-built scalar-prefix regression calls a four-outcome nibble
helper from an ordinary caller. Only two canonical caller outcomes remain. Moving
all traces out of before/after checkpoints and retaining only exit traces lost
three selected helper witnesses from the saved evidence; the existing assertion
observed one distinct helper witness instead of four.

FlowStep now saves the source ProofOperation and a separate call_requirements Arc
for the exact selected callee requirement/construction path. LifetimeEvidence
retains every row, CFG edge, invocation/activation and convergence correspondence.
Current checkpoints still contain no cumulative action/trace histories. No caller
result identity is merged and no finalization/placement check is relaxed.

Coverage: the unchanged four-witness expectation, canonical contract-postcondition
comparison, primitive acquire/restore and write-effects tests, immutable branch
snapshots, rollback, nested call provenance and ordinary source-to-native suites.
See [Stage 78](stages/78-compact-ownership-evidence.md). This fixes evidence retention;
it does not resolve STD-012's state budget or MEM-006's reservation placement.


## OWN-011 — Known empty input loses a guarding length predicate at a call

**Stage 96 verification** — The minimal guarded input and complete native
codec client now pass. The unconditional empty access still fails. Both
regressions run by default. The binary candidate remains outside installed
std. The following diagnosis records the original failure.

Reproducer: [the minimal client](reproducers/std-binary/empty.crb) calls
read_u8 with known empty bytes. [The candidate](reproducers/std-binary/binary.crb)
first returns BufferTooSmall when input.len()<1; its subsequent input[0] cannot
execute for that input. The module checks, but the normal caller build rejects
with ownership Bounds(OutOfBounds). The complete attempted
[client](reproducers/std-binary/client.crb) is preserved too, including ordinary
round trips, invalid booleans, narrowed ranges and all empty error cases.

Cause: ordinary expression ownership lowering reads its scalar operands and
creates an unknown result. The length comparison is not saved as a predicate
linked to the receiver extent. Contract requirement paths do not retain that
numeric guard, so the actual known-empty caller is checked against the indexed
path as well. This is an analysis precision/guarded-requirement gap, observed when
std resumed after Stage 78's measurement. Current-fact compaction does not add
numeric predicate evaluation or make an unknown path harmless.

Required shared direction: preserve guarded access requirements tied to saved
sequence-length and scalar predicates. Keep direct known-invalid bounds rejection,
runtime bounds checking, all reachable effects and source CFG identities. Do not
patch binary read_u8 by spelling/type recognition, switch it to native code or
weaken bounds checks. A broader scalar predicate representation must be made
explicit before dependent implementation.

Coverage: the default normal-driver regression checks the candidate module,
verifies the minimal client's ownership diagnostic and verifies no binary is
published. The full source-to-native expectation remains explicitly ignored for
OWN-011; it is not a migrated/installed API. Hex's STD-012 and MEM-006 blockers
remain separate. See [the reproduction notes](reproducers/std-binary/README.md).


## OWN-012 — Call predicates and scalar copies lost acquisition correlations

**Status:** fixed for saved boolean predicates/copy snapshots; general numeric
predicate analysis is not implemented by this fix (OWN-011 remains open).
**Stage:** ownership flow and contract replay.

Reproducer: `let x = choose(flag, a, b); if flag { read(b); } else { read(a); }`,
where choose returns a on true and b on false. The saved return witnesses lacked
branch predicates. Testing a scalar copy of flag also failed to relate that copy
to the original flag, so the valid sibling access was rejected as inactive.

Fix: save RestrictBoolean in the shared primitive trace, and track current boolean
copy-value equality separately from owners/addresses. Retain the condition through
calls; detach on writes, remove dead members and invalidate unknown/native facts.
The current-fact observer runs at the actual primitive boundary, not by executing
completed call action histories again. Replaying a setter's old writes had erased
its final true fact during development; the saved-postcall regression covers it.
Conditional source/availability/target columns share one decision domain in CanBe.

Coverage: decision graph and four-choice primitive tests; source guarded access,
unconditional/changed-flag rejection, call-final facts and recursion tests; native
four-choice mutation/restitution through check, emit-cpp and build/run. All complete
construction/return and indexed cleanup/cancellation rows remain required.

A previous recursion fixture used an unchanged false flag on the recursive path,
so it could never reach its true-only base return. It is now explicitly retained
as a one-origin/nonreturning-path regression, including its unreachable postcall
misuse. The two-origin recursion test now passes true on the recursive call; the
negative postcall-misuse test likewise reaches a returning call. This corrects
fixture reachability, without removing either original scenario or bounding recursion.

Two async placement tests also conflated possible returned bindings with reserved
storage. A known false input now yields one returning identity, while the existing
planner correctly preserves both generic ABI slots for values constructed before
the branch. Original known-input fixtures are retained, unknown-input variants
still check both outputs, and every variant verifies two distinct caller-supplied
reservations. Nested await native coverage includes true, false and a forwarded
future. No reservation rule was relaxed or physical result slots merged.

## OWN-013 — Expanded numeric verification branches increase ownership work

**Status: fixed by normal evolving flow; original larger source verified.**
**Stage:** ownership analysis, after parsing/types.

Reproducer: [expanded-guards.crb](reproducers/ownership-canbe/expanded-guards.crb).
It makes two independent conditional acquisitions, accesses the guarded available
siblings, mutates through the two holders, restitutes, then verifies each numeric
field with additional conditional comparisons. A development debug check was
interrupted after more than three minutes. The pre-CanBe compiler instead rejects
the guarded sibling access (OWN-012) in about six seconds; that failing baseline
is not an equivalent successful-work performance comparison. No hotspot was
established by sampling.

The original weighted-result native regression remains unchanged. It now also
builds the full larger source above, with every numeric verification branch, and
executes all four runtime flag pairs, expecting 42 each. The source regression
`original_expanded_numeric_guards_complete_normal_ownership_proofs` separately
checks successful complete ownership publication through the ordinary frontend.
The focused extended package test passes in 38.93 s; the direct build/run also
verifies all four exits. No analysis budget was raised,
failing path discarded or larger fixture replaced by the weighted version.
Stage 79's case-enumerating behavior is historical; Stage 80 records the normal
guarded execution and its separate remaining end-to-end latency (PERF-001).

## OWN-014 — Ancillary boolean caches can retain ended temporary entries

**Status: historical cache-compaction observation; current evolving-state cost
not established.** No acceptance bug or measured cost attribution is claimed.
**Stage:** current ownership value metadata / scope finalization.

The observation below concerned Stage 79's snapshot-based boolean caches, not
the normal Stage 80 interpreter. It is retained for audit rather than silently
counted as a verified cache optimization. Normal execution now uses the evolving
value fields and conditional resource publication.

Reproducer shape: `fn f(value:read bool){{let snapshot=value;}if value{}}`.
Inspect the saved state after leaving the inner block. Direct primitive
finalization feeds the boolean value observer, but the scope-exit path prunes
bindings without feeding its destruction actions to that observer. Current
boolean facts/equality groups may therefore retain dead temporary members.
Canonicalization filters nonlive addresses and dead-only equalities, and address
IDs are not recycled, so these members grant no access or false storage alias.
Surviving scalar snapshots remain ordinary independent storage.

This is not a new ownership rule or permission to drop indexed destruction
witnesses. A future reduction can expire only the dead cache members while
retaining live copy-value equalities and all effects/lifetime evidence. At that
checkpoint, conditional packets preserved the saved cache rather than deleting it.
The source shape is documented; no dedicated automated cache-compaction regression
or performance improvement is claimed. Existing copy/write/destruction and native
four-choice regressions verify the implemented behavior, not this optimization.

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
- `nested_error_payload_stops_at_unproved_memory_escape_without_publishing_a_binary`
  preserves OWN-001 as an explicitly unsupported native combination; Stage 80
  advances it past ownership and the remaining memory escape is still rejected.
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

### Sequence execution / byte migration verification

Stage 75's broader run passed 1,318 tests: 1,174 library, 115 backend,
24 package, 3 runtime and 2 documentation tests. The isolated hex placement
boundary regression then passed separately: 1,319 active passing tests in total.
The complete hex native expectation is explicitly ignored for STD-012/MEM-006,
with its source and candidate preserved under reproducers/std-hex. It is not a
completed API or a passing compilation claim. The 10 sequence-placement tests
also passed with saved cell-layout publication assertions. Formatting, changed
local links and diff whitespace checks pass; native execution is macOS ARM64.

### Scalar-prefix proof verification

Stage 76 passed the full cargo suite: 1,181 library, 115 backend, 25 package,
3 runtime and 2 documentation tests (1,326 total); the complete hex test remains
explicitly ignored for STD-012/MEM-006. Seven added regressions retain all four
helper returns while removing 24 redundant prefixes, preserve ordinary callers
and generic contexts, reject incomplete evidence and retain input/constant checks.
OWN-008 was found and corrected before completion of this batch. The final
activation-locality guard also passed a fresh run of all 249 ownership tests.
Native regressions ran on macOS ARM64. The approved optimization is complete;
the full hex migration remains blocked. Shared immutable proof snapshots are
being discussed and have not been implemented.

### Shared proof-history verification

Stage 77 passed the complete cargo suite: 1,187 library, 115 backend, 25 package,
3 runtime and 2 documentation tests (1,332 total); the complete hex native test
is explicitly ignored. Six history regressions and the focused 255-test ownership
run verify prefix sharing, immutable forks, chronological/nested provenance and
iterative release. Formatting, changed local documentation links and diff checks
pass. The full-client measurement is an ownership-budget failure, not a passing
compilation; the isolated memory-placement failure also remains recorded.
Scope/owner/tree snapshots and all analysis budgets remain unchanged.

### Compact ownership evidence verification

Stage 78 passed the full cargo suite: 1,191 library, 115 backend, 25 package,
3 runtime and 2 documentation tests (1,336 total); the complete hex native test
remains explicitly ignored for STD-012/MEM-006. Four new primitive tests and the
updated source-driven evidence regression cover current-fact reduction, writes
after restitution, immutable branch facts and exact call witnesses. OWN-010 was
found and fixed during the migration; the existing four-witness expectation is
preserved. A final focused primitive run passed after adding sharing-identity
assertions. Stage 77's deep-copy status is historical: current facts now use COW
and contain no event histories. All analysis budgets remain unchanged.

The Stage 78 full-client build ran 28.63 seconds at 298.05 MiB peak RSS and still
failed at the unchanged ownership budget; isolated decode ran 11.37 seconds at
103.25 MiB and still failed MEM-006. Fixtures match Stage 77 byte for byte.
[The measurement](measurements/78-compact-ownership-hex.json) records per-process
rusage, compiler/source hashes, commands and diagnostics. The earlier binary was
not rerun, so these single observations are not a controlled paired benchmark.
Memory consumption improved on this reproduction; native hex remains unproved.

After the hex measurement, std migration resumed with byte/bool binary APIs and
exposed OWN-011. The candidate and entire failing client remain outside installed
std. The added default package regression passes, verifying module check plus an
explicit ownership failure/no artifact for known empty input. This is diagnostic
coverage, not a successful native migration.

The final complete package rerun passed 26 tests with 2 explicitly ignored native
migration expectations (hex and binary). Combined with the preceding full-run
library/backend/runtime/doc groups, 1,337 distinct active tests pass. No installed
std API is claimed for either blocked candidate. Scoped formatting, changed local
links and diff whitespace checks pass.

### Conditional ownership verification

Stage 79's final full run passed 1,205 library, 115 backend, 27 package,
3 runtime and 2 documentation tests (1,352 total). The two existing full-native
std expectations remain explicitly ignored for STD-012/MEM-006 and OWN-011.
Conditional decisions retain all four correlated acquisition pairs, selected
restitution, write effects, rollback, nested context and concrete construction
witnesses. The normal driver checks/emits/builds/runs all four runtime flag pairs.
Known and unknown async return predicates retain their two distinct supplied
slots; known flags narrow only reachable outputs. The original recursion and
larger verification fixtures remain recorded. Scoped formatting, local links and
diff checks pass; native execution is macOS ARM64.

The Stage 79 unchanged-fixture measurement remains an explicit failed build,
not a native completion: full hex 28.57 s / 356.70 MiB, old binary rerun
27.43 s / 298.00 MiB, both ownership-budget failures. Isolated decode reaches the
same RepeatedEscape(AddressId(1528)) placement diagnostic. No performance gain
is demonstrated; all 4,096 canonical cases still count toward the original guard.


### OWN-031 — lexical unwind boundaries lost the physical release witness

**Status: fixed in the evolving-flow integration; focused native regression passed.**

Reproducer:
```corbo
fn twice(x:i64)i64{return x*2;}
fn main()i64{let n=3;let z=twice(n);return z;}
```

Affected stages: ownership proof publication, memory planning, executable backend.
The evolving ledger correctly destroyed `n`, but the recorder split one original
return/unwind operation whenever its current lexical activation changed. Its first
fragment had no completed endpoint, so the planner omitted the physical release.
The generated program failed with `live storage at program exit`. Treating the
intermediate scope settlements as independent alternative endpoints also produced
an inconsistent reservation/release schedule.

The recorder now retains one original operation cursor through its sequential
scope settlements, while preserving each event's actual activation, guard and
resource point. Distinct invocations retain their call-entry identities and paths;
each new `Before` starts a fresh operation. Final return/edge endpoints close the
whole operation. The planner also observes intermediate resource coordinates for
coexistence. No ownership snapshot, payload relocation or missing-release bypass
is introduced. Regression:
`tests/backend.rs::evolving_call_result_storage_is_released_after_the_return_binding`
passes through the normal source-to-native pipeline and returns 6. Stage 80
records the final full-suite verification and complete hex measurement.

### OWN-032 — contract and declaration retained different final proof identities

**Status: fixed; normal resource and four-return scalar proof regressions pass.**

Reproducer: `fn write(x:i64){x+=1;} fn inspect(x:i64){write(x);}`.
The hypothesis solver retained its previous-round guarded proof in the contract,
then reevaluated the declaration after hypothesis discharge. Those graphs had
different allocated identities. Publication now attaches the final successful
`Arc<GuardedBodyProof>` to both the contract and `BodyOwnership`. No constructor,
return or nested invocation witness is replaced. The resource-sharing assertion
and the unchanged four-return `nibble` fixture verify this on the normal pipeline.

### OWN-033 — optional projection completion read an already consumed receipt

**Status: fixed; original indexed-assignment resource regression passes.**

Reproducer: a user `index(self, position:usize) str` returning `self.data`, followed
by `items[0] = "new"` (the existing AST-composition fixture preserves its source
components and runs the normal semantic pipeline). Assignment had consumed its
receipt when the compiler-owned `FinishProjection` operation ran. Its strict
operand reader reported `vacant flow slot` before checking whether a projection
remained. Completion now applies only on the saved non-vacant slot guards; missing
or consumed receipts have no projection to complete. Ordinary source reads retain
their strict unavailable/consumed checks. No failed acquisition is treated as valid.

### OWN-034 — reserved descendant placeholders survived component replacement

**Status: fixed; shared primitive and original nested-constructor resource tests pass.**

Reproducer:
```corbo
struct Data { value:i64; new(){self.value=1;} }
struct Outer { child:Data; new(){self.child=Data::new();} }
```

Replacing the uninitialized `child` schema retired its root but left its reserved
child positions in their old region stacks. Installing the produced value reused
the target component positions with new storage. Mandatory resource publication
correctly rejected the resulting region mismatch as `InvalidLink`.

Assignment now uses the common finalizer to retire represented reserved
descendants before replacing their structure. The reserved phase releases every
non-ended placeholder; initialized descendants still follow ordinary value
finalization. An uninitialized placeholder performs **Release**, never value
construction, **Clean** or **Destroy**. Leaf placeholders continue to use the
existing root retirement. Direct coverage checks the old child region is empty,
new storage stays fixed and no value cleanup runs for the untouched placeholders.
The cancellation regression now explicitly checks the untouched field's release
while preserving the initialized sequence's finalization order. All 178 evolving
kernel tests and all 10 normal resource tests pass at this checkpoint.

### OWN-035 — temporary destination rejection was hidden by a source error

**Status: fixed; original normal-pipeline assignment regressions pass.**

Reproducer: `struct S{data:i64;} fn run(value:S){value.data:=1;}`.
The evolving assignment cursor checked the temporary source before rejecting an
already initialized destination. Destination eligibility now precedes source
acquisition. `:=` still accepts only an eligible uninitialized position and a
real restitution origin; no fresh-source exception is introduced.

### OWN-036 — finalizing an index operand deleted its pending selection

**Status: fixed; original eleven array-partial source cases pass.**

Reproducer: `fn inspect(data:[u8]){let value=data[0];}`. The index temporary's
`Finalize` instruction ran a global selection prune before `Assign` consumed
its saved `SequenceIndex` result. The next operation reported `UnknownPath`.
The shared ending cursor now prunes at the actual `Finish` boundary, rather
than after every individual finalization. Pending caller operands remain intact.
Scalar reads, disjoint element/range loans, overlap rejection and restoration
continue through the common primitives. No interval or byte payload is copied
by selection pruning.

### OWN-037 — lexical operand coordinates accumulated after their scope ended

**Status: fixed; primitive, normal-flow and original array-loop regressions pass.**

Reproducer:
```corbo
fn inspect(data:[u8], i:usize) {
    while i<3 { let copy=data[i]; i+=1; }
    let whole:=data;
}
```

Settlement exported every child projection and receiver into the parent. Each
loop visit therefore left a new saved selection token behind. Only changes to
an inherited pending operand now resume in its parent. Child-local coordinates
end with their lexical scope. The shared settlement prunes free projections
created by that ending activation; a live loan, including an empty interval,
keeps its predecessor. It never prunes a paused caller's pending selection.
Past selection, initialization, access and restitution witnesses remain in the
changed-resource proof columns. The direct operand test also verifies that an
inherited operand edit survives while a new child coordinate does not.

### OWN-038 — return metadata lost the final restitution/rebasing transition

**Status: fixed; generic async native regression passes.**

Reproducer: a generic async method copies `self.value` into a local scalar,
yields and returns that local. The runtime returned the correct number but
reported `result.definitive == false`. Terminal proof rows had no saved `Exit`
operation; after the parameter scope settled, their output no longer appeared
among callee slots. Metadata publication missed the final ownership mode.

The recorder now saves the original terminal operation. The metadata producer
projects the saved final output positions and descendants onto the original
return operand, using their actual predecessor and initialization facts. It
neither reconstructs a scope snapshot nor invents a scalar return. Actual
borrowed outputs keep their restitution mode. Static metadata recipes are also
intersected across all proved visits of an instruction, including visits that
needed no update, instead of emitting conflicting constant modes in sequence.
`generic_async_methods_reuse_captured_receiver_and_concrete_signatures` verifies
native execution and the definitive result bit.

### OWN-039 — a collapsed future finalizer inherited a child's variant guard

**Status: fixed; both enum capture variants pass native execution.**

Reproducer: an unstarted future retains a two-variant enum containing an Item
whose `clean` increments a temporarily acquired counter. Collapsing descendant
cleanup into the future's shared finalizer must use the future root's saved
Destroy guard, not the first visited child's nested enum guard. The producer now
retains and resolves the original ordered action guards, verifies their coverage
and selects the root evidence when delegating future finalization. The native
regression constructs each variant separately, drops the lazy future and checks
one cleanup and restitution. No capture is silently treated as definitive.

### OWN-040 — cyclic placement used an edge in place of a resource equation

**Status: integrated with normal flow; targeted ownership/placement tests pass.**

Reproducers include a local recreated in a loop, conditional replacement of
`holder.leaf`, and alternating temporary field acquisitions selected by a live
Boolean. The normal runner now saves an actual entry/reentry equation with its
incoming SCC edges. Exact equality compares independently versioned fields;
changed-key indices avoid rereading unchanged columns. A guarded relation may
instead bind prior equation variables and relate mutually exclusive generations
with the same saved creation provenance. Field factors retain correlations and
are projected by variable buckets; they are not expanded into ownership worlds.

Generation correspondences do not rewrite current AddressIds or OwnerIds and do
not create physical aliases. Distinct coexisting identities cannot share a role.
The certificate retains guards, birth coordinates, predicate bindings and the
field relation. Masking, initialization, read restrictions, bounds, predecessor
links and execution leases remain part of the proof. A numeric cursor match or
a finite unrolling count alone is insufficient. Persistent unbounded sequence
insertions retain their explicit finite-contents-summary diagnostic.

The memory reuse consumer references these saved loop equations and checks
storage/pin/bounds/restitution dependencies at entry, reentry and incoming edges.
The existing retained-generation regression still reaches `RepeatedEscape`;
ownership convergence does not grant unsafe storage reuse. Saved-flag and
second-iteration-consumption regressions reject invalid accesses. General
recursive callable application remains a separate unfinished integration below.

### OWN-041 — recursive callable postconditions are not yet integrated

**Status: fixed in normal evolving flow and proof publication (Stage 80).**

Reproducer: `fn recurse(value:i64){recurse(value);}`. During cutover the normal
runner rejected recursive calls because read/write sets alone could not describe
returned origins or changed stored restitution links, including unit results.

Fix: parametric input tails and complete guarded return-field/prefix equations,
with bidirectional shared-variable simulation and immutable model dependencies.
Every call applies saved primitive witnesses to the actual evolving ledger. A
bottom hypothesis invents no return, cleanup or restitution; all prefix effects
are still checked. Publication requires the complete fixed-point certificate and
generated finalizer discharge. No depth cutoff, access-only effect, synthetic
return, canonical-case enumeration or legacy fallback is used.

Coverage: all original recursion fixtures pass (direct/indirect origins, unchanged
false flags, nonreturning read restrictions, recursive async/finalizers/layout
rejection), as do original factorial/index-return native tests. New normal source
and native component tests preserve stored temporary obligations. Three direct
equation regressions cover correlated versus independent fields, forty independent
factors and missing fields/input-mode/prefix requirements. OWN-053/054 record the
representation details and the selection-coordinate fix.


### OWN-042 — call settlement removed an unrelated pending index

**Status: fixed in normal evolving flow.** Reproducer: the two indexed writes
in `docs/reproducers/std-hex/hex.crb`'s `encode`, with `digit(...)` on each RHS.
The argument-receipt cleanup after a call also pruned all saved selections,
including the paused caller's LHS. It now clears only that call's receipts;
explicit Finish and lexical-scope settlement remain the shared selection ends.
Source regression: `tests/evolving.rs` (pending index across RHS calls). The
byte-identical isolated hex module now passes normal `check`.

### OWN-043 — fixed-index insertions were missing from placement resources

**Status: fixed.** Known initialized lengths produce `Index(n)`; the reader
incorrectly required `Selected/Element` components. Match the shared saved
insertion membership and source selection identity instead. Preserve its
receiver/item conjunction in ownership and `SequenceInsertion` resources rather
than dropping the condition. All ten original memory sequence tests pass,
including scalar copy, distinct inserted values, returned items, child-scope
survival, original capacity, cleanup and nested restitution.

### OWN-044 — omitted Unit results acquired phantom callee storage

**Status: fixed.** `fn run(v:i64){let t:=v;}` gained a reservation, while closure
bodies could fail with missing returned storage. An omitted result now has no
callee payload; ordinary invocation adaptation supplies its Unit expression
binding in the resumed caller. Explicit values keep their existing storage.
Birth ownership comes from the saved primitive body/activation, not an AST
ancestry guess (a closure declaration also names its outer descriptor).
The original baseline, temporary-only and closure layout/planning regressions
pass. No payload relocation or new storage strategy is introduced.

### OWN-045 — a non-returning invocation's Before row was treated as return

**Status: fixed.** `fn spin(){loop{}}fn main(){spin();let unreachable=1;}`
reached the backend without a plan for the unreachable scalar. Normal proofs
retain the invocation's Before row even when no path returns. Executable
lowering now checks its saved continuing endings, retaining the call and
marking its suffix unreachable. All ten backend IR tests pass.

### OWN-046 — metadata witness searches multiplied redundant guard queries

**Status: fixed; normal native/full-client verification recorded in Stage 80.**
Profiling the unchanged full hex client
located the cost in comparing every old metadata operand with every new operand,
including values whose mode is already known. Known recipes now bypass runtime
witness search. Only genuinely conditional recipes search saved fields in a
second pass and intersect candidates across every original visit. No instruction
state is retained and no differing visit may overwrite another. Conjunction
coverage also removes conjuncts already established by its premises. Direct
Boolean-algebra oracle and eleven ownership-resource tests pass. The final full
native suite and unchanged-client measurement also pass; see Stage 80. Remaining
end-to-end latency is tracked separately in PERF-001.


### OWN-047 — scope queries could combine optional sibling frames

**Status: fixed; broad regression verification completed in Stage 80.** Physical frame
chains now include only scope memberships established throughout the queried
point's reach and verify one saved ancestry chain. Conditional may-membership
stays available for joint storage/scope interference checks; it is not flattened
into a fictitious release/hoisting chain. The normal nested-call/suspension
lifetime oracle passes.

### OWN-048 — native calls lost inherited read requirements

**Status: fixed.** Reproducer: a native body with an unqualified `i64` parameter,
called from `fn run(value:read i64)`. Its separately emitted native pointer is
mutable, but replay previously accepted the inherited read value. At the actual
executed native boundary, check the saved callable's native access requirements
using the common Access primitive. This preserves conditional execution: an
unreached native branch remains unreachable. Source regressions reject the
unqualified boundary, accept an explicit read contract, and accept a known-false
native branch. No path-insensitive whole-call write union is imposed.

### OWN-049 — nested construction paths were lost before backend resource numbering

**Status: fixed.** The existing nested partial native test returned 6 instead
of 9. Two simultaneously live nested descriptors had distinct ownership and
physical reservations but identical static construction keys because each
individual Create action began at its own root. Save relative birth paths from
the construction's final resource operands, as the original primitive witness
contract requires. The planner consumes those saved paths; sibling descriptors
then retain distinct static resources. Normal source lifetime/placement and the
original native regression pass. No descriptor or payload copy is added.

### OWN-050 — refinement duplicated one attached requirement connection

**Status: fixed; wider memory/native verification completed in Stage 80.** Reproducer:
`forward(flag) { return choose(flag); }` where choose constructs two co-live
objects and returns either. A later planning round refined a nested source
origin and allocated a second binding for the same `(owner, body, requirement)`.
The backend correctly rejected the resulting ambiguous attachment. Refresh the
same draft linked reservation's provenance, preserving its reservation identity
and physical contract, instead of creating another connection. An incompatible
layout/size/alignment/tail change remains an error. The original source-to-native
forwarding test now passes for both selections.

### OWN-051 — masked handles were excluded from metadata witnesses

**Status: fixed.** Reproducer: the original returned-wrapper test where its
contained Item is definitive on one path and temporary on another. An active
successor needed the former holder's runtime disposition, but that holder was
masked. Include initialized masked holders as *before* metadata witness operands;
keep *after* metadata targets active. The operand is saved compiler disposition
metadata, not a checked source-language read through an inactive possession.
All candidate guards and universal visit checks remain required. Both native
paths pass with their original cleanup/restitution counts.

OWN-044 follow-up: implicit cleanup callbacks have no source expression result.
They do not request the caller Unit expression adapter. This removed a phantom
zero-sized reservation during multi-scope unwind. The original range-loop
continue/break cleanup and stable appended-item address/cleanup/restitution
native tests now pass.


### OWN-052 — physical proof consumers rebuilt complete point inventories

**Status: fixed; native and full-client verification completed in Stage 80.** Profiling
the unchanged full hex diagnostic after ownership completed found the planner
reconstructing `Snapshot` inventories for numeric publication and targeted
queries. It also revisited identical resource-point IDs and compared an old
`step * 2` convention against the expanded observation list.

Production consumers now query relevant liveness/initialization/dependencies
from saved columns directly. Numeric lifetime publication streams per-resource
memberships and interns only source-point-to-numeric-point coordinates. Each
actual proof point remains represented once; no point stores a complete current
inventory. The complete numeric projection remains only in a finite test oracle.
Actual birth-boundary StoragePointIds replace the obsolete observation-index
arithmetic in placement fallback checks. Initial coverage passed 143 selected
memory tests and 12 source regressions. Stage 80 records the later complete
library, source, native/package/runtime suites and final paired measurement.


### OWN-053 — recursive interface comparison must preserve joint fields

**Status: fixed.** Stage: ownership equation solving and downstream proof gating.
A return type or input read/write union does not identify a returned input or a
stored field's predecessor. Independently unioning each field would also equate
`(first,first)` with two independent choices. The direct equation reproducer
uses exactly those two relations and must reject their equivalence.

The shared solver compares all saved interface-field observations with one
consistent source-variable binding, in both directions. Formal Boolean and
stored disposition inputs remain fixed. Variable-bucket projection quantifies
internal conditions jointly, without constructing output-world products. Forty
independent fields close in fewer than 1,024 decision nodes. Contracts save both
simulation certificates, requirements and original model proofs. Ending actions
retain input provenance from their saved region/copy coordinates after holder
columns end; their prefix effects cannot disappear. Incomplete
contracts prevent OwnershipInfo from reaching memory planning. Source/native
regressions retain recursive component loans and exact caller restitution.

### OWN-054 — selection instance numbers prevented recursive convergence

**Status: fixed.** Reproducer: the original backend sequence fixture
`choose(data:[i64],again:bool)` returning `data[0]` directly or recursively.
An intermediate diagnostic run retained raw Selected instance IDs in interface
child keys, so every equation generation appeared new; it was stopped and rerun
with the fix. This interrupted run is not counted as a passing verification.

Fix: use saved evaluated index coordinates and original selection source for
interface roles and component memberships. Keep actual address/owner/selection
IDs in the primitive and physical witnesses. Distinct coexisting positions may
not share one normalized role; unknown coordinates do not prove disjointness.
The unchanged source-to-native regression now returns 42. The contract still
retains original selected callee bindings and all construction witnesses.


### OWN-055 — Boolean ownership queries rebuilt temporary value graphs

**Status: fixed in the shared query primitives.** A CPU sample of the unchanged
full hex driver spent its ownership time in publication/availability queries,
including ConditionalFact<bool> bind/select/predicate composition. Those queries
needed a guard, but rebuilt a multi-terminal value graph first. This was repeated
Boolean algebra work, not permission to discard any ownership alternatives.

Fix: contains/active owner queries compute their Boolean equation directly on
the immutable conditional stack DAG and memoize by (stack root, owner). Position
queries combine the relevant region-field guards directly. General Boolean
selection cofactors its existing three operands instead of materializing unused
AND/NOT/OR products. Caches contain pure query results, never instruction states
or scope snapshots. Existing control/effect/schema guards are unchanged.

Coverage: the original finite concrete stack oracle, a forty-optional-owner
comparison against saved top-value predicates with polynomial work bounds, an
independent AND/OR selection oracle and foreign-domain rejection. Complete library,
source, native and driver regressions verify shared integration. These tests do
not change the separate 4096 control-frontier budget. Final hex timing measures
the whole compiler, without treating this local optimization as a speed claim.


### OWN-056 — parametric retained roots included illegal incoming loans

**Status: fixed.** Reproducer: a recursive function forwarding an `Item` parameter
with `retain`, where Item contains a temporary scalar field. Generalizing the
incoming root to both definitive and temporary violated retain's existing entry
precondition and rejected the valid body with ExistingObligation.

The symbolic entry builder no longer invents a temporary mode for a retained
root that must satisfy the ordinary definitive-entry precondition. Default
parameters still establish their normal temporary acquisition, and actual calls
keep their existing predecessor stacks. Contained prior obligations remain
independent formal fields. Actual temporary retained arguments still fail ExistingObligation.
Normal source tests cover both directions and recursive enum payloads; the native
component regression runs acquired and retained roots, modifies the stored scalar
and restitutes it to its original owner. No root debt is discarded.

### OWN-057 — nonreturn proof settlement looked like a physical scope exit

**Status: fixed in shared proof publication/consumers; full regression verification
recorded in Stage 80.** The unchanged full byte-comparison driver failed memory
UnresolvedEscape for a scoped `[u8]` interval descriptor. A [reduced source](reproducers/byte-view-lifetimes.crb) with
nonempty and empty scoped views reproduced it. The exact offending observation
was Terminated after proof-only scope settlement. The runtime can still be inside
that scope on a nonreturning path; the proof-context pop did not release its values.

Resource points now explicitly distinguish runtime-state observations from
nonreturn bookkeeping. The ownership event/field evidence remains saved, while
physical lifetime and numeric-step consumers retain actual live frontiers and
exclude the bookkeeping pop. There is no invented scope exit, cleanup, restitution,
release, hoist permission or result relocation. Normal returning/cancellation
operations are not reclassified. The reduced source builds and runs with exit 42;
normal source regressions check live loop certificates, nonphysical Terminated
points, physical actions and absence of bookkeeping memory steps. The original
full driver remains unchanged and active.

### OWN-058 — instruction boundaries could substitute for action coordinates

**Status: fixed in shared resource readers.** A logical operation can contain
several guarded observations or scope settlements. Using its first Before point
to filter every later action could hide a disjoint guarded witness or attach its
birth to the wrong activation. RegionalAction now retains its original action
point; guard pairing and birth scopes use that successful saved observation.
The normal source regression combines disjoint source-produced witnesses and
verifies both survive a grouped read.

Lifetime placement additionally checks each live/pinned/held resource implies
its candidate's exact scope activation. A scope need not exist on an unrelated
path where that resource is absent. Conversely, an outer resource or call lease
cannot be confined to a child scope. The direct positive/negative resource test
preserves these distinctions without assembling optional siblings into one frame
chain, snapshotting state or rerunning ownership.

### OWN-059 — literal interval creation missed lexical projection registration

**Status: fixed in the common projection primitive.** Literal ByteRange lowering
created its interval without a separate dynamic-coordinate instruction. Therefore
an ending lexical scope could lack the evaluation token used to prune a restored
projection. All new Selected/Interval projections now register their saved
selection origin at creation. The existing finalizer prunes only free metadata
after exact restitution. Live empty loans remain registered and cannot be dropped;
paused caller selections remain protected. A direct primitive regression checks
registration, refusal while acquired and pruning after restitution. This complements
the nonreturn-observation fix; neither alone was claimed to fix the full driver.

### OWN-060 — global contract rounds rechecked independent callable bodies

**Status: dependency scheduling fixed; general boundary mapping remains partial.**
The original complete hex phase profile checked all twelve concrete callable
entries twice, although none is recursive. Their main evaluations also walked
nested callee graphs, accounting for 200.56 seconds of 203.24 seconds ownership.

Saved Invoke/clean dependencies now form dependency-first components. Acyclic
independent entries are checked once; only cyclic groups repeat existing complete
interface/effect equations. Tests preserve recursive certificates, finalizer
discharge, all return choices and exact proof identity. No analysis guard changes.

The initial user-selected state functions additionally apply empty bodies and
direct whole-parameter forwarding through common boundary primitives without a
callee CFG walk. Their call receipts retain shared local body proofs and actual
input/output coordinates. Conformance rejects missing returns, wrong input storage
and incompatible input dispositions. Conditional origins, constants, narrowed
bounds, read/retain and contained restitution have source/native regressions.
The subsequent finite-construction extension also maps fresh entries through
shared primitives. General mutation, nested calls and branching bodies still use
full analysis;
symbolic length/bounds expressions are deferred. See
[Stage 81](stages/81-callable-state-functions.md) and PERF-001 for measurements.

### OWN-061 — dependency-first checking is not main-first level analysis

**Status: level draft verified; normal-driver cutover blocked.** The Stage 81
scheduler checked callee dependencies before callers. The user corrected the
architecture: main applies contracts and collects callees; those bodies are
checked only in the next level. Current-frontier completion is a barrier, and
contract assumptions stay provisional until their actual bodies discharge.

The new worklist and strict shared runner preserve every call dependency, original
source/effect context and deferred proof reference. Ten primitive/source-driven
draft tests cover the eight-callee frontier, diamonds/cycles, late invalid bodies,
false contract conformance, unreached declaration checks and rejected foreign
proofs. Fresh construction contracts have since been approved and implemented
(OWN-062). Missing general mappings still stop before entering their bodies;
the complete hex client needs guarded result/loop proof composition. Production
remains the interim implementation. The specific output-role representation is
proposed in [the design note](design/callable-output-roles.md); fresh-entry scope
is no longer an open question.
Do not relabel its successful native run or timing as completion of level analysis.
See [Stage 82](stages/82-callable-levels.md).

### OWN-062 — contracts could not create new result entries

**Status: finite construction mappings implemented; general cutover remains
OWN-061.** The original two-boundary recipe described only empty functions and
returned input roots. Bytes::new instead reserves a new self position, completes
its initialized fields and returns that position. Nothing in the model forbids
creating an entry; this was missing contract representation, not a language gap.

StateEntry now distinguishes vacant reservations and initialized bindings using
existing ValueShape/ValueInit resources. Restricted construction transitions map
those entries through the common engine, retaining source coordinates and fresh
per-invocation identity. Temporary fields and enum payloads preserve their exact
input restitution links. Newly created roots are checked against input-root
aliasing during conformance; construction instruction, block and exit provenance
must match the later local proof. An incomplete self cannot become a valid result.
Conformance also distinguishes a destroyed retained input from a carried one:
matching inactive input flags is insufficient. A claimed carried input must occur
in a live initialized returned component under the same joint resource guards.
A forged entry declaration and a falsely claimed carried input both fail discharge
even though their underlying local bodies are otherwise valid.

Source-driven tests cover scalar/tuple/empty-growing results, independent repeated
constructor instances, temporary payloads and variants, later conformance, and
fail-closed unsupported contracts. Native source tests cover tuple construction,
constructor cleanup and restitution and exit 42. No snapshot, new allocation
strategy, CFG fallback or general fresh-result fabrication was added. See
[Stage 82](stages/82-callable-levels.md).

### MEASURE-001 — sandboxed macOS time can misreport a successful compiler

**Status: measurement guarded; final pair uses resource-stat access.** During
the Stage 80 comparison, `/usr/bin/time -lp` could not read `sysctl kern.clockrate`
inside the restricted sandbox. It omitted peak RSS and returned 1 even when
the compiler reported a successful check. This was an instrumentation failure,
not an ownership or memory diagnostic. The incomplete run was cancelled and
excluded. The measurement script now rejects missing RSS rather than publishing
that wrapper status as a compiler result. The serial pair is rerun with the
required OS resource-stat access. See [the method](measurements/80-evolving-flow-method.md).

### PERF-001 — complete hex debug compilation remains slow

**Status: open performance issue; correctness integration verified.** Reproducer:
the unchanged complete hex client and the serial script in
[the measurement method](measurements/80-evolving-flow-method.md). The final
debug compiler completes the full normal pipeline in 441.19 seconds, peaking at
304.88 MiB; the resulting native binary exits 42 after its success/error assertions.
The broad suite also passes the unchanged byte-comparison `check`/`emit-cpp`/`build`
and native execution, but its package test is slow. The normal evolving state,
conditional stacks and direct proof consumers are integrated; there is no
production complete-case interpreter or per-instruction ownership snapshot.

Affected boundary: end-to-end compile latency. The original observation above
did not separate stages. The subsequent [stage-timed full build](measurements/80-hex-stage-profile.md)
completes in 433.66 s / 297.86 MiB: ownership takes 206.51 s, memory planning
200.99 s, combined 93.97% of the command. Frontend/source loading takes 19.84 s,
native compilation/linking 5.92 s; other stages are individually below 0.06 s.
The actual native binary exits 42 and its SHA-256 matches the earlier binary.
The optional timers and their tests are observational; no optimization is applied.
The native timings include four compile/link attempts through the existing SDK
fallback. Raw observations retain them all.

The internal cause within ownership/memory remains to be profiled; complete
stage durations do not attribute cost to a specific query or convergence loop.
The subsequent [ownership phase profile](measurements/80-ownership-phase-profile.md)
narrows the ownership cost: 203.24 s overall, including two global contract
rounds of 100.73 s and 102.49 s. Their `main` evaluations account for 200.56 s
(98.68% of ownership), including applying nested called graphs. Finalizer
discharge is 0.012 s and final publication below 0.001 s. The exact primitive,
guard or resource-publication hotspot inside graph evaluation is not yet isolated.
No algorithm optimization is applied. Stage inspection writing is separate:
0.89 s for all 19 result files, 0.76 s for ownership. The complete normal build
and its persisted native copy both return 42 with the earlier native SHA-256.
Reusable checkpoint loading was deferred by the user; the files are inspection
outputs, not restartable typed artifacts.

The approved callable/body separation now schedules dependency-first components
and checks acyclic independent entries once. Recursive components keep their
complete fixed-point certificates and finalizer discharge. Initial simple
restitution/retain/direct-forwarding mappings now apply through shared primitives
without walking the called CFG, preserving separate body proofs and exact call
witnesses. Other calls still traverse saved graphs. The new
`ownership.call_graph` and `ownership.apply_state_function` observations distinguish
those boundaries. See
[Stage 81](stages/81-callable-state-functions.md). General state-function coverage is
not claimed from the entry-check counter or the scheduling tests.

The cutover also exposes a representation gap: a fixed prototype output of
unknown sequence length cannot express `input.length + 1`; copying it would erase
caller facts. Bounds narrowed from an actual nonzero start likewise need their
input dependency. Symbolic fact expressions evaluated through existing primitives
were proposed and deferred by the user in favor of simple ownership mappings.
Direct forwarding transports existing actual facts through common primitives.
Do not overwrite actual bounds/owner tails,
erase known facts, or drop call/construction evidence to bypass this gap.
Do not mask the cost
by comparing it as a speedup against a baseline that rejects before completing,
substituting native hex, shortening fixtures, weakening proofs or changing guards.
See [Stage 80](stages/80-evolving-scope-state.md) for all test counts and actual
[measurement data](measurements/80-evolving-flow-hex.json).

Profiling follow-up, after the user's request to defer unrelated contract design:
the [current unchanged full-client profile](measurements/84-full-hex-profile.md)
completes in 333.559354 s of compilation / 334.025535 s command time, with peak
RSS 259.02 MiB and the same native binary hash and actual exit 42. Ownership is
103.862621 s; memory planning is 203.613969 s. This is the dependency-first
producer with initial state functions, not the unfinished main-first cutover.
Two five-second stack samples are included in those wall times. Do not treat
this as an isolated speedup comparison against historical compiler versions.

The ownership timers now distinguish 68.293312 s of exclusive saved-callee graph
application and 5.812195 s of initial state-function application. The memory
sample identifies lifetime-point collection and guarded parent queries as a hot
path. Inspection confirms that `add_lifetime_point` queries parents before the
planner deduplicates repeated observation IDs. A candidate fix is to query once
per unique observation, keeping every exact action/intermediate coordinate and
guarded relationship. This optimization remains unimplemented/unmeasured; the
profile establishes a target, not a proof of speedup or permission to drop evidence.
Unrelated questions are kept in
[the deferred discussion record](design/deferred-contract-questions.md).

### PERF-002 — lifetime collection queried parents before deduplicating points

**Status: fixed; evidence regressions and native checks pass. Full-client timing
comparison is recorded in the accompanying measurement report.**

Reproducer: the unchanged full hex client in PERF-001. Affected stage: memory
planning, `Pass::collect` / `add_lifetime_point`. The baseline stack sample shows
guarded storage-parent queries beneath repeated lifetime-point collection. The
same immutable observation can be mentioned by an instruction boundary, the
complete resource-point list, an exit or suspension/destruction point.
Parent queries previously ran for each occurrence before the IDs were deduplicated.

Fix: collect the same runtime observation IDs, sort/deduplicate them, then query
their parent/component relationships once per unique retained point during this
collection. The exact existing guarded query, original coordinates and eventual
parent-set union are unchanged. No ownership fact, witness, guard, cleanup path,
reservation or placement rule is removed or merged. Later point-specific parent
queries are unchanged; this is not a new whole-program alias or ownership pass.

Coverage: a finite test-only oracle compares all collected IDs and the full parent
union against the original repeated-query calculation, with reversed/repeated
references, conditional enum payloads, nested/zero-sized components and async
call/exit/cancellation points. Coordinate collection must leave the parent map
empty until the deduplicated collection is processed. All 149 memory tests pass,
including the new regressions. Native cleanup/restitution and suspended-parent
cancellation tests also pass. See
[the verification record](measurements/85-parent-query-verification.json) and
[the production patch against the measured baseline](measurements/85-parent-query-change.diff).

The [unchanged full-client comparison](measurements/85-parent-query-profile.md)
completes with native exit 42 and an identical binary hash. Memory planning changes
from 203.613969 s to 198.519206 s (2.50% lower in this observation); complete
compilation changes from 333.559354 s to 331.412892 s (0.64% lower). Ownership
changes from 103.862621 s to 106.235465 s despite being unmodified. This single
sampled pair is insufficient to establish a repeatable small speedup. PERF-001
remains open: the after-run memory sample is in result-slot coexistence checks
(`co_live` / `coexist_with_scopes`), not repeated coordinate collection. Those
checks are unchanged; the sample does not quantify their whole-stage share.

### PERF-003 — terminal ownership queries allocated conditional traversal tables

**Status: terminal query optimization implemented; all 1,512 library tests and
two native cleanup/restitution/cancellation regressions pass.**

Affected stage: ownership validation, shared `ConditionalFact::guarded_values`.
Reproducer: the unchanged full hex package. Attribution of the two saved ownership
stack samples finds resource publication in 76.74% / 76.54% of sampled stacks and
guarded-value queries in 49.53% / 47.72%. Those families overlap and the windows
do not establish whole-stage percentages. This is proof recording during primitive
evaluation, distinct from the final lightweight Program publication timer.

The query built visited/order/incoming traversal tables even when its reachable
guard was false or its value was already known. Fix: after preserving fact-domain
and reachable-guard validation, return an empty result for false reach, or the
original known value with the exact query guard. Conditional nonterminal queries
retain the original DAG traversal and guard combination. No cache, alternate
validator, new contract, proof pruning, guard relaxation or source-language change
is introduced.

Coverage includes original value identity and exact guards, foreign facts even
under local false reach, foreign true/false query guards, invalid node IDs and
the existing finite guard/conjunction oracles. Full source-driven library coverage
and both native regressions pass. The source change is limited to `guard.rs`.
See [the patch](measurements/86-terminal-query-change.diff),
[the verification record](measurements/86-terminal-query-verification.json), and
[the sample-attribution tool](measurements/86-attribute-ownership-sample.py).

The [full unchanged hex comparison](measurements/86-ownership-terminal-query-profile.md)
records ownership validation at 106.235465 -> 92.855644 seconds, a 13.379821-second
reduction (12.59%) in this diagnostic pair. Complete compilation is 320.253108 s;
the actual native binary exits 42 with the identical baseline hash. All 192 timing
spans close and stage/callee timer call counts are unchanged. The ownership sample
is earlier than in profile 85; percentages are window-specific and the exact
speedup is not a repeatability claim. PERF-001 remains open: ongoing proof
recording, conditional field queries and general callee-graph application remain
substantial costs. No main-first production cutover is claimed.

### OWN-063 — declared return sources need guarded, exact conformance

**Whole inputs, exact field paths, partial sources, independent paths and joint groups are implemented.** See OWN-091 and OWN-092 for keyed selections. A returned value
may preserve an input's storage identity, contain that input, or carry a debt to
an updated input slot despite having a fresh payload identity. Comparing only
result types, root addresses or independent input flags loses these distinctions.

The provisional suffix in [RETURN_CONTRACTS.md](../RETURN_CONTRACTS.md) is saved in
AST/signature/callable/call resources. Sources retain formal positions and exact
field declaration identities, including nested fields and bound receivers.
Conformance reads successful guarded storage and outstanding predecessor resources,
never histories or a second body execution. Together groups require joint evidence;
independent paths remain permitted. A field cannot prove its whole parent, and
permitting a field cannot hide the return of its parent or sibling. Exact
restitution witnesses survive acquired-target replacement. Failed conformance
publishes no ownership result. Constants remain provisional/to be challenged.

Tests exercise source parsing/scopes, generic and singleton-constrained field
identity, alternatives/groups, independent results, false/missing declarations,
replacement debts and normal native construction/cleanup/restitution. See
[Stage 83](stages/83-return-annotations.md). This is conformance, not completion
of the signature-only level worker or a new full-hex performance measurement.

Two concrete precision gaps must remain visible:

- Optional caller precision: `a | b` is a complete definition-level contract and
  may be broader than the body. It does not associate an alternative with a flag.
  The existing conditional
  caller test in `src/ownership/can_be_source_tests.rs` uses exactly that
  correlation. Two bodies choosing opposite sources satisfy the same simple
  annotation. Signature-only checking cannot recover the correlation by secretly
  inspecting either body. Caller checks must account for both permitted sources
  until the result ends. The user removed conditional `when` clauses: only source
  paths, alternatives and joint groups remain in return annotations. A known flag
  alone cannot refine the declared source set. The normal runner still expands
  general callee bodies (OWN-061), so conservative public-contract caller masking
  is not integrated yet. This is not a defect in the broad definition. The
  broad-caller reproducer records the interim behavior.
- `self.choice` names an enum field, not just a selected payload contained within
  it. The native recursive-selection fixture in `tests/support/backend_partials.rs`
  returns either a Direct payload or Nested payload's leaf. Exact variant/payload
  source notation remains unselected; widening those sources to the enum parent
  would be false. A second native fixture returns `data[0]` through recursion;
  its scalar assignment at the caller copies, but its direct callee return still
  transports the selected acquisition. Element-source notation is also unselected.
  The affected tests are selected_nested_variant_assignment_checks_tags_before_accessing_payload_cells
  and recursive_index_results_preserve_the_selected_callee_binding. Keep both
  regressions visible until their contracts can be expressed. Do not copy their
  payloads or weaken assertions as a workaround.

### PARSE-004 — Self competed with a named type in suffix-bearing headers

**Status: corrected, with regression coverage.** Bare `Self` could be parsed both
as TYPE_SELF and as SPECIALIZED_STRUCT. TYPE excludes TYPE_SELF from its named
alternative. Exact terminal exclusion can use a registered forwarding wrapper's
single, full-span lexical child without reparsing source. An unknown/general
opaque tree is not granted such a lexical view. The exclusion consumes original
input, preserving the accepted CST metadata.

A first attempted exclusion on SPECIALIZED_STRUCT itself also removed expression
uses such as `Self::SIZE`; that approach was reverted. Regression coverage keeps
the exclusion local to TYPE, checks the unique type/header CST, retains associated
layout queries, and preserves opaque named-tree ExceptMatcher behavior.

### OWN-064 — modified-parameter annotation proposal parked

**Status: withdrawn as a profiling blocker following the user's correction.**
The user clarified that a retained value cannot be assigned to an element that
must be restituted, rejected the detour and prioritized profiling parallelized
ownership validation. No parameter-field annotation or new conservative default
was selected. The earlier discussion and historical example remain in
[the parked record](design/parameter-poststate-contracts.md). Its new diagnostic
regression was removed because it had been introduced only to motivate that
withdrawn proposal; existing ownership coverage and frozen hex fixtures are
unchanged. This is not permission to relax restitution or treat the former example
as valid language design.

The profiling task now compares worker counts in the existing production body
analysis, over independent dependency frontiers. Main-first contract-only
integration and its complete proof composition remain separate unfinished work.

### OWN-065 — independent body workers need isolated identities and call proof links

**Status: approved representation implemented in the draft; production integration
and complete physical proof substitution remain incomplete.**

Flat local indices from independent allocators cannot identify distinct live
values globally. Cloning the current allocator into workers would collide; locking
a whole body check would serialize it. The user approved per-body proof/identity
tables and explicit call bindings resolved after callee checking.

Ownership IDs now include a namespace. Bounded draft workers reserve namespaces
before dispatch and consume frozen type/schema/symbol/effect resources with private
ledgers, guard domains and proof publishers. Completed tables publish immutably,
without ID rebasing. All workers join before results are imported; failures select
stable diagnostics and discard the level's unpublished results. Tests prove worker
overlap/panic join, isolated local zero indices, transaction rollback, immutable
registry reads, one/four-worker source actions/calls and failure without partial
identity import.

CallProofBinding retains every original invocation, activation, entry and return
coordinate, formal actuals including constants, and callee proof dependencies.
Resolution rejects missing, duplicate, foreign or altered links. It retains all
local callee return witnesses, not a representative result. These are saved proof
links; they do not yet provide the general guard/physical substitution certificate.
General call application, OWN-064, recursive/finalizer discharge and downstream
composition still gate the production switch and a new full-client profile.

Worker timing context now retains its level parent. The diagnostic parser uses
child-interval unions rather than summing overlapping worker elapsed spans;
finite trace tests preserve previous serial self-times and reject detached or
unfinished workers. See [Stage 82](stages/82-callable-levels.md) and
[the approved integration design](design/level-proof-composition-and-workers.md).

### PERF-004 — measure production ownership workers without changing contracts

**Status: experiment measured, then reverted at the user's request.** Normal
`OwnershipAnalyzer` is sequential again; the details below describe the historical
worker experiment. See [the recorded profile](measurements/88-parallel-ownership-profile.md).

The user redirected work to profiling parallelized ownership validation, clarified
the retained/restituted-element rule and parked the proposed parameter annotation.
The current production checker now batches independent acyclic components of its
existing dependency graph. Each job runs the same evolving equation checker,
including the existing validated simple mappings and graph application otherwise.
Recursive/cleanup components retain their unchanged sequential solver and budgets.
This is not the incomplete main-first contract-only producer.

Worker identity arenas are isolated and namespace-qualified. A frozen read-only
identity lookup shares dependency metadata (origins/types and completed table links),
not an allocator or an ownership-state snapshot. Failed jobs publish no successful
frontier. Joined results commit in stable BodyKey order; all return/construction,
call, cleanup, convergence and cancellation evidence remains in the normal resources.

Tests compare one/four-worker actions, call receipts and input read/write effects,
source-stable failures and publication rejection. The complete 1,526-test library
suite passes. Native cleanup/restitution and async cancellation tests pass. The
native timing regression was updated to expect dependency-frontier/body spans
instead of acyclic bodies being labelled as convergence rounds; its actual native
execution and persisted-artifact checks remain. Parallel timing accounting uses
child-interval unions and preserves prior serial self-times.

`CORBO_OWNERSHIP_WORKERS` selects a positive limit (default available parallelism).
One worker uses the same scheduler/checker as multiple workers. The profile uses
unchanged full hex with identical compiler/source/collector/fixture hashes,
sequential invocations and no concurrent tests, compilation or CPU sampling.
Do not treat a comparison with an older compiler as an isolated worker-count gain.

### OWN-066 — revert production ownership parallelism

**Status: implemented and verified.**

The user requested reverting the parallelism in `OwnershipAnalyzer`. Restore
sequential dependency-component validation using the existing `evaluate_equation`
checker and shared identity arena. Remove `resolve_with_workers`, production
worker-count environment handling, ready-frontier dispatch and the production
worker adapter. Keep the recursive fixed-point equations, finalizer discharge,
return conformance and transactional Program publication unchanged. The separate
strict level draft and historical profiling records remain intact.

Source-driven regressions retain the call receipts, effects, restitution and
stable failing-declaration checks, now exercising repeated sequential runs and
asserting that successful bodies use the ordinary arena. Native pipeline timing
coverage expects sequential round/body spans and rejects production worker spans.

Verification: `cargo test --lib -- --test-threads=4` passes all 1,525 library tests
with no failures or ignores (the obsolete ready-frontier grouping test was removed
with that production scheduler). The library test harness's threads do not enable
parallelism inside `OwnershipAnalyzer`. Native cleanup/restitution and async
cancellation regressions each pass; both pipeline timing tests pass, including
actual native exit 42, saved artifacts, failed-stage boundaries, absence of worker
spans and ignoring the removed worker environment setting. No analysis guard or
proof requirement changed; historical full hex measurements remain unchanged.

### OWN-067 — physical consumer preparation ran inside ownership validation

**Status: separation verified and unchanged full hex profile recorded.**

Ownership body completion previously derived executable operands, cleanup/native
recipes, physical lifetime/capture inventories and backend metadata for every
checked equation. The user requested ownership maintain only its validated state
and evolution. That preparation now runs once per successful body in memory;
original semantic proofs, all guarded changes and certificates remain unchanged.
`MemoryOwnership` retains the source prerequisite and separate consumer views.

Moving capture inventories exposed deferred-result consumers reading the original
semantic body. Passing the prepared view explicitly preserves their real captured
storage and forwarding requirements. Repeat-reuse checks similarly use prepared
construction witnesses. Consumer tests retain their existing assertions at the
new boundary; the original return-origin checks now query semantic return events
rather than physical exit inventories. No failed path or proof is omitted.

See [Stage 84](stages/84-semantic-ownership-boundary.md). The profile must separate
semantic evolution recording from physical consumer preparation and must not
claim all resource recording was memory-only or that shifting work accelerates
the complete build.

During separation, the normal evolving-flow suite caught a misclassification:
native access requirements also drive the executed ownership boundary check.
Moving them to memory incorrectly accepted an inherited-read violation (OWN-048).
They now remain semantic, while executable/physical preparation stays in memory.
A new library regression rejects the invalid call before memory exists and accepts
explicit-read and known-false native branches. The original source regression is
preserved. The same refactor also updates physical-interference and partial-view
integration assertions to run memory planning before querying prepared recipes.

The broad native run executes all 126 tests: 124 pass and the two existing OWN-063
selector-contract cases fail at ownership. Their exact sources were checked with
the saved pre-change compiler and the new compiler: both reject them with the
same return-relationship diagnostic. They remain unchanged and visible; no new
selector syntax, copy or weakened return contract is introduced for profiling.

The final [full hex profile](measurements/89-semantic-ownership-profile.md) succeeds
through native execution (exit 42, identical binary hash). Ownership is 80.279 s:
60.592 s publishes semantic evolution and 0.587 s records ordered witnesses across
18,098 observations. Memory consumer preparation is 14.072 s within the 219.104 s
memory stage; total compilation is 326.253 s. The remaining ownership target is
semantic resource publication, including broad known-position refreshes. The
separation does not remove that work or resolve PERF-001. Exact operation/DAG-visit
counts and a proven complexity bound remain unmeasured. No further recorder
optimization is included in this profile.

### OWN-068 — scope changes refreshed redundant derived ownership histories

Affected stage: ownership's evolution recorder. Reproducer: the unchanged full
hex client (PERF-001). Measurement 89 spent 60.592 seconds recording semantic
state evolution inside 80.279 seconds of ownership validation. The publisher
expanded scope/region dirtiness to known positions, descendants, slots and
operands, then recomputed and versioned availability, read flags and predecessor
relationships already implied by the local facts and conditional owner stacks.

Fix: keep the common local state/primitive engine; replace production derived
publication with committed individual field deltas and typed on-demand read
views. Share the working/saved position-query equations. Preserve scope/export
liveness, exact predecessor guards, birth/invocation identities and all ordered
witnesses. Changed-region link checks and complete cycle certification remain;
there is no production enumeration or old-publisher fallback. Query Boolean
nodes are isolated from the live arena, and borrowed stack caches are restored
before validation resumes. Field discovery is point-specific; a later field must
not appear earlier or on another position. A regression fixture initially used
InitializedElements, which creation already initializes to an unknown count;
it was corrected to exercise a genuinely new insertion field.

During incremental-check verification, changing a position's region exposed a
necessary invalidation dependency: checking only the new region could miss its
existing link in the old stack. The local identity index now includes old/new
region candidates and affected descendants; the existing shared InvalidLink check
remains authoritative. A direct malformed-transition regression verifies rejection.
This does not grant access from the candidate index or refresh all known facts.

Coverage: 1,532 passing library tests (including the finite all-column differential
oracle and old-region regression), 26 normal pipeline tests and two driver/dump
checks. The broad native run preserves 124 passes and the same two known OWN-063
failures; final library/source checks cover the later coherence restoration.
Actual stage dump evidence includes the local journal and conditional graph, not
just view counts. The unchanged full hex measurement is recorded separately.
See [Stage 85](stages/85-local-ownership-tracking.md) and measurement 90 for final
verification/results. PERF-001 remains open until the complete measured pipeline
latency is acceptable; recording latency alone is not the whole compilation.

### PERF-005 — saved read views evaluated absent resources and retained disposable answers

Affected stage: memory consumer preparation and later saved lifetime lookups after
OWN-068. The first serial unchanged hex measurement completed ownership in
25.997 seconds (1.380 seconds recording evolution), but memory consumer preparation
regressed from 14.072 to 215.644 seconds. Physical planning continued past ten
minutes total and a process observation reported about 1.4 GiB RSS. A two-second
sample identified repeated saved storage-field lookups. The task-owned compiler
was stopped; measurement 90 is explicitly **incomplete**, with no native-success
claim. Completed spans, unchanged source hashes and the sample are retained.

Cause: field readers resolved overlays before establishing presence; unit-flag
readers computed availability/read even when presence was already false. The
condition cache also retained absent answers for resource/point pairs. Lexical
ancestor chains were rebuilt on repeated lookups.

Fix: apply the exact Boolean identity `false AND flag = false` before resolving
irrelevant fields or computing flags. Schema presence also stops when an owner
or ancestor is proven absent. Unknown/mixed conditions still execute the full
shared equations. Keep immutable activation ancestry indexed once per activation;
it contains scope identities only, not instruction state. Cache only nonfalse
answers and bound the disposable answer cache at 65,536 entries. Eviction removes
no facts, guard equations, witnesses, cases, certificates or validation budget;
readers recompute the same equations when necessary. Invalid query domains and
points are still checked before the false-query shortcut.

The finite all-column oracle comparison clears the answer cache between queries,
checking that correctness does not depend on retaining memoized answers. Measurement 91 improved preparation to 97.858 seconds but was also stopped after
physical planning exceeded the original whole-compilation time. Both diagnostics
are explicitly incomplete. The remaining repeated scope-overlay search is removed
by journaling the working state's current visible field once at each committed
change. Disappearance is explicit; slot/projection/receiver declaration origins
remain saved. This is a per-field delta, not a state snapshot or a derived status
history. Measurement 92 exposed the additional canonicalization discrepancy
tracked in PERF-006 and was also stopped. Complete final verification and timing
are recorded in measurement 93. No stopped run is an end-to-end speedup claim.

### PERF-006 — saved readers omitted equal-value canonicalization

Affected stage: saved resource queries consumed by ownership conformance and
memory/backend preparation. The former column publisher coalesced equal values
by ORing their guards. The replacement readers initially returned separate
branches with identical values. Logical-equivalence tests passed, but consumers
repeated work over noncanonical lists and unnecessarily complex conditions.

Concrete regression: a binding selects position A under g and B under !g. Its
phase is Position on both arms. The old phase column returns `(true, Position)`;
the unnormalized reader returned `(g, Position), (!g, Position)`. The **value**
column must still distinguish A@g from B@!g. Normalizing the phase does not combine
those distinct owners or their restitution links.

The strengthened finite-oracle test first failed with exactly that 1-versus-2
phase discrepancy. The failure log is retained as
`93-missing-coalescing-regression.log`. Fix: canonicalize each queried field by
exact value equality with the common GuardArena OR operation, then retain the
existing rejection of overlapping distinct field values. Different addresses,
owners, input predecessors and fields are never combined. Source/query guards,
all construction/return choices and ordered witnesses remain separate.

The oracle now compares canonical value counts as well as both directions of
Boolean implication, clearing disposable answers between reads. An additional
Boolean primitive test exercises equal-value coalescing, distinct-value
correlation and rejection of foreign domains even on a false guard.

Measurement 92 is explicitly stopped/incomplete. It recorded ownership at 23.627
seconds and consumer preparation at 89.297 seconds before physical planning
continued beyond the old total time. Final verification and the complete profile
are recorded in measurement 93. No stopped diagnostic is a native-success claim.

### PERF-007 — physical lifetime publication repeatedly projects saved initialization facts

[Stage 95](stages/95-memory-planning.md) resolved the repeated publication
and release scans. See [measurement 99](measurements/99-memory-planning.md).
The following numbers describe the earlier regression.

The completed unchanged full-client measurement after local-state
integration takes 827.496 seconds versus 326.253 in baseline 89. Ownership improves
80.279 -> 23.697 seconds and evolution recording 60.592 -> 1.352 seconds, while
memory grows 219.104 -> 777.109 seconds (consumer preparation 14.072 -> 90.271).
Peak RSS is 308.41 MiB versus 260.22. The actual generated binary exits 42 and has
the identical baseline SHA-256; all 18,098 observations remain. A two-second
sample from the frozen measurement-93 compiler identifies
`MemoryPlanner::Pass::run -> PhysicalLifetimes::record_iter -> live_at ->
GuardedStorage::is_live -> storage_conditions -> LocalColumn::at -> storage ->
LocalQuery::present -> position_present_when -> ConditionalFact::predicate`.
The sample shows repeated traversal of immutable initialization facts while
publishing physical resource liveness. This is separate from the 23.697-second
ownership stage and its committed field recording.

The sample is retained in `docs/measurements/93-memory-planning.sample.txt`.
No state, lifetime witness, reachable guard or validation budget was removed to
obtain the ownership improvement. Do not claim an end-to-end speedup from the
ownership timer alone. Complete-run data and verification are saved in measurement 93;
the current implementation reuses the saved lifetime table for all physical consumers.

### OWN-069 — contract-only calls lack a policy for obligations appended into mutable inputs

Status: withdrawn as an implementation blocker following the user's correction
and direction to resume ownership work. No retain-policy change, parameter
annotation or conservative new default is selected. The diagnostic test added
only for that discussion was withdrawn; existing checks and regressions remain.

Historical investigation: a source-driven
regression checks two implementations of the identical header
`accept(items:[Item],item:retain Item)`: the empty implementation destroys item
and restitutes its temporarily acquired counter; `items.push(item)` keeps that
counter acquired in the new sequence cell. Reading counter immediately after
the call passes only for the empty implementation. Reading it after collection
cleanup passes for both. The existing production engine enforces all three
verdicts. This did not establish the user's intended contract interpretation.

This uses approved append/retain behavior, not the withdrawn acquired-element
replacement example from OWN-064. Return annotations cannot describe the
relationship because accept returns no value. The historical proposal argued that
a signature-only caller needs
either a validated conservative policy for possible storage in mutable inputs
or an explicit input-to-input relationship contract. Neither is silently selected.
See [the exact example, options and verification](design/contract-only-mutable-inputs.md).
The production scheduler, normal checks, frozen hex fixture and prior timings
remain unchanged. This test is not a contract-only cutover or speedup claim.

### OWN-070 — call proof receipts contained roots without field/predicate/result-origin substitution

Affected component: strict level draft, not the current production scheduler.
ResolvedCallProofBinding originally retained a callee root list and return-event
references, but no exact formal-field/actual-field or entry-predicate connections.
That was not sufficient to transport stored obligations or correlate result
origins across isolated identity tables.

Implemented: save exact input region bindings with caller guard conjunctions,
Boolean value/constant origins and predecessor-based disposition bindings. Match
returned regions to original input identities or saved construction coordinates
and qualified invocation paths. Keep sibling paths, every local return witness
and fresh actual identities at distinct calls. Verify each entry/return belongs
to that invocation, so another same-typed call's return cannot be substituted.

The first input-region implementation incorrectly required backing storage for
every enum schema field. The source regression failed for an inactive payload.
Fix: preserve the absent actual binding for that schema field; require covering
storage for the actual root, and preserve the stored-field guard memberships.
The successful earlier argument proof remains responsible for completeness.
Returned unselected input payloads also retain their local witness with no
invented actual storage. Input-derived output memberships conjoin entry and
return conditions rather than independently unioning targets.

Exact finite-recipe discharge retains inherited read, initialization and constant
restrictions. It refuses to use unguarded read/write sets as a proof of general
conditional requirements. Source regressions cover field-origin corruption,
foreign guard domains, copy/write independence, constant operands, retained
predecessor identities, repeated calls, sibling births and foreign return events.
The level suite passes 29 tests; broader verification is recorded in Stage 86.

General signature-only result application and guarded/physical substitution
remain incomplete. The scope-state proposal is
[deferred call results](design/deferred-call-result-state.md). No callee walk,
blanket retain restriction, fabricated result or full-hex speedup is introduced.

### OWN-071 — context-free AST mutation producers need the saved RHS distinction

Status: inherent producer methods and the checked primitive state applier are
implemented; complete upper-stage resolution and normal flow integration remain
pending. The specific saved-RHS type/disposition connection is now implemented
in the normal dispatcher (OWN-074 / Stage 89); other request families remain
open. A context-free AST assignment method cannot
read a resolved RHS type stored in Program tables. Treating every `=` as a move
would incorrectly consume scalar sources. The user selected explicit upper-stage
resolution of that missing fact, using the existing successful type resources,
and rejected a runtime scalar condition or a generic resolution framework.

The producer emits known concrete binding/value/owner-stack updates, and names
the specific missing input where it is absent from AST fields. Every component
has an inherent method; Component remains structural. NodeIds are scoped lookup
keys, not physical addresses or global runtime identities. An unresolved batch
cannot be partly applied, and a ready descriptor is not an ownership proof.
Source regressions preserve ordinary read/write and restitution rejection through
the existing analyzer. Write authorization belongs to the separate Permission
pass; an ownership-free scalar content write does not need RequireWritable.
See [Stage 87](stages/87-ast-ownership-mutations.md).

The explicit state-only endpoint uses the same prepared flow and evolving kernel,
main-first signature calls and later local conformance. It publishes no legacy
physical proof and has no body-walk fallback. This does not resolve every AST
marker or switch the normal driver. See [Stage 88](stages/88-state-only-ownership.md).

### OWN-072 — state-only scalar cleanup required an irrelevant physical prefix range

The unchanged full hex fixture initially stopped at client.crb 12:84 during main
cleanup. An independent result from a signature carries an unknown incoming
sequence length. Appending a byte preserves that unknown prefix and records the
inserted cell. The shared finalizer then required a saved physical incoming-prefix
range even when resource recording was disabled.

Fix: state-only finalization recognizes that primitive scalar incoming items
contain no possessions, debts or user cleanup, so their count adds no ownership
transition. Explicit inserted cells still run the ordinary child finalizer, and
the whole owner still has to be available. At that checkpoint, non-scalar
prefixes retained the error and proof production required a physical range.
See OWN-083 for the subsequent fix. No constructor body is consulted to invent
an empty sequence and the count-only endpoint publishes no backend witness.
A source-driven regression covers a factory result followed by a byte push and
scope exit. This is not completion of general sequence-prefix native support.

### OWN-073 — current-state traversal confused enum schema fields with live payloads

The next unchanged hex run reached encode and then reported DanglingTarget for
an inactive Result payload. The current return checker and exact loop-entry
reader followed the raw Child schema flag without its Alternative tag guard.
A schema field can exist without a live payload for that variant.

Fix: use the existing relevant_child_when equation (child presence AND selected
alternative) before following a payload. Do not ignore a missing live position
or invent payload storage. Source tests cover selected empty/value returns and
retain rejection of an undeclared input debt in the actually selected payload.
The unchanged full hex state-only endpoint then completed all 12 bodies and 31
finalizers. This fix does not select one global ownership combination or change
the ordinary enum representation.

### OWN-074 — AST RHS requests were not connected to the normal mutation consumer

Affected stages: ownership preparation and normal assignment execution.
`let a=1; let b=a;` had an inherent AST method but its named RHS returned an
Unresolved marker. Typed flow selected a copy separately, and the direct mutation
consumer was only exercised by isolated tests. Merely having both APIs did not
connect them.

Fix: pending RHS requests carry exact source/receiver NodeIds. Typed lowering
calls the component method and completes the request once from saved concrete
type/disposition facts. It saves one direct batch at each actual BodyKey/block/
instruction. The normal assignment continuation requires that entry and applies
it through the common mutation consumer at the RHS acquisition step, retaining
destination validation, cleanup, installation and source-ending order.

The two added updates are independent scalar birth from an evaluated source and
retain-eligible top replacement. Produced top transport and temporary PushOwner
reuse the existing updates. Temporary evaluated-region aliases introduce no
executable slots or owners. Returned transitions preserve real shared primitive
actions for existing consumers. There is no runtime scalar-effect selection in
the normal dispatcher and no missing-batch fallback.

Source tests cover names, fields, calls, constants, tuples, concrete generic
types and returned obligations. Removing/poisoning the saved named-RHS batch
makes the normal dispatcher fail. The complete native regression exits 42.
This closes the RHS connection, not unrelated call/capture/control-exit requests
or the Stage 88 main-first stage cutover. See [Stage 89](stages/89-rhs-mutation-completion.md).

### PARSE-005 — self had two interpretations in with headers

Affected stages: grammar/parser/CST before ownership mutation construction.
The source `struct Item{new(){}fn inspect(self){with(retain read self){}}}fn main(){}`
failed with Ambiguous(source_file): WITH_PARAM admitted both NAME spelling self
and the dedicated SELF production for the same target.

Fix: exclude the exact self spelling from the NAME arm of whole and partial with
targets, matching the existing return-path convention. Keep the SELF arm and the
same source spelling/qualifiers. The source-driven retain/read/self regression
uses the normal grammar/parser/AST/resolution/type pipeline and checks that the
new receiving binding retains read. This fixes CST ambiguity; it is not evidence
that retaining every temporarily acquired receiver is ownership-valid.

### PARSE-006 — an empty closure has two parameter-header CSTs

Status: open, independent of the AST ownership mutation API. The ordinary source
`fn main(){let callback=||{};}` reports Ambiguous(source_file). The grammar's
closure_parameters accepts DOUBLE_PIPE_OPERATOR and PIPE/empty/PIPE for the same
span. A non-empty typed closure has a unique CST. The exact empty source remains
in [the reproducer](reproducers/ast-mutations/empty-closure.crb), with a source-
driven rejection test documenting the current boundary. No test is ignored and
no later-stage/binary support is claimed for this failing source. Its grammar fix
is outside this producer-interface change.

### OWN-075 — A declared call discarded its supplied result destination

The mutation scheduler creates a logical output binding at a signature boundary,
not an inlined callee construction. Memory call preparation searched only for the
old construction origin, failed to match that binding and substituted a new
callee-local buffer. A returned byte sequence consequently referred to released
storage; the native runtime aborted with `unknown address view`.

Fix: preserve the declared call's explicit caller result destination. Continue
instantiating additional co-live callee requirements separately. Derive existing
typed structural addresses before insertion placement. The source-driven native
four-byte return test reads its length/last byte after return and exits 42. The
full unchanged hex client also builds and exits 42 through the normal CLI.

### OWN-076 — External restoration rejected inherited contained input tails

The symbolic input endpoint required every child to be definitive, rejecting
unchanged parametric nested debts during whole-value restitution. The common
restoration operation now returns local mirrors to their exact external typed
endpoints. It accepts only definitive children or the same inherited endpoint;
unrelated debts and live loans, including empty child loans, still prevent the
transition. Tests cover exact child-tail preservation and failed-transition
rollback with a live empty loan. No child is destroyed during whole restitution.

### OWN-077 — Scalar constant returns need an owned result

The user clarified that returning a scalar constant produces a new owned scalar.
Lowering and the common return primitive now use existing materialization, saving
its immutable constant origin. The scalar native return adapter materializes an
immediate result in the supplied caller slot. Owned scalar acquisitions retain
their existing obligations. Source/native tests cover mutation and retain of the
produced result; explicit temporary acquisition from a constant is still rejected,
including through indirect calls. The broader constant policy stays provisional
and **to be challenged**; non-scalar duplication is not selected.

### OWN-078 — A signature source does not identify a same-typed result field

Status: representation validated and implemented in the live kernel/signature
adapter; full cutover still in progress. `#(return: item)` permits containment
without saying which same-typed field holds item. A result now carries guarded
resource memberships using the original owner stacks; no field is chosen by
spelling/type, and no callee body is entered by its caller. The later successful
local proof retains exact component/construction links.

Movement/finalization, member-loan pins, rollback, joint/swapped tuple sources and
contained read restrictions have targeted coverage. A native Pair test preserves
actual field cleanup/restitution and exits 42. A compiler-produced logical entry
must transport actual runtime metadata rather than overwrite it as definitive;
the shared typed finalizer settles that metadata. See
[the validated representation](design/result-resource-memberships.md) and
[Stage 90](stages/90-normal-mutation-cutover.md) for the remaining regression
boundary. This is not a full integration or performance completion claim.

### OWN-079 — Completed levels are not recursive proof certificates

The first mutation driver lacked a certificate for cycles. A temporary
publication check rejected every recursive declaration. [Stage 91](stages/91-recursion-and-call-state.md)
now checks the prepared local mutations against immutable earlier generations
and requires bidirectional field simulation. Prefix requirements still apply
to a cycle with no returns. An obsolete continuation is settled without
synthesizing cleanup. Its proof context remains available through the call
binding. Direct, mutual, divergent and swapped-input tests exercise this path.

### OWN-080 — Conditional boundary accesses became unguarded requirements

The new local scheduler initially used an unguarded write union to check later
call dependencies. A native write reachable only when a Boolean argument is true
then incorrectly rejected a read argument even at a known-false call. The local
proof now preserves each operation's original guard. Saved call-entry value,
disposition and tag relations substitute those requirements per invocation; a
finite formula work queue propagates only changed constraints. No instruction or
callee body is executed again. True/unknown/repeated and indirect calls retain
the read rejection, while the false call passes. Guard proofs and their original
predicate bindings remain attached to the saved contract.

### OWN-081 — Result-place diagnostics followed an impossible physical match

An index implementation returning an independent value cannot supply an acquired
assignment place, even when its optional declared source has the same type. The
saved operation precondition is now discharged against all real local return
witnesses before physical output correspondence is attempted. This preserves
`NotAssignmentPlace` instead of hiding the ownership failure behind a later
missing-call-binding diagnostic. No independent result is fabricated as a loan.

### MEM-019 — An intermediate schema fixed its owner's region policy too early

The main-first plans keep reusable callees separate. Instantiating a nested call
inside an async/state/result schema prematurely selected that intermediate
scope's global fallback, hiding the actual owner creation block's capacity.
Attached requirements now preserve `RegionCapacity::Inherited` while their
physical anchor remains unresolved. An explicit local block still fixes its
creation capacity; the actual anchored owner selects the inherited fallback.
The existing source-driven regression verifies both an 8K caller override and a
2K body-local override without changing addresses, bounds or reservation rules.

### OWN-082 — A mutable call left stale enum owners and capture facts

An initial tag partition left speculative payload owners on inactive guards.
A later mutable call could register that owner twice or restore a different
storage identity onto its stack. Restrict input dispositions and initial
schema positions to their actual tag. Refresh only the changed guard.
When an old payload disappears, transfer any receipt to the existing carrier
membership with the same predecessor. Match an input membership by its exact
storage and joint guards on either side of the call. Repeated mutable calls,
nested tag replacement, capture masking and restitution are covered in Stage 91.

### OWN-083 — An incoming sequence and explicit insertions need one cleanup

Rejecting every non-scalar incoming prefix prevented normal cleanup.
Treat the extent separately from explicit insertion witnesses. Keep the
existing guarded insertion order, require the typed element finalizer and
close transitive cleanup writes before publication. Coalesce physical work
only under a covering typed callback. A native test counts two cleanups for
two items, one created in the constructor and one inserted by the caller.
Indirect insertion effects also reach the loop persistence check via saved
argument guards, including a wrapper around the appending helper.

### OWN-084 — Default sequence initialization lost at the call boundary

The generic fresh result discarded the zero count established by the compiler's
initializer. An empty index passed validation and two composite insertions
received unknown coordinates. Ownership now saves the compiler-only construction
mapping for an empty `new() {}` with direct sequence fields. Applying the shared
initialization primitives preserves zero under both global and local region
policies. The first two pushes then establish indices 0 and 1. The source tests
use definitively owned fields and check restitution of the selected elements.
User-populated constructors and ordinary factories still have an unknown
incoming extent. See [Stage 91](stages/91-recursion-and-call-state.md).

### MEM-020 — Replacement and insertion inside helpers need storage evidence

[Stage 95](stages/95-memory-planning.md) resolves the finite helper paths.
The callee can store a replacement or inserted item under an input even when
it returns unit. The input may itself be a projection of an external formal.
Propagate the linked requirement through each holder and invocation path
until a reservation covers the lifetime. The nested enum program from Stage 91
returns 42. The direct and forwarded append programs observe two live elements
then exactly two cleanups. Unknown or repeated escapes still require proof.

### OWN-085 — Field installation accepted external restitution obligations

Constructor initialization accepted `self.value := item`. A returned acquisition
could bypass an operator-only check, including through a nested result or a
sequence that was temporarily acquired and restored. Check the incoming stack
and guarded contents before replacement cleanup, during struct composition,
on insertion and before restitution into a field. Keep the receiver's debt to
the field legal. The full formal schema remains available without speculative
debts on struct contents. A helper that leaves a retained payload outstanding
now reports the offending input. See [Stage 92](stages/92-definitive-fields.md).

### OWN-086 — Loop equations mixed guard domains and omitted memberships

A local binding alternating between two returned acquisitions triggered
`InvalidNode` during loop closure. A saved query can synthesize a condition
outside the live arena. Import the field and liveness conditions through the
shared guard proof before combining them. Compare result memberships in both
boundary equations. Regression tests distinguish the current flag from a stale
copy and change a membership while leaving the storage facts identical.

### OWN-087 — Ownership tests expected inlined callee witnesses

After the main-first cutover, several assertions still counted transitive calls
inside the caller or expected the caller to use a callee-derived recipe.
Check each direct binding, its actual callee proof and the distinction between
permitted and realized exits. The expanded guard fixture now checks rejection
of early input access as well as success after restitution. The constant test
follows the original constant through scalar materialization.

### MEM-021 — One logical result has two construction witnesses

The caller has one logical result. Both independent constructions belong to
the callee. [Stage 94](stages/94-memory-flow-planning.md) records each
construction's storage identity and its selecting exits. The integration
test checks initialization at each exit, absence of interference at every
saved observation and a single supplied destination for mutually exclusive
constructions. Both the ownership and physical interference tests pass.

### MEM-022 — Conditional return storage

A call could reserve two coexisting candidates but lacked an explicit action
to release the unused reservation once callee cleanup finished. The planner
now records eligible caller slots at the invocation point. Generated code
matches the actual returned binding and releases unselected slots in reverse
reservation order. An interior dead slot waits for a later safe rewind.
Native cleanup markers verify that destruction still occurs exactly once
and before the caller resumes. The known-variant test checks the actual
supplied default and separate linked alternative even when a forwarding
caller already has a default destination.

A related gap in MEM-020 affected unit-returning helpers that replace a
component of a local input. The planner now instantiates the callee's saved
requirement against that holder and preserves the exact invocation path.
Tests check two distinct calls, bounded buffers and native execution.
Stage 95 extends this to finite insertions. Dynamic input selection and
repeated storage without a finite reuse proof remain separate concerns.

#### Stage 94 verification boundary

The memory suite moved from 141 passes and 18 failures to 154 passes and
12 failures. Seven result tests were added. Three older tests now check
the actual linked requirement and its owner. The recursive layout fixture
uses a definitively owned field so it reaches layout validation under CORE-07.
Five remaining sequence fixtures fail CORE-07 before planning. The other
seven failures concern enum coverage, deferred output and capture forwarding,
nested construction, propagated failure placement and insertion evidence.

An intermediate full backend run found 43 failures. Each also failed on
`0234e3d`. Rerunning those tests after the fixes confirmed that input
replacement and the known-variant case now pass. Of the 41 remaining
failures, 27 fixtures violate CORE-07. Others include unresolved storage
evidence and missing runtime witnesses for conditional dispositions.
All ten targeted native tests in [Stage 94](stages/94-memory-flow-planning.md)
passed. The comparison used targeted reruns after the full run.

### MEM-023 — A wrapper appeared to own the storage of a returned input

After local call validation, a logical variant payload could project from a
dying wrapper even when the saved callee output identified an input. An
extraction with `?` then failed with `UnresolvedEscape`. The same disconnect
prevented a retained constructor argument from using its containing slot.
Reconcile all typed component sources per invocation. A unique source keeps
its place. Only definitive roots can propose inline placement. A conflicting
pair stays dynamic. Tests exercise extraction, a two-source payload and a
retained constructor argument whose address is measured across construction.

### MEM-024 — One await binding obscured several result slots

A logical await output was counted as a physical candidate. Factory forwarding
also looked up requirements at the outer call instead of the original future
creation. Store the complete producer-to-slot map and use the creator path
from the linked result. Validate all fresh destinations after convergence.
Check both constant and unknown flags, direct calls, factories and unstarted
futures. A selected capture uses its actual candidate for containment and
the descriptor link for attachments. Missing and foreign selections leave
the numeric target unchanged.

### MEM-025 — Field writes invalidated the enclosing runtime disposition

A write to a selected component invalidated the entire owner. No second
runtime witness existed for the original selection, so lowering failed.
Use path depth and two-way guarded equivalence to preserve the unchanged
ancestor. At a closed callable exit, use the proved definitive predecessor
of the settled result root. Leave synthetic components and input-dependent
returns alone. Native checks exercise both choices, temporary mutation,
scalar identity and propagation through a variant.

### MEM-026 — Assertions mixed caller evidence with callee-local actions

Several tests looked for callee insertion and placement events inside the
caller or expected CORE-07 to allow external field debts. Check the owning
body's original instruction and the caller's supplied reservation together.
The updated fixtures use owned fields, test temporary access to an inserted
element and observe actual cleanup order. Enum coverage checks use the
conditional region table for alternative payloads and require the unconditional
view to exclude them. See [Stage 95](stages/95-memory-planning.md).

### OWN-088 — Caller requirements stopped at the last forwarding call

A temporary acquisition of a chained range used only the last position
requirement. Propagate it through saved whole-input forwarding edges and
verify every producer's exits. For a byte interval, keep the full selection
and bind only its corresponding backing input. See [Stage 91](stages/91-recursion-and-call-state.md#call-results-across-independent-body-proofs).

### OWN-089 — Scalar closure calls lacked a checked result interface

Prepare a candidate for locally produced scalar results, then require the
same local conformance and publication proof as other calls. The closure
tests exercise computed values and repeated updates to a scalar capture.
A direct return of an unclassified input still fails closed.

### OWN-090 — Returning a constant lost its origin or read restriction

Keep non-scalar operands on their return witnesses and require an exact
constant receipt at invocation. Owned scalar materialization and a later
read-qualified acquisition have separate effects. The nested scalar test
uses assignment to export a copy. The negative test retains the original
direct return and checks that validation rejects the escaping restriction.

### MEM-027 — A forwarded retained value lost its physical destination

A member created by a nested call has no outer formal input of its own.
Bind it to the guarded result holder and follow concrete component sources
through the saved call links. Reversed same-typed fields verify that each
source keeps its own address. See [Stage 95](stages/95-memory-planning.md#forwarded-components-and-return-evidence).

### MEM-028 — Return metadata lost the selected runtime disposition

A proved retention had erased the address needed to identify an enum
payload's prior carrier. Compare the original guarded modes during witness
selection. A second issue promoted static text to definitive ownership
because the owned storage columns omit constants. Check all return operands
before promoting a closed result. Native tests exercise both enum paths
and a string passed through a yielding child and its parent.

### OWN-091 — A result selected from an input had no usable contract

`return data[0]` and an index method returning one of two nested enum
payloads both carry input storage. Advertising an independent return
lost that link. Advertising the entire parent overstated what was returned.

`#(return: partial data)` requires a strict descendant for a carried result.
Keep candidate positions under their original variant guards. A selected
position used for assignment still requires a successful position proof
from every relevant exit. Recursive calls connect the formal projection
to their own guarded selection witnesses. A pushed item's creation address
can predate its insertion, so the parent at acquisition and the exact
stored address both matter. The original recursive and nested-variant
fixtures now exercise their native assertions. See [Stage 83](stages/83-return-annotations.md).

### OWN-092 — A second disjoint call required the entire input

Ordinary argument acquisition checked the completeness of the whole
sequence before selecting its item. A live result therefore blocked
even a provably separate index. A declared `in scope(i: unique)` now
permits a verified selection parent to carry existing holes across
argument preparation and call entry. Overloaded indexing preserves both
receiver receipts, including the one frozen before index evaluation.

Verify the projection against the declared key before accepting the body.
Use the ordinary selected region for built-in indexing and for calls.
Repeated coordinates conflict, including arithmetic collisions such as
0 and 2 under `i % 2`. Unknown overlap produces `UnprovenDisjointness`
at compilation. The original rollback test now checks the specific error
and still verifies frozen coordinates and identity rollback. Restitution
releases only the selected acquisition. No runtime registry is needed.

### PERF-008 — Planning rebuilt the same callable before placing it

The hex profile showed two complete preparation steps after ownership
validation. One populated executable views of all bodies. The other
visited their storage observations to derive lifetimes. Both traversed
facts that the planner would need again when handling instructions.

[Stage 96](stages/96-flow-memory-state.md) indexes saved coordinates and
applies mutations at the corresponding instruction or terminator.
Each occurrence contributes its guarded operands, allocation sites and
physical memberships directly. Reversing direction between branches
invalidates crossed edits. Reaching a different guard reselects unchanged
contributions. A pin and an ordinary position may both keep one address
alive. Removing either contribution alone must preserve the address.
The lifetime tests compare the new results against independent exhaustive
queries for loops, branches, nested calls, cancellation and suspension.
See the [paired hex measurement](measurements/100-flow-memory.md).

### MEM-029 — Transporting a constructor result obscured its field source

A call returned a deadline, a constructor retained it and an outer
success variant carried the constructed timer. Later wrapper inputs
were counted as candidates for the earlier field construction. This
made a valid placement appear ambiguous and produced UnresolvedEscape.

Identify the producing activation from the saved birth coordinate of
a call-created result. Preserve all relevant choices in that invocation.
A later transport still has its own binding and lifetime checks. The
native regression retained_constructor_input_keeps_its_origin_through_a_result_wrapper
checks both the propagated error and the actual deadline. The package
tests exercise the std timer on success and clock failure.

### OWN-093 — Mutable sequence calls left a stale initialized byte end

An empty sequence initially has a known end of zero. Calling a helper
that could append an element cleared the count but left zero as the
byte limit. The next valid access failed during ownership validation.

Direct insertion and a mutable call now invalidate the cached extent
through the same guarded bounds edit. Fixed limits, derived bounds and
read contracts remain intact. The runtime still checks the initialized
length. The package tests check a native append followed by an index,
an empty read-only input and an out-of-range index on a narrowed input.

### TEST-001 — Package regressions still expected superseded ownership rules

The package fixtures now check main-first ownership levels and a single
memory walk. CORE-07 requires an owned field, so cleanup emits an observable
byte per destruction. The retry fixture checks all seven marks as well as
address stability and caller restitution. A temporary field fails before
planning, while a separately valid ownership example reaches the repeated
escape rejection in placement. Neither may publish a binary.

The original broad return contract example remains a negative test while
the result lives. The positive fixture reads the inputs after restitution
and runs all four branch combinations. The guarded empty codec path
returns its declared error. An unconditional access to an empty input
still fails before planning.

### PERF-009 — Unrelated parser continuations shared one queue

A completed production was queued against every waiter at its position.
The parser then recomputed expected names to discard mismatches. Advancing
a surviving branch copied its matcher state and input list. The old full
hex measurement spent 20.799 seconds constructing three CSTs.

[Stage 97](stages/97-transition-network.md) compiles the reachable grammar
once per package build. The current state supplies legal transitions.
Joining on production and position wakes the appropriate continuations.
Persistent child paths preserve ambiguity without copying whole histories.
Nullable loops require input progress and exclusions keep their exact
factor boundaries. The [measurement](measurements/101-transition-network.md)
includes graph compilation, CST parity and native execution.

## PERF-010 — Address and coverage time increased on the full hex client

**Original observation.** Reproduce with the [measurement 103 commands](measurements/103-independent-memory-flow.md#reproduction-and-verification).
Median `memory.addresses` increased from 3.534 s to 4.157 s while flow
traversal became shorter and backend operand preparation moved later.
The combined timer does not identify which address or coverage operation
accounts for the increase. The native output matched the baseline and the
detached-proof regression reproduced coverage at every tested location.
Preserve all guards, holes and bounds when investigating this cost.

[Measurement 104](measurements/104-address-coverage.md) now separates the
physical table from guarded component queries and coverage publication.
The largest individual query totals are storage lookup per component and
root resolution. Descendant enumeration resolves the current slot again
with the same namespace, location and guard. Preserve the full guarded
root set when evaluating reuse. This identifies work in the current build.
Attributing the difference from measurement 102 would require profiling
that version with the same counters.

**Fix.** [Direct binding lookups](stages/100-direct-bindings.md) now expand
the selected root set once and use its zero-depth storage for symbol
resolution. A per-body cursor retains current guarded answers. Committed
changes invalidate slots through their labels, owners, stacks and containing
resources. Context changes clear the working set. Immediate children and
published component paths have separate direct indexes.

**Verification.** Test builds compare reused and fresh answers, including
masked roots and every hole. Forward, reverse and skipped visits exercise
the invalidations. [Measurement 105](measurements/105-direct-bindings.md)
compares the unchanged full client, query counts and generated binary
with measurement 104.

## PERF-011 — Repeated component and identity resolution

**Observation.** After root reuse, measurement 105 still recorded 8,632
component storage queries taking 464.994 ms on the full hex client. Two
visits can differ while the component's storage and visibility remain
unchanged. Reusing the root alone leaves those checks in the inner loop.
Multiple stages also searched unrelated declarations, body specializations,
reservations or executable resources to recover known identities.

**Fix.** [Stage 101](stages/101-direct-resolution.md) indexes storage by
exact position on committed writes. Condition reuse ends at a relevant
change to an owner, stack, containing resource or scope. The same change
index drives slot invalidation. Each stage indexes its repeated identity
lookups locally, preserving ordered candidates wherever more than one
answer can be valid.

**Verification.** Unit tests compare indexed results with fresh answers,
including reverse visits, shadowing, conditional replacement and placement.
[Measurement 106](measurements/106-direct-resolution.md) checks the workload
counts, native result and executable hash against measurement 105.

## PERF-012 — Scope exit revisited unrelated bindings and stacks

Ending one owner repeatedly evaluated conditional bindings in its callers.
Rebasing and checking restitution targets traversed all storage stacks.
Each ending array selection walked visible structures again.

[Stage 102](stages/102-ownership-exit-indexes.md) maintains activation,
binding, stack and selection lookups as the ownership state changes.
Guarded validation still runs for candidates and for any stack whose
structural consistency could not be established across every path.
Test builds check the indexes against full walks. [Measurement 107](measurements/107-ownership-exits.md)
records the stage times, candidate visits and native output comparison.

## STD-013 — Wrapped Base64 misclassifies ordinary bytes

On the frozen b719982 native macOS build,
[condition.crb](reproducers/std-freeze/clients/condition.crb) exits 1 instead
of 42. The mixed Boolean expression accepts 90 as whitespace when wrapping
is enabled. The exact compiler stage responsible is unconfirmed. The installed
decoder checks wrapping separately from the byte alternatives. The Base64
and PEM clients exercise strict and wrapped decoding. The compiler issue
remains open. PEM also exposed very slow ownership processing when scanning
and validating a footer in one loop. Separating delimiter search from footer
validation let the native client finish. Compute the encoded end before
acquiring both range arguments so the first endpoint stays available.

## STD-014 — A retained resource escaping through nested results

[placement.crb](reproducers/std-freeze/clients/placement.crb) extracts a
fresh Item with a clean method through question propagation and installs it
in an Owner returned in a second Result. Memory planning reports
UnresolvedEscape. This also blocks the [TCP and UDP candidates](reproducers/std-freeze/README.md).
The separate PlatformSocket test exercises connection, datagram, truncation,
peer and cleanup paths on loopback. Keep the higher wrappers pending until
placement and exactly-once cleanup can be verified without relocating the item.

### Compiler freeze

By explicit decision STD-013 and STD-014 remain deferred. In the emitted
C++ for condition.crb, execution can evaluate the inner comparisons then
take the outer condition from wrapped alone. Keep the failing client as a
regression target. The separate platform socket and Base64 tests are
positive controls for their installed implementations.

## STD-015 — Sequence methods and stored input shapes

The [index client](reproducers/std-freeze/clients/index.crb) fails ownership
shape resolution on generic Vector subscripting. Its positive control
`stdlib/tests/vector.crb` calls the same declared index method explicitly.
[Repeated insertion](reproducers/std-freeze/clients/repeat.crb) still encounters
the finite tracked-prefix limit of STD-004. [Pop](reproducers/std-freeze/clients/pop.crb)
and [str.len](reproducers/std-freeze/clients/text.crb) lack resolved primitive
operations. Use finite initialization and indexed updates for bounded algorithm
state. IPv4 parsing reads the current str descriptor through unchecked addrof.
These changes leave dynamic collection growth and extraction open.

## STD-016 — Early returns around an incremental digest

[sha_combined.crb](reproducers/std-freeze/clients/sha_combined.crb) fails
backend IR construction with InconsistentEvidence, conditional finalization
source lacks a covering executable binding. The ordinary sha256 and stream
clients verify full digest values, snapshots and continuation. The stream
client evaluates the expected results and consumes the state before exiting.
The original early-exit shape remains open. No cleanup was disabled.

## STD-017 — Platform verification boundary

`emit-cpp stdlib/tests/clock.crb --target windows-x86_64` rejects a non-Unix
backend target. Windows clock code is source only. Linux x86_64 and aarch64
emit C++ for clock, files, random and sockets. Actual native execution on
these targets remains unverified. A sandbox bind denial on macOS is distinct
from an API failure. Run the sockets client with local loopback access on
ephemeral ports. It requires no remote endpoint.

### STD-013 follow-up — Generated branch selects the wrong Boolean

With `emit-cpp` on condition.crb, block b11 stores the nested comparisons
in v[12] and jumps to b5. That block uses r15[1] for the outer result. Its
last write before b5 copied the original wrapped flag. The assignment from
v[12] is missing on this edge. The shorter condition with only 9 and 10
also exits 1. These names describe this particular emission only.

## STD-018 — Repeated crypto workspaces and early exits

On b719982 the initial byte-carry loop in PBKDF2 Work.advance used
`while self.counter[i] == 255` to clear bytes and decrement the index.
Ownership stopped making visible progress in the same body in builds
limited to 210 and 150 seconds. Computing the big-endian block number
from the bounded output offset let validation finish. Passing an extracted
digest through a nested loop with question propagation then produced
UnresolvedEscape. Each PRF application now finishes inside a helper and
updates the caller's initialized workspace. Keeping Work live across early
exits in the same body exposed STD-016. The constructor's scope now calls
fill and returns its result. The pbkdf2 regression checks zero iterations,
unchanged output on failure and all bytes across two blocks.

HMAC-SHA-384 also exposed STD-016 with a function-local one-byte pad
scratch and fallible calls inside a conditional digest branch. Feeding
the hash one byte at a time exceeded 55 seconds on the combined HKDF
client. One initialized block now handles both pads and the tag. See
[Stage 107](stages/107-stdlib-migration.md). The shared compiler defects
remain open despite successful std clients.

## STD-019 — Word ranges and typed names

[Word range selection](reproducers/std-freeze/clients/word_range.crb)
stops in call typing with NotNamespace for [u64]. The approved primitive
range API currently covers bytes. Zstandard works on whole word regions
with explicit counts. A distinct short table verifies a failed copy
leaves initialized data unchanged. The old SHA-3 type spelling Sha3_224
is rejected at the underscore during parsing. The installed streaming
types use Sha3x224 and corresponding names for the other three sizes.
All four digest clients pass.

The X.509 helper originally acquired input and then tried to read its tag
as a later argument to the same call. Ordinary ownership rejected the
second acquisition as Inactive. The tag is now copied into a local scalar
before passing the input. The identity test checks inclusive boundaries,
calendar validity, malformed limits and single-label wildcards.

### STD-020 — Gzip cursor state and initialized workspace

The reference Huffman builder needs two fixed arrays. The installed builder uses
five initialized workspace words per symbol, checked before the first write.
Both a direct push loop and a Vector push loop stop in ownership with the
finite contents summary diagnostic. No raw writes initialize spare capacity.

The parser rejected tuple destructuring of a propagated member result. A
Frame carries both byte counts. The first dynamic length loop and the
per-symbol loop failed memory planning with inconsistent reservation order.
The cursor now records filled lengths, output offset and end-of-block state.
A single step handles a run or symbol. Propagating results from the block
loop still caused UnresolvedEscape. The bounded bit cursor now stops on
the first failure and the member maps that status to a typed error.
The [variants](reproducers/std-freeze/README.md) preserve failing forms.
Native gzip, dynamic and entropy tests pass. Compiler diagnostics remain open.

BCryptGenRandom and Windows clock use the ordinary Windows target guards.
Both clients pass check for windows-x86_64 and windows-aarch64. The frozen
backend rejects Windows emission, so linking BCrypt and running on Windows
remain unverified.

The deflate test checks the complete stored and fixed byte streams in
little-endian chunks. One independent early return per byte took 163
seconds to compile locally. Grouping comparisons into two- and four-byte
reads retained all byte checks. A successful default-sized public
compression call still needs a large initialized region.

## STD-021 — X.509 extension iteration and Zstandard stream boundaries

The first X.509 extended key usage loop kept a DER descriptor local in
the loop body. Memory planning rejected its shared reservation order.
The [variant](reproducers/std-freeze/README.md) records that form.
One entry now returns a scalar next offset, with zero reserved for failure.
The native extensions client passed. No compiler fix is claimed.

Passing at and at+a in the same Zstandard stream call caused Inactive
during ownership validation. The first parameter already acquired at.
The same applies to the range each..2*each. Compute each end before the
call. The four-stream client checks all four destination groups and a
missing final marker.

For STD-014, binding the wrapper in a local or passing make()? directly
to its constructor still produced UnresolvedEscape. Passing the payload
of a match arm to retain instead reports ExistingObligation, because the
payload has to return to its variant. Neither approach resolves placement.

## STD-022 — Read-only scalar input to DER conversion

The first signature writer passed an indexed word from a read input
directly to der_octet, which accepts an ordinary acquisition. Ownership
correctly reported ReadOnly. Copying that scalar by assignment before
the call satisfies both contracts. The spki and signature_der clients
now run through native execution.

## STD-023 — AES cost and uppercase imports

The initial per-byte substitution in the aes client exceeded the
90-second native execution budget. Running all four column bytes in
one u32 with independent masks passed the same AES-128 and AES-256
vectors in about 26 seconds after a 28-second build. This remains a
functional implementation with substantial runtime cost. No security
audit or timing guarantee is implied.

An uppercase type name in a grouped import
`use std::crypto::aes::{AES128GCM,Error};` produced an ambiguous CST.
The gcm client now imports the module and qualifies the constructor.
The original type names remain intact. The compiler remains unchanged.

## STD-024 — TLS digest ownership and repeated expansion

Returning the payload of a matched digest directly from early_secret
triggered EscapingLocalTarget for its local Result. The output owns
the 32 byte values copied by scalar assignment. A propagated digest
inside the expansion loop separately caused RepeatedEscape in planning.
Consume that digest inside its match arm, and write the resulting bytes
to the existing output prefix. The [variant](reproducers/std-freeze/README.md)
preserves the prior form. Transcript and two-block label tests now pass.

## STD-025 — Readiness queues and target conditions

A conditional split across the contents of a native block failed parsing
in sys/net/reactor/queue.crb. Select a complete unchecked native operation
for each target. The reactor client exercises one-shot delivery and rearming
on macOS. The Linux paths reached C++ emission. The historical wait_socket
task interface is still unavailable through the current std boundary.

## STD-026 — Constructor phase and certificate metadata

Calling self.reserve_entry() while constructing Certificate failed ownership
with InitializationInProgress. Only the offsets field needs initialization.
The constructor initializes that field directly and the certificate client
checks both empty and nonempty extension intervals.

## STD-027 — Large finite codec workspaces

Calling a helper that pushes a word inside a while loop still stops with the
repeated insertion diagnostic in STD-020. The codec workspace sizes are
known. Named chunks of finite checked pushes initialized 2,048 words and
131,072 bytes in native probes. The latter wrote and read the last byte.
This leaves the general loop limitation unchanged. The full Gzip workspace
also exhausted a 512 KiB region because storage includes per-item overhead.
A 1 MiB region passed the public encode_gzip test with all 36,864
initialized words and an exact byte comparison against the expected member.

## STD-028 — Zstandard block and frame progress

Keeping three sequence states in locals updated inside the decoding loop
caused IncompatiblePlacement on the loop. The Cursors object now owns
those indexes across sequences. Computing both range endpoints with the
same temporarily acquired variable also caused Inactive. Computing the
exclusive end before selecting the subrange fixes the evaluation order.

A Result propagated from the compressed block loop triggered UnresolvedEscape
in decode_frame. Propagating the frame result from the outer loop did the
same in decompress_with_dictionary. Matching a fresh aggregate per iteration
instead gave a reservation order conflict. The decoder now uses a Block and
a Frame that track progress across iterations. The caller only advances
past a frame after validation of its size and checksum. Failure flags map
to the original public Error variants after leaving the loop.

The decode_zstd and sequences native clients passed after this change.
Initializing entropy tables lazily inside the encoding loop separately
reached the repeated insertion diagnostic from STD-020. Allocate and
initialize the alphabet once per frame before write_blocks. Conditional
initialization produced an uncovered conditional finalizer in the backend.
The public encode_zstd client passed with unconditional initialization.

## STD-029 — CBC block lifetime

The first AES-256-CBC port kept per-block temporaries in two nested
loops. Both loops gave IncompatiblePlacement on the shared backedge.
Separate single-block operations keep their temporary bytes local.
Early returns with a live block and schedule then caused the backend
to report a conditional finalization without a covering binding.
Both objects now have the same lifetime. A status flag ends iteration
on failure and the helper has one exit. The cbc client tests both
directions, a short key, a short destination and invalid padding.

The native test passed, including a byte comparison with the OpenSSL
ciphertext for the same key, IV and five-byte input. PKCS#8 tests exercise
the same two CBC operations through DER and PEM.

## STD-030 — Gzip dynamic encoding execution time

The public test covers the normal workspace with a short input. The first
dynamic fixture used 512 pseudorandom low nibbles, 1,024 heads and a
1,024-byte window. Its native round trip exceeded both 90 and 300 seconds
on the development machine. The reduced fixture uses the minimum candidate
length of 256 bytes, four symbols and a one-byte search window. The acceptance
conditions are a final dynamic block, a smaller member and byte-for-byte
recovery. The timeout remains a performance issue for the larger input.

The smaller round trip passed. See the gzip512 variant to reproduce the
longer run. The two budgets measure native execution after the build.

## STD-031 — Public file wrapper and path preparation

The [file candidate](reproducers/std-freeze/README.md) must translate the
platform error while installing the successful descriptor owner. A match
binding still owes its payload to the result. Ownership correctly rejects
retaining that binding as a field. Error absorption is deferred, and the
two error types differ.

Resolved in [std::io::File](../stdlib/src/io/file.crb). The platform helper
inspects only the failure code and returns its entire owned result.
`?.return` on that fresh call transfers the successful descriptor to the
constructor or constructs the public error. Applying it to a named result
still left a temporary obligation. Returning an extra aggregate error from
the helper also hit UnresolvedEscape. A scalar status suffices because the
platform APIs reserve negative codes for OS errors. The inner owner alone
closes the resource. See public_file and public_file_errors.

The separate file_path test covers rejection of empty text, copying a
relative path, and reusing the same storage for a shorter path. Only the
first valid length initializes the 32 KiB workspace. Each success writes
one trailing NUL and returns the usable prefix including it.

## STD-032 — Argon2id indexing and execution time

The old matrix uses 128 words per row. The new implementation indexes
one caller-owned sequence by block and word. Supplying a lane argument
and then computing another argument from the same lane caused Inactive.
Compute the start before calling seed_block. Keeping all the per-block
locals in fill led to IncompatiblePlacement on the loop. The argon-loop
variant preserves that combination. The installed version gives each
fill_block invocation its own scope.

The argon2id client builds through native linking. The first run exceeded
300 seconds at one pass, one lane and eight blocks. The client also checks
the short workspace error and clearing all 1,024 used words.

### STD-032 execution update

Running the identical linked argon2id executable again with a 1,200-second
limit completed in 637.4 seconds with exit 42. The full 16 bytes matched
the independently generated OpenSSL vector and the checked workspace was
zeroed. The runner now budgets 1,200 seconds for this case. This is a
functional pass with a serious performance limitation.

## STD-033 — X.509 parsing and resource identity

Returning a field directly from a local DER component made the name loop
fail with EscapingLocalTarget. Copy the scalar end offset before returning.
Passing newly parsed Properties to a retaining metadata constructor then
panicked in backend lowering at the saved resource root lookup. The
certificate-result variant reproduces the constructor. The installed parser
constructs definitive empty metadata once, validates extensions directly
in the rules field, then fills offsets and publishes the completed value.
The x509 native client passed. The compiler panic remains open.

## STD-034 — Repeated arithmetic results

The P-256 port initially constructed the temporary products in the
inversion loop. The point client failed planning at the backedge with
IncompatiblePlacement. The inverse-loop variant retains that form.
One invocation now owns each step's temporary sequences. Only the eight
assigned scalar limbs persist to the next step. The same separation
applies to the point multiplication loop. The limbs and point clients
passed. They do not execute a full signature or key agreement.

## STD-035 — Zero-capacity datagram receive

The macOS sockets client intermittently returned 7 when receiving a
one-byte packet with an empty destination. An iovec of length zero
did not reliably report MSG_TRUNC. Provide one byte of local storage for
the syscall and compare the returned count with the original capacity
in addition to the native truncation status. This never writes into an
empty range. The revised client sends both empty and one-byte datagrams
to a zero-capacity receive. It passed together with the connected stream
checks. See the zero-datagram variant. Windows follows the same capacity
rule with WSAEMSGSIZE but has only reached check.

## STD-036 — X.509 dependency on key storage

After adding the P-256 point implementation, importing the entire key
module into the X.509 package caused RegionCapacityRequired during memory
planning even for the framing test. Moving the client to the first file
reproduced the diagnostic. The same SPKI framing operation now lives in
the p256::spki module. The public P-256 entry forwards to it, and X.509
depends only on that operation. The x509, identity and extensions clients passed.
The original dependency is preserved as the certificate-capacity variant.
No global capacity override or change to compiler policy was made.

The first external PEM client read the private EncodedPoint.data field and
correctly failed with PrivateMember. As for an owned digest, expose len
and a scalar index operation. The producer keeps the sequence private.

## STD-037 — Region policy in multi-file private clients

The private finished, nonce and x509 packages failed at memory planning with
RegionCapacityRequired after imports brought in keys, SHA-256 or PEM storage.
A 4 KiB datastack default in main.crb and even a local block around the
entry call did not cover all allocation sites. The exact compiler cause is
open. See the [package reproducer](reproducers/std-freeze/README.md#multi-file-private-test-capacity).
Private tests of these three modules now use the same test entry and the
entire unchanged module in one file under that default. Finished and x509
returned 42. The public DER and PEM clients import the installed modules
normally. Single-file success does not resolve the package diagnostic.

## STD-038 — HTTP header iteration

Run the body-fail and body-escape variants with http_body. A loop with
local section counters failed reservation ordering. Propagating the result
of each step then failed with UnresolvedEscape. The private Section cursor
now owns its counters and termination flags for the entire loop. The
outer operation decodes the observed terminal state once. The http_body
and http_errors binaries exercised fragmented reads and malformed frames.

## STD-039 — Escape during X.509 construction

The cert-escape variant with cert_der caused UnresolvedEscape in from_der
when passing through the parsed aggregate and digest. The final Certificate
initializes its own fields from named scalars and the bounded original
point and fingerprint. The DER and PEM clients returned 42. A mismatched
input is rejected before output is touched. These framing tests establish
no certificate trust.

## STD-040 — Private key scratch lifetime and signing exits

Calling self.block() from PrivateEncoding.new() before the receiver was
complete failed ownership with InitializationInProgress. The caller now
runs initialize() on the completed empty workspace before writing bytes.
Both format clients passed. In the sign-fail variant, early returns while
the retry workspace was live caused the backend to report a conditional
finalization source without a covering executable binding. sign_digest
now owns the workspace across all retries and exits once. The sign client
linked and entered native execution. Linking alone cannot verify a signature.

## STD-041 — Linux test toolchain

The ARM64 Linux build using rust:1.94-bookworm stopped in Rust compilation
with E0658 on try_update. Use Rust 1.99 for the frozen compiler. The clock,
random, files, sockets and reactor clients all ran in both Linux architectures.
The x86_64 container ran under emulation on an ARM64 host. No compiler edits
or cross-target substitutions were required.

## STD-042 — An Ok payload cannot initialize an owned key field

The [cert_key client](reproducers/std-freeze/README.md#installing-a-public-key-from-a-variant-payload)
exercises the former X.509 PublicKey wrapper. Ownership reports ExistingObligation
at PublicKey::new(key) in the Ok arm of the import. Matching a payload creates
a temporary acquisition. The constructor requires a definitive key, as does
CORE-07. The old candidate remains a negative control. The installed wrapper
applies `?.return(...)` directly to a fresh SEC1 or DER import. Naming the
result first reintroduced ExistingObligation. PEM decoding checks caller
scratch and passes the decoded DER to that same importer. Both `cert_key`
and `cert_point` passed through native execution. See
[Stage 110](stages/110-stdlib-streams-and-keys.md).

## STD-043 — Time to execute portable P-256 vectors

Build and run `python3 stdlib/tests/run.py multiply_step` to exercise the
two bit transitions in isolation. On the development Mac under concurrent
test load the binary returned 42 in 31.06 seconds, measured after linking.
The complete scalar loop executes 256 transitions before conversion to
affine form. The scalar client linked in 56.25 seconds, then timed out
after 1,200 seconds of native execution. Signing and verification also do modular inversion. A full
signature cannot be certified from the nonce or two steps.

All four clients built and entered native execution. The signing, verification
and agreement runs were stopped after more than 15, 16 and 4 minutes
respectively while awaiting API decisions. None produced a verified result.

The runner labels the four full point-operation vectors as extended tests,
accepts them by name and has a separate native timeout override. A timeout
remains a failure. No compiler option, algorithm or validation was weakened
to reduce the measurement.

## STD-044 — Region policy for the HTTP limits client

Importing even the public HTTP constants with no datastack policy gave
RegionCapacityRequired in memory planning. The module includes byte-backed
framing fields. The http_limits entry now supplies the same 4 KiB default
used by the other HTTP clients. The binary checked all four values and
returned 42. The compiler has no special treatment for these imports.

## STD-045 — Scoped addresses and stream holders

The earlier address value could be copied as a scalar. Its source stayed
available and a second `addrof(value)` succeeded. The runtime binding now
has a target type, a temporary acquisition and a creator activation.
Both local spellings reject a second acquisition even when the first
address has never been used. A move keeps the original mask.

Four related failures appeared during integration.

- A fresh temporary accepted as a constructor argument had no position
  for restitution. Address-backed construction now checks the declared
  argument's origin before acquiring it.
- A whole-receiver relationship alone could lose the exact field carrying
  an external target when an input crossed a retained holder or nested
  handle. Saved constructor mappings and typed target projections preserve
  that binding. Dereference bodies must return the actual target on every
  exit. The whole receiver stays protected through nested acquisitions.
- Explicit dereference worked for a sequence while a forwarded push was
  rejected during lookup. Primitive method selection now runs at every
  receiver in the chain. The native regression appends a byte, reads the
  length, narrows a range and checks the restored sequence.
- The Unix and Windows socket wrappers assigned a second address when a
  buffer was nonempty. They now choose the first byte or the zero-length
  syscall's dummy byte before forming one immutable address. The local
  TCP/UDP client needs loopback access. Its sandboxed run returned 1 and
  the same client passed with loopback enabled.

See [Stage 108](stages/108-scoped-handles.md) for native and cross-target
coverage and the [stream client](../stdlib/tests/handle.crb) for cleanup.

## STD-046 — Buffered streams

- The old adapters held a temporary stream and temporary scratch buffer in
  fields. The new versions retain a caller-created handle and initialize
  their own byte window. The file test confirms that read-ahead advances
  the original cursor and dropping the adapter restores access.
- Returning a matched error as `Stream(error)` failed ownership validation
  with `EscapingLocalTarget`. Moving the matched result inside the arm
  conflicts with that acquisition. A deferred nested construction after
  the match also hit a backend saved-resource-root failure. The tested
  implementation wraps the whole result before matching. Both installed
  modules use the approved `Stream(Result::Err(error))` payload.
- An inline range passed into an awaited write failed memory planning with
  `IncompatiblePlacement`. Naming the pending range before the call
  preserves its storage through suspension. The native test checks the
  suffix after a short write, zero progress and retry.
- A [separate reproducer](reproducers/std-freeze/clients/buffered_local.crb) creating the stream and reader inside an async
  body reached `InconsistentEvidence("missing linked requirement ...")`
  during backend lowering. The tested local driver creates them in its
  calling scope. That form also exercises restitution on return from the
  future. The backend issue remains open under the compiler freeze.

See [Stage 109](stages/109-buffered-streams.md) for contracts and tests.

## STD-047 — Iteration over a scoped source

The old iterator kept a source reference. The installed iterator retains
a caller-created handle and restores its source at the final cursor.
Adapters own their callable and predecessor. Extracting items directly
from `next()` through `?` or `?.break` avoids a temporary match binding.
A scalar closure chain and a named-function chain over owned structs pass
native tests, including early exit, exhaustion and a retaining sink.

Two combinations still fail under the frozen compiler. The
[capture client](reproducers/std-freeze/clients/iter_capture.crb) closes
over a scalar offset. Installing its closure in the mapper field reports
CORE-07. The [struct closure client](reproducers/std-freeze/clients/iter_closure.crb)
reports a missing callable state interface at the map invocation. The
[owning client](../stdlib/tests/iter_owned.crb) uses declared functions
and passes. No capture is copied manually or exempted from validation.

## STD-048 — Member probing, backpressure and workspace cost

Matching the Gzip member and returning errors from inside a nested loop
scope failed memory planning with inconsistent reservation order. Returning
a local matched frame through a helper also hit UnresolvedEscape. The
installed probe keeps the frame local, passes the produced byte count
through an existing frame and returns the consumed length. Zero consumption
means more input is needed. The caller distinguishes a truncated final
member from a full input budget. The checksum regression verifies that
the failed member supplies no caller output and a reset permits reuse.

The [Zstandard stream test](../stdlib/tests/zstd_stream.crb) returned 42
on macOS arm64. The three-byte round trip took roughly ten minutes after
linking. Two one-second `sample` captures in the same process, about 157
and 482 seconds after launch, found `corbo_stack_release` at the top of
820/823 and 842/844 sampled stacks respectively. The first call chain
was initializing the 128 KiB decoder workspace. The second was in the
encoder's history initialization. These are sample counts, not a phase
timing breakdown.

[Release](../stdlib/native/runtime/src/memory.cpp#L365) traverses the
entire stack's view table to remove one slot's views. Releasing small
temporaries repeatedly while keeping many unrelated element views live
can dominate runtime. The frozen implementation remains unchanged. A
possible follow-up is to index view IDs by reservation and invalidate
only those IDs on release. Keep all existing stale-address, whole-slot,
pin, bounds and cursor checks. Rerun the same client with both complete
workspaces to measure any change. See [Stage 110](stages/110-stdlib-streams-and-keys.md).

## STD-049 — Dynamic disjoint ranges for issuer verification

The [reduced client](reproducers/std-freeze/clients/issuer_ranges.crb)
checks that the first interval ends before or at the second start. Passing
both dynamic intervals to one read-only operation still reports
`Unavailable` at the second argument. X.509 has exactly this shape when
the signed bytes and signature lie in the same certificate. A separate
end offset must also be evaluated before selecting a range if its expression
would reacquire the start while in use.

[Stage 111](stages/111-stdlib-records-and-verification.md) keeps both
operations in separate read scopes. The P-256 helper validates and decodes
the signature, ends its input acquisition and hashes the signed range.
The path walker compares names within the same chain using scalar byte
reads. The compiler limitation remains reproducible. The installed
cert_issuer, cert_chain, tls_path and key_errors clients verify negative
paths. Successful signature and trust-path execution remains open.

## STD-050 — Decoded signature results and storage placement

A first version of the range verifier tried to return both decoded
eight-limb scalars as Result<(Limbs,Limbs),Error>. A tuple binding with
direct question propagation stopped in parsing. Splitting those operations
as below reached a backend panic at lower/places.rs, saved resource root.

```corbo
let pair = signature_scalars(signature)?;
let (r,s) = pair;
```

The [installed verifier](../stdlib/src/crypto/p256/signature.crb)
uses the existing output convention for a decoder. Both scalar destinations
are initialized by the caller. The decoder writes them with word_copy only
after the complete DER pair passes validation. Failed decoding precedes
hashing. No input bytes are duplicated to evade an acquisition conflict.
The backend issue is deferred under the freeze.

## STD-051 — Hardware block layout and checked arithmetic

The AES-128 vector failed on arm64 with --cpu native. The first implementation
treated a Corbo sequence of u32 as packed native words. On this build
successive key columns began 16 bytes apart. Reading four adjacent bytes
per scalar at the observed stride restores both FIPS block vectors.
The input block itself is a contiguous byte sequence. The SHA-256 boundary
takes separate word addresses. Never assume a native array stride for
multi-byte Corbo values.

The first hardware GHASH test stopped with integer overflow. Left shifts
can discard bits in the field reduction, while Corbo checks for lost bits.
Mask the low coefficients before shifting and fold their carries separately.
The ghash, gcm and gcm256 vectors pass with the selected arm64 instructions
and the portable path. See [Stage 111](stages/111-stdlib-records-and-verification.md).

## STD-052 — Generic record streams and handshake boundaries

Stream read and write methods must be public to meet the requirements
of a different module. The first record_io test correctly failed with
PrivateMember. Calling writer.send_record<E,T> from a generic caller
failed with Unresolved in generic bodies even with typed kind and padding.
The shared record::send_record free function binds the stream as an
ordinary argument. close_notify uses the same send_sealed operation after
sealing an alert. The record_io and protected_io clients exercise split
progress, invalid counts, close notification, premature EOF and sticky
direction failure.

The test buffer cannot call a method on self while its constructor is in
progress. The client initializes the sequence after construction. In
receive_hello, propagating cursor.take with a bare question mark inside the
loop hit UnresolvedEscape. The stream boundary now maps the two possible
errors explicitly after each complete record. Reading compatibility records in a loop hit inconsistent
reservation order. The protocol already permits only one such record per
flight, so the reader consumes at most one before requiring protected data.

Repeated reservation order also failed when the sending loop held the
selected message range and when the hello loop held the parsed record.
send_fragment and take_hello_record now delimit one record per invocation.
The outer cursor sees only progress or a typed failure. The flight client
passes through native execution with split headers, a short destination,
type mismatch, repeated compatibility rejection and two coalesced messages.

## STD-053 — Public certificate fixture inputs

In [the shared fixture reader](../stdlib/tests/fixtures/x509/input.crb)
pushing the read parameter name directly into a byte sequence triggered
ExistingObligation. Sequence insertion retains its argument. A scalar
assignment creates the owned byte used by the path. Only the two public
certificates are stored. No signing keys are required for reproduction.

## STD-054 — Scoped stream inside two result variants

The original HTTP reader returns an optional message in a Result. On
1431ae0, instantiating the Ok arm with Option of a message containing a
Handle fails ownership validation with DanglingTarget. Even returning
Ok(None) failed in a request probe. The [minimal source](reproducers/std-freeze/clients/nested_handle.crb)
uses no stream, parsing or native code. Returning a message through a
single Result worked in a separate native probe. That alone would lose
the clean EOF distinction.

Resolved. Callable input registration demanded unconditional storage for
the target of a Handle present only under Some. The shared guarded-value
query now requires exactly one witness on the active path. An inactive
variant contributes no target. The package regression covers all three
outcomes, access while masked and escape rejection. Native HTTP factories
also required the independent placement fix in STD-056.

## STD-055 — HTTP acquisition and stream loop boundaries

The compiler rejected `partial self.line` for a returned byte range with
“partial source has no compatible active component”. Naming the actual
sequence field as `self.line` works. The storage contract covers that
field and the range limits the actual bytes. The negative clients
reject mutation and an undeclared escaping acquisition.

An unbounded delimiter search using the indexed byte as its loop condition
kept ownership analysis running for over a minute. The shared delimiter
walk now checks the length before each indexed read and terminates on
the selected byte. Two propagating transport reads in one line loop
hit ambiguous linked requirements during backend lowering. One receive
site plus a pending-CR flag covers both reads. Separate input and byte
storage also let the reader receive into a disjoint destination.

Mixing stream acquisition, propagation and field validation inside the
same loop produced UnresolvedEscape or inconsistent reservation order.
The reader collects a bounded section, then uses the shared in-memory
section validator. A fresh framing state checks trailers independently
of the original body. See [Stage 112](stages/112-http-streams.md).

## STD-056 — Nested result placement retained a retired parent slot

A message constructed before a fallible read may still be alive when the
call chooses None or Err. A tentative inline destination first used a
local parent. After the planner placed that parent inside the caller's
result, the child failed the new lifetime check but kept its old placement.
Backend destination lookup then failed at `saved resource root`.

The planner records the parent and its proven storage place for each
tentative inline placement. A changed destination invalidates that placement
before the next check. The original slot is again available for linked
placement. The memory regression
`nested_payload_rechecks_placement_when_its_parent_moves_into_result_storage`
checks the nested holder without relying on HTTP. The public HTTP tests
exercise the generated code. See [Stage 112](stages/112-http-streams.md).

## STD-057 — Forwarding enum arguments in the file wrapper

Passing FilePerm and SeekFrom through an extra helper reached backend
InconsistentEvidence for a path-dependent payload disposition without a
runtime witness. The installed methods match each enum where it enters
the API and pass scalar options onward. This resolves the std migration
issue. The more general compiler limitation remains deferred. The public
file tests exercise valid and invalid options and positioned I/O.
