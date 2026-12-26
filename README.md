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
- [x] Compile the grammar once per package build and dispatch CST continuations by production and position. See [Stage 97](docs/stages/97-transition-network.md) and the [hex measurement](docs/measurements/101-transition-network.md).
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
- [x] Resolve exact field and interval requests from saved state without a coverage pass. See [Stage 104](docs/stages/104-exact-bindings.md).
- [x] Skip assigned placement candidates, reuse unchanged reservation scopes and intersect live intervals before guarded conflicts. See [Stage 105](docs/stages/105-placement-queries.md) and the [hex profile](docs/measurements/109-placement-queries.md).
- [x] Apply physical binding changes during the flow walk and record lifetimes at their boundaries. See [Stage 106](docs/stages/106-storage-mutations.md) and the [hex comparison](docs/measurements/110-storage-mutations.md).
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
- [x] Port IPv4 numeric construction, decimal address parsing, socket errors and datagram metadata through check/build/run.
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
- [x] Execute finite sequence push, scalar indexing/writes and known composite selection through native code; preserve addresses and debts. See [Stage 75](docs/stages/75-sequence-execution.md).
- [x] Implement approved read len/capacity queries, including narrowed-range capacities, through the shared pipeline.
- [x] Port byte content comparison and verify its actual source through native execution.
- [x] Prove read-only scalar prefix coverage and preserve complete return/storage witnesses; see [Stage 76](docs/stages/76-scalar-prefix-coverage.md).
- [x] Share append-only proof histories and measure the complete hex client at the historical ownership-state budget. See [Stage 77](docs/stages/77-shared-proof-histories.md).
- [x] Separate compact current ownership facts, effects and lifetime witnesses; preserve required proofs and immutable branch facts. See [Stage 78](docs/stages/78-compact-ownership-evidence.md).
- [x] Represent CanBe facts and shared conditional acquisition relationships; retain all reachable cases/proofs through the common engine. Stage 80 supersedes this intermediate strategy. See [Stage 79](docs/stages/79-conditional-ownership.md).
- [x] Integrate the evolving scope state and conditional owner stacks into normal flow, parametric callable contracts, cleanup, memory and backend evidence. Production uses guarded resource fields and ordered witnesses without complete-case enumeration or per-instruction ownership snapshots; the original full hex client builds and runs natively. See [Stage 80](docs/stages/80-evolving-scope-state.md) for proof contracts, verification and measurements.
- [x] Deduplicate physical observation IDs before collecting guarded parent relationships, preserving every distinct point and the exact parent union. See [Stage 80](docs/stages/80-evolving-scope-state.md), the [regression checks](docs/measurements/85-parent-query-verification.json) and the [unchanged full hex comparison](docs/measurements/85-parent-query-profile.md).
- [x] Handle known and unreachable ownership-resource queries directly after domain/guard validation, preserving exact values and conditions. See [Stage 80](docs/stages/80-evolving-scope-state.md), [the verification record](docs/measurements/86-terminal-query-verification.json) and [the full hex ownership comparison](docs/measurements/86-ownership-terminal-query-profile.md).
- [x] Introduce simple ownership state functions for restitution, retain and direct parameter forwarding, with separate body proofs and dependency-first local validation. Qualified calls preserve boundary witnesses without walking their callee CFG. See [Stage 81](docs/stages/81-callable-state-functions.md).
- [ ] Complete general state-function coverage for composed calls, guarded result choices and loops. Finite construction mappings are implemented below; remaining general calls still use complete primitive graph application in the interim driver. Symbolic length/bounds expressions are deferred.
- [x] Allow contracts to create fresh invocation-local state entries through shared construction primitives, preserving definitive struct fields, variant payloads, cleanup and original construction evidence. See [Stage 82](docs/stages/82-callable-levels.md).
- [x] Add provisional suffix return annotations for whole-input identity/containment through grammar, CST, AST, saved signatures/callables, ownership conformance and native execution. See [Stage 83](docs/stages/83-return-annotations.md).
- [x] Permit independent annotated paths and preserve exact resolved input field paths, alternatives and together groups.
- [x] Preserve scalar closure results, chained position requirements and exact byte selections across calls. See [Stage 91](docs/stages/91-recursion-and-call-state.md#call-results-across-independent-body-proofs).
- [x] Follow retained components through forwarding calls and preserve conditional payload and static text dispositions at return. See [Stage 95](docs/stages/95-memory-planning.md#forwarded-components-and-return-evidence).
- [x] Support `#(return: partial data)` and `in scope(i: unique)` for selected input storage through native execution. [Stage 83](docs/stages/83-return-annotations.md) covers guarded payloads, indexed calls, overlap checks and restitution.
- [x] Keep exact and partial sources, alternatives and joint groups. Reject the removed `when` clauses throughout the shared grammar and parser.
- [ ] Complete conservative caller masking for all signature-only result forms. The normal mutation producer applies declared source sets and validated resource memberships, including same-typed fields and joint sources; complete downstream proof composition remains unfinished. See [Stage 90](docs/stages/90-normal-mutation-cutover.md).
- [x] Discharge recursive ownership equations, including nonreturning prefixes, through the normal mutation producer. See [Stage 91](docs/stages/91-recursion-and-call-state.md).
- [x] Refresh mutable call contents with guarded payloads, capture obligations and typed sequence cleanup. See [Stage 91](docs/stages/91-recursion-and-call-state.md).
- [x] Validate supported ownership contracts in main-first levels, preserving each local proof and invocation binding. Empty default sequence fields start at length zero independently of regional capacity. See [Stage 91](docs/stages/91-recursion-and-call-state.md).
- [x] Enforce CORE-07 during struct field initialization, replacement and restitution, including nested obligations. See [Stage 92](docs/stages/92-definitive-fields.md).
- [x] Isolate body identity arenas and run bounded parallel draft workers with stable level barriers and explicit per-call input/result proof links. One/four-worker and negative discharge tests cover the foundation; the production switch and complete physical proof composition remain pending. See [the approved design](docs/design/level-proof-composition-and-workers.md).
- [x] Extend draft call bindings to guarded input fields, entry value/disposition predicates and exact return/construction origins; reject foreign invocation witnesses and preserve distinct result identities. This does not complete general contract application or production cutover. See [Stage 86](docs/stages/86-call-boundary-proof-bindings.md).
- [x] Revert the earlier production worker experiment at the user's request. The [earlier worker profile](docs/measurements/88-parallel-ownership-profile.md) is historical. The subsequent mutation scheduler is also sequential; its unfinished main-first integration is tracked separately in Stage 90.
- [x] Keep physical planning and executable operand preparation separate from semantic validation. [Stage 84](docs/stages/84-semantic-ownership-boundary.md) records the first separation and [Stage 99](docs/stages/99-independent-memory-flow.md) defines the current boundary.
- [x] Replace redundant derived ownership histories with local field tracking and conditional owner-stack read views, preserving semantic checks and witnesses. See [Stage 85](docs/stages/85-local-ownership-tracking.md) for verification and full hex profiling.
- [x] Add context-free inherent `scope_mutation` methods on every AST component/enum, returning direct ownership-record updates or concrete upper-stage prerequisites. No ownership trait/context object is introduced. See [Stage 87](docs/stages/87-ast-ownership-mutations.md).
- [x] Expose `memory_scope_mutation()` on every AST component and enum. See [Stage 93](docs/stages/93-ast-memory-mutations.md).
- [x] Connect AST memory mutations to the flow graph, plan child scopes in the same body, and reclaim unused conditional result slots after cleanup. See [Stage 94](docs/stages/94-memory-flow-planning.md) for eligibility and verification.
- [x] Apply memory mutations and guarded storage changes directly during the execution-flow walk. See [Stage 96](docs/stages/96-flow-memory-state.md) and [the hex profile](docs/measurements/100-flow-memory.md).
- [x] Enter concrete callees from execution flow, link their result slots and query storage by execution location. See [Stage 98](docs/stages/98-callable-memory-flow.md).
- [x] Keep memory events limited to storage changes, including cancellation. Step and sequence lookups use execution locations.
- [x] Plan storage from execution flow, committed state and mutations with the ownership proofs detached. See [Stage 99](docs/stages/99-independent-memory-flow.md).
- [x] Map source nodes to slots and typed components. Query the saved guarded binding on use. See [direct lookups](docs/stages/100-direct-bindings.md) and [the full hex profile](docs/measurements/105-direct-bindings.md).
- [x] Index component storage on committed mutations and reuse unchanged conditions. Index repeated identity lookups across compiler stages. See [Stage 101](docs/stages/101-direct-resolution.md) and [the full hex comparison](docs/measurements/106-direct-resolution.md).
- [x] Resolve used temporary holders to original storage in the planning frame. See [Stage 103](docs/stages/103-mask-origins.md).
- [x] Index ending owners, restitution links and selection parents during ownership validation. See [Stage 102](docs/stages/102-ownership-exit-indexes.md) and [the hex comparison](docs/measurements/107-ownership-exits.md).
- [x] Plan releases from lifetime changes, link retained insertions across helpers and preserve deferred result choices, component bindings and conditional enum bindings. See [Stage 95](docs/stages/95-memory-planning.md).
- [x] Apply prepared AST ownership batches atomically to the shared evolving ledger, with exact field restitution and rollback, without resource-history recording. Write authorization belongs to the separate Permission pass.
- [x] Complete AST RHS requests from saved concrete type/disposition facts and consume the resulting direct updates in the normal assignment dispatcher, with no missing-batch fallback. See [Stage 89](docs/stages/89-rhs-mutation-completion.md).
- [x] Add an explicit state-only ownership endpoint with main-first signature calls, later local body conformance and no callee-body fallback. It returns counts, not the physical proof required by memory/backend; supported mappings and limitations are in [Stage 88](docs/stages/88-state-only-ownership.md).
- [ ] Complete the normal main-first mutation cutover and its full source/native regressions. The normal driver is switched and hex builds/runs, but general contract mappings and proof consumers remain unfinished; see [Stage 90](docs/stages/90-normal-mutation-cutover.md).
- [ ] Resolve the remaining AST mutation inputs from saved stage facts and integrate the checked deltas into normal flow/state/proof consumers; the current producer API does not replace ownership validation.
- [x] Eliminate repeated physical lifetime publication and whole-body release scans in the normal planner. See [PERF-007](docs/ISSUES.md) and [the full hex comparison](docs/measurements/99-memory-planning.md).
- [ ] Prove uncertain runtime-region disjointness and preserve conditional stored-item identities for dynamic composite indexing.
- [ ] Integrate source-level sequence push through finite repetition, prefix finalization, memory planning and native execution.
- [x] Compile scoped structs and enums, typed address acquisition, `valueof`, explicit and forwarded dereference and `std::Handle<T>` through native execution. See [Stage 108](docs/stages/108-scoped-handles.md).
- [x] Run blocking and async buffered stream clients with owned windows and scoped handles through native execution. See [Stage 109](docs/stages/109-buffered-streams.md).
- [x] Install both buffered stream modules with the intact typed stream result on failure.
- [x] Run installed hex, binary orders, Base64, DER and PEM clients through native execution. See [Stage 107](docs/stages/107-stdlib-migration.md).
- [x] Exercise scoped iteration, filtering, same-type mapping, reduction and collection into an owning sink. See [Stage 110](docs/stages/110-stdlib-streams-and-keys.md).
- [x] Round-trip Gzip and Zstandard streams with scoped workspaces, backpressure, partial frames and reset.
- [x] Import X.509 public keys from SEC1, DER, PEM and a parsed certificate.
- [x] Run issuer, chain and TLS rejection tests, including malformed signatures and mismatched DER. See [Stage 111](docs/stages/111-stdlib-records-and-verification.md).
- [x] Test target-enabled AES, GHASH and SHA-256 on macOS arm64 alongside the portable implementations.
- [x] Test TLS record I/O with fragmented streams, failed transfers and authenticated close notification.
- [x] Test finite Vector insertion, explicit indexing and region queries.
- [x] Exercise public std::io::File with bounded paths, typed errors, positioned I/O and cleanup on macOS.
- [x] Exercise Unix file operations, PlatformSocket loopback and OS randomness on macOS.
- [x] Verify portable SHA-256, snapshots, HMAC and HKDF against known results.
- [x] Test SHA-384, SHA-512, SHA-3, SHAKE, PBKDF2-HMAC-SHA-256 and legacy MD5 checksums.
- [x] Decode stored, fixed and dynamic Gzip blocks and check concatenated members, truncation and checksum failures.
- [x] Verify public Gzip encoding with the full initialized match workspace and force a dynamic block in the private round-trip test.
- [x] Check RSA key-container conversions, including both PEM label families.
- [x] Test the minimum Argon2id workspace against OpenSSL and check clearing the used words.
- [x] Read and write a P-256 public key in DER and PEM and reject an off-curve point.
- [x] Check file, socket, random and clock clients for Windows and emit Linux C++ on both architectures.
- [x] Run clock, entropy, file, socket and readiness clients on Linux x86_64 and aarch64 with [the Linux runner](stdlib/tests/linux.sh).
- [x] Exercise P-256 scalar validation and sampling, unencrypted SEC1 and PKCS#8 key import and X.509 DER input binding.
- [ ] Verify the complete P-256 signing, verification and agreement paths.
- [x] Round-trip X.509 DER and PEM, check path bounds and usage, and verify both scalar step choices and the RFC 6979 sample nonce.
- [ ] Verify certificate signatures and trust paths through the public API.
- [x] Check Zstandard frame scanning, XXH64, bit readers, FSE tables and Huffman literal sections independently of block coding.
- [x] Verify Zstandard frame coding with full workspaces and check table reuse and overlapping matches.
- [x] Test portable AES, GHASH, detached authentication, TLS record framing, protected closure and transcript snapshots.
- [x] Compare AES-256-CBC with OpenSSL and exercise PKCS#8 encryption and decryption in DER and PEM.
- [x] Test HTTP start lines, headers, fixed and chunked bodies, trailers and pipelined input in the private byte cursor.
- [x] Verify [bounded HTTP stream parsing](docs/stages/112-http-streams.md), read-only field access, typed failures and stream restitution inside std.
- [x] Publish HTTP request and response factories with distinct message, clean EOF and error outcomes (STD-054, STD-056).
- [x] Verify TLS hello framing, traffic keys and Finished messages.
- [x] Reassemble a fragmented TLS hello and retain a coalesced message across protected reads.
- [ ] Execute an authenticated TLS session between client and server.
- [x] Test one-shot kqueue and epoll readiness on macOS and Linux. Task wake integration remains pending.
- [x] Check P-256 SPKI and DER integer framing and unkeyed BLAKE2b against known bytes.
- [x] Check DNS labels, single-label wildcards, DER time intervals and certificate extensions.
- [x] Test UTF-8 split boundaries and empty pieces with the private byte cursor.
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
