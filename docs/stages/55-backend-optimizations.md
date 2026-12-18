# Ownership-derived backend guarantees

Normative specification: [BACKEND_OPTIMIZATIONS.md](../../BACKEND_OPTIMIZATIONS.md).
This implementation extends the saved scalar backend IR and native build driver;
it introduces no source qualifier or second ownership validator.

## Inputs and saved representation

`Backend::lower` consumes the successful ownership resource, its parameter
positions, scalar types, executable CFG and saved memory/constants resources.
`Function::access` records `Acquisition { slot, kind, contract }` for supported
initialized ordinary parameter positions. These are taken from the validated
ownership effects, not inferred from page state or a second alias analysis.
Every such parameter receives the same access guarantees on every invocation.
There is no eligibility flag, checked/exclusive function pair, wrapper dispatch,
page probe, or transitive suppression based on an `unchecked` syntax marker.
Supported scalar instructions inside `unchecked` still use validated ownership
primitives. Unsupported shared handles, external/indirect calls and async bodies remain explicit
backend diagnostics;
unknown access paths cannot silently bypass a proved contract.

## C++ calling convention

Each source body has one generated implementation. Its supported acquisition roots
are `unsigned char* __restrict__` parameters with one-based
`[[gnu::nonnull(...)]]` indices on the prototype and definition. At entry, each
Ref's ordinary data pointer is rebased onto that parameter. Aliases, returned
temporary acquisitions and nested calls preserve this derivation. A derived
view narrows the bounded capability and derives its pointer from its parent;
it is not a new unrelated root. Same-owner stores remain ordinary writes.

`Ref` carries a bounded runtime capability and a virtual data pointer, separate
from Corbo's language value layouts. `reserve` resolves that pointer with
`corbo_address_pointer` as soon as the reservation exists; `view` derives it
without looking up a new alias root. Neither operation commits or reads payload
pages. The pointer remains stable before and after commitment. Pointer binding
is not construction, initialization, transfer or permission to dereference it.

Actual ordinary loads/stores still call `corbo_address_access` for the complete
access span before touching bytes. It checks bounds, liveness and alignment and
commits only intersecting pages. Access uses the existing based pointer rather
than replacing it with the runtime's returned alias. Forbidden tails therefore
remain inaccessible and untouched gaps are never committed. The runtime exposes
non-null returns for bounded pointer lookup and checked access; null/failure
handling stays at the OS/resource boundary, not in generated acquisition dispatch.

`load_payload` and `store_payload` also expose restricted/non-null pointers for
their actual access scopes. This covers local and result storage while avoiding
a function-wide promise on distinct reservations that can sequentially reuse
the same virtual bytes. Stack metadata, vacant slots and optional/uninitialized
result capabilities are not ordinary acquired-value pointers and receive no
fabricated attribute. Result construction uses the same bounded access helpers.

Immediate constants retain their saved scalar bits and immediate representation.
For the uniform native calling convention, `argument_payload` supplies a
non-null pointer to the immediate operand's native bits; ordinary operands supply
their existing virtual pointer. This is value-representation handling, not a
choice between annotated and unannotated implementations. Constant loads use the
saved bits; immediate Refs keep no pointer into another operand’s native metadata.
Returned immediate operands remain self-contained and are rebased
from their current bits on each call. There is no language owner or datastack
allocation fabricated for constants. The ownership constant policy remains
provisional, to be challenged.

Corboc retains evaluation, construction, finalization, restitution, control flow
and checked arithmetic operations. It does not implement a machine-level load or
store elimination pass. GCC/Clang optimize the exposed accesses. A restriction is
an access/derivation contract over this implementation invocation, not simply a
comparison of two numerical addresses. Expanding the supported backend slice
requires proving these conditions for the additional runtime paths first.

## Native exceptions

Generated helpers, functions, entry points and main are `noexcept`. Generated
translation units use `-fno-exceptions`. The runtime uses allocating standard
containers and thread-launch/callback boundaries; it is compiled separately with
`-fexceptions` so its handlers remain operational. Public C ABI functions and
native worker entry points are non-throwing and catch native exceptions before
reporting fatal failure. Existing explicit callback failure handling is retained.
The C header uses an empty exception-specification macro in C, retaining C ABI
compatibility. External code generation is not yet supported; it must establish
an equivalent boundary before being admitted.

## Build configuration

`build --profile release` is the default: `-O3 -flto` at compile/link time.
`--profile debug` uses `-O0 -g` without LTO. Both preserve arithmetic/failure checks,
disable floating-point contraction (`-ffp-contract=off`), and avoid fast-math and
Ofast. LTO is supplied separately when compiling every compatible runtime unit
and when linking. Runtime and generated exception options are deliberately split.

`--target {linux,macos,windows}-{x86_64,aarch64}` selects semantic target resources
for check/emission/build; native code generation retains its existing supported
OS boundary. `--cpu baseline` is the default (x86-64 or armv8-a, generic tuning).
`--cpu native` explicitly chooses a local CPU. Named CPUs use `-march` on x86-64
and `-mcpu` on AArch64. `--tune` overrides tuning without introducing source
qualifiers. CPU/tuning names cannot inject compiler flags. Native selection is
rejected for cross targets. Cross builds require an explicit compiler; Clang also
receives its target triple. Sysroots, target libraries and compatible LTO/linker
support remain requirements of the selected toolchain. Output publication stays
atomic if compilation or linking fails.

## Verification

Backend unit tests check saved parameter contracts, the single restricted/non-null
entry for ordinary and unchecked bodies and their callers, and overlap rejection
before backend publication. Generated programs exercise same-owner mutation,
temporary restitution, immutable constants, reused scope storage and observable
RHS evaluation under `-O3`.

A native fixture checks non-null virtual roots and derived spans before backing,
sparse commitment on actual access, forbidden tails, stale capabilities and
caught allocation failure. Another invokes an actual generated acquisition entry
with unbacked and partially backed spans, confirming that entry/argument binding
never commits their untouched pages. Existing runtime tests continue to exercise
throwing callback boundaries and a genuine C ABI caller.

`tests/support/backend_optimizations.rs` compiles actual emitted calling-convention
signatures plus small load/store kernels with Clang (`CLANGXX`, default clang++),
then counts LLVM IR memory operations under `-O3`: unrestricted/restricted reloads,
a disjoint call, dead writes, observed writes, conditional writes and retained RHS
calls. The single generated function must expose nonalias/non-null parameters
without runtime eligibility tests. No physical register or target-specific
assembly sequence is required; the GCC 14.2 example in the normative document is
not a claim about the host compiler used by these tests.

[Stage 56](56-composite-backend.md) extends these contracts to fixed-size structs
and tuples, typed component cells, constructor destinations and saved cleanup.
