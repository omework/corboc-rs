# Stored sequence items and source append frontend

## Scope and inputs

This implements the validated relationship: a sequence acquires an inserted item
under retain, initializes scalar cells by copying, and preserves composite
ownership trees and contained restitution obligations. It extends the shared ownership representation, engine and typed
source-call integration. Finite native execution is now covered in Stage 75. No grammar,
parser or AST shortcut is added.

The primitive consumes an existing PathState, resolved semantic types, stable
ownership identities and an insertion SelectionId. It does not resolve source
names, rerun earlier stages, allocate physical backing, move payload bytes or
commit memory pages. The language contract remains push(self, item: retain T).

## Representation

OwnershipTree::sequence_contents() exposes optional SequenceContents metadata:

```rust
pub struct SequenceContents {
    incoming_elements: Option<u64>,
    inserted: Vec<StoredElement>,
}

pub struct StoredElement {
    pub selection: SelectionId,
    pub component: Component,
}
```

Each component identifies an ordinary child OwnershipTree. That tree is the only
record of the inserted value's AddressId, bounds, read restrictions, possession,
children and exact restitution targets. The metadata stores no duplicate debt
table. It preserves insertion order and the preceding incoming extent, distinct
from the current initialized count. None means a runtime extent, not empty.

Known positions use Component::Index. Unknown positions use Component::Element
with the saved insertion instance. An element is stored containment, not a
temporary Selected projection: view pruning must not remove it. Dynamic element
acquisition uses the existing conservative collection guard. Two executions of
one source site need separate insertion identities; a selection cannot be reused
for another live inserted item.

The metadata belongs to the compiler mirror. The runtime descriptor remains its
existing backing binding and initialized length. No runtime ownership tree or new
programmer-visible address/reference type is introduced.

## Transition

Operation::AppendSequence validates an active writable complete sequence, matching
element type, non-derived growing bounds, count arithmetic and insertion identity.
It composes the existing retained Transfer, so partial or already temporary items
are rejected by the ordinary rules. Contained composite debts remain untouched.
Scalar initialization composes ordinary Copy and Finalize: the stored value gets
a fresh identity and the retained input ends after copying. This applies the
existing initialization rule without changing the argument's retain contract.

The operation attaches the initialized child tree, retargets its contained links,
removes the intermediate holder and records the new initialized count. Physical
byte bounds remain unresolved until checked layout/backing evidence is available;
an element count is not permission to access unused capacity. Move and Mutate
actions describe logical ownership effects, not relocation or byte construction.

Path state, identity projections and actions commit transactionally. A failure
does not consume the item, alter the sequence or leak identities. Temporary
sequence acquisition/restoration and definitive transfer carry the same contents
through existing owner stacks and scope-boundary processing. Ordinary liveness
checks reject an inserted debt surviving its destination. Canonical equality
includes prefix, insertion order, instance selectors and child mirrors.

## Finalization

For contents built entirely from tracked insertions starting empty, the common
finalizer visits each stored item once in reverse insertion order. Each child's
own possession decides destruction or restitution. A second generic whole-array
callback is omitted; it would double-finalize those children.

An unrepresented incoming prefix needs a separately instantiated finalization
range. That part is not implemented: whole-value finalization reports an explicit
implementation gap without publishing partial state. Temporary restoration
preserves the unknown prefix and its exact new insertions. Existing sequence
values without inserted-item metadata keep their prior parametric finalizer.

## Source integration

Ordinary call syntax supplies the existing grammar/CST/AST representation.
SequencePushMember in MemberTable and CallTable saves the receiver, semantic
sequence type and element type. The interface accepts one item of that type,
with a retained parameter and Unit result. It rejects detached use, wrong arity
and explicit method type arguments. Generic bodies save their concrete context.
Only actual Type::Sequence has this primitive; no std container name is recognized.

CallTable::is_primitive keeps this interface out of executable user-body discovery.
There is no synthetic function declaration or SymbolId. Typed ownership lowering
evaluates/acquires receiver then item in normal order, emits AppendSequence and
uses ordinary Finish to settle evaluation intermediates. FlowRunner allocates an
insertion instance and invokes the common engine; it does not inspect source
syntax, repeat type analysis or maintain an independent ownership validator.

The normal source tests cover generic typing and item contracts, rejection of
consumed-name reuse/read receivers/temporary item retain, returned containers,
nested obligations and exactly-once source-defined cleanup. Finite link-cell prefixes pass
the driver check through ownership, memory and constants.

## Finite-prefix boundary

Exact mirrors do not represent arbitrary runtime iteration counts. The common
worklist observes inserted-prefix growth for the same live sequence identity at
cyclic construction/call points and declines the missing finite contents proof.
This is a conservative implementation admission check, not an ownership violation
or acceptance of a fixed number of iterations. Fresh per-iteration sequences,
distinct finite helper calls and a statically terminating one-shot loop have
source regressions. General repeated insertion needs a parametric contents effect;
origins and obligations must never be erased to force convergence.

Incoming-prefix finalization remains subsequent work. Finite executable append
is now covered in [Stage 75](75-sequence-execution.md). [Stage 73](73-sequence-item-placement.md) now saves finite
composite insertion placements using stable retained reservations and scalar
copies using checked component destinations, including raw bytes. Native ABI 3 preserves original growth authority separately
from the empty initialized view; see [native growing bounds](72-native-growing-bounds.md).
Placement must cover all stored values' lifetimes
and preserve stable addresses. No relocation, hidden allocator, alternate pipeline
or native byte-writing shortcut is introduced.

Build and emit-cpp now consume saved finite insertion witnesses, including raw
bytes and retained composite cleanup. The driver regression runs the complete
source-to-native pipeline on [the reproducer](../reproducers/sequence-push.crb).
The approved len/capacity queries also execute through the same pipeline.
Pop extraction remains pending. The constant policy remains provisional and to
be challenged.

## Verification

The shared tests in
[sequences.rs](../../src/ownership/validation_tests/sequences.rs) cover independent
scalar initialization copies, nested obligations, multiple distinct restitution targets,
temporary and definitive sequence transfers, scope lifetime failure, exactly-once
finalization, dynamic masking and pruning, count overflow, read/partial/derived
rejection, duplicate insertion identity and transactional failure.

The supplementary integration test
stored_item_finalization_reuses_source_built_cleanup_effects_and_restitution in
[integration_tests.rs](../../src/ownership/integration_tests.rs) builds actual
type/constructor/cleanup contracts from source, then exercises the storage
primitive and common finalizer with those saved effects. It verifies one clean
invocation, mutation of the captured value and subsequent restitution. This
checks the ownership-stage contract, not source-to-binary push.

Run the focused tests with cargo test --lib ownership::validation_tests::sequences.
See STD-002 through STD-005 in [the issue ledger](../ISSUES.md) for the causes, fixes
and deliberately unsupported integration boundaries.

Historical stored-item ownership validation: the full suite passed 1,148 library, 106 backend, 21 package,
3 native-runtime and 2 documentation tests: 1,280 total. The package source
reproducer also passed a focused follow-up run after extracting it into its
documented file. Native regressions ran on macOS ARM64; no new native append
execution or other-platform support is claimed. Formatting, changed local
documentation links and git diff --check pass.
