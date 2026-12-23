# 91 — Recursive proofs and ownership state after a call

The entry point is [OwnershipAnalyzer::resolve](../../src/ownership/analysis/mutations.rs).
It consumes the prepared callable graph and input shapes. It publishes only
after local validation, call binding, return conformance, recursive closure
and finalizer discharge have succeeded. These checks use the same evolving
state and guarded resource records as [Stage 90](90-normal-mutation-cutover.md).

## When a call can return

Consider this cycle.

```corbo
fn left(value:i64) {
    if value < 42 {
        value += 1;
        right(value);
    }
}

fn right(value:i64) {
    if value < 42 {
        value += 1;
        left(value);
    }
}
```

At the first visit to a recursive edge the caller still checks arguments,
acquisitions and effects up to the call. Initially that edge supplies no
returning state. The local exit that skips the call can already supply a
return witness. The next round can use this witness to continue after the
call. The runtime can execute any number of iterations.

1. Main-first levels collect each concrete body and each invocation separately.
   Ordinary callers use the declared signature. Calls between recursive bodies
   begin with an explicit `ContractBottom` assumption.
2. [The cycle solver](../../src/ownership/analysis/mutations/cycles.rs) freezes
   one generation of models. Each cyclic body runs its own prepared mutations
   against that generation. A call never enters its callee's graph. Each
   validation has its own identity namespace.
3. [Continuation binding](../../src/ownership/evolving/continuation.rs) imports
   the union of reachable exits. It jointly binds Boolean values, tag predicates
   and input dispositions to the actual arguments before their contents change.
   The shared `bind_when` equation imposes equality only under the operand's
   presence guard. Existential projection removes invocation-local predicates.
   This computes possible continuation. The declared return sources still
   determine what the caller may use. A known flag cannot narrow `a | b`.
4. The existing `ContractEquations` compare both generations in both directions
   over guarded return fields, predecessor relationships and prefix requirements.
   The certificate must refer to the successful local proof, original program
   and prior models actually applied. Exhausting the convergence budget fails
   validation. A stable cycle with no exit keeps its prefix obligations.
5. If a previously continuing call targets a body proved to have no exits, its
   caller is checked again with that dependency settled. This can propagate
   through wrappers. Rechecking an affected cycle starts a fresh induction.
   The set of established nonreturning bodies must grow on each such refinement.
   Unaffected ordinary callers stay outside the recursion rounds.

A terminated branch closes the compiler's proof context. It produces no
result, runtime exit, destruction, release or restitution. The call binding
retains its input and callee evidence. A caller finds the callee's loop and
induction evidence by following that binding. Body validation counts include
all actual local runs.

## What survives a mutable call

A value predicate answers a question about current contents. The conditional
owner stack answers who can use a storage region and who gets it back.
[Signature application](../../src/ownership/evolving/signature_effects.rs)
freezes the input predicates for the receipt before it changes current ones.

| Resource | Effect on the continuing guard |
| --- | --- |
| Read parameter | Preserve its tag and extent. The general opaque Boolean effect still applies across calls. |
| Mutable aggregate, closure or future | Follow the stored components in its saved shape. Keep owner stacks, capture obligations and bounds. Check pending receiver identities before accepting a possible component replacement. |
| Enum | Reopen the declared alternatives under the changed guard. A payload exists only on its selected tag. A newly possible payload receives a logical component identity under the same parent. |
| Sequence | Forget unpromised counts. Keep tracked insertion identities, active children and their guarded predecessor links. Preserve narrowed bounds and growth authority. |

First partition removes speculative payload positions on the guards where
they never existed. Encountering a real predecessor there fails validation.
A later tag change can remove a real field path. In that case the shared
membership primitive retains outstanding acquisitions on the containing
value, with the original storage and predecessor, until settlement. Losing
a field name cannot grant access to a masked input. A logically replaced
component is distinct from a physical allocation. The planner still needs
the callee's actual storage witnesses.

## Sequence cleanup and repetition

The finalizer settles tracked children in reverse insertion order. Any remaining
unknown extent requires the element finalizer contract. Cleanup writes propagate
through children, sequence elements and indirect cleanup calls using saved access
equations. Every child, element and cleanup dependency must exist before publication.
At emission a covering typed sequence callback visits the actual live cells
once. Guard coverage is required before combining callback work.

The guarded requirement solver carries insertion effects through the same
formal-to-actual parameter bindings as writes. It checks persistence across
the saved loop edge. Repeated growth of the same surviving storage still
requires a finite contents proof. Fresh storage per iteration is independent.

### Default sequence initialization at a call

The global `datastack.region_size` and nearest local `stack_region.max_size`
configure the backing space. A default sequence starts with zero initialized
items in either region. Reading index 0 before the first push is out of bounds.

During [ownership preparation](../../src/ownership/analysis.rs), an empty
parameterless `new() {}` with direct sequence fields and no return annotation
uses the same saved construction mapping as compiler-generated variants.
[Signature application](../../src/ownership/evolving_flow/signatures.rs) applies
the mapping through the ordinary initialization primitives. Each direct field
receives its own zero count. The constructor still gets its own local proof.
No call site walks the constructor body or computes a physical region size.

Two pushes into an empty sequence establish distinct children at indices 0
and 1. Each can be acquired independently. Both must be restituted before a
whole-sequence acquisition. A constructor with user instructions may already
have appended items. Its result keeps the ordinary unknown extent, as do
factory results without an extent guarantee.

## Verification and limits

- `cargo test --test evolving -- recurs nonreturn` checks direct and indirect
  recursion, nonreturning prefixes, preserved payload obligations and definitive struct fields,
  and the identity of the checked models.
- `cargo test --lib -- recurs nonreturn guarded_signature_refresh only_mutable_inputs repeated_payload_changes changing_a_nested_tag stored_capture_stays source_push stored_item_finalization incoming_non_scalar_prefix`
  exercises the kernel and normal source pipeline, including rejection with no
  partial publication.
- `cargo test --test backend -- mutual_recursion_restitutes unknown_prefix_and_local_insertion recursive_sequence_callbacks stored_general_and_recursive generic_multi_payload_and_borrowed_enum_arguments generic_callable_alias_uses_each_saved_concrete_specialization`
  builds and runs native programs. The sequence test counts observable cleanup
  calls for one constructor insertion and one caller insertion.

At this checkpoint the three commands above passed 8, 55 and 6 tests
respectively. The full `cargo test --lib` run passed 1,607 tests and failed
23. Of the 657 ownership tests, 655 passed. The two remaining ownership
failures are in `sequence_element_range_overlap_is_rejected_without_publishing_ownership`
and `sequence_scalar_reads_and_disjoint_element_ranges_keep_partial_availability`.
The other failures are in 20 memory tests and one backend test.

The two ownership regressions above were subsequently fixed in OWN-084.
The [source tests](../../src/ownership/integration_tests.rs) also exercise a
local capacity override, independent fields, an index at the initialized end
and a constructor that inserts an item. Exact composite selection after a
genuinely unknown prefix remains unresolved. The ownership check for
replacing a nested enum field passes. Executable lowering of that replacement
and of an item appended inside a helper still needs linked storage witnesses.
An indexed return such as `return data[0];` cannot be advertised as an
independent result. Index paths in return annotations are still undecided.
This change leaves the field-placement question open.
