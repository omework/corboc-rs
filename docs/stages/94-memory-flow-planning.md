# 94 — Scope planning and conditional return storage

[MemoryPlanner::plan](../../src/memory/planner.rs) builds one physical plan
per concrete `BodyKey`. A branch selects instructions in that same plan.
The caller supplies storage before entering the callee and receives the
selected binding after the callee has completed its exit actions.

## From AST to an execution point

[The AST](93-ast-memory-mutations.md) identifies source occurrences. One
declaration can produce several instructions. Only the instruction that
performs the initialization consumes the declaration's storage update.

[Flow preparation](../../src/memory/planner/flow.rs) visits the saved
graph from entry in depth-first order. It processes child scopes as reached,
keeps shared continuations once and stops revisiting blocks at back-edges.
A fresh execution of a block can create a fresh reservation instance.
A cycle alone never proves that one slot can serve all iterations.

| Source operation | Saved information used by the planner |
| --- | --- |
| Enter a block | The AST entry and the introduced scope identify the lexical block. The saved activation distinguishes dynamic instances. |
| `let x = 1;` | The AST requests reservation, scalar initialization and a binding. The destination can already have supplied storage. |
| `let y = x;` | The saved RHS effect for this concrete instruction distinguishes a scalar copy from a handoff. |
| `let t := x;` | A binding names the evaluated source. Its storage and existing restitution link survive. |
| Call or return | The invocation and exit witnesses identify concrete inputs, destinations, surviving dependencies and construction sites. |
| Unwind or cancel | Scope membership, pins and validated action order determine when the cursor can retreat. |

Only direct updates are stored in `InstructionMemoryPlan.mutation`.
Operations requiring multiple physical records use the instruction's site,
call and step indices and the block's exit table. An absent direct mutation
can still have an invocation, cleanup or reservation. The planner rejects a
missing RHS proof, disagreement with a direct AST update or incompatible
reservation schedules at a shared execution point.

## State and publication

[ScopeStack](../../src/memory/planner/scope.rs) indexes entry reservations
by `ScopeInstance`, construction reservations by proof step and resident
addresses by reservation. The shared address table maps values to places.
`ScopeRange` records the entry mark and the current top symbolically.
Concrete cursor positions belong to the running datastack.

[Stage 95](95-memory-planning.md) indexes the reservations affected by each
edge and checks all their surviving members. A reset crossing a live member fails planning. Ordinary exits and cancellation
use the same check. A suspended scope remains live. Cleanup and restitution
retain their original proof coordinates and order.

After resolving supplied destinations, linked storage and future requirements,
the planner freezes the following tables in [BodyMemoryPlan](../../src/memory/mod.rs).

- `blocks[block].instructions[index]` and `terminator` contain the ordered
  executable reservations and releases. Step indices keep every corresponding
  proof alternative. The backend executes the instruction once.
- `roots` identifies the physical resource for equivalent reservation witnesses
  at one site and invocation path.
- `candidates` groups exits by returned value identity. Each `ExitMemoryPlan`
  keeps the original exit index and selected place. Two exits can name the same
  value. Two distinct values can also share a place if their lifetimes exclude
  one another.
- A call point's `result_slots` lists the independent local slots eligible for
  release on that call's return. The list follows reservation order.

A call can also install storage into an existing input while returning unit.
[Requirement linking](../../src/memory/planner/owned.rs) charges the additional
storage to the input's existing reservation when all witnesses agree on that
local holder. Distinct calls keep their invocation paths. This rule cannot
infer storage reuse across a loop or pick one of several possible input roots.

## Two live candidates

```corbo
fn choose(x: i64, y: i64) Item {
    let a = Item::new(x);
    let b = Item::new(y);
    if a.n > b.n { return a; }
    return b;
}
```

Both values must exist for the comparison. The caller reserves two slots.
The callee constructs directly in them, evaluates the comparison once,
finalizes the unselected value and transfers the survivor's binding.
[Lowering](../../src/backend/lower.rs) emits `ReleaseUnselected` after the
call. [C++ emission](../../src/backend/cpp.rs) checks the selected stack and
slot against the supplied resources before releasing anything. Equal numeric
addresses alone cannot identify a reservation. The release runs no destructor.

| Selected binding | Immediately after the call | After the survivor ends |
| --- | --- | --- |
| Lower slot A | Release B and rewind to the end of A | Reclaim A |
| Upper slot B | Release A, leave the cursor above B | Reclaim B and the hole below it |

The table assumes no other live storage above the slots. Interior holes
remain unavailable. Reserving either slot commits no payload pages. Page
reclamation is independent of cursor movement.

Early release applies only when every invocation witness agrees on the same
complete set of locally supplied, independent synchronous result slots.
The primary destination must be reserved at this call. Each additional
slot needs an exact attachment with compatible layout and lifetime. An
input relationship, projection, forwarded place, deferred result, outside
dependency or ambiguous mapping keeps the ordinary proved release schedule.
There is no physical copy fallback without a separate relocation proof.

## Verification

Run the following from the repository root.

```sh
cargo test --lib -- ast::memory:: memory::result_tests:: memory::planner::
cargo test --test evolving -- physical_interference one_declared_result
cargo test --test backend -- conditional_result_cleanup conditional_returns_use caller_reserves_distinct forwarded_result_choices async_return_choices known_variant_return linked_requirements_forward_through_input_calls constructs_and_reads_fixed branch_initialization_and_repeated evolving_loop_reentry
```

[Planner tests](../../src/memory/result_tests.rs) check address identity,
uncommitted reservations, both cursor outcomes, shared destinations, nested
forwarding, repeated exits, scalar updates and input restitution.
[Native tests](../../tests/support/backend_composites.rs) compare live
candidates and exercise both selections. The cleanup trace `XAXXBX` marks
destruction with `X` and the caller's first observation with `A` or `B`.
Each unselected value ends before its marker and each survivor ends after it.
See [MEM-022](../ISSUES.md#mem-022--conditional-return-storage) for the
broader suite's original failures and [Stage 95](95-memory-planning.md)
for subsequent coverage.
