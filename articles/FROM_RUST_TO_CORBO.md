# From Rust to Corbo: Questioning References and Permissions

*What if passing a value without copying it did not require borrowing it?*

Rust was a major source of inspiration for Corbo. Its ownership model
demonstrates that the responsibility for a resource can be expressed in a
programming language and checked by a compiler, rather than left entirely to
the programmer.

Corbo begins with that same insight, but questions several of the design
choices that follow from it in Rust.

This is not an attempt to reproduce Rust with different syntax. It is an
attempt to reconsider the underlying problem, distinguish its essential
requirements from the complexity introduced by a particular solution, and
build a different model around a smaller set of primitives.

## 1. What problem are references solving?

Consider a value that a function needs to operate on.

We want the function to access the value without duplicating its contents.
We also want the caller to be able to use the value again when the function
has finished.

These are two requirements:

- Access the existing value without copying it.
- Preserve the caller's ability to recover the value afterward.

Neither requirement, by itself, says that the caller must remain its owner
while the function operates on it.

Rust solves this problem through borrowing. A function can receive a
reference to a value without taking its ownership. The original owner
remains responsible for the value, and the reference provides controlled
access to it.

For example:

```rust
fn increment(value: &mut i32) {
    *value += 1;
}

let mut value = 10;
increment(&mut value);
assert_eq!(value, 11);
```

This works. The value is not duplicated, and the caller can use it again
after the call.

But introducing a reference also introduces a distinction between the
entity that owns a value and the entity that is allowed to access it.

That distinction creates another problem to solve.

## 2. The complexity introduced by borrowing

Once ownership and access can coexist independently, the language needs
rules describing their relationship.

Can multiple references access the same value? Can they modify it? When
does a reference become invalid? Can the owner move or destroy the value
while it is still accessible through another path?

Rust addresses these questions through its borrowing rules, the distinction
between shared and mutable references, and lifetime analysis.

The system is coherent. These mechanisms are not arbitrary complications:
they protect the validity of the access model that Rust provides.

The question behind Corbo is more fundamental:

**Is that access model itself necessary to solve the original problem?**

In ordinary sequential execution, the caller does not need to operate on
a value at the same time as the callee. It needs the value to be available
before the call and available again afterward.

Instead of allowing access independently of ownership and then regulating
the interaction between the two, could we transfer ownership temporarily?

## 3. Zero Ref: transfer instead of borrowing

Corbo's answer is a model called **Zero Ref**.

A value has an exclusive active owner. Passing it to an ordinary function
temporarily transfers that ownership to the function. At the end of the
call, the value is automatically restored to its originating owner,
unless the function's contract specifies otherwise.

The conceptual equivalent of the previous example is:

```corbo
fn increment(value: i32) {
    value += 1;
}

let value = 10;
increment(value);
// value is now 11.
```

The transfer need not relocate or copy the underlying value. The compiler
can generate an address-based operation while the language expresses
a change of ownership.

During the call, the caller's ownership is suspended. The function owns
the value and can operate on it within its contract. After restitution,
the caller becomes its active owner again.

Restitution means restoring a valid value to its originating position.
It does not mean undoing the modifications made during the transfer.

This is the central difference:

| Rust borrowing | Corbo temporary ownership |
| --- | --- |
| The caller retains ownership. | The caller's active ownership is suspended. |
| The function receives a reference. | The function receives ownership temporarily. |
| Access is governed by the borrowing relationship. | Access follows exclusive active ownership. |
| The borrowing relationship ends. | Ownership is automatically restored. |

Corbo does not eliminate machine-level pointers or addresses. It eliminates
ordinary references as a primitive of the source-language ownership model.

That distinction matters. Zero Ref is not a claim that processors can
operate on memory without addresses. It is a choice about what programmers
must express and what the compiler must validate.

## 4. Why should ownership and permission be independent?

Rust distinguishes ownership, binding mutability and the kinds of access
provided through references. An ordinary owned binding is not mutable by
default, and different borrowing modes grant different capabilities.

Again, those choices are internally consistent with Rust's model.

Corbo takes a different approach:

**The active owner has full ordinary access to its value by default.**

There is no need to specify mutability every time an ordinary value is
created. Nor is there a need to arbitrate between the permissions of
multiple ordinary references when only one owner can access the same
resource region at a time.

Corbo still permits an explicit restriction through the `read` qualifier.
A developer may want to guarantee that a function does not modify its
input, or that a constructed value is read-only. This is a useful contract
in its own right.

But restriction is the exception to the owner's ordinary rights, not a
permission that must be granted on every occasion.

Likewise, `retain` describes a separate aspect of a contract: the receiving
scope takes the value definitively and does not restore it to its previous
owner.

The concepts answer distinct questions:

- **Ownership:** who has active possession of the value?
- **Read:** is modification restricted?
- **Retain:** does possession have to be restored?

The goal is not to remove useful guarantees. It is to avoid making the
programmer coordinate independent access capabilities merely to express
an ordinary sequential operation.

## 5. Restitution instead of user-expressed lifetimes

Rejecting references does not make the lifetime of a resource irrelevant.

Storage must remain valid while a value is in use, and a temporary owner
must be capable of restoring that value to a valid destination.

Corbo addresses these constraints through ownership states, scopes and
restitution obligations rather than ordinary reference lifetime parameters.

The compiler tracks the active owner, the originating resource position,
and any outstanding restitution obligation.

At a control-flow boundary, it examines the possible reachable exit
states. Every relevant path must satisfy the ownership contract.

A transfer cannot escape its valid restitution destination merely because
it is placed inside another value or returned from a function.

Corbo therefore still needs static analysis of resource validity over
time. The objective is to make that analysis a direct consequence of
resource ownership and restitution, while minimizing the additional
relations the programmer must describe.

A value may also be transferred definitively or temporarily through
assignment. The distinction is explicit:

```corbo
let temporary := resource; // Temporary ownership.
let permanent = resource;  // Definitive transfer of a non-copy value.
```

These lines illustrate independent alternatives, not successive operations
on the same unavailable source. Scalar copies follow the language's
existing assignment rules.

The operators do not introduce new ownership mechanisms. They express
the disposition of an ownership transfer.

## 6. Partial resources without references

An important test of the model is whether it remains useful when we do
not want to transfer an entire object.

A field of a structure, an element of an indexed container, or a bounded
portion of a string can be considered a region of an existing resource.

For example:

```corbo
let name := person.name;
let part := text[0..5];
```

The selected non-copy resource is temporarily transferred, with a known
restitution destination. The source cannot be accessed as a complete
value while a nonempty portion is outstanding. Distinguishable and
available disjoint portions may still be accessed.

If the compiler cannot distinguish two regions, it must conservatively
preserve exclusivity rather than assume that they are independent.

This is also the idea behind retaining `str` in Corbo: a bounded
possession of an existing text resource rather than an ordinary
borrowed reference. When acquisition is valid, no copy of the text
and no separate backing allocation are needed.

The same ownership rules apply. The model gains another way to identify
part of a resource, not a separate mechanism for managing its lifetime.

## 7. Sharing is a distinct requirement

Exclusive ownership does not imply that every useful program can be
written without shared identity, persistent handles or synchronization.

Rust already acknowledges these requirements through abstractions such
as `Rc<T>`, `RefCell<T>` and mutexes.

Corbo also needs mechanisms for sharing, but it does not make their
access model the default for ordinary values.

For single-threaded shared identity, Corbo proposes `Mow` (Multi Own).
Multiple authorized handles may identify the same underlying resource,
while access to that resource remains exclusive.

Where a conflict can be established statically, the compiler rejects it.
A conflict that cannot be established statically can be guarded by the
runtime according to the sharing abstraction's contract.

For concurrent access, synchronization is required. The ownership model
does not make the cost of synchronization disappear.

Corbo's decision is to encapsulate these requirements in dedicated
abstractions, with their own explicit costs and guarantees, rather
than to expose ordinary references throughout the language.

This has a trade-off: Rust permits multiple shared read accesses to an
ordinary value where its rules allow them; Corbo deliberately does not
provide that capability as a default ownership primitive.

Whether that restriction is acceptable in general-purpose programming
is an empirical question that Corbo must answer through real programs.

## 8. Consequences for memory and performance

Corbo separates the ownership of a value from the physical location of
its storage.

A temporary transfer can change who may use a value without moving the
value in memory. An exclusive owner does not need an independent copy
to operate on it.

Stable storage identities also provide the compiler with a basis for
tracking resource availability, identifying final storage destinations,
and making allocation decisions compatible with scope-based cleanup.

The allocation model can use fixed regions for growing containers,
with a tightly bounded configuration on embedded targets or generous
virtual address reservations on systems that support demand-backed
memory.

These are consequences of the proposed architecture, not evidence that
Corbo is already faster or safer than Rust.

A compiler must preserve all the relevant guarantees when lowering
the language into its backend. Any no-alias assumption communicated
to the C++ compiler, for example, must hold for the actual generated
access paths. Shared handles and unchecked operations cannot be treated
as exclusive ordinary values without proof.

The goal is to make optimization opportunities available without
requiring ordinary programmers to manually express the compiler's
internal memory analysis.

## 9. Simplicity as a design constraint

Corbo's ambition is not to make every operation legal, nor to promise
that the compiler can prove every property of every program.

It is to choose a small set of useful guarantees and develop a coherent
model around them.

When a new feature presents a problem, the first question should not
be which new rule or exception to introduce. It should be whether the
existing invariants already describe the problem, or whether those
invariants need to be expressed more precisely.

The compiler may need complex implementation machinery. The programmer
should not automatically be required to participate in that complexity.

This also means that Corbo must be honest about its own limits. It
needs to validate resource restitution across control flow, handle
partial initialization and destruction, preserve storage through
ownership transfers, and define the boundary between static guarantees
and runtime checks.

A smaller surface model is a design hypothesis. It is not, on its own,
a proof of soundness, implementation simplicity or runtime performance.

The success of the model will be determined by the programs it allows
people to write, the programs it correctly rejects, the quality of
its diagnostics and the performance of its generated code.

## Conclusion

Rust's ownership model changed the way we think about resource management.
Corbo is a continuation of that inquiry, not a rejection of ownership
itself.

The choice that Corbo challenges is the introduction of references as
the ordinary solution to accessing existing values without copying them,
followed by the system of permissions and lifetime relations necessary
to regulate those references.

By making ownership temporarily transferable and automatically
restitutable, Corbo asks whether the original problem can be solved
without introducing those additional relationships into everyday code.

If Corbo can deliver general-purpose expressiveness, sound resource
management and competitive performance with this approach, it will
provide evidence that references and their associated permission model
were a design choice rather than a fundamental requirement.

That is the experiment.

**Transfer ownership. Restore it when required. Keep sharing explicit.
Let the compiler handle the rest.**

---

### References

The descriptions of Rust in this article are based on its official
documentation. The proposed Corbo semantics are design choices, not
claims about the current completeness of the Corbo compiler.

- [The Rust Programming Language — References and Borrowing](https://doc.rust-lang.org/book/ch04-02-references-and-borrowing.html)
- [The Rust Programming Language — Validating References with Lifetimes](https://doc.rust-lang.org/book/ch10-03-lifetime-syntax.html)
- [The Rust Programming Language — RefCell and Interior Mutability](https://doc.rust-lang.org/book/ch15-05-interior-mutability.html)
- [Rust Standard Library — Rc](https://doc.rust-lang.org/std/rc/)
- [The Rust Reference — Interior Mutability](https://doc.rust-lang.org/reference/interior-mutability.html)
