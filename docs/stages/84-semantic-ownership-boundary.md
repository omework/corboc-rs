# 84 — Semantic ownership and physical consumer preparation

[Stage 96](96-flow-memory-state.md) supersedes the separate preparation
and lifetime projection steps. [Stage 99](99-independent-memory-flow.md)
replaces the historical ownership input described here with execution flow,
state and mutations. Executable operands are now prepared in the backend.

The user requested removing memory-planning information gathering from ownership
analysis, retaining the state and its evolution, then profiling full hex again.

Stage 85 subsequently replaced eager derived resource-column histories with
local field journals and saved read views. The semantic and native checks still apply. The timings below are
the historical comparison baseline. See [Stage 85](85-local-ownership-tracking.md).

## Stage boundary

Ownership runs the same sequential evolving-state engine and validates all
reachable acquisitions, mutations, restitution, cleanup, returns, suspension
cancellation and recursive/loop equations. Its saved guarded resource columns,
ordered semantic events, source coordinates, original invocation identities and
certificates remain required for ownership conformance itself. They are semantic
state evolution, not a physical allocation plan. Neither final-state-only
validation nor discarding proof dependencies is permitted.

Ownership no longer derives executable entry metadata, operand/construction/view/
insertion recipes, assignment predecessor operands, executable
cleanup operands, physical exit/suspension inventories, indexed-child capture
inventories, backend metadata updates or callback plans. Those computations are
performed by `memory::ownership_consumers` and `memory::ownership_metadata`, after
the complete successful ownership resource is available.

Native access requirements remain semantic. The executed native-boundary check
uses each saved callable's read/write requirement; removing these facts would
accept inherited-read violations. They are retained independently of physical
preparation, including conditional known-false native branches. C++ emission
reuses the same saved requirements.

`MemoryOwnership` holds the immutable semantic prerequisite and memory-owned
consumer views of each body. Views share the same guarded evolution and identity
allocator; they do not rerun ownership or clone a mutable allocator. Original
semantic proofs and their return/contract certificate pointers remain unchanged.
The memory result owns prepared views; backend emission reads them. Generation
checks still compare the memory result's original semantic prerequisite with the
current Program ownership resource.

Physical capture inventories must use the prepared view. Deferred result and
owner-attached reservation propagation receive that view explicitly. Repeat-reuse
proofs also consume prepared construction witnesses. No empty inventory is used
to infer that a real future has no captured input.

## Verification

The boundary regression starts with source through the ordinary parser, AST,
symbols, types and ownership. It asserts consumer-only data is absent, then runs
MemoryPlanner and checks prepared native/input/exit resources, exact shared
semantic resources and unchanged original contract proof identities. Existing
consumer unit tests now explicitly prepare their views in memory; their original
cleanup, input-mode, restitution, native-read and construction assertions remain.
Normal native and full-client tests establish integration separately.

All 1,527 library tests, 26 normal evolving-pipeline tests, five final native
boundary tests and two driver timing/native tests pass. A broad native run passes
124 cases and retains two existing OWN-063 selector-contract failures; both
reproduce with matching diagnostics in the saved pre-change compiler. That broad
run predates the final semantic-native requirement restoration; the final focused
native/source/library checks include it. No fixture or assertion was removed.
See [verification evidence](../measurements/89-semantic-boundary-verification.json).

The [unchanged full hex profile](../measurements/89-semantic-ownership-profile.md)
completes source-to-native with actual exit 42 and an identical binary hash.
Ownership takes 80.279 seconds, including 60.592 seconds publishing semantic
state evolution. Consumer preparation takes 14.072 seconds inside memory;
total compilation takes 326.253 seconds. This separation is not a material
end-to-end latency fix or a controlled statistical speedup claim. Semantic
evolution recording remains the primary ownership target.

## Profiling

The existing opt-in `CORBO_TIMINGS=1` records the normal stage spans. A new
`memory.ownership_consumers` span measures the preparation moved out of ownership.
Each body runner also emits one aggregated diagnostic row:

```text
corboc-ownership observations declaration count evolution_ns witness_ns
```

Fields are tab-separated. Evolution time covers publishing the committed semantic
state changes; witness time covers recording ordered operation evidence. Both are
inside body evaluation, not additional wall time. Aggregation avoids printing a
span for every primitive event. Diagnostics retain no state snapshots and do not
alter validation or execution. The ordinary full build still runs memory,
constants, backend IR, C++ and native compilation after successful ownership.
