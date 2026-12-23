# 95 — Physical lifetimes and storage across calls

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

The [metadata pass](../../src/memory/ownership_metadata.rs) checks the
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

## Verification

```sh
cargo test --lib -- memory:: ast::memory:: core07
cargo test --test evolving -- physical_interference one_declared_result
cargo test --test backend -- inserted_items_outlive appended_composites finite_scalar_cells question_failure_payloads composite_parameters_methods return_source_alternatives scalar_arithmetic_calls generated_await async_return_choices conditional_result_cleanup
```

The [lifetime oracle](../../src/memory/planner/lifetime_query_tests.rs)
compares both traversal directions with exhaustive guarded observations.
[Enum tests](../../src/memory/coverage_tests.rs) check conditional payloads
separately from unconditional coverage. The numeric tests check both direct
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

These failures remain open for the ownership and fixture work. The memory
planner requires successful ownership validation and never supplies a
missing origin, state interface or region proof.
