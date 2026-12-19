# 53 — Executable scalar IR and native C++ emission

## Boundary and publication

`backend::Backend::lower(&mut Program)` requires current successful constant
execution, which retains the exact memory and ownership generations. It never
runs a predecessor pass. The explicit `emit-cpp` driver orchestrates those passes
in order; that orchestration does not belong to a stage getter or emitter.

The pass publishes `Program::backend()` transactionally after lowering `main`
in the explicitly selected entry module and its reachable direct callees. The resource retains an immutable
`Arc<ConstantInfo>`; a new constant/memory/type/name/target generation hides the
old IR. A separately retained IR snapshot remains usable. `emit_cpp()` reads only
that snapshot. It never looks up an AST component, resolves a name, parses a
numeric spelling or asks another stage to build anything.

Each IR function preserves its exact `BodyKey`, including concrete generic
arguments, saved entry block and static slot identities. Instructions retain
original `NodeId` and line/column/span. Source locations are comments in emitted
C++; native arithmetic diagnostics currently identify the failure category,
not a generated source stack trace.

## Executable graph versus proof witnesses

The source of executable control flow is the saved
`CallableEffects.graph`: basic blocks, jumps, boolean tests, invokes and returns.
The backend does **not** concatenate ownership proof rows or replay every
contract outcome. Scalar computation supplements the existing graph using
saved operator/assignment typing, decoded character values and
`NumericLiteralValue` payloads. Scope/acquisition/finalization semantics have
already been validated; the backend performs no second ownership analysis.

`Access` at an operator becomes an operand snapshot before later evaluation or
source destruction. This preserves left-to-right effects in `n + change(n)`.
For short-circuit operations, the left snapshot also initializes the result
register; only the selected right-hand block overwrites it. Registers are
refreshed on each dynamic visit, including loop iterations. The signed-minimum
literal case uses its saved unsigned magnitude under its validated negation.
No out-of-range positive signed value is evaluated with native signed arithmetic.

The pass adapts saved compound-assignment types to the same scalar operations;
it does not infer operand types again. Constants and SIZE/ALIGN use
`ConstantInfo::operand`, preserving concrete owner and layout-query identity.

## Placement, dynamic instances and release

Allocation sites and compiler ABI layouts come from `BodyMemoryPlan`. This slice
accepts a unique datastack or caller-result placement per site. Result views use
the saved offset, size and alignment. The result buffer is reserved by the caller
before entering the callee. Returning an acquisition can instead return an input
capability without copying or relocating its value.

Memory evidence is normalized onto `(source BlockId, instruction index)`:

1. Select original-body rows with an empty lexical invocation path. Ignore foreign
   callee/replay coordinates; callee code executes its own graph.
2. Canonicalize witness reservations to their saved static allocation sites.
3. Deduplicate identical reserve/release schedules at a source point. Reject
   differing path-dependent schedules, which require explicit CFG refinement.
4. Emit planned reserves before construction and planned releases after the
   source instruction or at its exit. Scalar constant materialization constructs
   its planned temporary before copying into the destination.

A site is **not** a runtime address. Each actual reserve, including repeated loop
visits and recursive invocations, gets a fresh bounded runtime capability.
Per-invocation allocation bindings reject a second reservation while the previous
instance at the same site is still live. The pass does not introduce slot reuse,
move live storage, widen a view or reconstruct placement from AST cases.

There are no user-defined scalar cleaners. Scalar cleanup therefore lowers to
its saved release schedule; temporary labels need no runtime ownership stack.
Storage release remains distinct from value computation and alias binding.
The runtime trims only the dead suffix after release. This slice does not emit
additional scope marks/resets or page-reclamation optimizations; all planned
storage must already be released on the emitted path. Entry verifies zero live
local slots, reclaims dead pages and closes the virtual reservation.

Internal primitive temporaries can have synthetic owner origins. Memory planning
now retains that origin separately while locating construction at the saved
instruction when the origin is outside the callable. This allows constant
materialization/copy results to retain valid sites and caller-result storage.
It does not change constant ownership semantics.

## Native value ABI and checked operations

The C++17 module includes the native C ABI header. Corbo scalar payloads use the
saved fixed-width compiler layouts and bounded `corbo_address_access` followed
by `memcpy`; no native pointer or `Ref` metadata is embedded into a language value.
Reservations/views do not commit payload pages. Reads/writes commit only their
checked spans. Immediate immutable constants have no fabricated ownership address.

`Ref` is hidden backend capability metadata. Copying it for a temporary argument,
return or `:=` preserves the same storage. A scalar `=` writes independent
planned storage when initializing a position, or updates existing acquired
storage on reassignment. Thus `update(x)` can change the caller's scalar, whereas
`let copy = x` creates an independent value. Retain parameters are explicitly
outside this slice; they are not silently treated as temporary arguments.

Integer operations use checked 128-bit intermediates at the selected 8/16/32/64
bit width. Unsigned multiplication uses unsigned intermediates. Overflow,
division/remainder by zero, signed minimum divided by -1, invalid shift counts
and non-finite floating results terminate. Left shifts check the mathematical
result; right shifts preserve signed arithmetic semantics. Shift-count types
remain independent integer types. Floating payloads preserve saved IEEE bits;
f32 operations round at f32 precision. Boolean comparisons and character scalars
use the same bounded storage machinery.

The initial emitter targets little-endian macOS/Linux on x86_64/aarch64 with
Clang/GCC 128-bit integer support. The generated module rejects a mismatched
OS/architecture. Native execution tests currently establish macOS ARM64 behavior;
they do not establish execution on every supported target.

## API and command

```rust,ignore
// Program already holds successful preceding resources.
backend::Backend::new().lower(&mut program)?;
let cpp = program.backend().unwrap().emit_cpp();
```

```sh
cargo run -- emit-cpp example.corbo -o example.cpp
cmake -S stdlib/native/runtime -B build/runtime -DCMAKE_BUILD_TYPE=Release
cmake --build build/runtime
c++ -std=c++17 -I stdlib/native/runtime/include example.cpp \
  build/runtime/libcorbo_runtime.a -pthread -o example
./example
```

An entry-module `main` takes no parameters and returns unit or an explicitly annotated
integer type. Omitted return types retain the language's unit contract. The
standalone process exit status uses the low eight bits of the integer result.
`CORBO_NO_MAIN` suppresses the bootstrap for an embedding harness;
`extern "C" uint64_t corbo_entry(CorboStack*)` returns the full scalar bits using
a supplied workspace. Emission writes source; the driver does not invoke an
external compiler or automatically execute user code.

## Tests and remaining boundary

Unit tests cover source identity, unchanged predecessor resources, snapshot
independence, generation invalidation, entry diagnostics, reachable unsupported
storage, unused-body exclusion and failed-publication behavior. Native tests
compile emitted C++ with strict warnings, link the memory runtime and execute
calls/mutation, scalar independence, temporary restitution, acquired returns,
operand order, arithmetic widths, floats, constants/layout queries, branches,
short-circuit effects, 2,000 loop iterations within a 1 KiB datastack, recursion,
concrete generic calls and fatal arithmetic errors. The CLI test preserves an
existing output file on frontend failure. A memory-planning
regression covers internal constant-materialization origins.

This is the first executable backend slice. Aggregates/tuples, sequence backing
regions, constructors, projected/linked/frame storage, indirect callables,
function-value bindings/parameters/results, retain-parameter destruction and
async state-machine callbacks require further
lowering. Non-scalar selections and path-dependent placement/release schedules
report explicit diagnostics. Earlier frontend/memory diagnostics remain binding;
the backend does not bypass an ambiguous CST or an unproved result placement.

The constant read/materialization policy remains **provisional, to be challenged**.

[Stage 54](54-package-driver.md) now adds package/file commands and a native build
driver that bundles the current runtime sources and atomically publishes binaries.

See [backend guarantees and build profiles](55-backend-optimizations.md) for
systematic restricted/non-null scalar acquisitions, virtual pointer binding, exception
boundaries, release/debug profiles and explicit target/CPU/tuning selection.

[Stage 56](56-composite-backend.md) now extends executable lowering to fixed-size
structs/tuples, constructors, bounded component paths, linked destinations,
retained parameters and user clean calls. The scalar-only limitations above
describe the initial slice; Stage 56 defines the current composite boundary.
