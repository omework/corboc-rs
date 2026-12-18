# Partial Resources — Bounded Access and `str`

## 1. Objective

Keep `str` in Corbo as a bounded partial resource, without introducing
references or borrowing into the language.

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

Here, the illustrative String `range` method returns `str`, representing
the selected portion of `text`.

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

The `range` method's declared return type determines the kind of partial resource
produced. For String, that result type decides whether selection exposes
a text/UTF-8 resource or a byte resource. The API defines the indexing unit
and validates the corresponding bounds and text boundaries. UTF-8 encoding
alone does not select character positions versus byte offsets.

Bracket syntax does not impose one global text-indexing convention or infer
a special contract from the name String. The implementation supplies the
resolved storage interval and restitution relationship to the shared
resource machinery. A method call cannot bypass partial ownership rules.
The concrete result types for non-text containers belong to their APIs and
are not prescribed here.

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

A partial has a fixed extent. It does not grant growth or reallocation
capabilities over the selected storage. No additional growable/non-growable
qualifier is needed for partial resources.

## 4. Representation

Conceptually, a bounded resource can be represented by:

```text
BoundedResource {
    storage_identity,
    start,
    end
}
```

This is a conceptual representation, not a required ABI or a new
user-visible structure. The storage identity used by the validator is
an abstract compiler identity; it need not exist as such at runtime.

The selected `x..y` form already describes a half-open interval [x, y).
The method receives x and y as ordinary integer arguments and validates them
against its accessible extent, using checked arithmetic where conversion to
storage offsets is needed. The API's indexing unit remains relevant to this
resolution.

The two integer arguments describe the requested interval. They are distinct
from the resolved bounded resource returned by the method. Bracket lowering
does not construct a Bound<I>, Range<I>, or another range argument wrapper.

The representation must preserve:

- The identity of the underlying storage.
- The selected bounds within that storage.
- The exact restitution destination, including any enclosing partial
  acquisition and its ownership state.

Reuse the existing scoped OwnerStack representation and restitution
links. Do not introduce a separate ownership stack or lifetime system
specifically for str.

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
and C++ emission. See docs/stages/59-range-access.md. General sequence/text
interval construction and interval-based resource selection remain pending;
the syntax currently follows the selected method's actual operations and result
provenance.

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

Where the compiler cannot distinguish regions, apply the existing
conservative container-level availability rule. This specification does
not independently authorize dynamically selected partial transfers that
are currently forbidden by the language.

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
- A non-copy partial resource cannot be permanently extracted using
  `=` or retained directly from its source.

```corbo
let part := text[0..5]; // Temporary partial transfer.
let other = text[5..11]; // Rejected as a permanent partial extraction.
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

For a str derived from String, it is the existing text storage that is
accessed; its allocation and ownership trajectory remain governed by
the datastack and region allocation specification.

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
paths execute that call. Text/byte interpretation follows the result API; read
restrictions and restitution follow the saved ordinary contracts. APIs must
validate their accessible extent rather than rely on bracket syntax to infer
storage from their type or method spelling.

The remaining interval-storage work is:

Integrate interval selection into the existing structural region
resolution layer. Reuse the ownership engine, scoped state transitions,
exit validation and restitution processing.

For statically known intervals, disjointness and overlap can be
determined from normalized bounds. Do not expand an interval into a
separate owner per character or element merely to validate ownership.
The existing owner tree may describe its availability through bounded
regions.

Keep parsing, type resolution, region resolution and ownership
validation as distinct responsibilities.

## 9. Decisions not yet made

The following are deliberately not decided by this document:

- Any extension beyond the initial two-endpoint `x..y` form, including inclusive
  upper bounds and omitted endpoints, and the method signatures for those forms.
- The concrete text and byte API contracts, including their indexing units
  and handling of invalid text boundaries. These belong to those APIs and
  result types rather than a universal rule attached to brackets.
- The complete rules for empty ranges and string literals.
- The particular result types chosen by array and vector range APIs.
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
- Preserve the result API's distinction between text and byte access.
- Propagate explicit and inherited read restrictions without making `str`
  intrinsically read-only.
- Preserve the fixed extent of partial resources without granting growth
  or reallocation capabilities.
- Resolve statically known half-open intervals to storage offsets without overflow.
- Reject out-of-bounds intervals.
- Acquire a valid nonempty bounded portion temporarily with :=.
- Reject permanent partial extraction with =.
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
