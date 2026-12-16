# 41 — Type-level read and construction qualification

## Language contract

`read` on a struct or enum declaration restricts ordinary use of completed
instances, independently of parameter contracts. It propagates down through
stored components and nested calls. It does not turn a containing mutable type
into a read type merely because one stored component has a read type.

```corbo
struct Config: read {
    port: u16;
    new(port: u16) {
        self.port = port;
        self.port = 42;
    }
}
```

The constructor may initialize and modify its own storage until completion.
Already constructed read values and externally read inputs remain restricted
inside a constructor. Completion closes the construction privilege. An
unpublished value under initialization cannot escape through a whole-value read,
acquisition, ordinary method call or return as if it were complete.

`clean` has no additional mutation privilege. The same transitive restrictions
apply to explicit and generated cleanup, including a mutable nested type's clean
when that value is stored under a read owner. Compiler restitution, destruction
and storage release remain possible through the ordinary finalizer.

Read restricts mutation of a value. Moving, retaining, restituting, destroying or
replacing an independent binding remains governed by existing ownership rules.
A field of a mutable container can likewise be replaced without mutating its old
read value. A field under a read container cannot be replaced. Scalar copies
remain independent and writable; this includes existing scalar pattern-binding
copies. Composite acquisitions retain the source restriction.

The constant policy remains **provisional and to be challenged**; this change
neither makes constants ownership positions nor adds implicit composite copies.

## Grammar and AST

[Grammar](../../src/corbo.ebnf) adds:

```ebnf
READ_QUALIFIER = COLON, READ;
NON_SEND_MARKER = EXCLAMATION, SEND;
TYPE_QUALIFIERS
    = READ_QUALIFIER, [ NON_SEND_MARKER ]
    | NON_SEND_QUALIFIER;
```

Both struct and enum definitions accept optional TYPE_QUALIFIERS. Existing
`: !send` remains valid. Combined qualifiers use `: read !send`, in that order.
Read does not imply send or non-send; stored-component send propagation remains
unchanged.

[ReadQualifier](../../src/ast/declarations.rs) is a source component retained by
StructDefinition/EnumDefinition. It carries its original CST, span, node identity
and scope identity. A combined non-send qualifier retains its separate marker
CST/span. Standalone `: !send` keeps its existing NON_SEND_QUALIFIER origin.
[The resolver](../../src/resolver/declarations.rs) assigns scopes without
manufacturing declarations for either qualifier.

## Saved type properties

[Declaration type resolution](../../src/type_resolver.rs) reads the indexed
qualifier once and saves its SymbolId/NodeId in
[TypeTable](../../src/types/mod.rs). `read_origin(type_id)` returns that source
identity; `is_read(type_id)` answers the intrinsic property for a nominal type or
a partial selection of it. Generic instances preserve their declaration's
property through ordinary substitution/canonical storage. Unqualified types,
tuples, callable descriptors and futures have no intrinsic read flag; their
stored read values remain individually restricted.

The type identity stays nominal; no wrapper type or copied AST is created.
Ownership reads the saved TypeTable property. It never invokes a builder,
resolver or type-inference pass to discover qualification.

## Shared initialization phase

[OwnershipTree](../../src/ownership/tree.rs) now carries `initializing` separately
from field Initialization and Availability. This distinction matters after every
field has been initialized but the construction phase has not completed.
Canonical flow-state keys include the phase, so convergence cannot merge an
unpublished instance with a completed one.

[BeginInitialization](../../src/ownership/engine.rs) is a general region operation:

- It starts only on whole, active, uninitialized, definitively owned storage.
- It does not reopen a completed value, clear a read input contract or cancel debt.
- While active, only that storage's intrinsic type-read restriction is postponed.
  Stored completed components and inherited read contracts remain restricted.
- Ordinary whole-value use rejects an active phase, even when all fields happen
  to be initialized. Initialized field operations still use existing checks.

Constructor lowering emits Reserve followed by BeginInitialization for implicit
self. Every successful exit emits the existing CompleteInitialization, which
checks required components and availability, then closes the phase. Failure
rolls back the complete operation; no partial publication occurs. A whole-value
replacement installs the replacement's existing completed state rather than
transferring initialization privilege to it.

Unfinished initialization uses the common partial-storage finalizer: initialized
components are finalized, and the unpublished enclosing value's clean is not
invoked. This is shared lifecycle behavior, not a second constructor validator.
No fallible-constructor syntax is introduced.

## Shared access and finalization

The engine's effective-read query combines input/value read restrictions with
saved intrinsic type properties at every ancestor of the selected region.
Intrinsic restriction is postponed only at the region whose initialization
phase is active. The engine consults this query for writes, assignments,
replacement, acquisitions and recursive finalization.

Acquiring a descendant carries effective ancestor read into the receipt.
Unpacking a completed wrapper carries its effective read into extracted values;
peeling a read enum/partial wrapper cannot expose a writable composite.
Moves preserve type/phase identities. Scalar copy creates ordinary independent
storage. Restitution restores the predecessor's contract; a read wrapper holding
a temporary external value does not permanently freeze that external owner
once its debt is settled.

Callable effects, generic contexts, closures, async captures, suspension proofs
and cleanup all execute the same saved operations over this representation.
There are no AST-specific read checks in the primitive validator.

## Publication, tests and boundaries

Type properties clone with TypeTable and invalidate with declaration typing.
Ownership publication remains transactional. Source-linked qualifiers and
independent cloned Program resources survive reruns; upstream name publication
invalidates dependent types/ownership rather than leaving stale qualification.

- [AST tests](../../src/ast/builder/tests.rs) cover source origin and qualifier
  combinations on structs/enums.
- [Primitive tests](../../src/ownership/validation_tests/read_types.rs) cover the
  phase boundary, transactional rejection, ancestor-read acquisition, independent
  scalar copy, wrapper extraction and unfinished-storage finalization.
- [Integration tests](../../src/ownership/read_type_tests.rs) cover constructor
  writes, nested fields/calls/partials, read input restrictions, temporary fields,
  restitution, binding replacement, clean, generic types, enums, closures, async
  storage, send independence, reruns, clones and invalidation.

Physical layout and placement are implemented separately in
[Stages 42–45](42-memory-layouts.md); runtime allocation remains backend work. This feature does not
introduce a lock, smart-pointer exception or interior-mutation escape hatch;
future mechanisms must express their contracts through the common representation.

Full regression: **862 unit tests and 2 doctests pass**, including 188 ownership
tests. Changed Rust modules pass targeted rustfmt checks; Markdown links/fences
and `git diff --check` pass.
