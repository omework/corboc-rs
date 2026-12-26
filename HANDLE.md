# Handle<T> and scoped ownership

**Status** — Agreed ownership rules. The implementation uses the shared
pipeline through native execution. See [Stage 108](docs/stages/108-scoped-handles.md)
for the supported protocol and tests. The buffered reader here illustrates
a client of the API. [Stage 109](docs/stages/109-buffered-streams.md)
covers the blocking and async implementations, including their owned
byte windows and native stream restitution tests.

## Agreed model

`Handle<T>` is a definitively owned, scope-bound smart pointer. Creating it
has the acquisition effect of `:=` on an existing value. It masks the previous
owner, preserves the value's storage identity and gives the handle exclusive
possession. Ending that acquisition restores the previous owner automatically.

The distinction that matters for Zero Ref is who may act on the value.
The indirection is explicit. There is one active owner for any overlapping
region, even for reads. The programmer manipulates an owned value and never
supplies an address or a lifetime parameter.

| Mechanism | Effect |
| --- | --- |
| `:=` | Temporarily acquire an existing value and record where to restore it. |
| `retain` | Acquire the argument definitively. Its previous owner gets no restitution of that argument. |
| `scoped` | Limit how far a value and its holders may travel. |
| `Handle<T>` | Own a handle definitively while its target remains temporarily acquired. |

`scoped` is a general type qualifier, independent of `retain`. It grants
neither indirection nor permission to acquire another value. A handle adds
those specific operations. [Mow](MOW.md) permits several handles to a shared
descriptor. A Handle cannot be shared or cloned.

## Thread confinement

`Handle<T>` is always `!send`, even when `T` is send. The handle keeps a
temporary acquisition on the originating thread. Its scope limit controls
how long it may live. The independent `!send` qualifier prevents transferring
that acquisition to another thread. Declaring a type `scoped` alone does
not make it `!send`.

The ordinary send rules propagate this restriction through stored fields,
enum payloads, closure captures and stored future state. A `BufReader<T>`
containing `Handle<T>` is therefore automatically non-send. Passing the handle
or the reader with `retain` preserves this restriction.

## Two ownership relationships

Assume `file` is an available, initialized File. The following example
uses the std spelling.

```corbo
{
    let handle = Handle::new(file);
    let reader = BufReader::new(handle);
    reader.read(output)?;
}

file.read(output)?;
```

| Point | Owner of the handle | Active owner of the file between operations |
| --- | --- | --- |
| Before creation | None | `file` |
| After `Handle::new(file)` | `handle` | The handle's acquisition |
| After `BufReader::new(handle)` | `reader.stream` | The same acquisition |
| After reader destruction | None | `file` |

Moving the handle into the reader ends the local binding `handle`. It
neither restores `file` nor acquires it a second time. A call through the
handle can temporarily acquire the target again. It must restore the handle's
possession before that possession can end. Changes to the file remain visible
after restitution.

The reader owns the handle and the buffer definitively. The file remains in
its original storage. The reader has no inline File field containing a
temporary possession. [CORE-07](RULES_REVISION.md#core-07--propriété-définitive-des-champs-de-structure)
continues to reject such a field, including inside an ordinary nested value.
There is no exception for a struct whose name happens to be Handle.

Destroying a handle ends its acquisition exactly once. It does not finalize
the target. The restored owner remains responsible for the target under the
ordinary cleanup rules. The handle must finish before its restitution origin
or the target storage can disappear.

## Address<T>

**Approved language primitive.** The compiler provides `Address<T>`, a
typed, immutable binding to the address of a value of type `T`. A struct
may declare a field of this type. Only `unchecked` code may initialize
or inspect the address. Once initialized, the binding cannot be redirected.
The target remains subject to its own read and ownership restrictions.

For an addressable `value` of type `T`, `addrof(value)` produces
`Address<T>`. The inverse operation `valueof<T>` requires a matching
`Address<T>`. Neither operation grants independent ownership of the target.

## Address identity and dereferencing

The constructor uses `addrof(value)` inside `unchecked` to obtain the
address of the acquired value in its existing storage. The handle keeps that
binding fixed until it is destroyed. Moving the handle preserves the binding.
Every `Address<T>` is intrinsically scoped. Forming one immediately
acquires the designated position temporarily, exactly once. The previous
owner stays masked even if the program never dereferences the address.
The acquisition cannot extend the lifetime of the target.

```corbo
unchecked {
    const a = addrof(value);
    const b = addrof(value); // rejected, a still masks value
}
```

The local `const` spelling for `addrof` names a runtime binding. The same
rules apply with `let`. Moving the address transfers the acquisition and
its original scope limit. An initialized address cannot be redirected.
Disjoint components may be acquired independently. At the end of the last
holder the previous owner regains the exact position.

A constructor that initializes its result field directly from an acquired
parameter installs that existing acquisition. The caller creates the scoped
result, including its address binding. The binding transmits that scope
limit to its holder even without a qualifier on the enclosing type.
A separate local address created
inside the constructor cannot be promoted into that field.

`deref` uses `valueof<T>` inside `unchecked` to recover access to that same
value. For this known origin, the compiler already knows which live
acquisition, bounded region and storage identity the address belongs to.
It preserves them through the round trip. It neither reconstructs T from
copied bytes nor creates a second independent owner. Checked callers use
`deref`, `*` or ordinary method syntax without handling addresses.

The constant binding prevents redirection. The owner stack enforces
exclusivity. A numeric address alone cannot establish ownership, especially
when a later reservation reuses an address. Arbitrary native operations
inside `unchecked` remain the programmer's responsibility under the
[native block contract](docs/stages/65-native-blocks.md).

For a method on File, all three spellings use the same target access.

```corbo
handle.read(output)?;
(*handle).read(output)?;
handle.deref().read(output)?;
```

For a call whose result carries no acquisition, the same File goes through
these owner stacks, with the active owner on the right.

```text
Before construction     [file]
Handle alive            [file, handle]
During read             [file, handle, receiver]
After read              [file, handle]
After handle cleanup    [file]
```

These are logical ownership positions. Resolving `*` does not add a
second acquisition on top of the one required for the method receiver.
If a result carries an acquisition, the ordinary restitution rules keep
that acquisition live until the result releases it.

## Whole-receiver contract

`#(return: self)` covers access through an acquisition managed by the
receiver, including `*self`. While the result carries that acquisition,
the whole receiver stays masked, including its other methods. Releasing
the result restores the receiver. The original source stays masked until
the handle ends. The signature needs no separate `#(return: *self)` form.
The body must still establish the actual target and its restitution chain.

## Creation scope and scope limit

The creation scope determines normal local destruction. The scope limit is
the outermost active scope a value may reach. A directly `scoped` instance
gets its limit at its creation site. A move preserves that limit. A holder
inherits the limits of the values it contains, transitively.

```text
S0  file is available here before S1 starts
 └─ S1  create handle H here                    limit of H = S1
     └─ S2  create reader R containing H        limit of R = S1
         └─ S3  a helper may use R here
```

R still ends in S2 on ordinary fallthrough. Its inherited limit does not
promote it to S1. An explicit return from the callable in S2 may transfer
R into S1. A further return into S0 is forbidden while R contains H.
Returning explicitly never overrides a limit. The same restriction applies
to storing the value in a longer-lived object or capturing it in an escaping
closure or future.

If a holder has several limits, every applicable limit must hold. For
nested scopes this gives the innermost limit. Replacing or destroying a
component must settle its acquisition and preserve any remaining limits.
Choosing one branch cannot authorize an escape that fails on another
reachable branch.

## Why the target outlives the handle

The lifetime guarantee follows from temporary acquisition and scope
containment together. A valid handle can only be created from a live,
available target with a restitution origin. At creation, that origin is
in the current active scope or an enclosing one.

- The acquisition masks the previous owner. While masked, it cannot
  destroy or replace the acquired value, even through an enclosing object.
- The handle cannot survive its creation scope. Moving it into a holder
  carries the same limit, including through a retained argument or an
  explicit return. Ending the original handle label does not end the
  acquisition if the handle itself moved.

The handle therefore ends before the target, at the latest during cleanup
of the same scope. When both end together, the owner stack determines the
required order, even if the final holder was declared before the target.

```text
End active uses through the handle
    → finalize the handle and restore the previous owner
    → allow that owner to finalize the target if it is also ending
    → allow reclamation once the storage is no longer live
```

This order applies on normal exit, early return, error propagation and
cancellation. Suspension preserves the acquisition. An exit that cannot
honor the order is invalid. The same ownership and scope checks establish
the guarantee without programmer-supplied lifetime parameters or a separate
lifetime analysis pass.

## Buffered reader example

The reader accepts an already created handle with `retain`. The handle is
created in the scope that needs the reader. A reader constructor that creates
the handle inside its own body could not export that locally limited handle.

```corbo
#(type:T)
pub struct BufReader {
    stream: Handle<T>;
    buffer: [u8];
    start: usize;
    end: usize;

    pub new(stream: retain Handle<T>)
    #(return: stream) {
        self.stream = stream;
        self.start = 0;
        self.end = 0;
    }
}
```

The [return annotation](RETURN_CONTRACTS.md) records that the result can
contain the supplied handle. Its original limit travels with it. The
constructor sketch omits the stream's read constraint and buffering methods.
The buffer starts empty. Region capacity alone does not initialize its bytes.
Restoring the stream preserves its actual cursor. Read-ahead may already have
consumed bytes that remain in the reader's buffer.

## Implementation

### Standard library

Both operations are visible in [the std source](stdlib/src/handle.crb).
```corbo
#(type:T)
pub struct Handle: scoped !send {
    address: Address<T>;

    pub new(value: T)
    #(return: value) {
        unchecked {
            self.address = addrof(value);
        }
    }

    pub fn deref(self) T
    #(return: self) {
        unchecked {
            return valueof<T>(self.address);
        }
    }
}
```

### Compiler contract

1. Extend the existing type qualifiers on structs and enums with `scoped`.
   Keep the qualifier's source location on the AST and its declared property
   on the resolved type. The active limit belongs to a concrete value.
2. Extend the existing native address representation with a typed,
   write-once storage binding. The handle owns the binding itself. Only
   unchecked code can initialize or inspect its address. Preserve its
   resolved origin across moves. The current C++ block-local constant
   pointer alone cannot enforce this across calls.
3. Use the constructor call site's active scope as the limit of the new
   instance. Validate the stored address against the actual argument's
   temporary acquisition and the declared `#(return: value)` relationship.
   On successful construction transfer that acquisition to the handle.
   This prevents premature restitution at constructor exit. On failure
   unwind it normally. An annotation alone cannot create a binding.
4. Recognize a validated `deref(self) T` as access to the bound target.
   Save this effect on the resolved callable contract so callers cannot
   interpret its result as an independent T. Validate the body against the
   binding's type and origin. An ordinary method with the same name cannot
   acquire these privileges by spelling alone. Implement executable
   `valueof` through the shared flow, memory and backend stages.
5. Resolve a method directly on the receiver first. If the name is absent,
   try its validated dereference target. Explicit `*` uses the same
   operation. Evaluate the receiver once, preserve visibility, bounds,
   read restrictions and ownership checks, and reject resolution cycles.
   A failed argument or permission check on an existing method must not
   trigger fallback. Record the selected calls once during type resolution.
   A temporary target cannot be detached with a definitive move.

### Ownership state and mutations

Reuse the current value identities, guarded facts, scope activations and
owner stacks. A lexical ScopeId identifies the source block. An ActivationId
distinguishes visits to it, including recursion and repeated calls. Track the
limit by the actual activation in the appropriate body and invocation.

```text
per value, under its existing guard
    own limit          optional creation activation
    effective limit    own limit combined with live component limits

per handle identity
    acquisition        existing active position on the target's owner stack
```

The stack already records the restitution predecessor. Keep the handle's
acquisition separate from its definitively owned field contents. This lets
the existing field check inspect every stored value without skipping debts
or traversing the target as an inline child.

| Mutation | State change |
| --- | --- |
| Create handle | Acquire the source, push its new active owner and bind the fresh handle to that position and current activation in one transaction. |
| Move or retain | Transfer the handle identity and preserve its limit and acquisition. |
| Install or replace | Check the destination, update affected holders and preserve the original source guards. |
| Return | Check the receiving activation against the effective limit and the live restitution origin before transferring the binding. |
| Finalize | End nested uses, restore the predecessor once, then release the handle's own storage. |

Use the ordinary AST mutation producers and typed flow to resolve source
expressions once. At call boundaries map input limits through the saved
parameter and result bindings. Validate stores into existing caller-owned
objects as well as returned values. Track limits on the changed containment
path. No instruction snapshots, whole-program lifetime scan or second
ownership validator are needed.

### Storage and backend

Represent a handle with a fixed-size binding to the target's existing
bounded storage. Reuse the current address and reservation primitives.
Keep scope limits in compiler state. The handle occupies its own field
space, preserving the target's address, alignment, bounds and reservation
identity. Moving the handle never copies the target or creates a new
reservation for it.

Memory planning consumes validated execution flow and memory mutations.
It must keep the original reservation alive until the acquisition ends.
It must not inspect ownership proofs. Lower access and cleanup through
executable IR. Derived accesses preserve their relationship to the original
storage. No independently restricted alias may be fabricated.

### Acceptance checks

- Parse the qualifier and preserve it through AST, type resolution and
  generic specialization. An unrelated user-defined Handle has no privileges.
- Compare explicit `deref`, `*` and forwarded calls for the same target,
  receiver evaluation count, mask and restitution. Check direct method
  precedence, resolution cycles, mismatched origins, address reassignment
  and access outside `unchecked`. Preserve ordinary scalar copy semantics.
- With a send target, reject passing its handle or a containing reader to
  a send parameter. Verify that a closure capturing the reader is non-send
  and that local use and restitution still succeed.
- Reject simultaneous overlapping acquisitions, use of a masked source,
  sharing, implicit copying, and creation without a restitution origin.
- Move a handle through a retained constructor and a nested holder. Confirm
  stable target storage and exactly one restitution on success and early exit.
- End the holder and target in the same scope with the holder declared
  first. Verify restitution precedes target cleanup and storage release.
- Exercise S2 fallthrough, an explicit return to S1 and rejected escape to S0.
  Include two live limits, conditional replacement, repeated calls, recursion,
  escaping captures, suspension and cancellation.
- Keep ordinary temporary-field rejection intact. Test read restrictions,
  bounded subregions and destruction before the original owner ends.
- Run a real buffered stream client through the shared source-to-native
  pipeline. Check that the restored stream still operates and closes once.
