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
Thread creation belongs to std: its contract requires `Transferrable` captures
initialized with `retain`. Branch-family annotations are memory-management
planning hints retained on the AST; do not treat them as ownership effects,
infer capture contracts from them, or reject them as unsupported concurrency.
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
