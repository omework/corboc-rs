# Receiver-dependent member resolution

Implementation: [member_resolver.rs](../../src/member_resolver.rs),
[types/members.rs](../../src/types/members.rs),
[types/operations.rs](../../src/types/operations.rs), and
[types/info.rs](../../src/types/info.rs).

## Execution and inputs

`MemberResolver::new().resolve(&mut program)` requires completed operator typing.
It consumes the retained pre-default operator constraint graph and existing AST,
namespace, generic, signature, visibility and partial-selection data. It runs no
parser, AST builder or earlier compiler pass. Builtin operator refinement is a
shared data operation, extracted into types::operations; it is not an invocation
of OperatorTyper.

## Selection

Fields are looked up only in the actual struct/enum namespace. Unknown members
never fall back to lexical names. A member must be public or belong to the source
expression's module. Static methods and other non-instance members cannot be
selected through a value.

Known specialized field types/signatures are reused. For a finite path reaching
an uncached nominal instantiation, simultaneous substitution is applied to saved
declaration types/signatures. The resolver does not expand all possible generic
namespaces. A worklist resolves chains and aliases until no further member can
be selected.

For a partial receiver, the selected first field must be present in its saved
symbol paths. A complete selected field yields its ordinary type. A deeper-only
selection yields a canonical partial projection retaining the remaining paths.
Thus Foo{inner.x}.inner retains Inner{x}; accessing its y field is rejected.
This is a type-selection restriction, not a runtime availability/ownership proof.

Instance methods retain their original declaration SymbolId and a specialized
FunctionSignature. Dependent partial contracts remain explicit; known new
contract contexts use the shared finite field-selection operation. Generic
method arguments remain saved semantic TypeIds for subsequent call inference.
Method selection does not invent a callable type or claim the method was called.

## Publication and dependencies

`Program::member_types()` / `Program::typing().member_types()` expose MemberTable.
`get(expression)` returns ResolvedMember: expression/name/receiver NodeIds,
actual owner TypeId, selected SymbolId, Field/Method kind, optional field TypeId,
specialized signature and explicit type arguments. `member_symbol(expression)`
provides a direct declaration link. `resolved()` and `deferred()` enumerate results.

`PendingMember::Receiver` retains an unfinished receiver source; GenericReceiver
retains an abstract receiver TypeId. Method expressions remain pending callable
values until the callable pass supplies their representation. A field's actual
expression type is published only when its receiver producer is complete.

Field equalities are added before numeric defaults. Updated builtin operator
proofs and expression/binding types are published alongside member results, so
`let n=1; return n+object.u8_field;` can refine n to u8. Existing AST/source data,
lexical resolutions, declaration signatures, generic resources and feature results
remain unchanged. Failure publishes nothing.

MemberTable retains its input baseline and enriched inference state. Reruns are
deterministic. Earlier operator/expression publication and all upstream type
invalidations clear the member table/flag and owned expression additions.
`has_member_types()` means this pass ran for known contexts;
`has_deferred_members()` exposes dependent work. Getters run no analysis.

## Diagnostics and tests

MemberError contains an existing NodeId/span. Kinds cover missing prerequisites,
missing metadata, unknown/private/non-instance members, non-namespace receivers,
unselected partial fields, invalid generic arguments and wrapped type/operator
errors. Declaration SymbolIds remain stable; diagnostic type descriptions do
not require unpublished working-table IDs.

```rust
use corboc_rs::{Program, member_resolver::{MemberResolver, MemberError}};

pub fn resolve_members(program: &mut Program) -> Result<(), Vec<MemberError>> {
    MemberResolver::new().resolve(program)
}
```

[Tests](../../src/member_resolver/tests.rs) cover chains and aliases, operator
refinement, finite recursive generic paths, partial projections, method signatures,
visibility, lexical-fallback rejection, static methods, generic dependencies,
transactional errors, missing metadata, reruns, clones and invalidation.

```sh
cargo test member_resolver::tests
```

Callable materialization, generic feature-method selection and call/closure typing
are the next implementation steps in the active [completion ledger](TYPE_RESOLUTION_PROGRESS.md).
