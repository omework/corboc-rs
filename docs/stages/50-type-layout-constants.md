# 50 — Compile-time type layout constants

## Language contract

Every concrete semantic type has compiler-provided `SIZE` and `ALIGN` constants,
measured in bytes and typed as `usize`:

```corbo
const BYTE_SIZE: usize = u8::SIZE;
const BYTE_ALIGN: usize = u8::ALIGN;

#(type:T)
fn stride(value:T) usize { return T::SIZE; }

struct Buffer {
    data: [u8];
    const DESCRIPTOR_SIZE: usize = Self::SIZE;
}

fn sizes() {
    let buffer_size = Buffer::SIZE;
    let sequence_size = [u8]::SIZE;
    let tuple_alignment = (u8,u64)::ALIGN;
    let partial_size = Buffer{data}::SIZE;
}
```

Named paths include builtins, nominal types, explicit generic applications,
`Self`, imported/qualified types and type parameters. Compound type operands
retain their existing AST type components. Generated future types can use their
existing type spelling, e.g. `work::SIZE` or `work<u8>::SIZE`; a generic query can
also receive a concrete future or callable type through `T`.
Unit has no additional source type spelling introduced here, but its saved
semantic type has the same constant API as every other concrete TypeId.

`SIZE` includes the complete fixed representation, links, inline cells and
padding from the [compiler ABI](42-memory-layouts.md). It excludes separately
reserved growing sequence elements, allocation capacity, forbidden tails and
virtual/page reservation overhead. `ALIGN` is a nonzero power of two, and SIZE
is a multiple of ALIGN. Examples on supported 64-bit targets:

| Type | SIZE | ALIGN |
| --- | ---: | ---: |
| u8 / bool | 1 | 1 |
| u64 / usize | 8 | 8 |
| str / [u8] | 16 | 8 |
| unit / empty struct | 0 | 1 |
| struct with one u64 field | 16 | 8 |

A zero SIZE is intentional; the separate minimum reservation charge is not a
language type size. A std pool still needs a nonzero slot stride and must respect
ALIGN when choosing bounded addresses. These constants do not initialize memory,
create an allocation, widen bounds or permit an invalid address access.

`SIZE` and `ALIGN` cannot be redeclared as struct constants or enum variants.
Ordinary global/module constants with those names remain ordinary constants.
A value is not a type namespace: `value::SIZE` is rejected. An unapplied generic
constructor, unknown type/property or incompatible expected type is diagnosed.

## Saved frontend resources

The implementation extends existing passes; none invokes memory planning:

1. Grammar routes ordinary named expressions through `reference_expression`.
   The former constant/variant primary alternatives duplicated the same path
   spellings and are removed from that position. Constant initializer operands
   keep their restricted grammar, including compound layout queries.
2. CST-to-AST keeps named `NameExpression` paths. Compound, partial and explicitly
   specialized future operands use `TypeLayoutExpression` with `LayoutType` and
   `LayoutProperty`. All children retain their CST origins, IDs, scopes and spans.
3. Name resolution saves `LayoutReference { target, property, builtin }` for named
   queries. It resolves a type owner through existing namespaces and privacy
   checks without inventing a declaration symbol for a compiler constant.
4. Declaration types save the queried type on the owner segment/type component;
   generic and partial resolution validate its application/selection. The query
   expression itself is typed `usize`, independently of the queried type.
5. `ExpressionTypeTable::layout_query(node)` returns
   `TypeLayoutQuery { target: TypeId, property: LayoutProperty }`. The saved
   inference input references the original target node so concrete body
   substitution can reuse it. Generic partial selections finish in the concrete
   context. A generic generated future named only for its layout still receives
   the usual saved body typing, without synthesizing or executing a call.
6. `BodyTyping::expressions` carries queries for that exact BodyKey. Template
   queries remain symbolic; their concrete instantiations need not have the same
   SIZE. No global numeric fallback is assigned to a type parameter.

## Shared immutable operand

Ownership lowering emits the existing constant primitive with
`ConstantOrigin::TypeLayout(query)` and type `usize`. The other origin is
`ConstantOrigin::Symbol(SymbolId)`; Stage 51 also retains specialized declaration
owners. This generalizes constant identity without
fabricating a symbol or ownership address for a layout property.

Engine validates that a layout origin names a concrete type and its value type
is `usize`. Existing constant read, materialization, assignment and forwarding
rules apply. Reads create no owners or restitution links; scalar `=` may
materialize an independent value. `:=`, mutation and retain reject an immutable
constant origin. The **constant policy remains provisional, to be challenged**,
as documented in [Stage 37](37-constants-recursive-contracts.md). There is no
layout-specific ownership validator or hidden runtime sizeof operation.

## Numeric publication and backend input

[MemoryPlanner](../../src/memory/planner.rs) requires the existing current,
successful ownership resource and explicit target. It builds the same
[LayoutTable](../../src/memory/layout.rs) used for storage placement, including
queried types with no value construction. All concrete types already receive
saved ownership shapes. Generic future layouts select the concrete descriptor,
not the earlier dependent prototype with the same argument bindings.

[LayoutConstantTable](../../src/memory/constants.rs) resolves saved frontend
queries from that LayoutTable:

```rust
pub struct LayoutConstant {
    pub query: TypeLayoutQuery,
    pub ty: TypeId, // usize
    pub value: u64,
}

// Read already-published resources only:
let constants = program.layout_constants(); // Option<&LayoutConstantTable>
// constants.get(node_id)                  global concrete query
// constants.in_body(&body_key, node_id)   concrete generic-body query
// program.memory()?.layouts.size_of(type_id)
// program.memory()?.layouts.align_of(type_id)
```

Global entries omit dependent templates. The body lookup is exact; it does not
fall back to another instantiation. The TypeId API serves every concrete type,
including partials, closures, futures, tuples, sequences and unit, whether or not
the program explicitly queries a property. A later emitter reads the integer
value from this resource; it must not use Rust/C++ native `sizeof`/`alignof`,
rerun inference or reconstruct an AST type from its spelling.

Values publish atomically with MemoryInfo only after the whole memory pass
succeeds. Failed planning preserves the previous resource. Upstream changes hide
stale constants through the existing ownership/type generation checks; clones
retain their own valid saved resource. Pointer ABI settings other than the
currently supported 8/8 configuration reject explicitly.

This implements the layout intrinsics. [Stage 51](51-constant-evaluation.md)
now evaluates constant arithmetic and dependencies with cycle/overflow checks
using these saved layout leaves. Pool internals, runtime allocation and C++
emission remain separate work.

## Verification

[Layout constant integration tests](../../src/memory/constant_tests.rs) cover all
builtin widths, target data, padding, empty types, concrete generic contexts,
Self, qualified public types, enums, recursion, sequences and capacity exclusion,
partials and generic partial selections, generated futures without calls,
callable/tuple/unit API coverage, constant initializers, shared ownership rules,
invalid owners/arity/overrides, publication, clones and invalidation.
[Primitive tests](../../src/ownership/validation_tests/constants.rs) verify reads
without state changes, materialization origin, write rejection and transactional
validation of invalid compiler constants.
