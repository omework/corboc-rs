# 93 — AST memory mutations

Every language component exposes an inherent method.

```rust
pub fn memory_scope_mutation(&self) -> Option<MemoryScopeMutation>
```

[The producers](../../src/ast/memory.rs) describe one occurrence. They require
no context, never look up a symbol, and never invoke an earlier stage.
[Component registration](../../src/ast/children.rs) checks the method signature
at compile time. Transparent enums forward to the active variant. The structural
`Component` trait is unchanged.

## Reading a mutation

`None` means this occurrence makes no direct storage change. For example, a
function definition does not enter its body and a field declaration does not
allocate an instance. A compound scalar write preserves the current binding.
The operands, access checks and ending actions still matter.

[MemoryScopeMutation](../../src/memory/scope_mutation.rs) identifies values and
bindings by their indexed occurrences. Resolve each ID within its current
evaluation. Successive calls or iterations at one site can have different live
storage. A node ID alone cannot identify a reservation.

| Update | Meaning |
| --- | --- |
| `EnterScope` | Identify the block introducing the child scope, using its own node ID. |
| `Reserve` | Require bounded storage of the resolved layout. A prepared result or inline destination can satisfy the request. |
| `SetInitialized` | Record completion of construction, with the source occurrence for a copy or materialization. |
| `SetBinding` | Attach a label to the evaluated value's existing storage, preserving its identity, bounds and holes. |
| `Batch` | Keep related updates in order. Resolve every prerequisite before applying any part. |
| `Unresolved` | Record the occurrence, source span and specific missing input. |

`ensure_resolved()` reports the first outstanding input, including in nested
batches. It makes no claim about ownership validity, placement safety or page
commitment. A detached occurrence that needs indexing reports
`IndexedOccurrence` instead of supplying a synthetic ID.

## Example

```corbo
fn main() {
    let a = 1;
    let b := a;
}
```

For the declaration of `a`, the scalar initializer requires an independent
value. Its batch requests copy storage, records initialization from the literal
and binds `a`. For `b`, a single binding update names the evaluated use of
`a` on the right. Ownership establishes whether this acquisition is valid and
when restitution occurs. The memory update preserves the address.

A declaration such as `let c = a;` needs the saved RHS disposition because a
name alone does not determine scalar copy versus handoff. A known scalar
assignment such as `x = 2;` needs the destination's initialization facts.
A write can initialize an inline field or update existing live storage.
Explicit `[u8]::SIZE` is a layout expression, while `u64::SIZE` follows the
qualified-name path until resolution. No spelling-based shortcut is used.

## Integration boundary

Flow owns evaluation order. A block reports entry only. A `with` header
includes that entry and its acquisitions once, leaving statements to flow.
Tuple components and capture bindings must be established before aggregate
initialization. A range forwards its existing call. Call sites require saved
invocation and result bindings. Returns and other exits require the selected
edge, surviving values and cleanup evidence before any cursor reset.

[Stage 94](94-memory-flow-planning.md) connects these producers to the
physical planner. Flow supplies the actual execution point. The planner
uses the saved contract, construction and lifetime evidence to select
storage and schedule releases. See [the memory specification](../../MEMORY_ALLOCATION.md#7-memory-planning-representation).

## Verification

Run `cargo test --lib -- ast:: ownership::`. The [source-driven tests](../../src/ast/memory/tests.rs)
use the parser, CST, AST, symbol and type stages. They check wrapper forwarding,
copy and binding identities, aggregate prerequisites, scope entry, formals,
assignment, calls, ranges and returns. They also verify that a symbolic binding
cannot authorize invalid temporary initialization or publish a memory plan.
