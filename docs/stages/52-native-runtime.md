# 52 — Minimal native memory and async runtime

## Scope and implementation

The standalone [C++17 library](../../stdlib/native/runtime/CMakeLists.txt) exposes a versioned
[C ABI](../../stdlib/native/runtime/include/corbo/runtime.h). It implements real virtual memory
and task execution, alongside the existing numeric reference model. It does not
parse Corbo, run compiler passes, validate language ownership again, or infer
runtime behavior from nominal type names. Pool and `A<T>` remain std facilities.

[Stage 53](53-scalar-backend.md) emits synchronous scalar programs using this
memory ABI. [Stage 61](61-backend-completion.md) adds generated deferred machines,
yield/resume, await and typed cancellation callbacks. Native fixtures drive those
source-generated callbacks; public std executor/scheduler bindings remain std work.

| Layer | Responsibility |
| --- | --- |
| Saved type/ownership/memory/constant resources | Types, actual layouts, placement, accessible ownership, initialization and finalization plans |
| Backend | Emit control flow, checked accesses and typed callbacks using those resources |
| Native memory kernel | Stable reservations, bounded access, page backing, storage leases, release/reset/reclamation |
| Native task kernel | Lazy task identity, exclusive polling, ready/wake/completion transitions, callback ordering and worker lifetime |
| std | Pool/A allocation policies, synchronization, I/O adapters and public executor/handle contracts |

Runtime metadata uses private native containers/locks. Corbo values must still
use the compiler ABI and SIZE/ALIGN; a backend must not substitute `sizeof` of
native metadata or embed a CorboAddress record into a language descriptor.
Capabilities travel through the compiler/runtime's hidden storage bindings.
The language sequence descriptor remains backing-address plus initialized length.

ABI 3 also preserves original growth authority alongside initialized current
bounds in shared native position metadata. Range derivation does not inherit
that authority. See [Stage 72](72-native-growing-bounds.md) for prepare/commit,
source-backed integration and verification; source append emission is separate.

## Memory primitives and bounds

[Memory implementation](../../stdlib/native/runtime/src/memory.cpp) uses an opaque CorboStack.
Stack, slot, view and mark identities are globally unique in the process.
CorboAddress contains stack/slot/view IDs; size, offset and alignment live in
immutable runtime view records. Derivation checks the entire requested span
against its parent view and cannot widen it. Access additionally checks liveness,
checked arithmetic and actual absolute-address alignment. Stale/foreign IDs,
invalid alignment, capacity and bounds failures terminate with a runtime diagnostic.

`corbo_stack_reserve(size, alignment, tail)` implements the reference model's
`reserve_guarded`: claim aligned usable bytes followed by a forbidden tail, with
at least one identity byte charged for zero-size storage. Backend calls translating
`reserve_record` must include its saved/checked end padding in the tail charge,
as the reference executor does. Every region/backing reservation uses this same
kernel. No separate region allocator, region-name recognition or hole index exists.

Reservation and address inspection/derivation commit no payload. Only
`corbo_address_access` makes pages accessible, after validating the full byte span.
Commitment does not construct a value or authorize reading uninitialized storage.
Caller/generated code retains those responsibilities.

`corbo_address_pin/unpin` are storage leases, not a second language ownership
model. Pins prevent releasing a frame while a task can access it. Release requires
the entire reservation, no pins, and caller-completed finalization. It trims only
the dead top suffix, respecting the nearest active mark. An ordinary interior hole
is never indexed or reused. Marks reset in LIFO order and reject crossing live
storage. Closing a stack with live reservations rejects.

## OS backing and forbidden tails

[Platform implementation](../../stdlib/native/runtime/src/platform.cpp) reserves a page-rounded
virtual range plus a final inaccessible guard page:

- POSIX uses anonymous PROT_NONE mappings, mprotect for accessible pages, and
  replacement anonymous PROT_NONE mappings **only within its own reserved range**
  to discard dead backing without changing addresses.
- Windows uses VirtualAlloc MEM_RESERVE/MEM_COMMIT and VirtualFree
  MEM_DECOMMIT/MEM_RELEASE for the corresponding operations.

The implementation queries the actual page size. Accessible pages are stored as
sparse coalesced ranges, not a virtual-capacity-sized bitmap or committed prefix.
An access after a large unused reservation commits its own pages only. Stats count
these runtime-accessible pages, not measured physical RSS; the OS can still fault
physical pages in on first actual use.

Complete pages inside a forbidden tail remain inaccessible, including when a new
reservation reuses previously committed dead storage. A raw C guard-page test faults
in an isolated process. Subpage tails share physical pages where necessary and are
protected by mandatory bounded checks; the runtime does not claim subpage hardware
protection. Source code must not bypass these checks with raw C pointer arithmetic.

Release/reset retain backing. `corbo_stack_reclaim` discards only complete dead
suffix pages, retaining live boundary pages and the virtual mapping. Reuse preserves
existing live addresses. Counter overflow and OS failures are fatal.

Platform API references: [POSIX mmap](https://man7.org/linux/man-pages/man2/mmap.2.html),
[VirtualAlloc](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-virtualalloc),
[VirtualFree](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-virtualfree).

## Configuration and the sibling runtime reference

The sibling `../corbo-lang` working tree was inspected at HEAD `5e61023`, including
its untracked `runtime/cpp/tasks.hpp` and `runtime/cpp/memory.hpp`, plus
`docs/ASYNC_MULTITHREAD_RULES.md`, `docs/ASYNC_API.md` and
`docs/CONFIGURATION_CONSTANTS.md`. It is a design reference, not a build dependency
or an ABI-compatible library. The current repository's revised rules take priority
where older reference sections use references, branch annotations, synchronization
annotations or automatic typed frame pools.

Adopted contracts: lazy capture/state creation, stable frames, a scheduler that
polls outside its queue lock, remembered wakeups during polling, local child awaits,
separate blocking execution, explicit completion/result cleanup and startup
scheduler replacement. The current C++ reference defaults poll workers to online
CPU count and datastack capacity to available memory per CPU; those defaults are
used here rather than the older C reference's fixed worker array.

```c
CorboRuntimeConfig config = {
    CORBO_RUNTIME_ABI_VERSION,
    2,              /* poll workers; zero selects online CPU count */
    16 * 1024 * 1024 /* per-task datastack capacity; zero selects native default */
};
CorboRuntime *runtime = corbo_runtime_open(config);
```

The zero capacity default is resolved on the target machine using available
memory divided by online CPU count. It reserves addresses rather than that amount
of RAM. A task workspace is opened lazily on its first poll and keeps that capacity
and mapping across suspension/migration. Default poll workers start lazily on first
spawn. Blocking tasks run on separate dedicated threads.

[Rust RuntimeConfig::from_program](../../src/runtime.rs) reads the current saved
selected entry module's datastack policy without invoking memory planning or querying the compiler
host. It leaves native defaults as zero; explicitly configured zero source capacity
rejects. Region capacities and nearest-block overrides remain saved per-reservation
allocation data, passed as reservation extents; no native region configuration
object changes existing values after a transfer.

Worker count is an explicit startup ABI setting, not a new annotation.
The sibling's configurable/override specialization mechanism is **not** ported by
this change. Legacy async-pool/branch/join annotations remain unsupported/removed;
there is no automatic frame pool or compiler spelling-based pool recognition.

## Task identity and callbacks

[Task implementation](../../stdlib/native/runtime/src/async.cpp) creates control metadata and pins
caller-supplied stable frame storage. Capture initialization must already have been
performed by the caller's validated lowering. Creation never polls the body.
Callbacks receive the task's frame capability and a stable task workspace:

| Callback | Contract |
| --- | --- |
| poll | Resume generated state; return Pending, Yield, or Ready |
| take | Transfer the actual result’s bounded binding, preserving its storage |
| drop | Finalize remaining captures/state/result for its explicit destruction reason |

Raw callback frame pointers do not commit an entire frame or confer initialization
permission. Generated callbacks must access the actual spans through bounded
operations. The native tests use private native fixture frames; these are not a
language layout definition.

When `release_frame=1`, cleanup consumes the whole frame reservation after the
typed drop callback and unpin. Inline frames use zero and leave reservation release
to the caller's plan. The containing stack must outlive the task; a pin does not
promote its lifetime. Captures/locals/result finalization and restitution remain
compiler-generated operations, not runtime field inspection.

`block_on` drives an inactive future on the calling thread, allowing non-send
futures. Worker/blocking dispatch requires compiler-certified `is_send`; it does
not require every async future to be send. Send certification must use the saved
input/stored-state facts. Task addresses remain stable even when different poll
workers resume it. A mutex-protected running flag forbids concurrent polls.

`poll_child` executes an inactive child within the parent's current poll and carries
the same root waker through nested awaits. It does not launch a non-send child onto
workers. `task_wait` registers completion of an already launched handle under the
same lock as its ready check. Wakers hold runtime/task IDs, not pointers into freed
frames; duplicate notifications coalesce and stale task IDs are ignored while the
runtime lives. External wakers must not outlive the runtime itself.

## Completion, abandonment and replacement scheduler

Ready state retains frame/result storage until its owner consumes or drops the
handle. `take` consumes it once: result movement precedes typed cleanup and storage
release. `join` waits for launched completion; `block_on` drives and then consumes.
Launch/take/join status is 1 on success, 0 on launch failure; failed launch does not
write a result and cleanup receives LaunchFailed. Storage/access failures are fatal.

Dropping an unstarted future invokes Unstarted cleanup without running its body.
Dropping a quiescent directly awaited child invokes Suspended cleanup. Dropping a
launched handle abandons it: execution continues and completion runs cleanup once,
without extracting a result. Runtime close requires all owning handles consumed or
dropped, drains abandoned work, then stops/joins workers. A permanently parked
abandoned task still requires its external operation to make progress; this minimal
kernel does not invent forced cancellation of arbitrary native operations.

Scheduler replacement is installed once by the startup thread before first launch
or local driving. Spawn/blocking/wake hooks are serialized and enqueue-only; polling
inside a hook rejects. A replacement drives tasks through `corbo_task_poll` outside
hooks. It can start poll workers with `corbo_runtime_start_worker`; runtime records
and joins those threads after the replacement's stop hook signals exit. Callback
state must outlive that shutdown. The default scheduler's queues and blocking policy
are bypassed, while common identity, wake, completion and cleanup remain enforced.
The reference's direct-main installation rule would need source-binding validation;
the native ABI enforces startup thread/order, not Corbo source locations.

## Build and verification

See the [runtime build guide](../../stdlib/native/runtime/README.md). CMake builds a standalone
static library, a native regression executable and a genuine C ABI caller.
[Cargo integration tests](../../tests/runtime.rs) build and run the native suite,
exercise fatal failures in subprocesses, and compare actual cursor/backing
transitions with the shared CursorModel using the actual OS page size.

Evidence on macOS ARM64 includes sparse real accesses, physical guard faults,
reused tails, live-reset/pin rejection, lazy/non-send local execution, remembered
wakeups, blocking isolation, root/child and completion waits, suspended cleanup,
result lifetime, custom scheduling/registered worker shutdown and contended polls.
Release-mode native tests keep their checks enabled. UBSan execution passes.
ASan cannot initialize on this host: a trivial independently compiled probe also
hangs before main, so no successful ASan run is claimed. Linux/Windows platform
branches are present but were not executed here.

No network/timer reactor, channels/mutex std implementation, source runtime API
bindings, compiler bootstrap/emitter, general allocation escape policy or std
Pool/A implementation is claimed. Pending operations can register an external
waker; OS-specific I/O providers remain std/runtime follow-up work. The existing
constant ownership policy remains provisional, to be challenged; native execution
does not amend it or add runtime copies/ownership privileges.

The native C ABI is non-throwing in C++. Allocating/runtime operations retain
internal exception handlers and convert uncaught native failures to fatal
runtime diagnostics before they can unwind into generated code.
`corbo_address_pointer` resolves a live bounded virtual span to a non-null
pointer independently of backing; it never commits pages. Only actual checked
access requests backing for its span. See
[backend contracts](55-backend-optimizations.md).

Component-cell address export/import and native metadata are documented in
[Stage 56](56-composite-backend.md). Address words remain subject to proved
lifetimes; exact imported bounds and actual access checks are preserved.

## ABI 2: caller-reserved output and transferred result bindings

The caller's planned datastack scope reserves output storage before a call,
including before future creation. It is separate from the future's state layout;
the future holds only a compiler binding. Completion never performs a partial
definitive move out of a future field. The reservation does not initialize an
output, commit pages or execute the lazy body.

`CorboTaskResult { stack, address, constant, is_constant, definitive }` transports
the actual bounded result binding or an existing immediate operand, with its saved
root disposition. Unit uses an empty binding. `take`, `join` and `block_on` accept
a pointer to this native metadata record. They initialize it empty and leave it
empty on launch failure. This record supplies no replacement payload destination
at take time. The runtime does not allocate, copy or finalize language results.

Generated code constructs fresh outputs in their previously supplied storage.
An acquired output keeps its original binding and obligations. The take callback
supplies the selected binding before ordinary drop finalizes remaining state and
closes the task workspace. A result in that workspace or in a frame about to be
released is rejected. Static capabilities normalize to their program-lifetime
storage context before these checks. **The entire constant policy remains
provisional and to be challenged.**

Native kernel tests verify result survival after frame cleanup, scratch allocation
and runtime shutdown, followed by explicit storage release. Source-generated
callback tests additionally cover lazy creation/drop, suspension, child await,
retained capture cleanup, concrete generic methods and immediate/static operands.
The saved compiler plan controls reservation lifetimes and typed finalization;
the native result record does not infer a storage or ownership policy.

## Shared component operand transport

Component cells and task outputs share `CorboOperand` native metadata.
`CorboTaskResult` remains an alias with the unchanged ABI 2 layout. A bounded
operand preserves its stack/capability; an immediate constant preserves bits
without a source ownership address or payload reservation. Operand registration
and lookup perform bounded checks without page commitment. Clear/release erases
both forms. These operations transport proved facts; generated typed code still
performs restitution/finalization. See [Stage 62](62-backend-execution-gaps.md).
The constant policy remains **provisional and to be challenged**.
