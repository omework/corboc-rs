# Guarded callable output roles

**Status: historical internal proof-composition proposal, not implemented.** The
user subsequently chose explicit provisional signature annotations; public
contracts must come from those declarations. Body-derived roles may remain proof
provenance but are not a substitute for the declared interface. See
[Stage 83](../stages/83-return-annotations.md).

The original proposal below is retained for its proof-consumer discussion. Fresh invocation-local
construction entries are implemented in Stage 82. This proposal addresses the
remaining general-contract and proof-consumer boundary; it is not authorization
to enable a second ownership interpreter or to publish assumed proofs.

## Concrete missing connection

A flat construction contract can reserve `self`, initialize its fields and return
it. It cannot describe this complete boundary without replaying control flow:

```corbo
fn choose(flag: bool, a: Data, b: Data) Data {
    if flag { return a; }
    return b;
}
```

The result selects `a` under one predicate and `b` under its complement. Their
restitution links must remain correlated with that selection. A fresh-result
variant also needs the original construction origin, not merely `Data` as its
result type. For example, the hex encoder returns distinct Ok/Err constructions
and its local loop has saved projection and lifetime witnesses. A new arbitrary
Fresh(Result) is not their proof. Entering the encoder CFG to recover those
witnesses is the traversal the level architecture must remove.

Existing Stage 80 proofs preserve these relationships during full interpretation.
The missing part is a declarative, invocation-substitutable boundary *before* a
local proof exists, and a checked connection to that proof afterwards. Merely
running the old analyzer first would violate main-first scheduling.

## Proposed representation

The following is a schema, not compiling Rust or an implemented API. Its guard,
input-region, source-coordinate and proof primitives reuse the existing domains.

```rust
struct CallableStateFunction {
    inputs: Vec<InputInterface>,
    requirements: Vec<Guarded<InputRequirement>>,
    entries: Vec<CreationRole>,
    output: GuardedOutput,
    obligations: Vec<ProofDependency>,
}

// A role is instantiated afresh at each invocation. It is not a storage address
// or a promise to allocate, relocate, or merge physical objects.
struct CreationRole {
    source: CreationSite, // original BodyKey, block, instruction, component path
    ty: TypeId,
    initialization: InitializationRecipe,
}

enum OutputPosition {
    Input(InputRegion),
    Created(CreationRoleId),
    CallResult { invocation: CallSite, role: OutputRoleId },
}

struct GuardedOutput {
    result: Vec<Guarded<OutputPosition>>,
    // Existing guard domain, not independent pointwise sets of possibilities.
    inputs: Vec<Guarded<InputDisposition>>,
    relationships: Vec<Guarded<AcquisitionRelationship>>,
    effects: Vec<Guarded<AccessEffect>>,
}

struct CallProofBinding {
    assumed: ContractId,
    invocation: InvocationPath,
    inputs: Vec<InputBinding>,
    creations: Vec<CreationBinding>,
    output: Vec<Guarded<OutputBinding>>,
    // Deferred reference resolved only to a successful local proof.
    body: BodyKey,
}
```

For choose, the output is `flag -> Input(1)` and `!flag -> Input(2)`.
The dispositions and predecessor relationships use those exact same predicates.
There is no Cartesian product and no synthetic result replacing both inputs.
For a newly constructed result, Created names its actual original creation role;
component acquisitions can still point to formal inputs.

## Construction and application

Candidate construction reads saved typed primitives to derive boundary equations
and source roles, without allocating an ownership state, running the engine or
checking a callee body. Composition refers to another candidate's declared roles;
it never recursively validates that body's CFG. It must not be a renamed copy
of the entire primitive program.

Application substitutes actual positions and instantiates only the entries and
relationships declared by the mapping, through shared primitives. It retains
input predecessor tails, bounds, restrictions and exact invocation identities.
The mapping's size bounds this work; there is no promise of constant time for
creating an arbitrarily large number of output entries.

Later local body validation must establish conformance: every concrete return,
construction, access and nonreturn/suspension effect must have the declared guarded
boundary meaning. Reuse factored interface simulation where applicable, keeping
all original witnesses. A drained level queue or type equality is insufficient.
Recursive references retain the existing complete equation/finalizer discharge;
no depth limit or assumed successful return is introduced.

## Proof consumers and loops

Memory and backend consumers resolve CallProofBinding through saved successful
body proofs and the invocation substitution. They do not execute ownership again
or scan a callee CFG to reconstruct missing ownership facts. The local proof keeps
original internal loop, construction, return, convergence, cleanup, cancellation
and lifetime witnesses once. Each call keeps its own binding and all selected
output origins, even if checking its concrete BodyKey was deduplicated.

An iteration is not one physical instance of a static role. Existing activation,
loop-equation and invocation witnesses qualify that identity. Parent and child
positions must not be collapsed because they share a source site or type.
Physical placement and compiler ABI remain the existing planner's responsibility.

This proposal does not authorize symbolic arithmetic over input lengths or bounds.
Existing primitive semantics can evaluate an explicitly represented narrowing or
finite insertion against actual inputs. A general recurrence that cannot be
represented must remain a reported gap; neither unknown prototype facts nor a
fabricated return may replace it.

## Acceptance before production cutover

- Main completes its contract frontier before any collected body is checked.
- Fresh entries, returned inputs, guarded choices and contained restitution keep
  their exact identity, predecessor and construction provenance.
- Calls produce bindings to local proofs, never nested body graph walks.
- All dependencies, recursive equations, finalizers and substitutions discharge
  transactionally before Program publication.
- Existing source/native regressions remain supported. There is no silent fallback
  to dependency-first analysis or feature-specific validation path.
- The unchanged complete hex client builds and exits 42. Profile it serially with
  the existing stage timer and frozen source hashes. A failed/interim run is not
  evidence of completion or a speedup.
