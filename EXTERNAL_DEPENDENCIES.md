# Corbo — External Dependency Strategy

**Initial scope:** Native Corbo packages and C/C++ dependencies built with
CMake. Additional build systems and package managers may be supported
incrementally according to actual adoption needs.

## 1. Objective

**Using Corbo should not mean starting from scratch.**

Corbo should be usable without requiring developers to abandon existing
libraries or wait for an entirely native ecosystem to emerge.

The preferred public interface remains a native Corbo package. Such a
package may encapsulate existing C or C++ code as an implementation
dependency and expose a Corbo API with explicit ownership contracts.

A developer consuming that package should not need to understand or
manually invoke the external library's build system.

The integration is an adoption strategy as much as a compilation
facility. Existing libraries can be reused immediately, while native
Corbo implementations may replace them progressively behind compatible
public interfaces.

## 2. Preserve the existing package model

The compiler already manages packages and dependencies through TOML
manifests. Dependencies can be obtained from Git repositories or local
directories.

Reuse this infrastructure. Do not introduce a separate package manager
for native dependencies.

A dependency source and its build system are independent properties:

- Source: a Git repository or a local directory.
- Project kind: native Corbo, CMake, or a supported future external
  project kind.
- Build configuration: the target, options and platform-specific
  configuration needed to consume that project.

The external project does not need to adopt Corbo's manifest format.

After resolving the source directory, prefer the existing native Corbo
project detection. If no native manifest is present, detect a CMake
project through its CMakeLists.txt. A manifest may explicitly specify
the external build kind or a project subdirectory when automatic
detection is insufficient.

If a repository contains both a native Corbo package and a CMake
project, a request to consume the native package must preserve its
Corbo manifest and use its own declared dependencies. Do not silently
bypass the wrapper's public interface or ownership contracts.

## 3. Division of responsibilities

```text
Corbo manifest
    -> Resolve dependency sources
    -> Resolve native Corbo dependency graph
    -> Detect or select project kind
        Corbo -> Existing corboc build pipeline
        CMake -> External CMake build
    -> Collect validated native artifacts and usage requirements
    -> Compile Corbo-generated C++
    -> Link final executable or library
```

Corboc is the integrated tool responsible for native Corbo builds,
dependency resolution and final orchestration. It does not need to
reimplement CMake, Make, Ninja or another external build engine.

CMake remains responsible for configuring and building its own project,
including its own declared native dependencies. Its selected build
engine, such as Ninja or Make, is an internal detail of the external
build. The native Corbo build pipeline does not require either tool
merely because an external project may use it.

If an external project requires another tool, package manager or SDK,
the initial implementation may require that prerequisite to be
available and report a clear diagnostic if it is missing. Supporting
CMake does not automatically make every CMake-based project buildable.

## 4. Initial CMake integration

Implement the simplest reliable workflow first.

1. Retrieve or locate the dependency using the existing package
   resolver.
2. Select the directory containing CMakeLists.txt.
3. Create an isolated, out-of-source build directory.
4. Configure the project with the appropriate C/C++ toolchain, target,
   build configuration and explicitly supplied CMake options.
5. Build the required library or libraries.
6. Collect their actual artifacts and public usage requirements.
7. Make those requirements available to the Corbo compilation and
   final link.
8. Cache successful builds and invalidate them when relevant inputs
   change.

Illustrative commands for a single-configuration toolchain:

```sh
cmake -S "$source" -B "$build" \
    -DCMAKE_BUILD_TYPE=Release

cmake --build "$build" --target "$target" --parallel
```

Where a project exposes suitable install rules, an isolated installation
prefix can be useful:

```sh
cmake --install "$build" --prefix "$stage"
```

Installation is optional and project-dependent. For multi-configuration
generators, select the appropriate configuration at build and install
time. Cross-compilation uses the appropriate target toolchain
configuration rather than the host toolchain by default.

These commands illustrate the workflow; they are not a mandatory
command-line template for every CMake project. Pass process arguments
directly, without assembling arbitrary shell command strings.

Do not modify the dependency's repository or global system installation
to obtain its build products.

### 4.1 Configuration in the Corbo manifest

The exact syntax must follow the manifest schema that already exists
in corboc. The following is illustrative, not a new finalized schema:

```toml
[dependencies.mylib]
git = "https://github.com/example/mylib.git"
tag = "v1.0.0"
build = "cmake"
targets = ["mylib"]

[dependencies.mylib.cmake]
BUILD_SHARED_LIBS = false
BUILD_TESTING = false
```

A local source directory uses the existing local dependency format
instead of the Git source.

The manifest should be able to describe, when needed:

- Project/build kind and optional source subdirectory.
- One or more CMake targets to build and consume.
- CMake cache variables and target toolchain configuration.
- Explicit output or usage requirements when automatic discovery is
  insufficient.

Favor automatic detection and ordinary project defaults. Explicit
configuration is available for projects that need it, not a mandatory
burden for all consumers.

Options like BUILD_SHARED_LIBS and BUILD_TESTING only have the intended
effect if the particular external project honors them. Do not assume
that every CMake project supports the same conventions.

### 4.2 Artifacts and usage requirements

An external dependency is successfully built only when the required
linkable artifacts and their usage requirements are available.

A conceptual result is:

```text
NativeDependency
    source_identity / resolved_revision
    target_identity / build_configuration
    library_artifacts
    public_include_directories
    required_compile_definitions_and_options
    transitive_link_requirements
    runtime_shared_library_requirements
```

This is an interchange representation for corboc, not a new public
package format.

A dependency may produce static libraries, shared libraries or only
headers. A CMake target may also propagate include directories,
definitions, link libraries and other usage requirements.

Do not discover an arbitrary .a or .so by scanning the build directory
and assume that it represents the requested library. Use project-provided
exported targets or suitable CMake build metadata when available. The
CMake File API can assist in discovering configured target artifacts;
it is not by itself a universal substitute for consuming CMake target
usage requirements.

For the initial implementation, it is acceptable to describe the
required artifacts, include paths and extra link requirements explicitly
in the package wrapper when they cannot be reliably extracted.

Reject unsupported or ambiguous integrations with an actionable
diagnostic instead of emitting a link command known to be incomplete.

Support a modest initial set of projects correctly before attempting
fully automatic consumption of arbitrary CMake targets. Static
libraries with explicit, complete usage requirements are a practical
starting point; this does not exclude other library forms from the
architecture.

### 4.3 Compatibility and caching

The external artifact must be compatible with the Corbo backend and
target environment. In particular, account for architecture, OS,
target toolchain, relevant ABI settings, C++ runtime, build
configuration and the chosen static/shared linkage model.

Cache native builds according to the actual build inputs, including
the resolved Git revision or local source state, target and compiler
configuration, CMake settings and external dependency inputs where
they can be tracked.

Do not reuse an incompatible artifact merely because two dependencies
have the same name or version. Do not treat a moving Git branch as
an immutable revision. Local changes must invalidate affected builds.

Corbo's own package graph does not replace the build or dependency
graph managed internally by CMake. Two native dependency trees may
have conflicting link requirements; diagnose conflicts instead of
claiming universal resolution in the initial implementation.

Git retrieval and native build execution are separate actions.
Configuring or building an external project can execute code supplied
by that project. Treat third-party build definitions as executable
inputs, use isolated build directories, and do not assume that
isolation of output files is a security sandbox. The detailed trust
and sandbox policy is deferred; the first integration must not
advertise untrusted native builds as safe.

## 5. Native code interoperability is a separate concern

Successfully compiling and linking a C or C++ library does not mean
that Corbo automatically understands its semantics.

A native interface still requires the declarations and contracts
necessary to call its functions:

- Function signatures, calling convention and ABI-compatible types.
- Data representation and allocation/destruction responsibilities.
- Ownership transfer, restitution and read restrictions.
- Sharing, concurrency and any external retention of storage.
- Failure and exception behavior at the language boundary.

These obligations are especially important because external code may
retain addresses, mutate shared memory, call back into Corbo, or
allocate and release storage outside Corbo's datastack model.

The compiler cannot infer the truth of an arbitrary external
implementation's ownership behavior merely from a header or build
configuration.

The wrapper must express an accurate contract or use the existing
explicit unchecked boundary when the operation cannot be statically
validated. Native aliases must not be presented as ordinary exclusive
Corbo possessions unless the exclusivity guarantee actually holds.

Do not free an externally allocated resource using an incompatible
Corbo allocator. Where an external resource requires its own destructor
or release function, the wrapper must preserve that requirement.
Likewise, C++ exceptions must not escape into a backend path whose
contract assumes no exceptions.

Start with explicitly declared and reviewed native interfaces. A
future binding generator may derive declarations from headers, but it
must not fabricate ownership contracts.

This document does not finalize new FFI syntax or expand the ownership
rules. It separates build interoperability from semantic interoperability.

## 6. Native Corbo packages are the preferred interface

The intended user experience is a normal Corbo package dependency,
even if that package internally builds a C or C++ library.

```text
Application written in Corbo
    -> Corbo package: database
        -> Native C dependency: database engine (CMake)
        -> Corbo bindings and ownership contracts
        -> Public Corbo API
```

The package maintainer manages the native integration once. Every
consumer benefits from that work transitively.

The package may later replace its native dependency with a Corbo
implementation without changing its public API, provided the behavior
and contracts remain compatible.

External projects can also be explicitly declared where low-level
integration is needed. The preferred ecosystem nevertheless consists
of reusable Corbo packages, not applications repeatedly writing their
own native build configuration and FFI wrappers.

## 7. Incremental extension

Begin with one external build integration: CMake.

No elaborate adapter framework or universal package manager is required
before this first implementation works. Keep the existing source
resolution, build selection and artifact collection responsibilities
separate. That gives subsequent integrations a natural extension
point.

Potential future integrations, based on actual library needs:

| Project configuration | External tool |
| --- | --- |
| Makefile | Make |
| configure / configure.ac | Autotools |
| meson.build | Meson |
| conanfile.py or conanfile.txt | Conan |
| vcpkg.json | vcpkg |
| xmake.lua | Xmake |
| BUILD / BUILD.bazel | Bazel |

Conan and vcpkg principally manage dependencies; other entries
principally manage builds. They may also be used together. The presence
of a dependency manifest does not necessarily mean it is a complete
build system, nor should it replace a project's selected build engine.

Future adapters should delegate to the corresponding existing tools,
not duplicate their complete package resolution systems.

## 8. First implementation acceptance checklist

- [ ] Existing native Corbo dependencies continue to work unchanged.
- [ ] A Git dependency with CMakeLists.txt can be fetched and built.
- [ ] A local CMake dependency can be built.
- [ ] Native Corbo packages take precedence when both project kinds exist.
- [ ] An explicit project subdirectory, build target and options work.
- [ ] External build products are isolated from the dependency's sources.
- [ ] A supported C library can be linked and called through a Corbo wrapper.
- [ ] A supported C++ library can be linked and called through a Corbo wrapper.
- [ ] Complete include paths, compile definitions and required link inputs
      are carried into code generation or final build orchestration.
- [ ] A Corbo application can use the wrapper without manually building
      or linking the underlying library.
- [ ] Successful native builds can be reused when their build inputs
      have not changed.
- [ ] Changing the source revision, target or relevant options invalidates
      the affected build.
- [ ] Missing tools, unsupported configurations and failed builds are
      reported with actionable diagnostics.
- [ ] The native wrapper preserves the external lifetime, cleanup and
      relevant ownership contracts; successful linking is not mistaken
      for proof of memory safety.

The objective of this stage is not universal C/C++ compatibility.
It is an end-to-end, repeatable integration with useful external
libraries and an architecture that can grow progressively.

**Native Corbo first. Existing ecosystems accessible. One developer-facing
tool. No unnecessary duplication of external build systems.**

## References

- [CMake command-line interface](https://cmake.org/cmake/help/latest/manual/cmake.1.html)
- [CMake File API](https://cmake.org/cmake/help/latest/manual/cmake-file-api.7.html)
- [CMake: Using dependencies](https://cmake.org/cmake/help/latest/guide/using-dependencies/index.html)
