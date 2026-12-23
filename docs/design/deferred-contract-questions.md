# Deferred contract discussion

Current user priority: profile the unchanged full hex client and optimize its
actual pipeline. Questions unrelated to obtaining/interpreting that profile are
recorded here instead of interrupting the work. Contract-only caller enforcement
and the main-first production cutover remain unfinished; the profile must identify
the producer actually running.

## Validated decision, implementation deferred

The user chose to forbid escaping a read-restricted local result, for example
`with(read value) { return value; }` when value is local. No new read return
qualifier was selected. Preserve read restrictions inherited from inputs and
intrinsically read types. Implement this through shared scope/return primitives
after the profiling priority; do not erase read proofs or silently permit writes.
The current regression in read_type_tests.rs records the existing behavior and
will need updating when this decision is implemented. It is not a new approved
language rule requiring a read return qualifier.

## Source selectors awaiting discussion

Element and enum-payload selectors in provisional return annotations still need
syntax validation. Previously proposed examples were `data[0]` and
`self.choice::Direct.0 | self.choice::Nested.0.leaf`. They are not approved syntax.
The two affected native fixtures remain visible in Stage 83 / OWN-063. They do
not justify changing or shortening the full hex profiling fixture.

## Implementation boundary to resume after profiling

The declared-return choice primitive is a tested kernel draft. It preserves
broad alternatives, optional Boolean guards, joint groups and selected-stack
restitution without enumerating cross-call worlds. It does not construct an
independent result, compose callee construction/lifetime evidence, or establish
normal caller enforcement. Do not claim a new level producer from its tests.

Further result-representation or API questions belong here unless an observed
failure actually prevents full hex stage profiling. Do not invent a local
workaround, change the fixture or weaken proofs to obtain a profile.
