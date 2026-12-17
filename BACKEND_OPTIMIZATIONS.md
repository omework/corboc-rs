# Corbo — Ownership-driven Backend Optimizations

**Status:** Incremental optimization specification.

This document records one optimization at a time. It complements the
ownership validation and memory allocation specifications. No new
language rule is introduced merely to enable an optimization.

Corboc generates C++ and relies on an optimizing C++ compiler for
machine-level transformations and register allocation. Its responsibility
is to preserve and expose the guarantees already proved by semantic
analysis.

## 1. Redundant load elimination

### 1.1 Problem

A memory value may already have been loaded into a register. Reloading
it is unnecessary if the previous loaded value is still available and
has not been invalidated by an intervening operation.

There are two distinct responsibilities:

- Determine whether the stored value can have changed in memory.
- Determine whether the previously computed value is still available
  in a register or another machine-level representation.

Corboc provides semantic information for the first responsibility.
The C++ compiler handles register allocation, register clobbering,
spilling and machine-level load elimination.

### 1.2 Invariant

> A previously loaded value may be reused when no intervening operation
> can invalidate that value and the previous result remains available.

An ordinary write through another independent active owner cannot
modify the relevant storage, because Corbo's ownership invariant
prohibits overlapping independent active possessions.

An operation through the same owner may modify the value. Read
contracts, calls, runtime operations and other effects must still be
respected. Ownership exclusivity is not a guarantee of immutability.

### 1.3 Expose the ownership guarantee to the C++ backend

GCC and Clang support restricted-pointer syntax as a C++ extension.
For the ordinary independent ownership positions proved by Corboc,
the generated code can use `__restrict__` where the corresponding
backend access contract is valid.

```corbo
fn process(a: Data, b: Data) {
    // Independent active acquisitions
}
```

Illustrative C++ lowering:

```cpp
void process(
    Data* __restrict__ a,
    Data* __restrict__ b
) {
    // ...
}
```

The pointers are backend implementation details, not Corbo
source-language references.

For validated ordinary independent acquisitions supported by the lowering,
expose this guarantee systematically. Virtual pointer resolution is independent
of payload page commitment. Resolve the bounded virtual pointer without touching
payload pages; actual checked accesses request backing for their own spans.
Do not choose between restricted and unrestricted function implementations
according to whether pages happen to be committed.

The absence of overlapping independent active possessions is already
established by ownership validation. No duplicate general alias
analysis is required to establish that property.

However, `__restrict__` is a backend promise about the actual accesses
and their derivation over its applicable scope, not merely a promise
that the numerical pointer values differ. Generate it only when the
lowering preserves that contract.

### 1.4 Verified example

Without the access guarantee:

```cpp
unsigned normal(unsigned* a, unsigned* b) {
    unsigned x = *a;
    *b = 10;
    return x + *a;
}
```

The compiler must account for the possibility that the write through b
also changes the object read through a.

Actual assembly observed with GCC 14.2, x86-64, -O3:

```asm
mov eax, DWORD PTR [rdi]
mov DWORD PTR [rsi], 10
add eax, DWORD PTR [rdi]
ret
```

With the guarantee:

```cpp
unsigned exclusive(
    unsigned* __restrict__ a,
    unsigned* __restrict__ b
) {
    unsigned x = *a;
    *b = 10;
    return x + *a;
}
```

Actual assembly observed with the same compiler and options:

```asm
mov eax, DWORD PTR [rdi]
mov DWORD PTR [rsi], 10
add eax, eax
ret
```

The second memory read of a disappears. The backend reuses the value
already held in eax.

This is a demonstrated optimization opportunity, not a guarantee that
all equivalent source code will emit an identical instruction sequence
on every backend or target.

### 1.5 Preserve the contract during lowering

For ordinary independently acquired storage regions, use the validated
ownership guarantee as the source of truth.

The C++ backend must nevertheless preserve the conditions under which
that guarantee is expressed:

- Derived pointers into a value must respect the same access
  relationships. Do not treat overlapping parent/child regions as
  unrelated exclusive roots.
- A pointer annotation must remain valid for its actual backend scope.
  Do not attach a whole-function promise to an access guarantee that
  only holds for a shorter acquisition interval.
- Shared handle metadata and indirectly accessible payloads must not
  automatically be treated as disjoint merely because their handles
  occupy distinct storage. Mow and synchronization mechanisms have
  their own acquisition guarantees, which may be exploited when proved.
- Unchecked code, external calls and runtime access paths must not
  invalidate a promise provided to the backend.
- Read-only contracts can supply additional information about
  modifications, but a C++ const pointer alone does not establish
  absence of aliasing or all memory effects.

If a backend promise cannot be justified, omit that promise. Do not
change Corbo's ownership semantics to force a particular optimization.

### 1.6 Implementation and acceptance

1. Consume validated ownership information from Program.
2. Select the backend access representation matching each proven
   exclusive acquisition.
3. Emit the appropriate restriction where valid.
4. Let the C++ optimizer eliminate unnecessary loads and allocate registers.
5. Check correctness and inspect optimized code on representative targets.

Test ordinary disjoint acquisitions, derived component accesses,
temporary restitution, overlapping-region rejection by the ownership
validator, shared handles, and unchecked/external operations.

Include a microbenchmark or generated-code test equivalent to the
verified example. Compare memory operations, not just source-code size.
No particular physical register allocation is required.

References:
- GCC, Restricted Pointers:
  https://gcc.gnu.org/onlinedocs/gcc/Restricted-Pointers.html
- LLVM, Introduction to load elimination in the GVN pass:
  https://blog.llvm.org/2009/12/introduction-to-load-elimination-in-gvn.html

## 2. Dead store elimination

### 2.1 Problem and invariant

An instruction may write a value to memory that is never observed
before that stored value is overwritten or its lifetime ends.

> A write may be eliminated when its result cannot be observed on any
> reachable path before being overwritten or destroyed, and the write
> itself has no required observable effect.

Example (ordinary scalar field):

```corbo
data.value = 10;
process(other);
data.value = 20;
```

If process cannot observe the first write, the first store of 10 may
be omitted. The final store of 20 remains.

### 2.2 Existing Corbo information

Use the existing ownership identities, structural availability,
exclusive access guarantees, read/write effects and control-flow
information. The validated independent acquisition of other excludes
access to data through that acquisition when the regions are disjoint.

Do not infer that an entire call has no other effects merely from
the exclusivity of its ordinary arguments. Account for other reachable
storage, runtime operations, shared abstractions and unchecked or
external code as required by their contracts.

Every reachable continuation must satisfy the non-observation
condition. An earlier read, a conditional path that does not overwrite
the value, or a required observation during cleanup can prevent the
optimization.

### 2.3 Preserve semantic operations

Eliminating a physical store does not authorize eliminating construction,
cleanup, required destruction, restitution or observable evaluation of
the right-hand side. Replacing a non-scalar value can perform finalization
even if its physical content is never subsequently read.

Preserve required observable accesses, including volatile or atomic
operations where the backend semantics require them.

### 2.4 Backend integration

Expose the existing non-aliasing and effect information through correct
C++ lowering, including the restrictions described in Section 1.
Let the C++ backend perform dead-store elimination where it can prove
the transformation. No new Corbo qualifier or separate ownership
validator is required.

Acceptance tests should cover:

- Consecutive scalar writes with no intervening observation.
- Writes separated by a call proven unable to observe the old value.
- An intervening read or possible read: preserve the necessary store.
- Conditional control flow: remove only when safe on all reachable paths.
- Replacement/finalization and observable right-hand-side evaluation:
  preserve required effects.
- Unknown external, shared or unchecked access: do not make unsupported
  non-observation promises.

## 3. Non-null ordinary acquisitions

### 3.1 Guarantee

An active, valid ordinary ownership position designates an existing
value. When its C++ representation is a pointer to that value,
the backend must preserve this guarantee: the pointer is non-null.

This is not a new source-language qualifier or an extra ownership
validation pass. It is an existing validity property made explicit
in the generated C++ when useful.

Expose this validity property systematically for pointer representations of
validated ordinary acquisitions. Non-nullness does not depend on whether the
virtual address currently has committed backing. Do not insert runtime null
checks to re-establish that ownership guarantee; preserve the checks required
at OS/resource, unchecked and external boundaries.

### 3.2 Backend expression

For a pointer-based calling convention, Corboc may supply the
`[[gnu::nonnull]]` function attribute for the applicable parameters:

```cpp
[[gnu::nonnull(1)]]
void process(Data* __restrict__ data);
```

The example marks the first argument non-null in addition to its
independent restricted-access guarantee. The backend can exploit
this fact to eliminate unnecessary null tests and related control
flow, when applicable.

If Corboc represents an acquisition using a valid C++ reference,
the corresponding non-null object-reference requirement is already
expressed by the representation. A redundant pointer attribute is
not required.

### 3.3 Preconditions

The attribute is a promise, not a runtime null check. Apply it only
to arguments guaranteed non-null on every valid call to the generated
function. Do not mark an arbitrary nullable runtime pointer,
uninitialized storage handle, optional payload, external pointer
or other representation merely because its enclosing Corbo value
is itself valid.

Preserve required null handling at unchecked, runtime and external
boundaries. The guarantee concerns the pointer to the acquired
value, not every pointer contained inside that value.

Validate the generated calling convention and its attributes; no
new language rule or machine-level optimization pass is needed.

Reference:
- GCC, Common Function Attributes (nonnull):
  https://gcc.gnu.org/onlinedocs/gcc/Common-Attributes.html

## 4. Explicit error propagation and no native exceptions

Corbo uses explicit error values (Result and Error), the associated
propagation operators, and fatal runtime failures. Ordinary Corbo
execution does not require C++ exception propagation.

When this property is preserved by lowering, declare the generated
functions `noexcept` and compile compatible generated code without
C++ exception support. Explicit Result returns and ownership
finalization remain governed by Corbo's existing rules.

```cpp
Result<Data, Error> process() noexcept;
```

The generated runtime and external interfaces must honor this
contract. If an external dependency can throw C++ exceptions, handle
them at an appropriate boundary before allowing the exception-free
generated code to execute across that boundary.

Do not remove necessary cleanup, failure handling or restitution
merely because C++ exception support is disabled. A non-throwing
function may still return an error or trigger a fatal runtime failure.

## 5. Backend compiler optimization configuration

Corboc is responsible for both generating C++ and invoking the
selected C++ toolchain with an appropriate optimization configuration.

> Enable every useful backend optimization compatible with the
> semantics of Corbo, the selected build profile and the target
> platform. Do not trade semantic guarantees for presumed speed.

### 5.1 Optimized build profile

The initial optimized GCC profile should use:

| Option | Purpose |
| --- | --- |
| `-O3` | Enable the backend's aggressive general-purpose optimizations. |
| `-flto` | Enable link-time optimization across compatible compilation units; supply the option at compilation and linking. |
| `-fno-exceptions` | Disable native exception support for generated code and runtime components satisfying Section 4. |
| `-march=<target>` | Select the intended processor instruction set. |
| `-mtune=<target>` | Tune code generation for the intended processor where applicable. |

Example for an optimized local native build:

```bash
g++ -O3 -flto -fno-exceptions -march=native ...
```

This example is conditional on the runtime/foreign-interface exception
contract and is not the default for portable distribution binaries.

Do not use the build host's instruction set for a different deployment
target. Expose target selection as compiler/build configuration and
use compatible options for the actual backend and architecture.

### 5.2 Preserve language semantics

Do not blindly enable every available flag. In particular, do not
enable -Ofast, -ffast-math or other semantics-relaxing modes unless
the language explicitly defines the corresponding behavior.

Keep required validation, bounds checks, capacity checks, failure
semantics, cleanup and ownership effects in optimized builds.
Eliminate checks only when their redundancy is proven.

The profile is not a claim that -O3 always gives the fastest result.
Measure representative workloads and select compatible options
accordingly. Debugging and diagnostic build profiles may use different
optimization levels.

The backend should implement its existing optimizations itself.
Corboc should provide ownership-derived guarantees and a suitable
configuration, rather than duplicating machine-level optimization
passes.

References:
- GCC, Optimize Options:
  https://gcc.gnu.org/onlinedocs/gcc/Optimize-Options.html
- GCC, Code Generation Options:
  https://gcc.gnu.org/onlinedocs/gcc/Code-Gen-Options.html
- GCC, x86 Options (target-specific architecture selection):
  https://gcc.gnu.org/onlinedocs/gcc/x86-Options.html

## 6. Further optimizations

Only pursue information established by Corbo that the C++ backend
cannot necessarily recover from the generated program itself.
Do not enumerate its existing optimizations as separate Corbo
features or introduce language qualifiers merely for optimization.

Functions' purity may often be inferred by the backend with sufficient
visibility; no new pure qualifier has been selected. Stronger-than-
natural allocation alignment has not been selected either.

Further optimization guarantees are to be developed individually.
