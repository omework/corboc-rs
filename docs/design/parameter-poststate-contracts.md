# Modified-parameter contract discussion — parked

The user redirected work to profiling parallel ownership validation and clarified:
**a retained value cannot be assigned to an element that must be restituted.**
The earlier example is therefore withdrawn as a reason to introduce a new
parameter annotation. No `#(holder.item: item)` syntax or conservative new default
was approved. This document keeps the earlier discussion for later review; it is
not a blocker for profiling the current validated production analysis.

The general main-first contract-only cutover remains separate unfinished work.
The current profiling task parallelizes independent bodies in the production
dependency frontiers, retaining their existing body checks and proof machinery.

## Historical discussion — no new rule selected

## Reproduced issue

Item temporarily acquires a scalar counter in its value field. Holder definitively
owns an Item, preserving that Item's inner temporary obligation:

```corbo
struct Item {
    value: i64;
    new(value: i64)
    #(return: value) { self.value := value; }
}
struct Holder {
    item: Item;
    new(item: retain Item)
    #(return: item) { self.item = item; }
}
```

These two implementations have identical existing signatures:

```corbo
fn install(holder: Holder, item: retain Item) {
    // Implementation A: item is destroyed at function exit.
}
```

```corbo
fn install(holder: Holder, item: retain Item) {
    holder.item = item; // Implementation B: item survives inside holder.
}
```

If item temporarily owns n, implementation A restitutes n when its retained item
is finalized. Implementation B keeps n masked while holder holds that item.
Retain still means no restitution of the Item root; it does not erase the inner
obligation. This is the existing validated model, not a proposed rule change.

The source regression
`a_mutated_parameter_can_keep_a_retained_items_temporary_payload_alive` proves
that the current normal analyzer accepts reading n after A and rejects that same
read after B. It executes normal parsing, typing and ownership validation. No
fixture is hand-built to manufacture the distinction.

`#(return: ...)` cannot express it: install returns no value. A signature-only
caller cannot safely choose one post-state by inspecting that header. Reading
B's body at every call would defeat the approved level architecture.

## Proposed declaration-level extension

Generalize the existing return-relationship clause to permit an existing mutable
parameter field as its destination:

```corbo
fn install(holder: Holder, item: retain Item)
#(holder.item: item) {
    holder.item = item;
}
```

Proposed meaning: the named destination may receive or contain the source, with
all of its existing obligations. This is permitted source/containment information,
not permission to mutate a read argument, widen a partial, retain a temporary
root or suppress cleanup/restitution. Use resolved parameter positions and typed
field paths, and the same common guard/relationship operations as return clauses.
No physical storage destination is prescribed.

The matching default would be: a function must declare newly introduced
cross-parameter containment/debt relationships; without a clause it cannot silently
leave one input acquired inside another. Local body conformance would report the
missing declaration. This tightens an existing expressible signature and must
therefore be explicitly validated before implementation or fixture migration.
The syntax and exact coverage of alternatives/guards remain provisional like
return annotations; this proposal selects no index or enum-payload notation.

## Alternative

Let every ordinary mutable argument potentially carry retained inputs after a
call, preserving their correlations and obligations conservatively. This avoids
requiring the new clause, but also makes implementation A's caller unable to
assume n was restituted. Those relationships must remain conditional possibilities,
not several simultaneous actual owners. This is also a new default contract
interpretation and cannot be silently chosen as an implementation shortcut.

## Separation from approved compiler internals

Isolated body identity tables, immutable proof publication and per-call
input/result links have been approved independently. Their implementation can
continue without this language decision. They do not make an unspecified
parameter post-state known and cannot justify weakening or dropping a debt.
The production cutover and its full hex performance claim remain blocked until
the general boundary policy is defined and all required proof composition closes.
