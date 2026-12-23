# 98 — Callable memory plans and execution locations

## How the body determines placement

Two functions with the same header can have different storage requirements.

```corbo
fn choose(flag: read bool, a: Item, b: Item) Item
#(return: a | b) {
    if flag { return a; }
    return b;
}
```

This body selects existing storage. The caller keeps both reservations.
If the body instead constructs two independent locals and chooses between
them, both locals can be alive together. The same contract permits that
body. The caller supplies two slots before the call. The executed return
selects one. Cleanup precedes reclamation of any unused slot. A hole below
a live slot cannot rewind the cursor.

The [walker](../../src/memory/planner/flow.rs) uses a stack of frames.
Each frame holds its block cursor, pending successors and evolving state.
It starts at main when present, then covers remaining concrete roots.
An invocation suspends the current frame at its continuation. The first
visit to a specialization enters its graph. Further visits keep their own
call sites and share that specialization's plan. An edge to an active body
stays a link. The existing finite placement checks still apply to cyclic
dependencies. Traversing an async body prepares its storage without
executing the future.

## Physical linking

Each returned storage identity is associated with its exit block and a
physical lifetime point. A constructor may reserve a component, then
replace it with a retained input. Following every recorded parent link
would confuse that vacant component with the live input. The linker
selects only the links present at the return point. A static substitution
requires agreement on the supplying input. A conflict keeps a dynamic
projection. The caller's actual bound input supplies the address.

Deferred results use the producer's return places and the indexed children
of the stored descriptor. Forwarding preserves the original creation
site and invocation path. Distinct slots remain distinct. The callee
cannot turn a captured input into a new allocation by returning it.

## Queries

Select a concrete address table through `program.addresses().body(key)`
after checking the optional resources. Each `MemoryLocation` contains the
specialized body, basic block, optional instruction, invocation path,
cancellation source and visit within that coordinate. A missing instruction
identifies the terminator. Use `CoverageSide::Before` or `After` to select
which side of the instruction to inspect.

```rust,ignore
for location in table.coverage().locations() {
    let binding = table.resolve_symbol(symbol, location, CoverageSide::After);
    let coverage = table.coverage().at(location, CoverageSide::After, slot);
}
```

A masked position cannot expose an older binding. A conditional region
keeps its guard and any holes. A location in a different specialization
cannot select this body's local slot by coincidence.

## When a mutation takes effect

The walker indexes visits by flow coordinate when it opens a frame. At a
witnessed instruction, `Frame::apply` resolves the AST mutation and passes
it directly to [FlowState::apply](../../src/memory/planner/state.rs).
A batch runs in order. The next instruction sees the updated symbolic
state. The schedule retains the mutation for inspection. There is no queue
of AST mutations to replay at the end of the function.

Physical placement needs the other exits of the same body. When that body
finishes, the planner selects slots, including caller-supplied result
storage, before the suspended caller resumes. Linking resolves dependencies
across completed plans. The final schedule gives each execution coordinate
its reservations before the instruction and releases after its effects.

## Action history and physical events

```corbo
fn main() i64 {
    let n = 42;
    return n;
}
```

The assignment in this example has three ownership actions, `Read`, `Copy`
and `Move`. The literal and destination already have storage. The assignment
updates the binding and initialization state without a physical reserve or
release. Its memory event list is empty. The instruction still executes.

The earlier plan emitted one pair of ownership indices per action and one
triple per cancellation action. Tests required the pairs even though the
backend consumed the operations separately. The physical event stream now
records only scope entry, reserve, pin, unpin, component binding, release
and reset. Each cancellation outcome retains its own settlement. An empty
settlement never suppresses a finalizer. The backend executes cleanup
before releasing the selected storage. See [lowering](../../src/backend/lower.rs)
and [cancellation tests](../../tests/support/backend_async.rs).

Both `StepPlan` and `SequenceInsertion` use `MemoryLocation`. The indices
in `InstructionMemoryPlan.steps` select entries in this body's own memory
plan. They carry no ownership action numbers.

## Subsequent change

This version still opened the semantic proof to obtain visits, construction
operands and exits. [Stage 99](99-independent-memory-flow.md) removed those
reads. The location API and storage event ordering above remain current.

See the [full hex profile](../measurements/102-callable-memory-flow.md).
