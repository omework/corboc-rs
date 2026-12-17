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
