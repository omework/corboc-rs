# Synchronous struct and tuple execution

This extends [Stage 53](53-scalar-backend.md) using the existing ownership,
layout, placement and bounded-address contracts. Constructors keep implicit self,
dedicated `new` syntax and the validated initialization-completion rules.
No native C++ aggregate layout or second ownership validator is introduced.

## Saved input and executable representation

`Backend::lower` reads current successful ownership and memory/constant resources.
It traverses `CallableEffects.graph`, including reachable direct methods,
constructors and user clean bodies. Fields, substitutions and selected types
come from the saved concrete `BodyKey`, ownership shapes and `LayoutTable`.
The immutable executable snapshot remains sufficient for `emit_cpp` after its
originating Program changes; emission never requests earlier-stage work.

The IR now distinguishes scalar encodings, unit, direct callable placeholders
and aggregates through `ValueKind`. Aggregate values are storage handles, never
scalar bit patterns or byte copies of native C++ structs. A `Place` contains a
slot and saved `ComponentLayout` steps, including link/inline offsets and the
actual child's size/alignment. `Location` describes physical reservation,
input, result, attached or projected storage without depending on an AST lookup.
All instructions retain source NodeIds/spans as before.

`BindStorage` binds reserved self, `Initialize` initializes component selector
words, and `Compose` installs tuple components. Ordinary aliases, scalar copies,
component writes, argument/result transfers and destructuring use the same
place representation. Initialization changes were validated already:
BeginInitialization permits descriptor initialization in reserved self;
CompleteInitialization has no extra runtime ownership check. Completed `read`
instances retain their ordinary transitive restrictions.

## Component cell ABI

The compiler ABI remains the [saved cell layout](42-memory-layouts.md): an
8-byte link word plus an optional aligned inline buffer. Link zero selects the
inline buffer; a nonzero link is the virtual address of existing independent
storage. Selecting a link does not relocate an initialized value. Link-only
cells use their child's saved layout even though they have no inline buffer.

The native ABI adds `corbo_address_export/import`. Export registers the exact
bounded capability outside language value bytes and produces its address word.
Import requires a registered matching size/alignment and a live capability;
it cannot fabricate a widened view or resolve an arbitrary unregistered word.
These operations do not commit payload pages. Address words are not generation
IDs: reuse/lifetime safety still comes from the ownership proof and ordinary
bounded reservation identities. This is not an unchecked pointer facility.

Generated `component` first reads the bounded link cell, then derives an inline
view or resolves the exported bounded target. `bind_cell` writes zero when the
saved value already occupies that inline buffer, otherwise installs its exported
address. It copies no component payload. Descriptor initialization writes only
selector words, leaving uninitialized payload bytes untouched. Scalar operations
continue to use checked bounded load/store helpers.

Restricted/non-null roots apply systematically to supported aggregate as well
as scalar parameters. A child view preserves its parent pointer derivation;
parent and child are not separately declared independent roots. A descriptor's
restricted pointer is not a blanket claim about every indirectly linked payload.
Actual payload accesses use their own valid access scopes. Optional result
capabilities and vacant positions are not falsely marked acquired values.

## Physical resources and destination passing

The backend consumes datastack, result, inline and attached placements. Plain
reservation/view binding creates stable virtual pointers without backing pages;
actual descriptor/payload accesses request only their checked spans. Forbidden
tails remain excluded by ordinary address bounds.

Proof ReservationIds are not executable allocations. Alternative witnesses are
normalized by static allocation site and lexical invocation path onto dense
body-local resource slots. Each dynamic reserve gets a fresh runtime capability;
loops and recursive calls do not share live instances. Reserve/release sequences
use the saved event order, with duplicate witness observations collapsed. Genuinely
different schedules at one CFG coordinate remain explicit diagnostics. Entry
reservations are emitted before the saved entry block.

Foreign source sites are provenance evidence, not instructions executed again in
the caller. A source-site placement can have several caller observations (for
example first construction inline and a later replacement attached); the backend
executes the original callee with the appropriate supplied destination instead
of arbitrarily selecting one foreign observation.

Attached requirements retain separate identities from their mutable component
holders. Calls pass dense native arrays of bounded handles selected using saved
source SiteKeys and relative call NodeIds. Result and input-rooted requirements
work through nested wrappers, distinct calls and clean invocations. Owner-attached
buffers are reserved with the owner's saved dependency events and released only
after the validated lifetime ends. No hidden allocator, storage relocation or
reanalysis is used to repair an absent plan. Ambiguous/missing provenance fails
transactional publication.

## Restitution and finalization

Composite `=` transports the selected handle; scalar `=` retains the validated
copy/write behavior. `:=` carries the same storage and existing obligation.
Rebinding a named temporary composite ends its former acquisition before owning
the replacement, so the former source is restituted under the existing rules.
Assignments through a returned acquisition use the predecessor position saved in
the proof; indexed methods returning a statically identifiable component use
this mechanism too. An unknown/path-dependent predecessor is not guessed.

Clean actions at a source boundary become calls to the saved clean body, in
proved order, before component destruction and physical release. The backend
filters nested invocation traces to avoid executing a clean body twice. Parent
clean can mutate or replace components; subsequent child clean observes the
result. Borrowed components are restituted, not destroyed as independent owners.
Construction and destruction remain distinct from reserve/release.

Ownership now retains clean invocation FlowSteps just as it retains explicit
call witnesses, preserving source context, call paths and nested constructor
resource witnesses through ordinary traversal and contract replay. Flattened actions remain
effect summaries. Speculative suspension-destruction observations do not leak
into the ordinary execution proof. This evidence addition changes no primitive
transition or language rule; it lets memory planning preserve cleanup allocation
provenance instead of attributing nested allocations to the enclosing scope exit.

## Verification and boundary

Native `-O3` tests cover ordinary/read/generic constructors, nested fields,
scalar and composite parameters/results, direct methods, tuple composition and
destructuring, retained components, temporary restitution, scalar component
arguments, returned component assignment, branching/early exits and loop instances.
Linked replacements are exercised directly, through input helpers, across
wrappers and at distinct calls. Tests check parent-before-child clean, borrowed
mutation at clean, and cleanup that constructs a replacement. Backend unit tests
check immutable predecessor resources, snapshot invalidation, saved layout paths,
dense resource identities and cleanup provenance. Native primitive tests cover
inline/link selection, no commitment during export/import, type/bounds mismatch
and stale capabilities. Existing optimizer memory-operation checks still apply.

This supports fixed-size structs and tuples recursively containing supported
primitive/composite values. [Stage 57](57-enum-backend.md) adds enum construction,
payload selection and parametric incoming finalization evidence. Strings and sequence backing,
partial-view descriptors, closures/indirect calls, async frame/state-machine
emission, and dynamically selected component paths remain further backend work.
Their unsupported operations fail explicitly. Source grammar ambiguities remain
frontend boundaries; semantic tests may assemble independently parsed components
rather than changing grammar as part of this backend work. The constant ownership
policy remains **provisional, to be challenged**.

## Resource-only ownership evidence

[Stage 80](80-evolving-scope-state.md) moves entry modes, sparse metadata updates,
ordered callback plans, cancellation plans, acquired-assignment predecessors and
partial descriptor identities into saved ownership resources. Executable lowering
reads these directly, with no FlowStep ownership environments. Formal entry modes
are installed once, including cleanup's temporary self acquisition. Ordinary
calls transport the actual binding metadata. Raw scalar sequence cells have no
ownership-bit storage and receive no metadata update instructions. The executable
IR and physical calling convention otherwise preserve their existing contracts.
