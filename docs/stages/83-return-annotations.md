# 83 — Provisional declared return relationships

**Status: whole-input/field sources, independent paths and joint groups are
implemented through native execution. Two existing native cases are blocked by
unselected element/variant-payload source forms.**
The syntax and semantics remain provisional. Main-first production cutover and
the requested full-hex profile are not complete. This stage does not relabel the
interim dependency-first producer as level analysis.

The language proposal is [RETURN_CONTRACTS.md](../../RETURN_CONTRACTS.md).

## Interface and syntax

```corbo
fn choose(flag: bool, a: Data, b: Data) Data
#(return: a | b) {
    if flag { return a; }
    return b;
}
```

The annotation follows the return type and immediately precedes the body.
Canonical formatter placement is a new line with `{` after the annotation.
There is no formatter implementation in this change. Methods can name `self`;
constructors have an implicit result and accept the suffix after their parameters.
Feature function/method requirement headers use the same production.

`value`, `a | b`, and `(a, b)` declare a single relationship, alternatives, and
simultaneous relationships respectively. The return is the input itself or
contains it, preserving actual acquisitions and restitution. The independent
default permits no carried input relationship. Scalar copying remains an
assignment operation; returning a scalar input directly needs its relationship.
Unit-valued inputs can be returned as unit values; an integer input cannot be
claimed as the contents of a unit result.

These are declared promises. A body can satisfy the promise or fail validation;
it cannot silently enrich the public interface for callers.

The permitted path set may overapproximate the body's actual returns. Every
actual relationship must be permitted, but not every declared alternative needs
to occur. `a | b` is therefore a complete definition-level contract. Conditional
`when` clauses have been removed: an annotation lists sources without associating
them with input values. Broad contracts deliberately restrict the caller's
unconditional access to potentially masked inputs until the result ends.
An inability to justify a caller access under a broad contract does not make the
callee's definition invalid.

## Saved frontend resources

The shared grammar defines return_annotation, return_relationship, return_source
and return_path. The former return_guard production is removed.
The ordinary parser builds their CST. ReturnAnnotation is an indexed/scoped AST
component with the relationship kind, ReturnSource components containing FieldPaths,
original CST and Span. Neither AST nor semantic ReturnSource contains a guard.
It is a dedicated suffix field on headers/constructors, rather than a prefix or
block annotation.

The resolver binds each source to a formal input in this callable's own scope.
Global names, enclosing inputs and unknown names are rejected. Declaration type
resolution saves normalized position-and-field-based ReturnContract alternatives and the
annotation NodeId in FunctionSignature. Receiver position zero precedes method
parameters. Duplicate names and incompatible unit relationships are diagnosed.

CallableType and CallTyping retain the saved relationship through specialization
and bound callable values. Their indices stay declaration-relative, including a
bound receiver: binding the receiver does not rename its source position. Feature
requirements initially compare normalized declared relationships exactly, alongside
the existing parameter contracts. This compatibility choice is provisional too.

An optional relationship on internal callable types distinguishes missing intrinsic
or inferred interfaces from a declared independent named result. None is not a
license to assume independence for a future signature-only worker.

## Common boundary conformance

CallableEffects receives the saved declared relationship. After successful shared
primitive validation, the producer checks each reachable root return against that
interface using GuardedBodyProof resources. The check neither parses syntax nor
executes the body again. The strict level worker uses this same conformance query.

For every live initialized returned component, conformance reads its storage
origin and its outstanding predecessor relationships. Reassignment can settle an
old loan or preserve a loan to an updated acquired destination; the two outcomes
must remain distinct. Checking original storage identity alone is insufficient.

Predecessor reachability uses a monotonically growing guard equation per position,
with a dependency worklist. It does not enumerate ownership worlds or path lists.
Guard equations preserve joint return, storage, liveness and debt conditions.
Matching input indices independently cannot prove a simultaneous return pattern.

ReturnContractProof keeps source witnesses, its immutable predicate equations,
an explicit mapping from original body predicates, and an Arc to that exact body
proof. Its debug representation references the body key instead of expanding a
second copy of the complete body proof. Publication requires a matching certificate;
failed conformance leaves Program unchanged. Getters read saved certificates.
The timing span is ownership.return_contracts.

Memory planning, constant evaluation, executable IR, C++ emission and native
compilation continue through the existing pipeline. The annotation introduces no
physical copy, indirection, placement exception or hidden allocation. Original
construction, return, cleanup, convergence, cancellation and lifetime evidence
remain in the shared body proof.

## Approved precision and remaining gaps

Independent paths under an explicit annotation are approved. Every return may
carry exactly a declared alternative or carry no inputs. A together group is
checked jointly, not as a union of separately permitted sources.

ReturnSource stores the formal input position and a vector of resolved field
SymbolIds. Field declaration/visibility and generic field substitution reuse the
same finite selection operations as partial types. The AST retains every path
segment and its locations. Known nominal generic fields preserve their declaration
identities under specialization. A singleton allowed type is an exact saved fact
and can identify that nominal type's field declaration; multiple possible nominal
declarations are never arbitrarily collapsed. Access to fields of an unconstrained
type parameter cannot manufacture a field declaration.

Conformance accumulates guarded InputRegion origins. A declared source needs
whole-source evidence, including ordinary bounded narrowing. Additional returned
origins must lie within that source. A returned field cannot prove its whole
parent; a permitted field cannot hide a larger returned parent or a sibling.
Original origins, including restitution predecessors after replacement, remain
in the saved certificate. Exact source grouping and joint guards are preserved.

Array-index, enum-payload and captured-source notation remain unselected.
No conditional source syntax is supported. In particular, `a | b` cannot tell a
caller which flag chooses a source; the declaration intentionally provides only
the possible source set. Report a concrete gap instead of recovering public interface
facts from a secretly inspected body. Legacy fixtures are being migrated to the
approved explicit relationships; no regression test is ignored to hide gaps.

## Verification

Source-driven coverage includes suffix/newline CST and locations, method self,
formal-name binding, invalid names/duplicates, generic and bound callable values,
feature compatibility, missing/false annotations, independent assignment copies,
alternative versus simultaneous containment, retained inputs, restitution after
acquired-target replacement, and failed transactional publication.

A source program with two temporarily initialized Data values selects one through
an annotated function, changes its field and runs cleanup/restitution. It reaches
the normal native backend and exits 42. This proves native execution for the
supported form, not main-first analysis for every construct. The full hex fixture
and its prior timing artifacts have not been modified or reprofiled as a cutover.

The last complete library run passes 1,493 tests; the subsequent focused suffix/
field suite passes 20 tests. The evolving proof integration suite passes 26 tests.
Fourteen native migration/annotation cases pass; two existing native cases remain
failing at ownership because their exact sources cannot yet be written:

- partials::selected_nested_variant_assignment_checks_tags_before_accessing_payload_cells
- sequences::recursive_index_results_preserve_the_selected_callee_binding

They are not ignored or changed to copy their results. Their proposed source
selectors await user decisions (OWN-063). The native
corpus is therefore not all green, and the level cutover/profile is not complete.

The std source migration includes min_i64's two permitted inputs, exact fields
on Duration/FileStats/SocketAddr getters, and Timer's retained deadline. A return
source records transported identity even for a retain input; it does not invent
a restitution obligation. Nine driver integration cases pass across the selected and follow-up batches:
actual std imports/getters, IPv4/I/O metadata, fatal duration overflow, Timer
wait/sleep and clock-failure restitution, generic callable aliases, saved simple
mappings, and all four conditional acquisition/restitution choices. These run the
normal check/build/native path; they do not prove signature-only level cutover.

The historical expanded-guards.crb is preserved. Its explicitly named
expanded-guards-return-contracts.crb counterpart differs only by choose's suffix;
tests parse that actual file, with identical body and assertions, rather than
inject an annotation in a helper. This migration is distinct from the unchanged
full hex measurement fixture.

## Removal of conditional return clauses

The user removed `source when condition` from the provisional contract. Grammar
rejection occurs before AST construction, including function/method requirement
headers, field sources, joint groups and constructor suffixes. `when` remains an
ordinary identifier and can be used as a formal source name.

ReturnSource now contains only its formal position and resolved field declaration
IDs in semantic resources; the AST keeps the exact source path and provenance.
Resolution, specialization, feature comparison and ownership conformance no longer
store, validate or interpret return-source Boolean conditions. Source sets can
overapproximate body choices, and independent results remain permitted. Ordinary
branch predicates, exact joint proof guards and saved input Boolean facts remain
part of the shared ownership representation and call-proof composition.

The declared-choice primitive creates mutually exclusive source alternatives and
the independent possibility in the existing guard arena, without reading Boolean
arguments or enumerating combinations. A known flag cannot eliminate a listed
source. Groups remain one joint choice. Invalid interfaces fail transactionally.

This does **not** complete the signature-only call worker. The interim normal
runner still applies general callee bodies and can learn more than a broad public
contract declares. Native execution verifies the ordinary pipeline and body
conformance, not conservative contract-only caller enforcement. OWN-061 remains
open; main-first cutover and a new full-hex profile are not claimed. Feature
compatibility retains exact normalized source-set comparison; no variance rule
is introduced.

Regression coverage rejects removed clauses, preserves ordinary `when` names,
checks generic and bound-method source positions, accepts either conditional
body mapping, rejects undeclared sources and incomplete joint groups, and keeps
choice/restoration proofs. The native regression uses `a | b`, drives both flag
values through opaque native input, and checks selected mutation and restitution
after the result ends.

Verification after removal: all 1,541 library tests and all 26 evolving-pipeline
integration tests pass. The 64 focused return-related tests pass, as does a final
focused rejection check covering the former constructor guard form. Three native
contract tests pass: identity/containment/alternatives, fields/joint groups, and
both runtime choices with exact restitution. These are normal-pipeline tests;
they do not establish main-first contract-only cutover or full backend coverage.
