# 92 — Definitive ownership of struct fields

[CORE-07](../../RULES_REVISION.md#core-07--propriété-définitive-des-champs-de-structure)
requires a struct to own every field definitively from its first initialization.
A temporary holder may acquire a field and must restore it. The field cannot
itself owe a value to an external owner.

```corbo
struct Item { new() {} }

struct Holder {
    value: Item;
    count: i64;

    new(item: retain Item, count: i64)
    #(return: item) {
        self.value = item;
        self.count = count;
    }
}

fn update(h: Holder) {
    {
        let selected := h.value;
        h.count = 1;
    }
    h.value = Item::new();
}
```

The constructor stores the retained item and copies the scalar. The annotation
allows the result to contain the input identity. Inside `update`, the temporary
holder suspends access to `h.value`. The disjoint count stays available. Ending
the inner scope restores the item before replacement.

## Shared state transitions

The normal [mutation driver](../../src/ownership/analysis/mutations.rs) and
the state-only checker use the same [field check](../../src/ownership/evolving/field_ownership.rs).
It uses resolved symbols, conditional positions, child presence guards and
existing stack predecessors. The nearest declared field in a destination path
identifies the containing field, including writes below it. A closure capture
can also use a Field component, so the component spelling alone is insufficient.

1. [Assignment](../../src/ownership/evolving/assignment.rs) resolves the effective
   destination, including acquired targets, then stages the prepared RHS mutation.
   For each reachable destination it checks the staged owner under the intersecting
   source guard. A scalar copy has independent storage. A scalar write to an
   initialized position keeps the existing owner.
2. The check uses `temporary_when` from finalization. Any outstanding predecessor
   on a reachable incoming position rejects installation. Traversal follows the
   same active children and result-resource memberships as return conformance.
   A tuple returned with `#(return: (a, b))` can carry both inputs without fixing
   their physical order. Neither obligation disappears on assignment.
3. Rejection precedes the prior occupant's cleanup. The primitive transaction
   rolls back staged transfers, bindings and temporary identities. The diagnostic
   identifies the field and source location. No successful ownership resource is
   published for an invalid body.
4. [Composition](../../src/ownership/evolving/composition.rs) applies the invariant
   when building actual structs. Partial acquisitions, independent tuple and
   variant results, and closure captures keep their ordinary contracts.
5. [Insertion](../../src/ownership/evolving/sequences.rs) checks items accepted
   by a sequence field. On [restitution](../../src/ownership/evolving/restoration.rs)
   into a field, check the holder's contents before restoring them. The root
   receipt is exactly the debt being settled. This catches an insertion through
   a temporary label without rejecting the temporary acquisition itself.

For example, `self.value := input` fails even if the field is empty.
If `identity(input)` returns a temporary acquisition of the item, storing
`self.value = identity(input)` also fails. An ordinary local may receive
that same result and later restore it.

## Callable and loop proofs

[Callable entry](../../src/ownership/evolving/callable.rs) still registers the
complete input schema. A struct argument may owe restitution as a whole.
Its stored fields cannot arrive with their own external predecessors. Other
eligible payloads remain parametric. A retained input with an unsettled
contained acquisition outside the result fails exit validation with
`UnsettledInput`, even when the helper only sees a sequence parameter.

Each caller records its direct invocations. Saved call bindings link them to
independent callee proofs, including all actual return witnesses. The contract
`a | b` permits three possibilities at the caller, including an independent
result. A particular callee may have only two exits. A flag that selects an
exit inside the callee does not narrow the public contract.

Loop closure compares the guarded carrier, storage region and member in both
the exact and relational equations. Live Boolean and enum-tag checks import
query-derived guards into the equation arena before conjunction. This preserves
the connection between a local flag and its current owner stack without
enumerating combinations or saving instruction snapshots.

## Verification boundary

```sh
cargo test --lib -- ownership::
cargo test --test evolving -- --skip physical_interference
```

The [primitive tests](../../src/ownership/evolving/assignment_tests.rs) cover
transaction rollback and mutually exclusive guards. The [publication tests](../../src/ownership/evolving/publication_tests.rs)
distinguish changed memberships with unchanged storage. The [source tests](../../src/ownership/constructor_tests.rs)
cover construction, replacement, scalar copies, temporary field access, nested
payloads, result memberships, and sequence restoration. The [integration suite](../../tests/evolving.rs)
also checks recursion, call proofs, loops and conservative caller access.

The library filter passed 684 tests (665 ownership tests and 19 AST ownership
tests). The second command passed all 26 ownership integration tests. The
mixed suite also contains `physical_interference_preserves_exclusive_return_constructions`.
An unfiltered run reached that separate planner assertion and found one
physical output where it expected two. The ownership proof retains the two
callee exits. The planner and its tests are unchanged.

## Backend fixtures

The [Stage 95 baseline](95-memory-planning.md#regression-boundary) identified
26 backend tests that stopped at `FieldRestitution`. The updated constructors
copy scalars or install definitive values. To exercise restitution, a temporary
label acquires an initialized field and returns it before its owner is cleaned.
The [wrapper test](../../tests/support/backend_sequences.rs) uses an enum
payload for the choice between a temporary input and a fresh item.

The [backend test helper](../../tests/backend.rs) adds a Corbo function that
writes one byte per observation. Tests check the exit code and the exact bytes
emitted by the executable. This makes an omitted, repeated or out-of-order
cleanup visible without giving a struct a temporary counter. For example, the
parent adds three to its leaf's initial value of one and emits four. The leaf
adds two during its own cleanup and emits six.

```sh
cargo test --lib core07
cargo test --test backend -- --test-threads=6
```

All five CORE-07 tests passed. The initial fixture migration passed 124 of 138 backend tests.
None of the 26 migrated tests failed with `FieldRestitution`. The final
cross-workspace fixture, which acquires a temporary from an owned sequence
cell, also passed separately. The ten unrelated baseline failures remain.
Four migrated tests exposed further failures. The
[cleanup changes](95-memory-planning.md#cleanup-at-a-storage-boundary)
address two of them.

| Test operation | Result after cleanup changes |
| --- | --- |
| Replace a leaf during parent cleanup | Fixed. The native trace changed from `[4, 9]` to `[1, 4, 9]`. The original leaf is cleaned before replacement and the new leaf after parent cleanup. |
| Forward an error through an explicit conversion | Ownership validation cannot link the conversion result to its original caller binding. |
| Propagate an error with `?` across different success types | Fixed. The native trace changed from `[42, 42, 43]` to `[41, 42]`. The caller sees the unmodified payload and cleanup runs once. |
| Return an enum containing either an input or a fresh value | Backend lowering lacks the saved runtime evidence to select restitution or destruction. |

[Stage 91](91-recursion-and-call-state.md) records the remaining limits on
dynamic composite indexing and return-path syntax. CORE-07 changes neither capacity configuration nor placement.
