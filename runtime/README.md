# Minimal native runtime

A standalone C++17 static library with a C ABI for the compiler's saved memory
and async contracts. It allocates real virtual memory; `CursorModel` remains its
numeric reference. Pool and `A<T>` are std types and have no native special case.

```sh
cmake -S runtime -B build/runtime -DCMAKE_BUILD_TYPE=Release
cmake --build build/runtime
ctest --test-dir build/runtime --output-on-failure
```

Include `corbo/runtime.h` and link `corbo_runtime` plus the platform thread/C++
libraries. CMake propagates the required linkage. ABI version is currently **1**;
this is independent of the sibling project's runtime ABI. Public runtime records
are opaque capabilities and callback metadata, not language object layouts.

`cargo test` also compiles and executes the native tests on Unix (requires a
C++17 compiler; `CXX` selects its executable). CMake additionally checks a genuine
C caller. Explicit `SDKROOT` is honored on macOS. If an installed Apple linker
cannot read a newer default SDK's TAPI format, the Rust harness can select a
compatible installed SDK without modifying system configuration. For CMake,
select it explicitly with `-DCMAKE_OSX_SYSROOT=/path/to/MacOSX.sdk` if needed.

See [Stage 52](../docs/stages/52-native-runtime.md) for lifetimes, memory backing,
async configuration, scheduler replacement, platform evidence and integration
boundaries. [Stage 53](../docs/stages/53-scalar-backend.md) emits synchronous
scalar Corbo programs using this memory ABI; async source callbacks remain work.

The native C ABI is non-throwing in C++. Allocating/runtime operations retain
internal exception handlers and convert uncaught native failures to fatal
runtime diagnostics before they can unwind into generated code.
`corbo_address_pointer` resolves a live bounded virtual span to a non-null
pointer independently of backing; it never commits pages. Only actual checked
access requests backing for its span. See
[backend contracts](../docs/stages/55-backend-optimizations.md).

[Stage 56](../docs/stages/56-composite-backend.md) adds component-link export/import:
address-sized words remain in value cells while exact bounded capabilities stay
in native metadata. Link resolution preserves bounds/liveness and commits no
payload. Generated code still performs actual checked accesses.
