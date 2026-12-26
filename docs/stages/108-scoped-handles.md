# Stage 108 — Scoped values, typed addresses and dereference

[HANDLE.md](../../HANDLE.md) defines the ownership rules. The stage number
indexes this change across the existing pipeline. There is no separate handle
pass. The library implementation lives in [handle.crb](../../stdlib/src/handle.crb).

## Using the API

```corbo
use std::Handle;

struct Counter {
    n: i64;
    new() { self.n = 40; }
    pub fn increment(self) { self.n += 1; }
}

fn main() i64 {
    let c = Counter::new();
    {
        let h = Handle::new(c);
        h.increment();
        (*h).increment();
    }
    let result = c.n;
    return result;
}
```

The counter stays at the same address. While h exists, accessing c directly
would conflict. During each call the receiver acquires the counter through h.
When that call ends, h regains access. Ending h restores c with both increments.

## Grammar and saved semantic resources

- Struct and enum qualifiers use `: scoped`, `: scoped !send` or
  `: read scoped !send` with the independent markers optional. The AST retains
  the qualifier, its CST and source location. The type table records the
  defining symbol and qualifier node across specializations.
- An unqualified `Address<T>` takes one type argument. Name resolution
  records the built-in type constructor and resolves T normally. Type
  interning, inference, substitution and diagnostics keep the target TypeId.
  Address expressions require `unchecked`. The built-in type is always scoped.
- The local declaration `const p = addrof(x);` allows an explicit type.
  It creates an immutable runtime address through the normal variable
  declaration pipeline. The same address rules apply to `let`. Module
  constants and compile-time constant evaluation are unchanged.
- The AST builder gives `*h` the member and call structure of `h.deref()`
  while retaining the star's syntax and location for protocol checking.
  `(*h).method()` uses the ordinary member lookup on the result.
- During declaration typing a receiver with one matching direct
  `Address<T>` field can implement a synchronous, non-generic
  `fn deref(self) T` with `#(return: self)`. The signature table saves the
  matching field by declaration identity. The receiver's enclosing type
  can itself be generic. The address field transmits its limit even when
  the enclosing type has no explicit qualifier. Names such as Handle do not select a layout or
  grant access to a target.
- Member lookup tries the original receiver first. Only a missing name can
  start forwarding. A visibility error, a contract violation or a bad
  argument list for an existing member remains an error. MemberTable stores
  the selected dereference calls with their substitutions. Repeated receiver
  types end the search with a cycle diagnostic. The body typer registers the
  concrete callable bodies. Lowering evaluates the receiver once and invokes
  the saved chain using the ordinary call operations. Primitive sequence
  methods use the same receiver path, including push, len, capacity and range.

## Ownership mutations

| Operation | State update |
| --- | --- |
| Local `addrof(x)` | Acquire x temporarily. Form the typed address from that acquisition. BindAddress attaches its live position to the binding. Limit records the current activation. |
| Direct constructor field initialization | Install the existing whole parameter acquisition on the field. The declared constructor relationship must permit that parameter. The resulting scoped value is limited at the caller's construction site. |
| Move or retain | Move the binding, its guarded contents and original limit together. The address never takes the scalar-copy path. |
| `valueof<T>(p)` | Resolve exactly one live target with type T on every reachable guard and acquire it. A conflicting access fails through the shared owner stack. |
| Finalize | End outstanding nested acquisitions first. Restore the original position once the address holder ends. |

`ScopeLimit(ActivationId)` is a guarded structural fact. A receiving activation
must equal or descend from each active creator of the value and its live
contents. This check also applies when returning a value or installing it
in an older object. Repeated visits to a lexical scope have different
activation identities. The limit does not schedule destruction. Normal
scope exits, replacement, unwinding and cancellation still do that work.

The binding occupies definitive field storage under CORE-07. AddressBinding
distinguishes the external acquisition from that inline content. A move of
a holder retains the outstanding target stack and restriction. The ordinary
field validator continues to reject temporary inline contents. The existing
send checker propagates the library's explicit `!send` through holders.

## Calls and return contracts

The caller applies the declared source relationship to the whole receiver.
The callee must also establish that every returning path of the dereference
protocol selects the live target of the declared address field. Returning
an unrelated T would violate this requirement even if its type matched.

For a formal handle the input schema records the external acquisition at
`[Field(address), Target]`. Nested carriers extend that path. The logical
contract reports `self`, while the physical input origin preserves the
entire projection for call binding. The validator uses guarded membership
and predecessor links to restore the receiver before the original source.
Finite constructor recipes preserve the field receiving a retained
descriptor. An aggregate with the right type alone supplies no evidence
of a live target.

## Placement and native execution

The planner consumes typed execution flow and binding changes. The address
occupies one pointer-sized cell. Target is an external projection, so
the cell reserves no second T. Creation and transfer preserve the target's
bounded reservation. The backend records the source's home stack and
binding with the address cell, then selects the same storage using T's
saved size and alignment for ValueOf. Native C++ interpolation still
receives a constant pointer binding. Arbitrary native operations remain
the unchecked author's responsibility.

## Verification

- `cargo test --offline scoped_` covers ownership primitives, local
  address conflicts, escape and read checks, dereference resolution,
  calls through retained fields, nested handles and native cleanup.
- `python3 stdlib/tests/run.py handle` builds the [buffered stream
  client](../../stdlib/tests/handle.crb). It keeps the buffer in its own
  region, reads twice via the handle, then reuses the stream after
  restitution. The package test checks both exit code 42 and a single
  cleanup byte.
- The platform socket wrappers select a real first byte or the zero-length
  syscall's dummy byte before forming a single address. Run
  `python3 stdlib/tests/run.py sockets files random` for local native tests
  and `python3 stdlib/tests/targets.py` for cross-target boundaries.
