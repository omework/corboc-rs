# Stage 63 — Exact bounded access

The former flat coverage pass has been removed. [Stage 104](104-exact-bindings.md)
supersedes its table and API. A partial selection still excludes omitted fields
and masked ranges. The compiler checks the requested position in saved flow
state and uses its existing physical binding.

For example, acquiring `data.a` prevents use of the original `data.a` and
the entire original `data`. An access to `data.b` can still succeed. The
planner never calculates the complement of `a` or frees its storage.
Restitution changes which identifier can use the bytes without moving them.

The [bounded address model](47-bounded-addresses.md), [array selection
rules](74-array-partial-availability.md) and [virtual memory
model](48-virtual-memory-model.md) still apply. The original measurements
of coverage construction are historical.
