# Feature constraint checking within type resolution

Implementation: [feature_checker.rs](../../src/feature_checker.rs),
[types/features.rs](../../src/types/features.rs),
[types/selection.rs](../../src/types/selection.rs) and
[program/types.rs](../../src/program/types.rs) and
[types/info.rs](../../src/types/info.rs).

## Input and execution

`FeatureChecker::new().check(&mut program)` returns
`Result<(), Vec<FeatureError>>`. It requires `Program::has_partial_types()` and is
a separate pass within type resolution, after declaration typing, generic
validation/substitution and partial field resolution.

The pass reads existing declarations, saved allowed-type restrictions, alternative constraint scopes, canonical
types, callable signatures, module visibility and substitutions. It calls no
parser, AST builder or earlier resolver. Missing prerequisite resources produce
an error instead of being reconstructed. Getters perform no analysis.

For example:

```text
#(type:T with {fn get(self: read) u8;})
struct Box {value:T;}
struct Foo {fn get(self: read) u8 {return 1;}}
fn usebox(value:Box<Foo>) u8 {return 1;}
```

The application Box<Foo> creates an obligation for Box's T. A proof links the
existing get requirement symbol to Foo's get declaration. Both retain their AST
node IDs, source spans and CST origins. No new declaration or AST node is invented.

## Obligation inputs and finite processing

Inputs are validated source type applications, known nominal specializations,
their materialized fields/methods/variant payloads, and declaration signatures.
Their structural arguments, tuples and partial bases are visited. Each distinct
source-context/application pair is processed in sorted order. Newly instantiated
nominal namespaces are not recursively expanded; recursive generic fields cannot
force an infinite specialization closure.

For each applied nominal or parameter constructor, formal parameters are paired
with actual arguments. The complete simultaneous substitution is retained. For
Pair<A,B>, a feature on B can mention A; Pair<u8,Foo> and Pair<bool,Foo> are
different contexts even though B's actual argument is the same Foo.

Known specialized member types are inputs even when the resulting nominal type
has no complete cached specialization. Thus Wrapper<Bad> with a materialized
Required<Bad> field checks Required's bound. Applications requiring receiver/body
inference remain outside this finite input set; this pass does not infer them.

## Whole alternatives and signature compatibility

A concrete argument must satisfy every member of at least one complete feature
block. `with {a;b;} | {c;d;}` cannot be proved by providing a and d. Failed or
pending blocks do not prevent selecting a different fully proven block. If no
block is proved but one remains dependent, the obligation is deferred. If every
block definitively fails, checking returns an unsatisfied-feature diagnostic.

Lookup searches only the argument's nominal member namespace. It never falls
back to free functions or enclosing lexical scopes. Fields, constants and enum
variants cannot satisfy callable requirements. A member must be public or belong
to the requirement's defining module; private access is module-wide.

The checker compares:

- Async status, receiver presence, and ordered parameter count.
- Receiver and parameter types after substitution, including canonical partials.
- Exact `read`, `retain` and `send` contracts on receivers and ordinary parameters.
  `retain` means no restitution.
- Return types after substitution; an omitted annotation denotes Unit.
- Method generic binder count/kinds and their admissible bounds.

A receiver-free function requirement can be implemented by a static associated
method: callable shape matters, rather than the Function/Method symbol tag.
Self in a requirement is replaced by the actual constrained type, including its
arguments. Generic implementation signatures use their saved types and owner
arguments; substitution is a pure data operation, not a call to a previous pass.

Method binders are compared by position, with implementation binders renamed to
the requirement's existing binder IDs. A required polymorphic U is rigid and
cannot match a fixed u8. An implementation's generic bounds must be justified by
the requirement's bounds; adding a bound to an otherwise unrestricted binder is
rejected. Requiring fewer bounds is permitted. Omitted returns denote Unit;
None remains source-presence metadata in the declaration signature.

## Abstract arguments and pending information

When the argument is a generic parameter with declared alternatives, every
possible provided alternative must imply at least one complete required block.
Extra provided methods are allowed. Alternatives on the provided parameter are
not combined. A satisfied abstract proof records one witness block for each
provided alternative.

If its declared bounds do not establish the needed feature, a dependent argument
remains an obligation for future instantiation. It is not marked satisfied.
`FeatureStatus::Deferred` stores explicit reasons:

| Reason | Missing information |
| --- | --- |
| `UnprovenParameter` | Declared generic bounds do not establish the requirement |
| `DependentSignature` | Type equality depends on unresolved outer parameters |
| `DependentSelection` | A partial signature path still reaches a generic parameter |
| `IntrinsicMembers` | A builtin has no declared method namespace; final completion rejects a concrete method requirement |
| `ConstructorConstraint` | A constructor application still lacks its full input domain |
| `RecursiveConstraint` | Recursive proof is already active or reaches the finite recursion limit |

Recursive assumptions are never accepted as proofs by themselves. This pass
checks concrete nominal features and provable generic bounds. Constructor-domain
bounds are checked against the promised inputs, recursively: an implementation
cannot demand stronger input bounds. Constructor-level methods are checked on
the applied input context. Kind/arity validity remains the generic pass's result.
Only the established builtin operator capabilities are supported; builtin method
requirements do not acquire invented implementations.

## Partial signature contexts

An original requirement such as `fn get(self: read{data}) u8;` has a dependent
selection on T. Checking Foo creates a new context for that selection on Foo.
The checker first reuses saved field results. A genuinely new context uses the
shared finite field-selection operation over saved namespaces, field types,
substitutions and module metadata. The partial resolver uses the same operation;
neither pass executes the other.

The feature table owns these contextual selections, exposing them through
`features().selections()`. Original field tables, node/symbol maps and signatures
remain unchanged. Failed alternative selections publish no invalid field prefix.
Resolved partial types compare their canonical field-symbol paths, preserving
module visibility and exact selected-field identity.

## Storage, navigation and publication

`Program::features()` returns the immutable `FeatureTable`:

| API/data | Meaning |
| --- | --- |
| `get(FeatureKey)` | One stored application/parameter check |
| `checks()` | All checks; iteration order is unspecified |
| `deferred()` | Stored checks still awaiting information |
| `selections()` | Saved and new contextual partial signature selections |
| `FeatureKey` | Source NodeId, full application TypeId, formal parameter SymbolId |
| `FeatureCheck` | Key, actual TypeId, complete substitution and status |
| `FeatureStatus::Satisfied` | Whole-block evidence and member declaration witnesses |
| `FeatureStatus::Deferred` | Explicit pending reasons, never a successful proof |

Evidence stores the required block ScopeId, optional provided abstract block
ScopeId, and requirement/implementation SymbolIds. These IDs navigate existing
Program scopes, declarations and AST components directly. A concrete proof has
one chosen block; an abstract proof can have one per provided alternative.

The pass drafts types and feature resources and publishes them together on
success. Previously published TypeIds remain stable; new canonical comparison
and partial types are appended. It preserves the AST, symbols, name bindings,
node/symbol types, original signatures, generic specializations and original
partial-field results. Any failure leaves every resource present at entry intact.

`has_feature_checks()` means this pass completed for its finite known inputs.
`has_deferred_features()` reports remaining obligations; a completed pass is not
a claim that every generic instantiation is already proved. An ordinary generic
template can retain dependent obligations while concrete applications are proved.

Successful upstream publication/mutation clears feature results and their flag,
including partial resolver reruns, new type interning, node-type reassignment,
name/scope/module/target changes. Failed mutations and interning an existing type
preserve them. Reruns and Program clones preserve IDs and deterministic content.

`FeatureError` retains an existing source NodeId/span. Its kind is
`PartialTypesRequired` or `Unsatisfied`, with the formal parameter and failures
per complete alternative. Member failures identify the requirement and available
implementation symbol, plus a structured mismatch reason. No diagnostic requires
access to an unpublished working-table TypeId.

## Public entry point and tests

```rust
use corboc_rs::{Program, feature_checker::{FeatureChecker, FeatureError}};

pub fn check_features(program: &mut Program) -> Result<(), Vec<FeatureError>> {
    FeatureChecker::new().check(program)
}
```

The [full pipeline](README.md) calls this explicitly after partial resolution.
[Tests](../../src/feature_checker/tests.rs) cover concrete and abstract proofs,
Self, correlated substitutions, static and generic methods, stronger bounds,
async/type/contract mismatches, whole alternatives, dependent signatures, visibility,
new partial contexts, nested materialized types, finite recursive types, explicit
builtin/constructor obligations, prerequisites, excluded ASTs, transactional
failure, clones, reruns and invalidation.

```sh
cargo test feature_checker::tests
```

[Basic expression typing](22-expression-types.md) now follows this pass; feature
publication invalidates its expression table and owned bindings. Later
[type-analysis passes](30-type-analysis.md) handle members/calls and validate
concrete generic bodies. Nominal operators are rejected; ownership/control-flow
proofs remain separate. [Builtin operator typing](23-operator-types.md) now follows basic
expression typing. This pass checks feature signature promises, not method
bodies or runtime transfers.

## Allowed types combined with methods

`is A | B` is checked by the same shared constraint operations used by this pass
and newly inferred calls. Exact type membership is conjoined with `with`, never
an alternative to it. Method-generic compatibility rejects stronger allowed-type
bounds, and higher-kinded inputs preserve their promised domains. A finite
allowed domain can prove a method requirement for every alternative. See
[explicit type alternatives](58-type-alternatives.md) for the saved representation,
substitution, deferred obligations and enum annotation support.
