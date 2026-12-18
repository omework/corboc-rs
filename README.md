# Corboc

Corboc is the compiler for Corbo, a systems programming language designed for memory safety, predictable memory management and performance without a garbage collector or a general-purpose allocator.

The compiler is implemented in Rust and targets C++.

## Technical documentation

[Compiler stage contracts](docs/stages/README.md) documents the implemented
grammar, source reader, consumers, matchers, parser, AST builder, program resources
lexical symbol resolver, type analysis, ownership validation and physical storage
planning, including their APIs, state, invariants, errors and tests. Backend and
runtime work is identified separately.

## Roadmap to C++ code generation

### 1. Grammar and lexical analysis

- [x] Define the language grammar in EBNF.
- [x] Implement the lexer.
- [x] Audit grammar and lexer consistency.
- [x] Pass the complete lexer test suite.
- [x] Validate the consolidated grammar and lexer.

### 2. Syntax analysis

- [ ] Implement or complete the parser and AST.
- [ ] Audit every grammar production against the parser.
- [ ] Parse the entire standard library.
- [ ] Extend the independent grammar oracle to all syntax categories.
- [ ] Test valid and invalid syntax and error reporting.

### 3. Semantic analysis

- [ ] Resolve modules, imports, names and scopes.
- [ ] Resolve types, generics, functions and methods.
- [ ] Validate expressions, assignments and function calls.
- [ ] Evaluate compile-time constants and validate annotations.
- [ ] Validate control flow and return types.

### 4. Memory and concurrency safety

- [ ] Validate ownership, moves and initialization.
- [ ] Validate restitution contracts, read-only access and partial transfers.
- [ ] Validate pool allocations and allocation lifetimes.
- [ ] Validate stack regions and object lifetime guarantees.
- [ ] Validate thread transfers and asynchronous safety.
- [ ] Determine destruction and cleanup order.

### 5. Code generation readiness

- [ ] Define the validated representation consumed by the C++ backend.
- [ ] Make ownership transfers and cleanup operations explicit.
- [ ] Resolve compile-time constructs required by the backend.
- [ ] Validate the complete frontend against the standard library.
- [ ] Pass all positive and negative frontend tests.

## Package commands

```sh
cargo install --path .
corboc-rs new demo
cd demo
corboc-rs check
corboc-rs check --watch
corboc-rs build
./build/demo
```

`check`, `build` and `emit-cpp` also accept a single `.crb`/`.corbo` file or a
package directory. `check FILE --watch` keeps checking that file's module/import
context, including transitive local dependencies, and recovers after errors.
Watching is limited to checks. `build -o OUTPUT` overrides the default artifact.

Packages use `package.toml` with `[package].name`, optional `[bin].name` and
`[dependencies]` entries using local `path` or `git` plus a full commit `rev`.
Files in a source directory share a module; `src/math/value.crb` belongs to
`demo::math`. Native builds bundle this compiler's C++17 runtime and require a
C++ toolchain. Compatible STD sources can be selected with `--stdlib-dir` or
`CORBO_STDLIB_DIR`. See the [package/driver technical documentation](docs/stages/54-package-driver.md)
for manifests, source selection, watch behavior and implementation limits.

## Next milestone

The [first scalar backend](docs/stages/53-scalar-backend.md) generates executable
C++ from validated Corbo programs using saved control-flow, ownership, memory
and constant resources. `cargo run -- emit-cpp example.corbo -o example.cpp`
produces a module that links to the native runtime.
The four initial memory layers are implemented: layouts, baseline reservations
and lifetimes, safe scope reclamation, and final-destination construction.
See [the memory-stage contracts](docs/stages/42-memory-layouts.md). The numeric
cursor model validates storage operations. [Unsized sequence fields and configured
backing-region plans](docs/stages/46-sequence-regions.md) are implemented.
[Bounded compiler addresses](docs/stages/47-bounded-addresses.md) unify ordinary
storage and region reservations, including saved async activation requirements.
The [numeric virtual-memory model](docs/stages/48-virtual-memory-model.md) separates
virtual reservation from sparse on-demand page commitment and safe reclamation. Actual
[native runtime execution](docs/stages/52-native-runtime.md) now implements these
memory primitives plus lazy async execution and configurable scheduling. [Fixed-size struct/tuple execution](docs/stages/56-composite-backend.md),
constructors, bounded fields, linked replacements and user cleanup are now emitted.
[Enum execution](docs/stages/57-enum-backend.md) adds tagged variants, match/let/question
control flow and guarded payload finalization with preserved restitution.
Pool internals, source-level runtime bindings, sequences/strings and async
C++ state-machine emission remain subsequent work.
[Linked placement fallback](docs/stages/49-linked-placement.md) supplies separate
stable reservations when occupied inline destinations cannot hold a new value.
[Type layout constants](docs/stages/50-type-layout-constants.md) expose compiler
ABI `T::SIZE` and `T::ALIGN` as usize values, resolved per concrete instantiation.

[Compile-time constant evaluation](docs/stages/51-constant-evaluation.md) computes
checked arithmetic and declaration dependencies, rejects cycles/overflow and
retains concrete generic values through saved operand origins.

Build the standalone native runtime with the [runtime guide](runtime/README.md).

## Backend optimization configuration

`corboc-rs build --profile release` (the default) uses `-O3` and LTO.
`--profile debug` selects `-O0 -g`. The default CPU baseline is portable within
the selected architecture; opt into local instructions with `--cpu native`,
or configure `--target`, `--cpu` and `--tune` explicitly for deployment.
Generated code disables native exceptions; runtime exception handlers remain
behind non-throwing ABI boundaries. No fast-math mode is enabled.

See [the optimization specification](BACKEND_OPTIMIZATIONS.md) and
[implementation contracts](docs/stages/55-backend-optimizations.md).
