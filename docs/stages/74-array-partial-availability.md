# Array partial availability

## Pipeline and boundary

The existing index AST and assignment-place projections remain unchanged. Type
analysis recognizes `[T][i]` as an element of T and saves IndexTyping with no
nominal protocol method; nominal objects still use their resolved index method.
Index arguments keep the existing usize contract. No reference, copy trait,
source qualifier or new syntax is introduced.

Ownership lowering captures the receiver before evaluating the index, then emits
SequenceIndex with the evaluated index operand, saved numeric literal coordinate
when available, and concrete element shape. Receiver capture includes its owner,
the selected value AddressId and structural path; reassigning an intermediate
field or receiver during evaluation cannot
silently redirect selection. The index is evaluated once. Later passes consume
the saved flow instructions, selections and successful ownership proof.

Scalar and known stored-composite selection now execute through saved bounded
cells. The driver tests check, emit, build and run finite append/index programs.
[Stage 75](75-sequence-execution.md) describes frozen executable bindings, dynamic
bounds checks and projection lifetime. Unreachable functions still undergo
ordinary source validation, regardless of executable reachability.

Builtin interval selection remains the existing `[u8]` API. This change does not
invent a generic `[T].range` implementation or alter ordinary nominal range calls.

## Shared regions

OwnershipIdentities stores immutable SelectionRegion facts:

```rust
pub enum SelectionRegion {
    Element(Option<u64>),
    Bytes(Option<ByteRange>),
}
```

A missing coordinate is a captured runtime value, not evidence that two selection
events are disjoint. Recording conflicting coordinates for an existing selection
fails transactionally. Identity checkpoints include these facts.

SelectElement resolves metadata of an initialized active sequence, including a
partially available one. A known stored Index child is reused with its AddressId,
actual fields, contained obligations and finalization behavior. Otherwise the
existing saved Selected projection designates the element. Known projected
indices reuse their existing path while that projection remains live.

The shared overlap checker is called by selection and ordinary path resolution.
Access, Copy, writes, assignments, Transfer and scope settlement retain the
existing transition machinery. Known element indices compare by equality; byte
intervals compare half-open spans; an index into `[u8]` compares with byte spans
at stride one. Empty intervals mask no bytes but retain their live target.

```corbo
fn inspect(data: [u8]) {
    let copied = data[0];       // Independent scalar; source remains available.
    let first := data[0];      // Holds only element 0.
    let middle := data[1..3];   // Disjoint interval.
    let last = data[3];        // Independent scalar copy.
    // data[2] is unavailable; acquiring all of data also fails here.
}
```

A transferred child makes its parent Partial, without an extra direct mask on the
whole parent. Whole access still rejects Partial; accessing an available disjoint
child succeeds. Restore returns to the exact predecessor path. It prunes restored
metadata views, never actual inserted children. Changing the original index after
acquisition does not change this target. Ordinary function argument/return
contracts and retain restrictions are unchanged.

Known initialized lengths and narrowed byte bounds reject known out-of-range
coordinates. Dynamic coordinates require checked runtime selection, including
when an abstract extent is empty and a runtime guard may skip the access. Selected bytes preserve their backing identity and absolute narrowed
bounds. A projection does not become an independently constructed array item:
available definitive metadata views are removed before original sequence
finalization, avoiding duplicate item destruction.

## Memory resources

Element projections use existing StorageBase::Projection recipes. They reserve no
independent payload and remain marked as requiring checked bounds. The planner
uses the saved sequence cell layout, including alignment padding, to subtract
known acquired elements from initialized backing coverage. Known byte intervals
remain separate holes; nested interval endpoints are relative to the derived
binding. The physical coverage never spans holes or grants spare capacity.

Tracked linked items retain their exact payload paths and reservations. Restoring
an element restores its original coverage. Numeric resource publication performs
no payload access, page commitment, relocation or ownership reanalysis.

## Explicit unsupported cases

- Competing runtime selections whose disjointness is unproved reject with a
  runtime-region-check diagnostic. Different IDs are never assumed disjoint.
  No executable runtime disjointness check is claimed.
- A dynamic composite index cannot select an exact stored identity, including
  from an unrepresented incoming prefix, until
  conditional item identity is saved. The operation rejects rather than create a
  placeholder that loses contained debts. The same applies to a known composite
  index that could alias a stored item at an unresolved insertion index.
- A derived range that has been rebased while a descendant survives may remain
  conservatively unavailable over its original span; no unproved complement is
  published.
- Finalizing projected items with new contained obligations requires a saved
  prefix partition. This stops explicitly, rather than both finalizing the
  projection and applying a whole-prefix callback.
- Generic sequence ranges remain separate implementation work. Finite native
  selection/append is covered in Stage 75. The provisional constant policy remains to be challenged.

## Coverage

[Primitive tests](../../src/ownership/validation_tests/regions.rs) assert scalar
copy identity, absence of acquisition, read propagation, disjoint element/range
loans, overlap in both orders, empty results, transactional rollback, frozen
coordinates, narrowed bounds and exact stored-child debts.

[Source tests](../../src/ownership/integration_tests.rs) exercise ordinary
parsing/CST/AST/resolution/typing and ownership, including assignment projections,
loops, changed index variables, composite fields and inserted items. Failed
analysis publishes no ownership certificate.

[Coverage tests](../../src/memory/coverage_tests.rs) verify byte holes,
non-byte padded cell strides, exact restoration, derived interval coordinates
and checked projection resources. [Driver tests](../../tests/packages.rs) cover
check through memory/constants, overlap rejection, emission/build and native
selection execution. New Stage 75 tests extend the earlier ownership-only checks.

Historical ownership/memory-only validation: the full cargo suite passed 1,171 library tests, 107 backend tests,
23 package/driver tests, 3 runtime tests and 2 documentation tests (1,306 total).
Changed Rust files pass scoped formatting checks; changed local Markdown links
and git diff --check pass. These historical totals predate Stage 75; its current source-native regressions
cover finite sequence indexing and push.
