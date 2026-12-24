# 95 — Physical lifetimes and storage across calls

[Stage 96](96-flow-memory-state.md) supersedes the separate preparation
and lifetime projection steps. [Stage 99](99-independent-memory-flow.md)
replaces the historical ownership input described here with execution flow,
state and mutations. Executable operands are now prepared in the backend.

[Stage 94](94-memory-flow-planning.md) describes the scope schedule and
delayed reclamation. This stage connects the plan to the saved local
ownership proofs. The driver still calls `MemoryPlanner::plan` once after
ownership succeeds. The planner publishes layouts, addresses, lifetimes and
the executable schedule together. On failure it publishes none of them.

## 1. Build the lifetime table once

[Observations](../../src/memory/planner/observations.rs) indexes the saved
points of each concrete body. Repeated mentions of an observation use one
physical ID. Different observations with identical contents keep their own
IDs. The planner includes the endpoints needed for unwind and cancellation.

1. Stream the changed position keys from the immutable ownership columns.
   A known end removes a key. Conditional positions remain candidates.
2. At each requested point, check the owning activation, query the guarded
   column and intersect it with reachability. A parent link requires the
   child and parent guards to hold together. Two individually possible
   addresses alone never establish containment.
3. Include capture pins and the holds of active call frames. Record live
   addresses, parent links and scope membership in `PhysicalLifetimes`.
   Append the keys that changed since the preceding indexed point. Discard
   the working sets after projection. The preliminary descriptor index reads
   only indexed children and their parents.
4. For an edge from P to Q, collect changed addresses between the two
   coordinates in either direction. A change on a different path may add a
   candidate. Only the actual endpoints can establish a release or new link.
   The same rule works for back edges and branches that skip observations.

[ScopeStack](../../src/memory/planner/scope.rs) looks up each affected
reservation by address and includes reservations created on this step.
The creation index covers a value constructed and ended within one operation.
A release requires that the reservation was live or created here and that
**all** its members are dead at the destination. Reset also checks the
reservations charged to each exiting activation. A dead interior slot waits
for a dead suffix. Suspension preserves its scope.

Presence can rule out interference. When both values may exist, the planner
still asks the original guarded coexistence query. It preserves activation
identity, pins, alignment, capacity, forbidden tails and cleanup order.
Finalization policy can read a nonphysical context without turning it into
a runtime cursor event.

## 2. Connect result components to their original storage

Consider an input acquired temporarily through a variant.

```corbo
enum Maybe { Some(Item), #(?) None }

fn get(value: Item) Maybe
#(return: value) {
    return Maybe::Some(value);
}

fn extract(value: Item) Item
#(return: value) {
    let result = get(value)?.return(Item::new());
    return result;
}
```

On success the wrapper can end before the returned item. Its payload
denotes the caller's existing input. The alternative construction has
separate result storage. Both exit witnesses remain in the plan.

[Component binding](../../src/memory/planner/bindings.rs) uses the resolved
call's output paths, logical components and actual input storage. A static
substitution requires agreement on one typed address. A membership without
a path, competing origins, constants and missing alternatives cannot justify
that substitution. Dynamic component links retain runtime selection. Cyclic
substitutions fail planning.

Only a definitively retained input root can propose a new inline destination
in a constructed parent. The ordinary placement pass checks the layout,
interference, activation and earliest construction before accepting it.
If accepted, the containing reservation can start before its constructor.
A temporary input keeps its original location. Bindings follow final
placement changes, including linked fallback. There is no payload relocation.

The [metadata pass](../../src/backend/ownership_metadata.rs) checks the
written path before invalidating an ancestor's disposition. An unchanged
ancestor requires equivalent guarded modes in both directions. A successful
return from a closed activation with no incoming owners can settle a local
temporary into a definitive result. The saved definitive predecessor and
empty birth path justify this for the returned root only. Input-dependent
and component dispositions keep their runtime evidence.

## 3. Supply storage through a chain of helpers

```corbo
fn append(items: [Item]) {
    items.push(Item::new());
}

fn forward(store: Store) {
    append(store.items);
}
```

`append` owns the insertion instruction. Its actual element must survive
the call. [Requirement linking](../../src/memory/planner/owned.rs) follows
the formal input to the holder. A local holder supplies the reservation.
An external holder forwards the requirement through its physical input,
result or frame. Each projected step records the parent place, concrete
parent type and component. This keeps private body identities out of the
outer address space.

Calling `forward` twice on one store supplies two distinct slots. Each
uses the outer invocation followed by the inner invocation as its path.
The sequence computes the next cell from its initialized extent when the
call runs. The compiler retains the callee's insertion witness and both
caller bindings. Scalar copies use the existing cell-copy operation.
CORE-07 requires every stored struct field to be definitively owned.
Temporarily acquiring an element and restoring it remains valid.

An ambiguous input or an escaping replacement on a repeated call without
a finite placement proof fails before publication. A loop that repeatedly
appends surviving composite items can already fail at ownership's finite
contents check. The planner cannot supply missing ownership evidence.

## 4. Keep every deferred result slot

A single logical await result can have multiple co-live physical candidates.
[DeferredResult](../../src/memory/mod.rs) keeps caller identities in
`outputs` and maps each fresh producer witness to its supplied place in
`supplied_returns`. The latter exists even before the first poll. A result
acquired from an input keeps the input binding. A unit completion needs no
payload reservation.

A factory forwarding a future preserves the original producer invocation
through its linked reservation. The plan checks every result and attached
slot after the requirements converge. The numeric forwarding operation
checks the corresponding bounded addresses before publishing any bindings.
An unresolved capture, unrelated selection or overlap leaves the target
unchanged. For a selected capture the physical candidate proves containment
in its frame. The descriptor component still identifies its attachment.
No forwarding operation commits pages.

## Cleanup at a storage boundary

The compiler distinguishes the position that is ending from the holder
used to reach it. Two operations make this distinction observable.

### Replacement

When `self.leaf = Leaf::new(9)` replaces an initialized field, the old leaf
ends before the new binding is installed. A method, including `clean`, holds
`self` temporarily. Testing the whole receiver's definitive flag would skip
the old leaf's cleanup.

[Callback lowering](../../src/backend/lower/callbacks.rs) reads the target of
the saved assignment or replacement. For an acquired target it uses the
selected predecessor and keeps the receipt comparison. The
[runtime disposition](../../src/backend/lower/ownership.rs) checks the retiring
position and every component below it on the path to the callback. The full
place still supplies the enum tag guards. An unrelated callback or ordinary
scope exit retains the checks from the slot root.

### Extraction

The [unpack primitive](../../src/ownership/evolving/unpack.rs) cleans the
wrapper, transfers selected children and ends the remaining contents.
A typed whole-value finalizer walks the contents visible before the
instruction. Calling it for a dismantled wrapper would finalize the children
that are about to survive in new bindings.

[Callback preparation](../../src/backend/ownership_metadata.rs) checks the
saved source positions of moves in the same step. If a move leaves a strict
descendant of the ending position under a compatible guard, preparation
keeps the individual cleanup actions for that wrapper and its remaining
contents. Containment uses the scope, owner, address and component path.
An intact result can still use its whole-value finalizer. This applies to
tuple extraction and enum payload propagation through the same proof.

## Verification

```sh
cargo test --lib -- memory:: ast::memory:: core07
cargo test --lib -- only_intact_call_results replacement_cleanup_checks
cargo test --test backend -- cleanup_can_replace temporary_receiver_replaces unpacked_call_result question_propagation_changes
cargo test --test evolving -- physical_interference one_declared_result
cargo test --test backend -- inserted_items_outlive appended_composites finite_scalar_cells question_failure_payloads composite_parameters_methods return_source_alternatives scalar_arithmetic_calls generated_await async_return_choices conditional_result_cleanup
```

The [lifetime oracle](../../src/memory/planner/lifetime_query_tests.rs)
compares both traversal directions with exhaustive guarded observations.
[Enum tests](../../src/memory/binding_tests.rs) check that guarded payloads
require the corresponding active variant. The numeric tests check both direct
and factory-supplied slots, including rejected capture selections. The
[native sequence tests](../../tests/support/backend_sequences.rs) observe
stable addresses, restored element updates and exactly-once cleanup.
The trace `AXX` records the caller observing two live items before their
two cleanup callbacks.

See [measurement 99](../measurements/99-memory-planning.md) for the full hex
build and the distinction between stage and end-to-end timings.

## Regression boundary

The combined memory, AST memory and CORE-07 filter passed all 176 tests.
The ownership filter passed all 684 tests. These filters overlap. Both
physical interference and declared result integration tests passed.

The full backend run passed 100 of 136 tests. The two subsequent native tests
`retained_constructor_input_stays_in_the_original_slot` and
`replacing_a_nested_tag_through_an_input_preserves_the_new_payload` also
passed with the full source parser. The 36 failures were already present in
the previous backend comparison. Each fails before a memory plan is requested.

| Ownership diagnostic | Tests |
| --- | ---: |
| External restitution in a struct field, rejected under CORE-07 | 26 |
| Constant origin missing in a signature-only result | 2 |
| Callable missing its declared state interface | 2 |
| Returned input missing its region binding | 2 |
| Invalid assignment place | 1 |
| Missing restitution origin | 1 |
| Read-only violation | 1 |
| Return relationship violation | 1 |

The [CORE-07 fixture migration](92-definitive-fields.md#backend-fixtures)
removed the 26 field rejections and exposed four later failures. The two
native cleanup failures now pass. The replacement and propagation examples
produced the same traces in debug CLI builds and optimized native tests.
The [additional native tests](../../tests/support/backend_composites.rs)
verify replacement through a temporary method receiver and separate
destruction of unpacked tuple children.

The backend rerun passed 128 of 140 tests. Eleven failures stop at ownership
validation, including the missing caller binding for explicit error mapping.
One stops at backend lowering because a returned enum lacks a runtime
witness for its payload's ownership. No previously passing test failed.
The related library filter passed all 81 tests, including the link from
the caller's typed finalizer to the cleanup body's replacement reservation.

## Forwarded components and return evidence

Consider a constructor that receives two retained values of the same type
and installs them in reverse order. A forwarding method returns the
constructor's result. The caller needs a destination for each original
value before either is constructed.

1. The [output binder](../../src/ownership/call_proof_binding/outputs.rs)
   saves the holder position when it visits a guarded resource membership.
   A result created inside the forwarding body can have no matching caller
   input. Its projection then names the enclosing result's actual binding
   under the same return event and covering holder guard. The empty relative
   path records membership only. The member keeps its separate storage ID
   and construction witness.
2. [Component placement](../../src/memory/planner/bindings.rs) follows the
   saved invocation and component path through each forwarding body. It
   checks the logical slot identity, the nested formal input and its actual
   storage against the forwarding body's entry origins. Every applicable
   witness must agree. Cycles, missing identities and conflicting choices
   yield no static source. The existing placement checks still decide
   whether a retained root can use the destination.
3. [Runtime metadata](../../src/backend/ownership_metadata.rs) uses covered
   retain actions to determine whether a disposition update is needed.
   For a conditional update it compares the original address-tagged modes
   to find the runtime witness, preserving the selected producer. An enum
   payload can therefore return a temporary input or a definitive local.
   The native trace checks that the latter is cleaned once and the former
   is restored before the caller reads it.
4. A constant exit has no owned position. If the result includes a constant
   alternative, the closed-scope rule cannot force a definitive flag from
   the owned alternatives alone. A forwarded static text descriptor keeps
   its read disposition after child completion and frame release.

The native tests `forwarded_retained_components_keep_distinct_source_addresses`
and `explicit_error_mapping_preserves_nested_restitution_and_cleanup` check
actual addresses and cleanup. The enum and async tests check both payload
choices and program-lifetime text after executor shutdown. The complete
suite runs with `cargo test --test backend -- --test-threads=6`.

### Verification after the binding fixes

| Command | Passed | Failed |
| --- | ---: | ---: |
| `cargo test --lib -- ownership:: memory:: backend:: --test-threads=4` | 873 | 0 |
| `cargo test --test evolving -- physical_interference one_declared_result recursive_contracts_publish recursive_payload_modes simple_state_functions_transport_existing simple_state_functions_preserve_constant --test-threads=2` | 6 | 0 |
| `cargo test --test backend -- --test-threads=6` | 139 | 2 |

The full backend run took 300.07 seconds with zero ignored or filtered
tests. All 128 previously passing tests passed again. Ten prior failures and
the new reversed-field address test passed. The scalar optimization fixture
now copies the read result before returning it. The library suite checks
that the direct escape still fails.

The two failures at that checkpoint were resolved by
[partial return contracts](83-return-annotations.md). The recursive selector
declares `partial data`. The writable variant selector declares `partial self`.
Storage planning uses the saved selected item or active payload at each call,
including inserted items whose original address predates their containment.

Both tests remain enabled and execute their original native assertions.

### Verification after partial-source integration

The final rerun included both previously blocked fixtures and three new
native tests for keyed functions, direct indexing and method receivers.
Each suite ran without filters or ignored tests.

| Command | Passed | Failed | Elapsed |
| --- | ---: | ---: | ---: |
| `cargo test --lib -- --test-threads=5` | 1,672 | 0 | 168.11 s |
| `cargo test --test evolving -- --test-threads=2` | 27 | 0 | 43.59 s |
| `cargo test --test backend -- --test-threads=6` | 144 | 0 | 338.63 s |

These are test suite durations. The runs overlapped and do not measure
the cost of compiling a single Corbo program.
