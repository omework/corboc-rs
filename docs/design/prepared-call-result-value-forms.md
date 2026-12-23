# Prepared call result value forms

Status: not selected. The user clarified the scalar example: returning a scalar
constant produces a new owned value. Use the existing materialization primitive
at return rather than adding the proposed callable result-form representation.
The broader constant policy remains provisional and to be challenged. The
historical proposal below is not authorization for new syntax, implicit
non-scalar copies or body-inferred public ownership contracts.

## Concrete missing fact

The current compiler distinguishes these existing results:

```corbo
const LIMIT:i64=42;
fn owned()i64{return 42;}
fn constant()i64{return LIMIT;}
```

The first result is an owned scalar evaluation. The second keeps the existing
owner-free constant operand and its immutable origin. `let n=constant()` can
materialize a scalar copy through the ordinary assignment primitive. Passing
`constant()` to a retain parameter cannot retain the static constant. Both
functions have the same result type and no input-source annotation.

This is not the withdrawn retained-item example. There is no temporary
possession or nested restitution obligation in this example.

The new mutation controller currently stops on constant returns rather than
substituting a fresh owned value. Removing that diagnostic alone would bypass
the existing constant policy. Calling the old validator afterward or walking
the callee body at the call site is not an acceptable replacement.

## Proposed saved representation

Expose already resolved value forms alongside the saved result type and
declared return-source relationship. Illustrative compiler schema:

```rust
enum PreparedResultValue {
    Owned {
        ty: TypeId,
        components: Vec<(Component, Arc<PreparedResultValue>)>,
    },
    Constant(ConstantValue),
    Input(ReturnSource),
    Alternatives(Vec<Arc<PreparedResultValue>>),
}
```

`ConstantValue` already retains the constant symbol or specialized/layout-query
origin and its resolved type. No constant payload is evaluated early. Component
forms also retain constants inside tuples and callable/future captures. Shared
alternatives remain factored; do not enumerate combinations across components.

The upper preparation boundary supplies the saved forms from successful resolved
value data. The ownership state consumes the corresponding existing owned or
constant primitives. A later body checks conformance. Calls read the saved
resource, without invoking typing, resolving names or walking a callee graph.

Input relationships still come from the selected return annotation for declared
functions/methods. This proposal does not infer a richer public input-source
contract from their bodies, introduce a new source annotation, copy on return,
or change the provisional rules for constants. Inferred callable interfaces
must remain explicit rather than defaulting to an independent result.

The precise producer and conformance boundary must be validated before this
representation is used for successful normal-stage publication. Cached value
forms are not themselves a successful body or physical construction proof.
