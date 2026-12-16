# Agent instructions

## Ownership validation

Read `OWNERSHIP_VALIDATION_PROCESS.md`, `RULES_REVISION.md` and
`RULES_REVISION_IMPLICATIONS.md` before implementing ownership analysis.
Read `ASSIGNMENT_OPERATORS_REVISION.md` as the authoritative assignment
amendment: `=` is definitive assignment/scalar copy; `:=` is temporary
initialization into an eligible uninitialized position. It supersedes earlier
assignment examples and conventions.
The constant policy in process section 6.6 is implemented but provisional and
explicitly to be challenged; keep that status visible in technical documentation.
Parameter qualifiers follow the colon in fixed `retain read send` order.
Use `value: retain read send T`, `self: read send`, and `|value: read send|`;
`with(retain value)` keeps its existing acquisition syntax. Types are send by
default. The declaration opt-out is `struct Local: !send {}` or
`enum Local: !send { Value }`, replacing `#(thread:transfer=false)`.
The old annotation is rejected. Stored fields, payloads and captures propagate
non-send automatically and transitively, even on unqualified outer declarations;
unused generic arguments do not.
Thread creation belongs to std: its contract requires `send` captures
initialized with `retain`. Branch/join annotations have been removed from the
language and AST; do not reintroduce them as ownership effects or memory-planning
hints. Thread contracts use the ordinary parameter qualifiers.
Async calls acquire arguments at future creation; execution is lazy. Await
consumes the future and restitutes only acquisitions not carried by the result.
Yield/await preserve live scopes, owners, read restrictions and restitution links;
validate destruction at every reachable suspension with the shared finalizer.
Async bodies may call synchronous helpers; blocking offload is the programmer's
runtime choice. Ordinary closures are synchronous boundaries. Futures inherit
send from captured inputs and stored suspension state; async alone requires no
send marker. See process section 10.7 and docs/stages/39-async-validation.md.
Constructors use dedicated `new(...) { ... }` syntax without `fn`, an explicit
receiver or return annotation. `new` is reserved; invocation is `Type::new(...)`.
Reserve implicit self and use the shared initialization-completion operation at
each successful exit. Preserve ordinary assignment/restitution contracts.
Type-level `read` is transitive down through completed struct/enum instances.
Use `: read` or `: read !send`. BeginInitialization postpones only the reserved
self region's intrinsic restriction; CompleteInitialization closes that phase.
Do not export construction privilege or bypass external/stored read restrictions.
Clean has no additional mutation privilege. See docs/stages/40-constructors.md
and docs/stages/41-type-read.md.
The process specification defines the shared ownership representation and
validation architecture; the revised rules define the language semantics.

Ownership validation operates on primitives and the shared representation,
not on a catalogue of language cases:

- Build the representation defined in the specification and run the common
  validation process over it.
- Syntax-specific lowering may translate AST constructs into primitives.
  Exclusivity, restitution, cleanup and destruction checks belong to the
  shared validation machinery, not to individual AST constructs.
- Express behavior through existing primitives and their composition first.
  If a previously unhandled situation cannot be represented, introduce a
  general primitive and define its representation, transitions and validation
  semantics. Do not patch the gap with case-specific validation.
- Update the technical specification and test the primitive's state effects
  and invariants. End-to-end examples verify integration; they must not become
  independent implementations of ownership rules.

Apply this architecture to every language construct, including assignments,
calls, returns, closures, iteration and control-flow exits.

## Physical memory planning

Read `MEMORY_ALLOCATION.md` before changing allocation strategy. Memory planning
consumes saved successful type/ownership resources; never rerun earlier stages
inside the planner. Use shared AddressId trajectories and structural relationships,
not AST-case ownership checks. Keep reserve, construct, transfer/restitution,
clean/destroy and release distinct. A static allocation site is not a runtime
instance. Proof rows are witnesses, not a linear executable instruction list.

Preserve stable live storage and prove every cursor reset safe. Ordinary interior
holes are never indexed/reused; pools alone may eventually manage such holes.
Reserve parent/result/frame storage before child construction and scope entry
where required. Decline unsafe placement and report unresolved escape planning
when no valid baseline exists. Never silently relocate live values or infer a
std resource contract from a type's spelling. Current layouts use an explicit
compiler ABI, not Rust/native C++ layout. See docs/stages/42-memory-layouts.md
through docs/stages/45-memory-placement.md.
