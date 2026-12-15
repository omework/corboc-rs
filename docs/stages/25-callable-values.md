# Callable values

`CallableResolver::resolve(&mut Program)` requires completed member typing. It
reads saved signatures, resolved names, specialized member selections and the
pre-default inference graph. It invokes no preceding pass or syntax builder.

`Type::Callable(CallableType)` records the original declaration NodeId, ordered
parameter TypeIds, exact read/retain/send contracts, result TypeId, remaining generic
binder SymbolIds, captured/specialized arguments and async flag. Dependent partial
parameters keep their already-built source selection descriptors alongside base
types until a concrete invocation resolves them. Declaration identity distinguishes callable
items and closure origins. Callable children participate in interning, child-ID
validation, structural inference and capture-free substitution. Substituting a
binder removes it from the resulting interface's open binders.

An omitted named function/method result annotation denotes Unit: `fn main() {}`.
The saved declaration signature keeps `None` to preserve source omission. A
callable interface always has a concrete result TypeId. No function result is
inferred from its body; no new `unit` source spelling is introduced.

Bound methods remove the receiver from ordinary arguments and preserve its
source NodeId and specialized owner signature. Unbound methods include the
receiver first. Payload variant values become constructors using the saved
variant signature. Static paths specialize explicit owners; unapplied owners
supply fresh inference binders. Variant payload constructors infer their enum
arguments, and empty generic variants use their value context. Their result is the containing enum and their arguments are
the ordered payload types. Empty variants remain ordinary enum values.

`Program::callable_types()` and `Program::typing().callable_types()` expose
CallableTable. Its resolved records include source, declaration, optional symbol,
bound receiver, semantic type and explicit substitution. Unresolved partial
contracts and closures have explicit pending entries; the call pass completes
closure interfaces. Publication is transactional; upstream publication clears
callable outputs. Repeating resolution starts from its saved input graph.

Tests cover function aliases, explicit Unit normalization, open and explicitly
specialized method interfaces, bound owner substitution, payload constructors,
prerequisites, cloning, reruns and invalidation.
