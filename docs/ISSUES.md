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

**Status: awaiting API validation, then implementation.**

[T] has its descriptor/region plans and finalization; source length/capacity,
element initialization/growth and ordinary indexing are needed for Vector/String,
text parsing, encodings and I/O buffers. The proposed len/capacity/push/pop/index
interface has not been approved. Collection algorithms must remain visible in std
and use the shared ownership/bounded storage primitives. No container stub or
compiler type-name implementation is installed to bypass this dependency.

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
