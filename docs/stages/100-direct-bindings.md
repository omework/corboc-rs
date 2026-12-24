# 100 — Direct binding and component lookups

A source occurrence identifies a place. Its storage and permitted bytes
depend on the execution point. For example, during `let loan := pair.b`,
`pair` still names the same slot. A lookup of `pair.a` can succeed while
`pair.b` is masked. Restitution makes the
field accessible again at its original address.

## Stable identities

[Typed lowering](../../src/ownership/lowering.rs) records the place it has
already selected for a declaration, expression or assignment target.
This includes parameters, implicit constructor self, captures and the
intermediate projections of an assignment target. The concrete body key
separates generic specializations. Repeated lowering retains all distinct
places for a node. The [execution flow](../../src/ownership/execution.rs)
shares the resulting map with the address table.

```text
BodyKey + NodeId ─► Place { slot, path }
                           │       └─► static component or frozen selection
                           ▼
             activation + slot
                           │
                           ▼
           guarded root position ─► exact root storage
                           │
                           └─► typed component path ─► storage + guards
                                                             │
                                                             ▼
                                      requested bounded address or unavailable
```

A position carries its owner and logical address. Storage selection uses
the saved physical binding, which can differ from that logical address.
No new identity allocator is needed. A slot number alone has meaning only
inside its activation. A numerical address alone cannot distinguish
reused reservations.

## Querying a planned body

[Stage 104](104-exact-bindings.md) supersedes the earlier binding cursor.
Use `Program::bindings` to resolve the requested symbol, node, place or
interval at one execution location. [Stage 101](101-direct-resolution.md)
explains the saved component storage index. The earlier address-construction
measurements describe the removed whole-state scan.
