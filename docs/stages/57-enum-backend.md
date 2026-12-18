# Enum construction, selection and propagation

This extends [Stage 56](56-composite-backend.md). It consumes current successful
type, ownership, memory and constant resources. `Backend::lower` publishes an
immutable executable snapshot; C++ emission needs neither the AST nor another
invocation of a preceding compiler pass.

## Layout and construction

`TypeLayout::enumeration` saves an `EnumLayout`: the discriminant's byte offset,
size/alignment and a variant-symbol-to-u32 map. The compiler ABI uses four bytes
at offset zero and declaration-order ordinals, including payload-free variants.
Ordinals are independent of global SymbolId numbers and native C++ enum layout.
Generic specializations keep their nominal variant identities with concrete
payload layouts. Existing SIZE/ALIGN queries still describe the compiler ABI.

`Instruction::Compose` carries an optional saved `Discriminant` and the selected
payload cells. Payloads are constructed using their planned destinations, then
the descriptor's tag and active selector words are written. Overlaid variants
do not initialize, read or finalize each other's cells. A payload-free name
constructs the same tagged representation without fabricated payload storage.

Only creation constraints in the original source graph supply tag writes.
`RestrictAlternatives` in proof witnesses is a semantic narrowing fact, never a
runtime assignment to an existing discriminant. Transfers transport bounded
handles; they do not copy native C++ structs or relocate live payloads.

## Executable control flow

The IR preserves `Terminator::Variant` with a bounded source place, saved tag and
two successors. It emits a checked four-byte tag load and a conditional jump.
Payload paths reuse the ordinary component-cell operations. A nested pattern
tests its enclosing variant before accessing the next enum or scalar payload.

The source ownership graph already expresses `match`, `if let`, `while let` and
question propagation through `TestAlternative`, unpacking and ordinary scope
edges. Code generation executes that graph, rather than recognizing the source
construct again. Ordered arms, wildcard/binding arms, nested variants, boolean
patterns and scalar equality retain their original order and successors. This
does not add a match-exhaustiveness rule: unmatched paths follow the existing
validated graph.

`ownership::Terminator::TestEqual` now retains the source place and immutable
expected operand NodeId, with a sign flag for negative patterns. Ownership still
explores both scalar-equality successors and uses the ordinary access primitive.
Backend lowering reads saved NumericLiteralValue payloads or existing character
values; it never reparses numeric spelling. Integer widths, signed minima and
floating-point comparison use the same checked scalar helpers as expressions.

`?` extracts the non-annotated variant. Its annotated variant takes the saved
failure edge: ordinary propagation, return, lazy return-value evaluation, break
or continue. No exceptions or type-name recognition are involved. Multi-value
success payloads form an ordinary tuple; zero-value success supplies Unit. Await
and source-level async emission remain outside this synchronous backend.

Two grammar ambiguities are removed at their source. After a question suffix,
`.return`, `.break` and `.continue` retain their control meaning instead of being
parsed again as ordinary member calls. Ordinary member syntax without a question
suffix keeps its existing grammar. Boolean literals in patterns select literal
patterns rather than also creating bindings named `true` or `false`.

## Finalization and call ABI

The shared boundary explorer uses its existing outcome-choice tape to select an
unknown sum alternative before finalizing its payload. Selection composes the
existing `RestrictAlternatives` primitive; every possible alternative is checked
transactionally. A temporary whole-value possession restores immediately and
does not select or destroy its payload. Equivalent terminal states can converge
after their different guarded finalization effects have been recorded.

Saved Clean actions retain their ordered outer-to-inner variant guards. Native
cleanup short-circuits those tag tests before deriving a nested payload address.
Guarded callback lists are merged using their saved order constraints; conflicting
orders or unexpressed path-dependent ownership differences reject publication.
The source position is resolved by exact owner, scope and address, so an older
suspended owner cannot hide the active parameter owner at the same address.
Cleanup observations survive contract-replay exits as well as instruction exits;
allocations in nested callbacks retain their original body and invocation path.

An incoming wrapper can contain either definitive or temporary possessions.
Its symbolic type shape alone cannot authorize cleaning every payload. Functions
therefore accept a compiler-only boolean disposition array for incoming components
whose types have a saved user-clean contract. `OwnershipInput` records each
parameter/component path. Call lowering consumes the actual saved pre-call
possession trees and passes `Disposition::Definitive(bool)` or a forwarded
`Disposition::Input(index)`. Stable input AddressIds identify forwarded components
even after transfer/reparenting; names are not used to rediscover their origin.
Inactive variants impose no disposition requirement. Conflicting dispositions
for the same active component at a common source coordinate require explicit CFG
refinement and currently produce a diagnostic.

Cleanup requires both the saved variant guard and the incoming definitive
disposition. Restituted payloads are not cleaned. New owned payloads are cleaned
once, and the same evidence is forwarded through nested helpers and callbacks.
These hidden arrays have native call lifetime and occupy no language descriptor
bytes. They transport validated effects; they are not a runtime ownership checker
or a new source contract. Restricted/non-null ordinary input roots remain
systematic, with the same pointer derivations and backing-independent access
rules. The extra metadata does not introduce an alternative optimized entry.

## Storage and proof normalization

A returned call outcome may be represented by a witness different from the first
outcome observed at that invocation. Result-destination publication now follows
the saved alias relation to its representative, keeping the whole shared result
reservation outside the callee's reclaimed scopes.

Unpacking a multi-value payload can transport its children into a later tuple.
When a child has several descriptor holders, placement may keep it in its original
caller-provided result buffer if the saved invocation path proves that buffer
exists before construction. Later holders link to that stable storage. Existing
type/layout, scope, overlap and co-liveness checks still apply; a later holder from
another branch is not guessed to be an available early destination.

Unit has no bytes or user cleanup and lowers to the existing zero-bit operand.
Its symbolic ownership operations still run, but native Unit reservations and
stores are omitted. This also avoids treating implicit callback Unit results as
physical allocations at their caller's boundary. Empty user structs remain
ordinary aggregates with stable bounded reservations.

Complete ownership proofs identify unreachable source blocks, including impossible
variant arms. Those blocks and their callees need no fictitious allocation plans.
Reachable non-returning calls remain executable; subsequent unvisited instructions
do not acquire invented storage. Physical plans with genuinely incompatible
runtime placement or reserve/release schedules still fail explicitly.

## Verification and remaining boundary

Native optimized tests cover unit/single/multiple payloads, generic enums, nested
and ordered patterns, signed minima, large unsigned literals, characters, floats
and booleans. They exercise both outcomes of let/question conditions, loop
re-evaluation, break/continue/return, lazy return expressions, failure payload
preservation, returned acquisitions, mutation/restitution through payloads,
replacement and nested/retained cleanup. Owned and temporary payloads cross the
same retained-wrapper helper to verify exactly-once cleaning versus restitution.
An ordinary source-file parser test compiles `?.return(value)` end to end.

Unit tests check the shared finalizer's alternative-specific effects and seed
isolation, unchanged predecessor resources, saved tag/equality IR, immutable
emission, generation invalidation and unreachable/non-returning code. Existing
scalar/composite execution, optimizer load/store checks and native bounds tests
remain regressions.

Strings/sequence backing, partial descriptors, indirect callables and async state
machines remain further backend work. Concrete stored types without finite
compile-time layouts are rejected before this stage; recursive fields are never
silently replaced by links. Recursive destruction through explicitly sized storage
forms still requires an executable recursive finalizer contract when its callbacks
cannot be expanded into the existing finite graph.
The cumulative Error representation is separate from ordinary enum propagation.
Other existing frontend ambiguities and unproved physical escapes are not silently
accepted. The constant ownership policy remains **provisional, to be challenged**.
