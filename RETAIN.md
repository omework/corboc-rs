# Retain — Call-site ownership transfer

## Principle

`retain` is a call-site qualifier, not a callable parameter qualifier. The caller decides whether to transfer ownership temporarily or definitively.

```corbo
process(value);         // Temporary ownership transfer
process(retain value);  // Definitive ownership transfer
```

A temporary transfer carries a restitution obligation. A definitive transfer relinquishes the caller's ownership without restitution. An existing restitution obligation toward another owner must not be silently erased.

## Read permissions

`read` remains part of the callable signature. It constrains modification of the received value independently of the transfer mode. A read-only possession can be transferred definitively.

## Callable compatibility

The callable defines its behavior; the caller chooses the transfer mode. The compiler rejects calls whose ownership conditions are incompatible with the implications of the callable body.

For example, `Vector.push` integrates an element into the vector's definitive ownership:

```corbo
vector.push(retain value);
vector.push(retain value.clone());
```

The first call relinquishes `value`; the second relinquishes an independent copy. Passing `value` temporarily is invalid if `push` cannot satisfy the resulting restitution obligation.

No `retain` qualifier is required in the definition of `push`.

## Ownership validation

The existing two-pass, scope-based ownership validation remains the foundation.

1. The first pass analyzes the scope using callable signatures and records callable nodes.
2. The second pass analyzes callable bodies and establishes their ownership implications. These implications are checked against the signature where relevant and against the actual call conditions.

The callable analysis context can contain the signature, call and body. Existing ownership mutations and scope-state rules remain applicable.

Return propagation annotations, such as `#(return: a | b)`, remain part of the callable contract. They describe possible origins of returned ownership, independently of the call-site decision to retain an argument.

## Scope finalization

Destruction remains dynamic. At scope finalization, the runtime resolves the actual ownership responsibilities:

- Temporary possessions are restituted according to their obligations.
- Definitively owned values are destroyed if their ownership has not been transferred to a value surviving the scope.
- Values whose ownership survives the scope are not destroyed by that scope.

Destruction of a value remains distinct from reclamation of its storage. The existing scope-based memory planning and cursor restoration rules remain unchanged.

## Code generation and optimization

The same callable implementation can support different compatible transfer modes. Its effective destruction behavior depends on the ownership conditions of the invocation; separate generated implementations are not required solely because of `retain`.

Static resolution of destruction decisions is a future optimization wherever the compiler can prove the effective ownership state. It is not a requirement of the language semantics.

## Superseded rule

This revision supersedes the previous rule that `retain` is declared on callable parameters. The decision to relinquish ownership belongs to the caller; the callable's behavior determines whether that decision is admissible.
