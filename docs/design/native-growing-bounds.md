# Native growing bounds — validated design

Status: validated by the user and implemented in native runtime ABI 3.
The language sequence descriptor and compiler type layouts are unchanged.

## Observed gap

The numeric model separates a reservation's usable capacity from a position's
initialized bounds. Native initialize_bytes previously exported a zero-length view
for an empty sequence and saved that view as its backing binding. The initialized
view is correct for existing reads/range selection, but cannot authorize growth:
derivation may narrow its zero-length bounds, never widen them to capacity.

The ordinary full reservation still exists in the memory plan. Native append
needs its explicit capacity authority to survive descriptor/call transfers,
without recovering a larger permission from an initialized subview or raw pointer.
The current source push path stops at executable backend lowering; no widening
or native append shortcut has been installed.

## Validated shared native address resource

Compiler-managed bounded-position binding metadata extends the existing binding,
keeping the language
sequence descriptor at its existing two words:

```rust
// Conceptual native/compiler resource, not a Corbo value layout.
struct BoundedPositionBinding {
    current: BoundedBinding,
    growth_limit: Option<BoundedBinding>,
}
```

Each BoundedBinding designates an existing bounded reservation/view, including
its storage instance token and actual storage context. This is native transport
of saved address facts, not an ownership checker, allocator, source reference or
new mutable alias available to checked code.

For an original growing owner:

```text
same reservation / fixed storage identity
usable capacity       [--------------------------------)
initialized bounds    [---------)
next append cell                [--)
forbidden tail                                         [xxxx)
```

current names the initialized view. growth_limit names the original reservation's
usable bounds. Empty initialization sets current to the existing empty view and
preserves the full saved usable reservation as growth_limit. It commits no
payload pages and grants no read access to uninitialized elements.

A derived possession carries its narrowed current binding and no growth_limit.
It cannot obtain authority by looking up its containing slot, exporting/importing
a number, copying another capability or inspecting the reservation's capacity.
Ordinary transfers carry exactly the previously validated authority; they cannot
reclassify a derived position as an original growing owner.

## Use by a future executable append

1. Use the saved original growth limit, current initialized count and compiler
   element-cell stride. Keep all arithmetic checked.
2. Derive and validate the full next-cell span within usable capacity. The
   forbidden tail is excluded. Region overflow remains a fatal failure.
3. Perform the saved element construction/binding under the existing ownership
   and stable-placement proof. This resource does not permit payload relocation.
4. Publish the new initialized view/count only after successful initialization.
   Actual checked writes commit only the pages they touch.

The original initialized upper bound advances within the fixed capacity; derived
bounds never widen. Read/range/finalization operations keep using initialized
bounds. Cleanup, restitution and reclamation continue through their existing
contracts. No length/capacity user API or pop semantics are selected by this
representation.

## Scope and separate remaining work

This is implemented as a shared native bounded-position resource using existing
reservation tokens and bindings, with std-visible native/runtime sources. Do not
add capacity words to language descriptors or alter T::SIZE/T::ALIGN. Runtime
ABI integration is explicit and tested.

## Native implementation

CorboPositionBinding carries current and growth_limit CorboBinding records; a
zero growth_limit is absent. Current is stored in the existing component binding
table. Only growth authority is additional metadata, keyed by the same live
holder slot and offset. Ordinary component replacement, constant replacement,
clear and holder release remove that authority. A transfer of the complete value
keeps its existing descriptor binding rather than creating a derived position.

corbo_position_binding_set installs previously validated initialization or
replacement facts. It validates liveness, source context, same storage instance,
same prefix start and current size within the explicit growth limit. A static
span cannot supply mutable growth authority. This is a trusted compiler/native
boundary, not an ownership proof or a public checked-language conversion.

corbo_position_prepare derives an adjacent, aligned span within the explicit
limit without touching payload or changing current bounds. corbo_position_commit
validates the live span and publishes the enlarged prefix after caller-proved
construction. Duplicate, nonadjacent, foreign, over-limit, revoked and stale
operations fail fatally. Commit compares the saved current binding before
publication; it cannot overwrite an intervening replacement.

Lowering now supplies InitializeBytes with the memory plan's full usable backing
extent, not the previous zero-sized location. Caller-sized backing keeps its
already bounded caller-supplied extent. initialize_bytes installs the separate
empty current view and original limit. bind_backing for range results installs
only current and clears growth. The native commit_backing helper checks stride
arithmetic and count/span consistency before updating the existing two-word ABI;
it constructs no element and performs no ownership transfer.

See [Stage 72](../stages/72-native-growing-bounds.md) for the API, invariants,
source-backed verification and remaining executable append boundary.

This solves capacity authority transport, not every append task. Finite repeated
contents, incoming-prefix finalization and stable element placement remain
separate saved contracts. Exact source prefixes now reach typed ownership and
memory/constant planning, but native push is explicitly unsupported.

See STD-002 through STD-005 in [the issue ledger](../ISSUES.md).
