# Deferred call results in the scope state

Status: proposal for review; not implemented. This addresses general result
application in ownership validation. No new language syntax or ownership rule
is proposed.

## The exact representation gap

The approved per-body identity tables and per-call proof bindings are implemented
in the draft. Stage 86 connects their input fields, entry predicates and original
result origins. They currently connect results that the finite construction
candidate has already built through actual primitive construction recipes.

The working scope's SlotValue can currently be Owned(LabelId), Constant or Vacant.
Owned requires a concrete current ownership position and storage identity. There
is no general result binding that the scope can reason about before a callee's
body proof supplies its actual constructions/returns.

For main's call to four, the declared header supplies Bytes and an independent
result contract. Main must continue checking without entering four. Only four's
later local proof supplies the actual returned root, sequence storage and all
construction/lifetime choices. Inventing a fresh concrete Bytes tree at main's
call would not be that evidence. Copying four's CFG into a recipe would recreate
the body walk.

## Proposed extension

Extend the existing scope slot representation with a deferred call-result binding:

```rust
// Schema only; not implemented Rust types.
enum SlotValue {
    Owned(LabelId),
    Constant(ConstantValue),
    Vacant,
    CallResult(CallResultId),
}

struct CallResult {
    invocation: CallProofBindingId,
    declared_type: TypeId,
    declared_sources: ReturnContract,
}

struct ResolvedCallResult {
    result: CallResultId,
    origins: Vec<Guarded<BodyOutputRef>>,
}
```

CallResultId identifies a compiler result binding, never a source-language
reference, physical payload address, allocation, copied value or assumed
constructor. Common primitives must consume its declared interface facts and
record unresolved body-proof dependencies. They must not treat it as vacant,
manufacture a definitive fresh owner, erase input debts or skip an availability
check. Broad return annotations remain broad for caller enforcement.

After the next levels check the callee, resolve that binding to every actual
saved return/construction origin using qualified invocation identities and guarded
substitution. Keep all original cleanup, loop, cancellation and lifetime evidence.
Distinct coexisting constructions stay distinct. Any missing or false assumption
prevents publication; recursive and finalizer discharge remain mandatory.

Memory/backend consumers read those successfully resolved resources. They do not
run ownership again or relocate payloads. An unresolved binding cannot reach
successful physical planning or code generation. No runtime representation or
storage strategy is selected by this proposal.

## Why review is required

This goes beyond adding metadata to existing completed call receipts: it changes
the operands representable by the live scope and consumed by the shared primitive
engine. AGENTS.md explicitly says the remaining output-role proposal "requires
review before replacing that representation." The previous proof-link approval
does not, by itself, establish this new operand's transition semantics. Review
this extension before implementing dependent state transitions or production
cutover. The existing language rules, retain behavior, assignments and pipeline
remain unchanged while it is under review.
