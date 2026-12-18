# Call and closure type inference

`CallTyper::resolve(&mut Program)` requires CallableResolver output. It resumes
saved constraints; it does not parse source, resolve symbols, reconstruct an AST
or invoke preceding analysis passes. Program owns the resulting CallTable in
TypeInfo alongside the refined expression, operator, member and callable tables.

A call checks arity, constrains each argument against its ordered formal type,
and unifies its result with the expression slot. Inferred/explicit generic
arguments are checked against their kinds and feature requirements, including
newly materialized nested type applications. Numeric literals receive these
constraints before the established i64/f64 fallbacks. Callable aliases keep their
existing declaration identity. New receiver-dependent members reached through a
call use shared operations over stored declarations and signatures.

Each generic invocation creates fresh inference slots for its own binders.
Arguments and expected results constrain the same slots. Tuple and nominal type
shapes decompose structurally; the rigid parameters of enclosing declarations
are not global inference variables. A completed call records the inferred
SymbolId-to-TypeId substitution. A generic binder with no determining context
produces a CannotInfer diagnostic instead of silently adopting an arbitrary type.

Closures create structural callable interfaces whose parameter/result slots are
shared with their existing body expressions. Typed parameters constrain their
slots; inferred parameters acquire their types from body use and calls. The body
tail, explicit returns and question-return actions constrain the result, with nested callable boundaries
respected. A closure with no result source has Unit result. Source parameter
symbols and nodes receive links when their types become known.

The temporary graph supports unknowns, known types, tuples and structural
nominal/callable/partial shapes, including higher-kinded constructor applications. Unknowns never enter TypeTable. Union operations
check heads, arity and recursive occurrences, then propagate child equalities.
All completed semantic descriptions are canonically interned.

`Program::call_types().get(call_id)` returns CallTyping with callee and declaration
NodeIds, specialized parameter and result TypeIds, and substitution. Pending
callee/inference entries remain explicit. Argument wrapper nodes acquire formal
type links; expression nodes retain their actual type. A whole value can satisfy
a partial selection contract, and an available parent selection can satisfy a
required descendant. Generic retain parameters cannot instantiate to partial
types. Ownership and restitution proofs are validated in a separate stage.

Call publication is transactional, preserves AST/CST/symbol resources, and clears
with upstream output. The original basic expression plan is retained so a basic
or operator rerun cannot accidentally reuse call-derived facts.

Tests exercise ordinary/aliased calls, literal refinement, independent generic
invocations, expected-result inference, nested nominal arguments, methods reached
through call results, closure inference, arity/type errors, uninferrable binders,
reruns and invalidation. Deferred protocol and generic capability obligations are
tracked in the completion ledger; this pass alone is not stage completeness.

Concrete generic-body validation follows in [stage 29](29-instantiated-bodies.md).
Its contexts preserve lexical generic environments in closure identity and
resolve dependent static paths without overwriting prototype links.

## Qualifier preservation and send checking

`CallTyping::contracts` retains resolved read/retain/send flags alongside argument
TypeIds. Typed and inferred closure interfaces preserve post-colon qualifiers;
receiver substitutions and feature comparisons retain them too. Final marker
eligibility and captured-value requirements are checked by
[Stage 38](38-parameter-qualifiers-send.md), after concrete body typing.

## Calls originating from bracket ranges

The AST builder supplies the ordinary method-call tree inside
RangeAccessExpression. This pass resolves that existing tree using the same
member, inference, generic-bound and contract operations as an explicit range
method call. Its CallTyping belongs to the embedded call NodeId; value typing
records the source range-to-call link and validates integer endpoints. Concrete
body contexts retain their own records. See [range access](59-range-access.md).
