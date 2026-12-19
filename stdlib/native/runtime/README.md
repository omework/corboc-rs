# Minimal native runtime

A standalone C++17 static library with a C ABI for the compiler's saved memory
and async contracts. It allocates real virtual memory; `CursorModel` remains its
numeric reference. Pool and `A<T>` are std types and have no native special case.

```sh
cmake -S stdlib/native/runtime -B build/runtime -DCMAKE_BUILD_TYPE=Release
cmake --build build/runtime
ctest --test-dir build/runtime --output-on-failure
```

Include `corbo/runtime.h` and link `corbo_runtime` plus the platform thread/C++
libraries. CMake propagates the required linkage. ABI version is currently **3**;
this is independent of the sibling project's runtime ABI. Public runtime records
are opaque capabilities and callback metadata, not language object layouts.

`cargo test` also compiles and executes the native tests on Unix (requires a
C++17 compiler; `CXX` selects its executable). CMake additionally checks a genuine
C caller. Explicit `SDKROOT` is honored on macOS. If an installed Apple linker
cannot read a newer default SDK's TAPI format, the Rust harness can select a
compatible installed SDK without modifying system configuration. For CMake,
select it explicitly with `-DCMAKE_OSX_SYSROOT=/path/to/MacOSX.sdk` if needed.

See [Stage 52](../../../docs/stages/52-native-runtime.md) for lifetimes, memory backing,
async configuration, scheduler replacement, platform evidence and integration
boundaries. [Stage 53](../../../docs/stages/53-scalar-backend.md) emits synchronous
scalar programs. [Stage 61](../../../docs/stages/61-backend-completion.md) emits async
creation, poll/resume, await and typed cleanup callbacks through the same pipeline.
Native fixtures drive generated callbacks while std executor source APIs remain
separate work.

The native C ABI is non-throwing in C++. Allocating/runtime operations retain
internal exception handlers and convert uncaught native failures to fatal
runtime diagnostics before they can unwind into generated code.
`corbo_address_pointer` resolves a live bounded virtual span to a non-null
pointer independently of backing; it never commits pages. Only actual checked
access requests backing for its span. See
[backend contracts](../../../docs/stages/55-backend-optimizations.md).

[Stage 56](../../../docs/stages/56-composite-backend.md) adds component-link export/import:
address-sized words remain in value cells while exact bounded capabilities stay
in native metadata. Link resolution preserves bounds/liveness and commits no
payload. Generated code still performs actual checked accesses.

The backend completion work also registers immutable program-lifetime spans via
`corbo_address_static`. Their bounded views use the same liveness, alignment and
derivation checks. `corbo_address_read` permits reading such storage; mutable
access rejects. Static spans consume neither datastack cursor capacity nor page
commitment. Their backing must remain valid for the program's lifetime.

Component bindings carry their source stack and bounded capability as native
metadata. This permits a descriptor in one workspace to designate validated
storage in another without making arbitrary foreign capabilities importable.
Disposition bits transport saved definitive/temporary facts. Clear/release removes
the corresponding metadata; these operations do not perform language cleanup
or extend a source stack's lifetime. See the
[completion ledger](../../../docs/stages/61-backend-completion.md).

ABI 3 adds CorboPositionBinding: initialized current bounds and optional original
growth authority in compiler-managed native metadata. Empty initialization keeps
the full usable reservation separately from its zero-length current view. Range
bindings have no growth limit. Prepare checks the adjacent span without touching
payload; commit publishes after caller-proved construction and rejects stale,
foreign, nonadjacent or excessive spans. Ordinary rebind/clear/release removes
growth authority. The source sequence descriptor remains two words. These
resources do not infer ownership or extend lifetimes. See
[Stage 72](../../../docs/stages/72-native-growing-bounds.md) for native/source tests
and the separate unfinished executable append boundary.

ABI 2 makes `corbo_task_take`, `join` and `block_on` return a
`CorboTaskResult` bounded binding. Its output record is native metadata, not a
caller-supplied language value destination. Generated take callbacks transfer the
already constructed result binding. They never relocate its payload. The saved
memory plan retains/releases the result's reservations independently of the
consumed frame and closed task workspace. Unit returns an empty binding. Failure
leaves that record empty. A binding into the soon-closed task workspace or a frame
that the runtime releases is rejected. Stored obligations remain a responsibility
of the generated typed plans, not of this opaque native record.

Native tests verify frame destruction followed by result access, stable result
bounds across scratch reservations and runtime shutdown, and explicit later result
release. These kernel tests do not claim async source emission is complete.

The caller reserves result storage before invocation or future creation. The
output payload is separate from the future state: only its compiler binding is
stored there. Taking a result selects existing storage, without a partial
definitive move from the future or a replacement buffer supplied by an executor.
ABI 2 also preserves existing immediate operands and root disposition in native
metadata. **The whole constant model remains provisional and to be challenged.**

Component cells also preserve immediate immutable operands using `CorboOperand`,
the same bounded-or-immediate native record used by task results.
`CorboTaskResult` is an alias with the unchanged ABI 2 layout. Constants have no
ownership address, definitive disposition or payload reservation. Ordinary
bindings retain their exact source capability; replacement/clear/release removes
old metadata. See [Stage 62](../../../docs/stages/62-backend-execution-gaps.md).
The whole constant model remains **provisional and to be challenged**.
