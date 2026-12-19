# Native blocks and constant C++ pointer bindings

## Selected interface

`@c`, `@c++` and `@asm` are lexically enclosed in `unchecked`. `addrof(value)`
forms the actual storage address of an addressable Corbo position; `valueof<T>(p)`
is the inverse typed-access form. Addresses are not manipulated by checked code.
Neither operation allocates or relocates the pointed-to value, and valueof is not
an implicit duplication operation.

Address operands enter C++ as **constant pointer bindings**. The generated
binding is `void* const`, and valueof's explicit type supplies typed access.
Reassigning that binding, including through a mutable pointer-reference parameter,
is invalid C++. A local native pointer copied from it is a separate native local.
The pointed-to value is not made constant by pointer constness.

```corbo
fn update(value: i64) {
    unchecked {
        let pointer = addrof(value);
        @c++ {
            *static_cast<int64_t*>(${pointer}) = 42;
        }
    }
}
```

This is an unchecked responsibility boundary. Native code can violate Corbo
contracts or cause undefined behavior. Const pointer inputs do not prove arbitrary
native pointer accesses, casts, lifetime management or thread safety. The native
implementation must preserve the declared ownership, initialization, read,
restitution and cleanup contracts. Native bytes do not silently establish a new
checked possession or restitution origin.

All std/runtime implementations, including their C/C++/assembly, must remain
available in std source. The maintained runtime is in `stdlib/native/runtime/`
and the shared generated-code helpers are in `stdlib/native/compiler-support.hpp`.
The driver embeds those same files for standalone compiler installation.
The compiler retains semantic analysis and code it
automatically generates, such as finalization, ABI glue and async state machines.
Do not implement a collection behind recognition of its type name.

## Source, grammar, CST and AST

The grammar uses the registered special sequence `? native block body ?`.
The source/parser lexical step recognizes the opaque body's extent, balanced
braces, strings/characters, C++ raw strings and comments. Only `${name}` outside
those lexical units is an interpolation. C++ statements are not parsed as Corbo.

The lexical step builds a `__native_body` CST with text fragments and explicit
operand nodes retaining original locations and delimiters. Normal consumers
recognize NATIVE_BODY and native_instruction; the complete parser still selects
the root CST. Raw whitespace/comments in native text are preserved once. The AST
builder consumes these already-recognized pieces; later passes never rescan the
source or reconstruct operands from native strings.

NativeInstruction stores language, literal header requests and ordered text/
expression parts, plus its CST and source location. AddressOfExpression and
ValueOfExpression have normal indexed expression/place/type children. Native
operands use existing Name/Self expression resolution and type inference.
Only explicit interpolations resolve as Corbo names. Literal header paths are
validated and deduplicated; they are not arbitrary compiler options.

## Saved type and ownership resources

Type::NativeAddress is a compiler-owned address value, separate from ordinary
usize. Its ABI layout uses pointer size/alignment. This lets copying a pointer
binding preserve its native class and constness rather than lose that information
in an ordinary integer. Address expressions are rejected outside unchecked,
including a pointer result consumed through an inferred callable.

The AddressOf flow primitive checks the source through common access validation
and creates only the address value. It does not acquire or duplicate the source,
change its existing obligations, or commit the source's payload pages.
OpaqueEffect validates its operand positions through the same engine and
invalidates scalar boolean facts across native execution. Mutable input effects
are conservatively recorded. It does not independently implement ownership or
infer initialization/transfers from foreign statements.

Memory planning consumes those saved effects and publishes ordinary reservations
for address-value storage. The existing bounded source binding supplies the
actual pointer. Slot formation/liveness validation does not commit its payload;
writing the address value touches only that value's own storage.

## Executable C++ lowering

Native lowering saves operand places, value categories and read-only facts from
successful proof rows. It retains ordered native fragments as executable IR.
The emitter resolves no names, reparses no text and reruns no earlier pass.

Each NativeAddress operand becomes a block-local `void* const` initialized from
its saved address value. Ordinary mutable scalar operands designate existing
scalar storage; read-only/constant scalar operands are read-only native inputs.
No native C++ aggregate copy is used to implement a Corbo value. Pointer aliases
make no independent restriction promise about the pointed-to objects.

The C++ toolchain checks the generated constant-binding contract. A native source
assignment `${p} = ${q}` fails compilation; it is not silently discarded or
redirected to a temporary mutable pointer. Writes through a valid pointer update
the original payload, including selected component storage and temporary inputs.

## Current implementation boundaries

Grammar/CST/AST, enclosure/name resolution and typing cover all three native
forms and both address expressions. Source-to-binary execution currently covers
addrof and C++ blocks with scalar/address operands. C emission, assembly emission,
valueof execution and direct aggregate operand exposure still fail explicitly at
their unsupported stage. They must be completed through the same pipeline before
claiming the entire std migration complete. No C-as-C++ compatibility is inferred.

The complete constant ownership/materialization policy remains **provisional and
to be challenged**. Header strings are compilation data, not runtime materialization
of an owned String.

## Verification

Parser tests preserve opaque bodies, interpolation locations, raw strings and
comments, and rewind malformed input. AST tests retain the originating CST;
resolver/type tests cover unknown operands, enclosure and checked-address use.
Shared primitive tests check source-owner/obligation preservation, fact
invalidation and failure without partial state changes.

`tests/support/backend_native.rs` uses the full source-to-binary path. It checks
constant pointer types, compilation failure on rebinding, mutation of the original
payload, local native pointer copies, Corbo pointer copies, selected-field
restitution and boolean updates through calls. Positive cases include debug and
optimized execution on macOS/arm64. The std migration consumes the same machinery;
see [Stage 64](64-standard-library.md).
