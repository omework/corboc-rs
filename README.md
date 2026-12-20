# Corboc

Corboc is the compiler for Corbo, a systems programming language designed for memory safety, predictable memory management and performance without a garbage collector or a general-purpose allocator.

The compiler is implemented in Rust and targets C++.

Known defects, fixes, reproductions and validation boundaries are tracked in
[the issue ledger](docs/ISSUES.md).

## Technical documentation

[Compiler stage contracts](docs/stages/README.md) documents the implemented
grammar, source reader, consumers, matchers, parser, AST builder, program resources
lexical symbol resolver, type analysis, ownership validation and physical storage
planning, including their APIs, state, invariants, errors and tests. Backend,
native runtime and std integration have their own documented contracts.

## Compiler pipeline checklist

Checked items are implemented and tested through their documented stages. The
backend completion checklist is covered through native binary generation. Std
APIs and external dependency integration remain separate work; see the
[verification scope](docs/stages/62-backend-execution-gaps.md).

### 1. Grammar and lexical analysis

- [x] Define the language grammar in EBNF.
- [x] Implement the lexer.
- [x] Audit grammar and lexer consistency.
- [x] Pass the complete lexer test suite.
- [x] Validate the consolidated grammar and lexer.

### 2. Syntax analysis

- [x] Implement staged CST parsing, the AST model and CST-to-AST construction.
- [ ] Audit every grammar production against the parser.
- [ ] Extend the independent grammar oracle to all syntax categories.
- [x] Test valid and invalid syntax, source locations and error reporting.

### 3. Semantic analysis

- [x] Resolve modules, imports, names and scopes.
- [x] Resolve types, generics, functions and methods, including type constraints.
- [x] Validate expressions, assignments and function calls.
- [x] Evaluate compile-time constants and validate supported annotations.
- [x] Validate control flow and return types.

### 4. Memory and concurrency safety

- [x] Validate ownership, definitive/temporary transfers and initialization.
- [x] Validate restitution contracts, read-only access and partial transfers.
- [x] Plan storage lifetimes, finite layouts, safe reclamation and placement fallbacks.
- [x] Validate stack regions, bounded addresses and object lifetime guarantees.
- [x] Validate retain/send contracts, async acquisition, suspension and restitution.
- [x] Determine destruction and cleanup order.

### 5. Code generation readiness

- [x] Define saved typed, ownership, control-flow and memory resources for the backend.
- [x] Make ownership transfers, restitution and cleanup operations explicit.
- [x] Resolve compile-time constants, concrete generics and T::SIZE / T::ALIGN.
- [x] Pass the existing positive and negative frontend regression tests.

### 6. Backend and native binary generation

- [x] Lower saved validated resources to executable backend IR and C++17.
- [x] Emit scalar arithmetic, direct calls, concrete generics and control flow.
- [x] Emit structs, tuples, constructors and component access.
- [x] Emit enums, variant selection, match, if let, while let and question propagation.
- [x] Emit cleanup, replacement and restitution for supported stored values.
- [x] Emit integer-argument range calls and same-type bounded `[u8]` ranges.
- [x] Preserve fixed storage identities, bounded accesses and forbidden tails.
- [x] Publish flat typed coverage for struct holes, nested components and slice bounds.
- [x] Use the native runtime for virtual reservations and sparse page commitment.
- [x] Expose validated restricted/non-null acquisitions and exception-free generated code.
- [x] Provide optimized/debug profiles and explicit backend target configuration.
- [x] Build and link native executables from a single file or a package.
- [x] Execute generated binaries in end-to-end tests, including their expected exit statuses.
- [x] Provide package/dependency management and check-only watch mode.
- [x] Emit closures and function-value bindings, parameters and results.
- [x] Emit indirect callable invocation and captured descriptors.
- [x] Emit async state machines, suspension/resumption and await callbacks.
- [x] Emit partial descriptors and method-selected component reads/assignments.
- [x] Emit stored sequence descriptors, backing and element finalization; std initialization APIs are deferred.
- [x] Emit string literals and builtin str storage using the selected byte-storage model.
- [x] Execute recursive finalization contracts requiring recursive cleanup callbacks.
- [x] Preserve branch-dependent storage lifetimes using saved lexical reservations and caller-supplied slots.
- [x] Execute integer for ranges, including boundary values and suspended cursors.
- [x] Forward async reservations rooted in captured inputs, preserving their lifetimes.
- [x] Preserve constant operands across capture, suspension and await.

The native runtime, async validation and generated state machines are tested.
Native executor harnesses drive source-generated callbacks; public std executor
bindings are deferred. See [Stages 52–62](docs/stages/README.md) for exact contracts
and tested boundaries.

### 7. Standard library migration — in progress

The reference std in `../corbo-lang` contains 107 files covering collections,
allocation, iteration, text, encoding, compression, cryptography, I/O, networking,
environment, time, synchronization and runtime interfaces. The rewrite lives in
[stdlib/](stdlib/README.md); the [file ledger](stdlib/MIGRATION.md) tracks its full
scope and unresolved native interface decisions.

- [x] Inventory all reference modules and preserve provenance/third-party notices.
- [x] Port min_i64, text error enums and Duration; verify imports through native execution.
- [x] Add Result/Option, I/O option types and POSIX clock/Instant with source-to-native tests.
- [x] Port IPv4 numeric construction, socket errors and datagram metadata through check/build/run; text parsing remains pending.
- [x] Propagate declared errors and support explicitly written error mappings through the shared pipeline.
- Deferred: cumulative Error absorption, implicit from and unpublished-result promotion; see [the design record](docs/design/error-absorption.md).
- [x] Fix primitive-input scheduling for the generic-source and full IPv4 CST growth regressions; see [Stage 69](docs/stages/69-parser-growth-blocker.md).
- [x] Prove finite repeated call-result placement; integrate Timer/wait/sleep through native execution.
- [x] Represent exact inserted sequence items and their obligations with shared ownership primitives; see [Stage 71](docs/stages/71-stored-sequence-items.md).
- [x] Select/type source sequence push and lower it through common ownership effects; finite prefixes pass check through memory and constants.
- [x] Preserve original capacity and initialized bounds separately in native ABI 3; verify narrowing, commitment and source initialization/ranges.
- [x] Prove stable retained-item placement for finite link-cell sequence insertions, including returned containers and nested restitution; see [Stage 73](docs/stages/73-sequence-item-placement.md).
- [x] Apply automatic scalar cell-initialization copies, including raw-byte push, using fresh identities and checked component destinations.
- [x] Validate array scalar reads, distinguishable element/byte-range partial acquisitions, overlap rejection and exact restitution with shared region primitives; preserve physical holes. See [Stage 74](docs/stages/74-array-partial-availability.md).
- [ ] Execute sequence element selection and checked dynamic disjointness; preserve conditional stored-item identities for dynamic composite indexing.
- [ ] Integrate source-level sequence push through finite repetition, prefix finalization, memory planning and native execution.
- [ ] Implement and integrate std Vector/String APIs, including initialization and growth.
- [ ] Implement std Pool/A facilities and their resource contracts.
- [ ] Expose the std executor/thread APIs over the native runtime.
- [ ] Port encoding, compression, crypto, I/O, networking and platform modules.
- [ ] Parse the entire standard library and validate its complete pipeline integration.

The constant ownership/materialization policy remains **provisional, to be challenged**.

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

## Native binaries and next milestone

`corboc-rs build example.corbo -o example` runs the compiler pipeline, generates
C++, and invokes the selected C++ toolchain to compile and link a native
executable with the bundled runtime. The resulting program runs independently
of the Rust compiler process. Corboc does not directly emit machine instructions.

For this input:

```corbo
fn main()i64{let n=40;n+=2;return n;}
```

A successful `build` exits with status 0. Running the generated executable exits
with status 42, derived from main's integer return value; it does not print 42.
This source-to-executable path has been built and executed, and file/package
build behavior is covered by [native build tests](tests/packages.rs).

The backend completion work, including callable execution, async state machines
and the four reproduced execution gaps, is covered by source-driven native tests.
Std container/allocation/executor APIs and external dependency contracts remain
separate integration work. The constant model remains provisional.

Build the standalone native runtime with the [runtime guide](stdlib/native/runtime/README.md).

## Backend optimization configuration

`corboc-rs build --profile release` (the default) uses `-O3` and LTO.
`--profile debug` selects `-O0 -g`. The default CPU baseline is portable within
the selected architecture; opt into local instructions with `--cpu native`,
or configure `--target`, `--cpu` and `--tune` explicitly for deployment.
Generated code disables native exceptions; runtime exception handlers remain
behind non-throwing ABI boundaries. No fast-math mode is enabled.

See [the optimization specification](BACKEND_OPTIMIZATIONS.md) and
[implementation contracts](docs/stages/55-backend-optimizations.md).
