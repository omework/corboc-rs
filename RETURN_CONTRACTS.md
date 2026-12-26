# Provisional return ownership annotations

**Status: provisional design approved for implementation.** Syntax, placement and
meaning may change when concrete language cases expose a gap. This is a callable
ownership contract, not a source reference or a new storage representation.

## Syntax and placement

```corbo
fn identity(value: Data) Data
#(return: value) {
    return value;
}

fn choose(flag: bool, a: Data, b: Data) Data
#(return: a | b) {
    if flag { return a; }
    return b;
}

fn pair(a: Left, b: Right) (Left, Right)
#(return: (a, b)) {
    return (a, b);
}
```

The annotation follows the return type and immediately precedes the body. The
preferred formatter layout puts it on its own line, with the opening brace on
that same line. Whitespace does not change parsing. Methods use the same position;
`self` names their receiver. Constructors have an implicit result and can declare
the relationship after their parameter list, without adding a return type.

## Relationship

A named input is the existing value itself or a value contained in the result.
This preserves storage identity and any existing acquisition/restitution links;
it does not describe equal copied contents. A newly constructed wrapper may
contain an input and therefore have a return relationship despite its fresh root.
[CORE-07](RULES_REVISION.md) still requires definitive ownership of struct
fields. Declaring an input as a return source cannot authorize a field to
owe restitution to that input’s owner.

- `value`: the result is or contains that input.
- `a | b`: alternative relationships; the result is or contains one of the inputs.
- `(a, b)`: the result contains both inputs together.

Names refer to formal inputs, including a method receiver. Symbols and parameter
positions are saved during resolution; ownership and later passes must not look
names up again. Return types, argument qualifiers and these relationships form
one saved callable interface, including when a callable is used as a value.

The annotation is declared at the function definition and describes permitted
source paths. It may be broader than the paths actually used by the body.
Conformance requires every actual return relationship to be permitted; it does
not require every declared alternative to occur. `a | b` is a complete, valid
definition-level contract without a flag-to-source mapping.

Return annotations describe source relationships only. Conditional `when`
clauses have been removed and are rejected by the grammar. An input Boolean,
even one known at compile time, does not associate an alternative with that
Boolean's value. `when` remains an ordinary identifier and may itself name an
input source.

Caller policy is deliberately conservative: while a returned acquisition is
alive, each permitted input source is potentially masked. Unconditional access
must be valid for every remaining possibility. With an unresolved `a | b`, neither
input can be accessed unconditionally. Actual runtime ownership still masks only
the selected input. The annotation supplies no flag-to-source refinement. This
restriction makes the cost of a broad contract visible and encourages clear
ownership flows.
Independent returned values remain permitted under explicit annotations too.

Omission proposes an independent result carrying no input value or acquisition.
Functions returning no value or independent computed/constructed values need no
annotation. Scalar assignment copying is unchanged: passing or returning a scalar
still follows the ordinary acquisition rules. Returning a scalar parameter itself
is not silently converted into a copy.

An explicit annotation permits an input source; it does not require that source
on every return path. Independent results remain permitted. Thus `value` accepts
an input-carrying path and a fresh independent path. For `(a, b)`, a path carrying
inputs must carry both together; it may instead be fully independent. A path
carrying only `a` does not satisfy `(a, b)`.

Field paths are approved, including nested fields and method receivers:

```corbo
fn get(self) i64
#(return: self.value) {
    return self.value;
}

fn pair(a: Left, b: Right) (Item, Item)
#(return: (a.left, b.right)) {
    return (a.left, b.right);
}
```

`a.left | b.right` keeps these two exact sources as alternatives. A field source
is not its parent or its sibling. Returning `a.left` does not establish that the
result contains all of `a`. Returning `a` establishes its descendants too, but
cannot satisfy a declaration permitting only `a.left`: the parent carries more
than that source. Ordinary same-type bounded narrowing retains its existing
identity/bounds rules.

## Whole receivers and explicit indirection

For the [dereference protocol](HANDLE.md), `#(return: self)` covers the
receiver's active acquisition, including access through `*self`. A live
result carrying the acquisition prevents reuse of the whole receiver.
The callee must establish the actual bound target for every successful
dereference. A fresh value of the same type cannot satisfy that operation.
The physical projection through the address field stays internal.

A constructor such as `Handle::new(value)` uses `#(return: value)`.
The result owns its address binding and continues the target acquisition
until the holder ends. Returning the holder never lifts its scope limit.

## Partial input sources and unique selections

```corbo
fn first(data: Data) i64
#(return: partial data) {
    return data.value;
}

fn at(data: [i64], i: usize) i64
#(return: partial data in scope(i: unique)) {
    return data[i];
}

fn parity(data: [i64], i: usize) i64
#(return: partial data in scope(i % 2: unique)) {
    return data[i % 2];
}
```

`partial data` permits a proper part of the input, including a stored field,
an active variant payload or a selected sequence element. Returning the whole
input violates this contract. The exact spelling `data.value` still promises
that specific field. A source may also start at a field, as in `partial self.items`.
The definition can permit more than one possible part. At a call, each
potentially selected part must be treated as unavailable for conflicting
access while the returned acquisition lives. Unrelated parts remain usable.
The runtime result carries only the actual selected storage and restitution
target. An independent return is permitted by the ordinary relationship rules.

`in scope(i: unique)` says that the acquired part is indexed by the value
of `i` at entry. The compiler checks the definition and the calls separately.
The key is local to the selected storage. On two distinct arrays the same
key is valid. Two simultaneously active selections of the same array require
proof that their keys are different. The obligation follows the value through
transfers and ends on restitution. A nested lexical scope does not reset it.

```corbo
{
    let a := parity(data, 0);
    let b := parity(data, 3);
    // parity(data, 2) would select the same element as a.
}
let c := parity(data, 2);
```

The example requires at least two initialized elements. Its first two keys
are 0 and 1. After the block restores both items, key 0 is available again.
A direct `data[0]` acquisition conflicts with the same live key. Distinct
variable names alone prove nothing. If the compiler cannot establish
disjointness, it rejects the second acquisition at compile time.

The first implementation recognizes integer parameters, integer literals,
integer constants and arithmetic with `+`, `-`, `*`, `/` and `%`. The body
must justify its key by a matching built-in sequence projection. Equivalent
expressions requiring algebraic reasoning and arbitrary helper calls do not
supply this proof. See [Stage 83](docs/stages/83-return-annotations.md) for
the conservative verification boundary. Bounds, initialization, input modes
and definitive field ownership still apply.

Exact index or variant syntax, captured-variable source paths and conditional
return guards remain outside this notation.

## Validation and stages

The parser and CST recognize the shared annotation productions. The AST owns its
annotation, source field paths and their identifiers, original CST and locations. Name resolution binds
formal inputs; declaration/type resources preserve position-and-field-identity relationships
through generic specialization, feature requirements and callable values.

The ownership validator checks every reachable return against the declared
relationship through the shared saved guarded resources. A missing or violated
relationship is a diagnostic, not permission to enrich a caller's interface by
secretly inspecting the body. Read/retain/send, initialization, finalization and
all existing debts remain applicable. Constants remain provisional under the
existing policy; this annotation does not alter it.

A caller uses the declared interface without entering the callee CFG. Bodies are
checked later by main-first levels. Actual construction, return, cleanup,
convergence, cancellation and lifetime evidence remains saved separately for
memory and backend consumers. The annotation is not itself a physical placement
proof, a constructor-origin witness or a license to fabricate a fresh return.

No formatter is introduced by this change. Generated C++ consumes the normal saved
executable representation; it does not interpret Corbo annotation text.
