# Finite sequence execution and read queries

## Pipeline contract

Ordinary calls and index expressions retain their grammar, CST and AST nodes.
MemberTable and CallTable save the primitive interfaces of actual semantic `[T]`
types; detached primitive methods, wrong arity and method type arguments reject.
Member resolution, body discovery and contextual typing consume the same primitive
predicate, including imported modules. No Vector/String spelling selects code.

The approved queries are `len(self: read) usize` (initialized item count) and
`capacity(self: read) usize` (authorized capacity in items). Typed lowering uses
ordinary read acquisition, SequenceQuery and Finish. The result is a fresh scalar.
A partially unavailable whole sequence cannot acquire a metadata-only privilege.
Original bindings report their growth grant; a derived range reports only its
narrowed extent, including zero for an empty range.

Memory planning publishes SequenceCellLayout in LayoutTable, keyed by concrete
element TypeId. The record contains stride/alignment and optional link/inline
FieldLayout. It is built after finite value layouts, so a sequence descriptor
does not turn a finite recursive container into an infinite stored-field layout.
Placement, coverage, finalization and executable lowering read this saved ABI;
none recomputes it. Raw u8 cells contain bytes, without a link/disposition word.

## Saved receivers and selected cells

CaptureRegion saves the evaluated owner position **and the selected value's
AddressId** before evaluating the index operand. Replacing an intermediate field
cannot redirect selection merely because the root owner and path still match.
SequenceIndex saves the evaluated coordinate and the normal checked selection.

Executable IR reserves activation-local reference slots for the captured receiver
and resolved selected cell. Async slots belong to their persistent frame. The
index is evaluated once, checked against initialized length, and resolved using
the saved stride/alignment and existing bounded backing. Later uses of a selected
place read this frozen binding, even if its source index variable changes. A
recursive invocation sharing the same NodeId does not share the binding: local
selection provenance must match the saved local production witness.

A known coordinate is checked statically when its extent is known. A dynamic
coordinate uses the checked runtime operation, even when an abstract path has
an empty extent: a surrounding runtime guard may skip that operation. Executing
an invalid index fails fatally before accessing payload. The analysis does not
pretend to prove scalar comparisons such as `i < data.len()`.

## Append execution

Backend lowering consumes SequenceInsertion witnesses, their source coordinate,
copy flag, cell ABI and ordinary reservation plans. It rejects missing or
inconsistent saved evidence. PreparedComponent denotes the bounded scalar
initialization destination supplied by this operation; it is not an allocator.

The emitted operation:

1. Reads the current descriptor and obtains a checked prepared cell through the
   existing native position growth contract. Capacity/overflow/alignment failure
   precedes cell or payload writes.
2. For a scalar, initializes the fresh stored identity by the saved scalar copy:
   raw bytes at offset zero, other scalars at the saved inline offset. For a
   composite, binds its original stable reservation without moving its payload.
3. Publishes the cell link when applicable, then the new initialized count and
   bounds through the existing prepare/commit protocol.
4. Saves the actual stored binding for subsequent uses and common finalization.

The retained input's ending and the stored child's later finalization remain
separate saved semantic operations. Composite cleanup runs once and preserves
contained temporary obligations. Caller/attached reservations keep returned
containers' linked items alive at their original addresses. No aggregate memcpy,
hidden per-item heap allocation or address change implements insertion.

Reservation and binding resolution do not commit payload pages. Checked accesses
commit their actual span. Queries read metadata and do not touch unused capacity;
derived bindings never recover growth authority from an enclosing reservation.

## Projection lifetime and shared restitution

Read restitution removes only newly introduced free metadata views, preserving
predecessor selections used by an enclosing expression. A free view requires all
its descendants to be available, definitive and untransferred. An empty interval
can still have a live restitution target despite masking no bytes.

Restoring an owner also rebases outgoing restitution targets through the existing
boundary primitive, including empty descendants. Re-read the holder mirror after
rebasing before replacing its predecessor; contained links may have changed.

FinishProjection ends a temporary scalar lvalue receipt **after** RHS and target
intermediates finish. It removes only free Selected metadata, preserves enclosing
predecessor receipts, and never removes stored Index/Element children. This lets
ordinary scalar write loops converge without accumulating completed views.
Writes invalidate cached boolean facts for any possibly overlapping sequence
sibling, using the common region checker; unrelated scalar facts remain valid.

These are shared metadata/transition operations, not a byte-comparison or loop
ownership validator. They add no source reference or scalar argument copy rule.
A borrowed scalar returned from a local array still cannot outlive that array;
an explicit scalar assignment in the caller creates the independent copy.

## Supported boundary and verification

Finite tracked insertions, scalar indexing/read/write loops, distinguishable
byte-range acquisitions and known stored-composite selection execute through the
normal driver. General repeated insertion, incoming-prefix finalization,
conditional composite identity, generic ranges and uncertain competing runtime
regions remain explicit unsupported boundaries (Stages 71 and 74). Dynamic
composite indexing rejects even for an unrepresented incoming prefix; it cannot
substitute a debt-free placeholder for an unknown stored item. Pop is not approved.

[Backend source regressions](../../tests/support/backend_sequences.rs) cover raw
bytes, padded scalar cells, helpers, frozen indices, disjoint ranges, stable
composite addresses/cleanup/restitution, recursion and overlapping boolean facts.
Isolated native failures cover dynamic indices into original/derived empty
storage, out-of-length access and a first cell larger than its region.
[Primitive tests](../../src/ownership/validation_tests/regions.rs) cover read
projection pruning, predecessor receipts and empty-target rebasing.
[Ownership integration](../../src/ownership/integration_tests.rs) checks query
contracts, saved typing/read effects and transactional receiver-replacement
rejection. [Driver tests](../../tests/packages.rs) check/emit/build/run finite
append/index programs and the actual migrated std byte-comparison source,
including empty data, mismatches and narrowed capacity.

Hex migration is not complete. Its combined client exposes replay growth, and its
isolated decoder exposes repeated-result placement; both reproducers and status
belong to [the issue ledger](../ISSUES.md). No source/native completion is claimed
for that module. The constant policy remains **provisional and to be challenged**.

Validation for this batch: the broad cargo run passed 1,174 library, 115 backend,
24 package, 3 runtime and 2 documentation tests (1,318), excluding the blocked
full hex client. The newly added isolated hex boundary regression passed
separately, bringing active passing coverage to 1,319; the full hex expectation
is explicitly ignored with STD-012/MEM-006. The 10 sequence-placement tests also
passed after strengthening saved-cell publication assertions. Native execution
was on macOS ARM64. Scoped Rust formatting, changed local documentation links
and git diff --check pass. No other-platform execution is claimed.
