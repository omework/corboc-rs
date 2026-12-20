# Partial Resources — Fixed Storage and Changing Bounds

## 1. Objective

String and str, including the str descriptor, are ordinary APIs over [u8]
storage. A str exposes a bounded portion of that byte storage through its API.
Its text operations and UTF-8 interpretation belong to that API, not to an
interval primitive in the core language.

Keep ordinary typed values and their compiler-managed bounded storage positions.
Storage identity remains fixed while a position's accessible bounds can change
under the existing ownership rules. Partial transfers preserve the type of the
transferred region. No separate reference or view type is introduced.

Extend the existing partial ownership model to support intervals of
components. This is an extension of the set of addressable resource
regions, not a new ownership model.

All existing rules concerning exclusive ownership, temporary transfer,
restitution, scopes, availability and destruction remain applicable.

## 2. Syntax

Use indexed range access rather than a dedicated `slice()` operation.

| Expression | Method call | Selection |
| --- | --- | --- |
| `data[i]` | `data.index(i)` | One contained element |
| `data[x..y]` | `data.range(x, y)` | From x inclusive to y exclusive |

The selected range syntax has two explicit integer endpoints. Inclusive-end and
omitted-endpoint forms remain outside this initial protocol.

Example (illustrative String construction API):

```corbo
let text = String::new("Hello World");
let part := text[0..5];
```

Here, the illustrative String `range` method returns an ordinary String with
narrowed bounds over the same backing storage as text. It does not duplicate
the bytes. The returned acquisition preserves its restitution relationship.

This syntax also applies to indexed containers such as arrays and
`Vector<T>` when their types provide the required `range` method.

### 2.1 Separate index and range protocols

Single-element access and interval access select different instance methods:

| Syntax | Selected method | Arguments | Result |
| --- | --- | --- | --- |
| `object[i]` | `index` | Integer `i` | One contained element |
| `object[x..y]` | `range` | Integers `x`, `y` | The bounded portion declared by the API |

An object must provide a `range` method to support bracket range access.
Conceptually, `object[x..y]` invokes `object.range(x, y)`. The compiler passes the
integer endpoints directly. Single-element indexing keeps its existing index
protocol. This follows the protocol approach used for `iter`/`next` in for loops:
method resolution, argument typing, result typing and parameter contracts use
the existing call machinery and type-constraint annotations. Implementations and
generic requirements express `index` and `range` as separate method signatures.

When range expresses a partial acquisition, the transferred region keeps its
type. String.range produces an ordinary String with narrowed data bounds.
The selected storage in source.data and result.data remains [u8] in both
positions. Narrowing is a property of the value's storage position, not a
conversion to a reference type or a special partial-view type.

String and str, including the str descriptor, remain ordinary APIs over [u8].
This does not make str an implicit result of a String partial transfer. Explicit
API construction and composition continue to obey ordinary type and ownership
rules, preserving every contained restitution obligation.

The API defines the meaning of its integer arguments and validates any text
boundaries. It resolves character positions or element indices to byte intervals
before acquiring the corresponding storage interval. Core interval selection has no text/byte mode,
UTF-8 flag or character-position unit. The compiler still validates typed accesses,
byte bounds and alignment using the ordinary shared resources.

Bracket syntax does not impose one global text-indexing convention or infer
a special contract from the name String. The implementation supplies the
resolved storage interval and restitution relationship to the shared
resource machinery. A method call cannot bypass partial ownership rules.
Ordinary range methods that compute independent values retain their declared
call semantics. The same-type requirement applies to a transferred storage
region; it does not reinterpret every method named range as a partial transfer.

## 3. Core invariant

A bounded partial resource is an exclusively possessed region of an
existing resource, with a known restitution destination.

A structural field, indexed element and bounded interval are three ways
of designating a region of a resource:

```corbo
data.field
data[i]
data[x..y]
```

Only their region designation differs. The ownership validator must
operate on the resolved region and apply the same existing transitions
to all of them.

A range acquisition never creates another independent owner of the
selected components. It transfers their active ownership temporarily.

A partial resource is owned under these ordinary rules. `str` is not
intrinsically read-only. Read-only access is expressed through the existing
parameter qualifiers; effective read restrictions inherited from the source
or enclosing acquisition continue to propagate.

Accessible bounds belong to an ownership position and may change through valid
operations. A partial acquisition is restricted to the region it acquired; it
cannot widen itself into adjacent storage merely because the same reservation
contains those bytes. It grants no reallocation or extra growth capacity.
No additional growable/non-growable qualifier is needed for partial resources.

## 4. Representation

All types use typed positions with flat physical coverage. The ownership mirror
continues to describe availability, initialization and restitution. Memory
planning publishes its resolved available regions using existing physical IDs:

```rust
pub struct PositionCoverage {
    pub position: OwnershipPosition,
    pub ty: TypeId,
    pub regions: Vec<BoundedRegion>,
    // Resolved instances additionally retain private bounded reservation tokens.
}

pub struct BoundedRegion {
    pub path: Vec<Component>,
    pub address: MemoryAddressId,
    pub bounds: ByteRange,
}
```

A struct acquisition selecting a and c has entries for a and c, with no entry for
b. Nested paths flatten into corresponding bounded component regions. Tuples,
active enum payloads, scalars and sequence intervals use the same list. Paths
preserve zero-sized identities and variant conditions. Numeric enclosing bounds
alone cannot authorize the holes. Each leaf follows its actual existing storage
binding; separate allocations are not treated as one larger interval.

The label still resolves to its existing ownership position. Programmer code
accesses ordinary types and APIs; it does not manipulate these addresses. This
resource does not change language value layouts or add runtime ownership trees.

Fixed spans materialize directly. Runtime-sized spans use saved coverage recipes
until actual initialized backing is bound, then produce the same flat coverage.
Unknown bounds never mean unlimited access or zero length. No elements are
constructed and no payload pages are committed merely by resolving coverage.
See [Stage 63](docs/stages/63-flat-coverage.md) for APIs and verification.

### Fixed identity and changing bounds

Storage identity identifies one live backing storage instance. It stays fixed
through acquisitions, restitution and authorized bounds updates. A static
allocation site is not such an instance, and later reuse of the same numerical
address does not revive an earlier storage identity.

For a fixed-capacity region, reserved_start and reserved_end remain fixed for
that reservation. The forbidden tail remains outside usable capacity. These
shared reservation bounds are stored once in the existing bounded-address
resources; each ownership position carries its current permitted interval.
The storage identity itself does not change when that interval changes.

The following rule applies to every derived possession, including region-backed
storage:

> A derived possession may narrow its bounds, but may never extend beyond the
> bounds from which it originates.

Every individual region satisfies:

```text
address_start <= bound_start <= bound_end <= address_end
```

For a compound position, the general rule is inclusion of its typed region set:

```text
derived permitted regions ⊆ originating permitted regions
```

The derived set cannot bridge a hole, change component identity, or acquire a
sibling sharing the same reservation. Grant, initialization and availability
remain separate facts. Restitution restores the exact recorded positions;
physical storage is not compacted or reclaimed because an acquisition makes a
hole in its predecessor's coverage.

The reservation's usable capacity is fixed. The original growing value's
accessible upper bound advances as elements are initialized; it is not frozen
at its initial length. A derived possession receives only the interval acquired
from its predecessor, and may narrow that interval. Sharing a reservation never
authorizes widening a partial into its predecessor's other bytes or spare
capacity. This applies equally to regions and ordinary storage.

Bounds updates must be validated state transitions. A growing value may advance
its initialized, accessible end within its region's fixed capacity as elements
are successfully constructed. Narrowing can expose only a smaller permitted
interval. Neither operation moves the existing data or silently reserves another
backing region. Bounds changes cannot invalidate an outstanding acquisition or
its exact restitution destination. An acquired partial position cannot widen
past the region authorized by that acquisition.

### String ranges and same-type transfers

For an illustrative String containing data: [u8]:

```text
original: String
    data: [u8]
    backing storage A
    accessible interval [a, b)

result: String
    data: [u8]
    same backing storage A
    narrowed interval [x, y), with a <= x <= y <= b
```

The result is an ordinary String. Its data position receives the selected part
of the original data position, with the same [u8] type and exact restitution
provenance. Ownership transfers between positions; no reference/view status is
encoded by changing the type. The original position cannot access the acquired
portion while the result is its active owner. Proven disjoint portions continue
to follow the existing partial-availability rules.

The same backing storage does not require the two String descriptors to occupy
the same descriptor address. A distinct value descriptor does not imply a new
allocation or copy of the backing bytes. Bounds and ownership must preserve that
backing relationship through ordinary construction, composition and returns.

A partial transfer preserves the actual transferred region's type: [u8] to [u8]
here, or T to the same T in another typed position. Narrowing does not retag bytes
as another type, grant an unchecked cast or leave two independently active owners
of overlapping storage.

### Item layout and checked access

Item stride is the byte distance between consecutive stored items, including
alignment padding required by their actual storage layout. It comes from the
saved compiler ABI layout for the concrete item type, not just content width or
host/native sizeof. No extra item-size/stride member is introduced by this model.

For a positive stride and an interval aligned to whole items:

```text
byte_extent     = end - start
item_count      = byte_extent / item_stride(T)
item_address(i) = start + i * item_stride(T)
```

The shared checks establish common storage provenance, ordered bounds, item
alignment, whole-item extent and checked arithmetic. Selection must fit the
initialized, accessible source extent, not simply unused reserved capacity. The
exclusive end is a boundary, not a dereferenceable item address. Derivation and
bounds updates do not themselves commit payload pages; actual checked accesses
use the existing on-demand commitment path.

### Ownership and bounded-address resources

The selected interval and exact predecessor position remain facts in the shared
owner/selection resources. The conceptual selection fact is:

```text
StorageSelection {
    source: OwnershipPosition,
    byte_start,         // relative to the source storage
    byte_end,           // exclusive boundary in the same storage
}
```

OwnershipPosition already identifies scope, owner, abstract address and structural
path. Restitution follows that saved position rather than re-evaluating the
endpoint expressions. Runtime-dependent interval facts retain their evaluated
selection identity; their concrete encoding is not selected by this draft.

Memory planning maps those saved facts to narrowed bounded-address resources in
the same backing reservation. Symbolic ownership AddressIds and physical
MemoryAddressIds remain distinct; the conceptual storage identity above does not
introduce a parallel identity allocator or replace their existing relationships.
Derived regions may have their own bounded-address records while retaining the
same backing storage instance. They cannot widen their inherited permissions,
include uninitialized capacity or access a forbidden tail.

String and str provide ordinary operations over their bounded [u8] data. UTF-8
validation and conversion from character positions belong to those APIs. The
compiler has no text-specific interval mode or Elements/Bytes discriminator.

The flat coverage representation is implemented in the shared address resource.
The range(x, y) call protocol, byte interval selection and bounds updates use the
shared ownership and address primitives. Empty results are allowed and mask no
source bytes. Zero-stride item-count rules remain open in section 9.

### 4.1 Direct integer endpoints

The `range` method takes start and end as two integer parameters. The start is
included and the end is excluded. Its declared parameter types supply the
ordinary type context for the endpoint expressions.

Generic APIs can declare an integer endpoint type I using the implemented
annotation constraint:

```corbo
#(type:I is i8 | i16 | i32 | i64 | isize
        | u8 | u16 | u32 | u64 | usize)
```

A range API can use that I for both endpoint parameters. Concrete APIs can use
concrete integer parameter types. Normal call typing and generic constraint
checking apply; bracket syntax introduces no implicit integer conversions and
no universal conversion to usize. Each supplied endpoint is evaluated once,
following the existing source evaluation order.

The previous Bound<I> and Range<I> argument design is superseded by direct
integer arguments. These types are not required std dependencies of the bracket
protocol. The implemented is-constraint syntax and type annotations on enums
remain general language features; see docs/stages/58-type-alternatives.md.

The two-endpoint bracket protocol is implemented through grammar/CST, AST-built
ordinary calls, type resolution, shared ownership validation, saved memory plans
and C++ emission. See docs/stages/59-range-access.md. Interval selection and
same-type byte interval transfers and shared bounds primitives are implemented
in Stage 60. Nominal range calls still follow the method's actual operations and
result provenance; String and Vector remain std APIs.

### 4.2 Combining type and method constraints

Generic annotations support both `is` and `with`. The clauses are optional:
`is` restricts admissible concrete types, while `with` specifies required
method/function signatures using the existing feature-constraint mechanism.
They can occur together in the same parameter declaration:

```corbo
#(type:T is A | B with {
    fn len(self: read) usize;
})
```

A and B refer to previously declared types under the existing resolution rules.
A concrete argument must be one of the listed types and satisfy the method
contract. The with requirement applies to T as a whole, across the allowed-type
alternatives. Existing alternative with blocks retain their existing meaning.
Without is, the method constraint is checked without an explicit allowed-type
list; without with, only the allowed-type constraint applies. An annotation with
neither clause remains an unconstrained type-parameter declaration.

## 5. Acquisition, availability and restitution

On temporary acquisition:

1. Resolve the active source owner and selected region.
2. Validate the bounds and the existing partial-transfer restrictions.
3. Check availability of the selected region.
4. Register the receiving owner and mark the acquired region transferred.
5. Update the source's availability and preserve the restitution link.

The source is unavailable as a complete value while a nonempty portion
is transferred. A distinguishable, available disjoint region may remain
accessible under the existing partial ownership rules.

An overlapping acquisition is rejected:

```corbo
let text = String::new("Hello World");
let first := text[0..5];
let second := text[3..8]; // Rejected: overlapping active possession.
```

An acquisition of a distinguishable disjoint region follows the same
availability check:

```corbo
let text = String::new("Hello World");
let first := text[0..5];
let last := text[6..11];
```

An empty interval owns no bytes and leaves source bytes available. It still
has a distinct selection identity and a live restitution destination. Several
empty acquisitions at the same endpoint must not replace one another's links.
Destruction or bounds changes cannot invalidate those links.

Arrays use the same structural partial availability as structs. `let n = data[i]`
for a scalar performs an independent copy. `let item := data[i]` holds only the
selected element; the existing `[u8]` interval primitive can hold disjoint ranges
beside it. Whole-array operations remain blocked until the missing parts return.
The saved selection, not the current value of an index variable, is the restitution
target. The compiler must not substitute a default-shaped item for a stored item
carrying existing obligations.

Where coordinates cannot be distinguished, reject a competing access rather than
assume that different selection IDs mean different indices. Dynamic disjointness
checks and conditional stored-item identities remain explicit implementation
boundaries. This does not independently authorize transfers otherwise forbidden
by the language. See [Stage 74](docs/stages/74-array-partial-availability.md).

While an obligation is outstanding, operations on the source must not
invalidate the storage, bounds or restitution destination. This follows
from the existing availability and restitution invariants.

At the end of the receiving scope, or other existing restitution point,
restore the selected region to its predecessor owner. Once every
outstanding portion is restored, the source is fully available again.

```corbo
let text = String::new("Hello World");
{
    let part := text[0..5];
    // Use part under its ownership contract.
}
// text is fully available again.
```

The portion is not independently destroyed or deallocated upon
restitution. Final destruction of the underlying storage remains
governed by the existing ownership and cleanup rules.

## 6. Assignment and function contracts

The assignment revision remains unchanged:

- `:=` is a temporary transfer into an eligible uninitialized target.
- `=` is a definitive transfer (or an implicit scalar copy where
  already permitted).
- A non-copy partial resource cannot be definitively extracted or retained while
  still attached to its source. Assignment preserves existing return obligations
  as required by the authoritative assignment revision; bounds narrowing does
  not erase those obligations or change the transferred region's type.

```corbo
let part := text[0..5]; // Temporary partial transfer.
// An assignment receiving an existing return obligation must preserve it;
// it cannot turn that partial acquisition into independent definitive ownership.
```

Passing a bounded resource to a function follows the existing function
ownership contracts. Returning or transferring a wrapper containing an
outstanding restitution obligation must not erase that obligation.
A bounded resource cannot outlive its valid restitution destination.

An API can request read-only access with the ordinary qualifier:

```corbo
fn inspect(part: read str) {}
fn edit(part: str) {}
```

The unqualified contract permits the ordinary operations authorized by the
resource and its API, subject to all effective inherited read restrictions
and text-validity requirements. Neither signature grants growth of a partial.

No range-specific exception to retain, return, scope exits or cleanup
is introduced.

## 7. Memory model

Acquiring a bounded resource must not require copying the underlying
elements or allocating a new backing region. The compiler may
materialize a small descriptor when needed.

For a substring, String.range returns an ordinary String whose data retains the
same backing storage identity with narrower bounds. String and str operations
both use the shared bounded-storage machinery for their [u8] data. Allocation and
ownership trajectories remain governed by the datastack and region allocation
specification; no text-specific allocation or ownership resource is introduced.
Growth of an owning value within a region updates its initialized extent under
the existing fixed-capacity and forbidden-tail rules, preserving storage identity.

No new region, reference-counted handle or independent backing storage
is necessary for an ordinary bounded acquisition.

A runtime-only bounds check, when needed and otherwise allowed, must
occur before the resource is acquired. A failed acquisition must not
leave a partially updated ownership state.

## 8. Implementation direction

The grammar and AST support `object[x..y]`, preserving both endpoint expressions
and source locations. RangeAccessExpression owns the ordinary range method call
built from those source components. Single-element indexing and for-loop ranges
retain their existing forms.

Element access selects `index`; range access selects `range` and passes x and y
directly as integer arguments. Call/type resources retain the selected method,
contracts and substitutions. The common invocation, ownership, memory and backend
paths execute that call. String/str interpretation belongs to their ordinary
APIs over byte storage; read restrictions and restitution follow the saved
ordinary contracts. APIs must
validate their accessible extent rather than rely on bracket syntax to infer
storage from their type or method spelling.

The implemented interval-selection and bounds primitives are documented in
[Stage 60](docs/stages/60-byte-intervals.md). Their architecture is:

Represent stable storage identity and per-position bounds through the existing
ownership and bounded-address resources. Partial transfers keep the region's
type. String.range creates an ordinary String with narrowed data bounds; no new
reference/view type or text-specific selection operation is introduced.

Represent selection facts in bytes, independently of String/str API semantics.
Reuse the ownership engine, scoped state transitions, exit validation and
restitution processing. The ordinary API resolves its argument semantics before
requesting a storage interval. Bounds changes for growing region-backed values
must compose the same resource operations, preserving initialized extent,
capacity, forbidden tails and outstanding restitution links.

For statically known intervals, disjointness and overlap can be
determined from normalized bounds. Do not expand an interval into a
separate owner per character or element merely to validate ownership.
The existing owner tree may describe its availability through bounded
regions.

Keep parsing, type resolution, region resolution and ownership
validation as distinct responsibilities.

### Literal backing decision

Literal bytes use immutable program-lifetime storage and the existing bounded
str descriptor. String construction remains an ordinary std API. This does not
introduce a text-specific interval primitive. **The entire constant ownership
model remains provisional and to be challenged**, including materialization and
assignment restrictions. See [the backend completion ledger](docs/stages/61-backend-completion.md).

## 9. Decisions not yet made

The following are deliberately not decided by this document:

- Any extension beyond the initial two-endpoint `x..y` form, including inclusive
  upper bounds and omitted endpoints, and the method signatures for those forms.
- The concrete String/str and other container API contracts, including the
  meaning of their integer arguments and handling of invalid text boundaries.
  These are ordinary APIs over bounded [u8] positions, not core interval modes.
- Std construction contracts for materializing independent containers from literals.
- Logical item-count handling for zero-stride element layouts; address bounds
  alone do not retain their multiplicity.
- Concrete array/vector API construction contracts, subject to same-type partial
  transfers and ordinary result obligations.
- Any relaxation of existing restrictions on dynamic partial transfers.

Do not infer these decisions from Rust or another language. Preserve
existing Corbo behavior where applicable and request a design decision
where implementation requires one.

## 10. Validation checklist

- Parse `object[i]` and `object[x..y]`, preserving both endpoint source locations.
- Reject malformed range expressions and forms outside the selected protocol.
- Preserve single-element `index(i)` dispatch and select `range(x, y)` for the
  two-endpoint bracket-range form.
- Pass integers directly with ordinary argument typing; evaluate supplied
  endpoints once in source order.
- Require a resolved `range` method and validate its argument, result and
  acquisition contracts through the existing method-call machinery.
- Preserve the backing storage identity across narrowed results, growth and
  restitution; do not identify separate runtime instances by one static site.
- Store shared reservation bounds once and validate each typed position's changing
  accessible bounds against its granted region and initialized extent.
- Enforce address_start <= bound_start <= bound_end <= address_end; a derived
  possession may narrow, never widen its acquired interval. Growing original
  values advance initialized bounds within their fixed reservation.
- Keep partial transfers same-type, including [u8] to [u8] between String data
  positions; String.range produces an ordinary String with narrowed bounds.
- Derive item stride from the saved concrete storage layout, including alignment
  padding, and check whole-item alignment/extent with overflow-safe arithmetic.
- Keep String and str, including the str descriptor, as APIs over [u8]; do not
  introduce a separate reference/view type or text-specific interval mode.
- Preserve source ownership position, selected byte interval and exact restitution
  links in the shared compiler resources.
- Propagate explicit and inherited read restrictions without making `str`
  intrinsically read-only.
- Allow growing values to update initialized bounds within their fixed region
  capacity; prevent acquired partial positions from widening past their grant.
- Reject bounds updates that invalidate any live acquisition/restitution target;
  preserve stable addresses, source storage and forbidden tails.
- Resolve statically known half-open byte intervals without overflow; consume
  API/layout-resolved storage intervals rather than infer character positions.
- Reject out-of-bounds intervals.
- Acquire a valid nonempty bounded portion temporarily with :=.
- Preserve existing return obligations through =; reject attempted definitive
  partial extraction or retain that would erase restitution.
- Reject overlapping acquisitions and whole-container access while a
  nonempty portion is outstanding.
- Accept distinguishable disjoint acquisitions when authorized by the
  existing partial-transfer rules.
- Preserve exact restitution destinations through nested scopes.
- Verify restitution contracts for every reachable scope exit.
- Reject any operation invalidating a live restitution destination.
- Restore full source availability after the final restitution.
- Ensure no independent backing allocation, content duplication or
  premature cleanup is introduced by an ordinary range acquisition.

The objective is a single ownership validator. Bounded resources add a
way to select a resource region; they do not add another ownership
paradigm.
