# Parameter qualifiers and send marker validation

## Non-send type definitions

The opt-out is placed directly after a type's name:

```corbo
struct Local: !send {}
enum LocalResult: !send { Success, Failure }
```

This replaces `#(thread:transfer=false)`. It changes only the declaration spelling:
default send eligibility and propagation through stored fields, payloads and
captures are unchanged. No negative parameter-contract qualifier is added by
this decision.

Propagation is automatic and transitive, including when the outer declaration
has no explicit qualifier:

```corbo
struct Local: !send {}
struct Outer { value: Local; }
```

`Outer` is non-send because it stores Local. Its author does not need to repeat
`: !send`. Omitting the outer marker never cancels a contained restriction.

The syntax is implemented for both definitions, including public declarations,
annotated structs and generic enums. The old annotation is rejected. The suffix
is placed after the struct name or the enum's generic declaration and before
its opening brace. Duplicate, dangling and positive `: send` definition suffixes
are rejected, as is a negative parameter qualifier such as `value: !send T`.

## Source grammar and AST

Parameters use `name: qualifiers Type`. Whole qualifiers have one order:
`retain read send`, each optional. For example:

```corbo
#(type:T)
fn dispatch(value: retain read send T) {}

struct Example {
    fn inspect(self: read send, value: read i64) {}
}
```

The EBNF now defines `SEND = "send"`,
`PARAM_CONTRACT = [RETAIN], [READ], [SEND]`, and
`PARTIAL_PARAM_CONTRACT = [READ], [SEND]`. A named parameter puts its contract
after `NAME, COLON` and before `TYPE` or `PARTIAL_TYPE`. Partial parameters still
cannot retain. Prefix forms such as `read value:T`, duplicate qualifiers and
out-of-order qualifiers reject during parsing.

A receiver keeps its implicit Self type: bare `self`, `self: read send`, or
`self: read send{field}`. Inferred closure parameters use bare `|value|` or
`|value: read send|`. Typed closure parameters use `|value: read send T|`.
`SELF_CONTRACT`, `PARTIAL_SELF_CONTRACT` and `INFERRED_PARAM_CONTRACT` represent
an optional colon followed by a nonempty qualifier sequence. This preserves a
real zero-width CST contract node for the default form and rejects a dangling
colon. No source representation or location is synthesized by the AST builder.

`with(retain read value)` retains its existing acquisition syntax. Its separate
`WITH_CONTRACT` and `PARTIAL_WITH_CONTRACT` productions do not accept send.
`send` is a parameter type requirement, not a new block acquisition operation.

`OwnershipContract` records retain/read/send; `PartialContract` records read/send.
Their original CST nodes, source spans, node IDs and scope links are retained.
Receiver/inferred contracts include the colon wrapper's original syntax; named
contracts retain their qualifier CST between the colon and underlying type.
The qualifiers belong to the parameter contract, not to the underlying semantic
TypeId. A T may be passed under different contracts.

The definition production is:

```ebnf
NON_SEND_QUALIFIER = COLON, EXCLAMATION, SEND;
```

Both struct and enum definitions accept one optional `NON_SEND_QUALIFIER` before
`LEFT_BRACE`. The grammar no longer defines `THREAD_ANNOTATION` or accepts it in
struct/enum prefixes. `Annotation::Thread` / `ThreadAnnotation` have been removed.

`StructDefinition::not_send` and `EnumDefinition::not_send` are optional
`NonSendQualifier` components. Each component owns its original CST and span;
Program indexing assigns its NodeId and the resolver assigns the containing type
context as its scope. The marker is a definition qualifier, not a trait or an
annotation. Enum definitions no longer need the obsolete thread-annotation list.

## Saved semantic contracts

`ParameterContract` adds `send: bool`. Declaration typing copies the parsed flag
for whole/partial parameters and receivers. Closure inference copies it for typed
and inferred parameters. Callable interfaces, generic substitutions, specialized
members and compiled ownership-effect parameters preserve the entire contract.
Internal synthetic acquisitions use send=false unless they carry an existing
source contract.

`CallTyping::contracts` records the resolved argument contracts alongside its
concrete parameter TypeIds. Bound receivers are checked using their existing
signature and saved call substitution. Feature signature matching preserves the
existing exact contract comparison, now including send. A requirement with a
different send flag is a contract mismatch. Callable canonicalization also
includes the flag through `ParameterContract`'s equality/hash representation.

## Send eligibility

Types are send by default. A `NonSendQualifier` on a struct or enum is the
explicit opt-out. Send depends on the values actually stored:

- Structs follow stored fields under the existing generic substitution.
- Enums follow payloads of every possible variant.
- Tuples follow their elements.
- Partial values follow selected field paths and retain an explicit opt-out
  on their base type. Unselected stored fields are not acquired by the partial.
- Closures follow captured symbol types; bound method descriptors follow their
  captured receiver type.
- Unused generic arguments and callable input/output types do not by themselves
  block send. A function accepting Local is not a descriptor storing Local.

`SendChecker` constructs finite type-dependency equations from existing AST,
symbol, signature, field, generic and body-context resources. Substitution is a
pure type-data operation and may intern concrete child descriptions. No parser,
builder, resolver or previous typer is invoked. Capture discovery reads existing
declaration/use links, then saves complete capture SymbolId/TypeId pairs in the send table. A generic
prototype with unresolved capture types remains Dependent and exposes no
misleading empty capture descriptor. Concrete requirements must be proved.

The initial concrete assumption is Send. Explicit opt-outs and dependent stored
parameters propagate through the dependency graph until stable. Recursive type
cycles without an opt-out are send; a reachable non-send stored type blocks the
cycle. Diagnostics retain a stable originating opt-out qualifier NodeId. Generic
prototypes retain dependent stored-field equations without repeatedly expanding
type-changing recursive applications. Concrete instances use their actual saved
types. Schema exploration has an explicit 4096-type limit; exceeding it fails
validation rather than accepting a truncated proof.

## Requirements and publication

`SendChecker::check(&mut Program)` requires completed body typing. It checks send
requirements from declaration signatures, inferred callable parameter contracts,
resolved calls, receiver substitutions and every concrete generic body context.
A known non-send type is rejected. An unresolved requirement may remain dependent
in a generic prototype; it cannot complete a concrete invocation/context proof.
Generic body operations retain the language's existing concrete-instantiation
checking policy.

The pass produces:

```rust
pub enum SendStatus {
    Send,
    NotSend { declaration: NodeId },
    Dependent,
}

pub struct SendCheck {
    pub node_id: NodeId,
    pub context: Option<BodyKey>,
    pub ty: TypeId,
    pub status: SendStatus,
}
```

`Program::send_types()` / `TypeInfo::send_types()` expose an owned `SendTable`
containing type statuses, source/context obligations and concrete capture pairs.
Getters run no analysis. Upstream type changes clear these resources along with
completion. Cloned Programs retain independent, readable snapshots. Append-only
extensions may add synthetic types after this pass; prior marker facts remain
valid and a status for an unclassified new type is absent, never assumed proved.

Publication is transactional. Errors carry the source node/span, optional BodyKey,
type identity and originating opt-out marker. No partial table is installed on
failure. `TypeAnalyzer` runs this pass after concrete body typing and before its
final completion checks, preserving diagnostic contexts under the stage name
`send contracts`. TypeInfo completion requires a completed send table. Standalone
publication invalidates final completion; the orchestrator marks the full stage
complete only after all checks succeed.

## Ownership and std boundaries

`send` requires transfer eligibility. `retain` still means no restitution;
`read` still forbids mutation. These are independent. Send alone does not consume
a value, change capture modes, erase existing loans or permit mutation. Ownership
analysis applies the existing common transitions to the saved contracts.

Ownership shapes reuse the capture type pairs already stored by send validation.
The shared capture-discovery helper remains available for explicitly partial
test/tool pipelines with no completed send resource; it reads existing semantic
links and never executes an earlier compiler pass.

The std can express a thread entry's argument as `task: retain send F` using
ordinary contracts and the existing rules for its captured values. This change
provides no special recognition of a thread API or concurrent ownership graph.
The std runtime implementation is separate work. Branch/join annotations are
removed from the grammar and AST; memory planning uses validated ownership
effects and ordinary std contracts.

## Tests

- [AST tests](../../src/ast/builder/tests.rs): all whole qualifier combinations,
  partial contracts, receivers, inferred closures, exact CST spans, migration
  rejection, qualifier order/duplicates, unchanged with syntax, definition suffixes
  with original CST/spans, public/generic definitions and legacy-annotation rejection.
- [Send tests](../../src/send_checker/tests.rs): defaults/opt-outs, stored fields,
  enum payloads, tuples, recursive cycles, generic substitution, unused arguments,
  selected partials, captures/bound receivers, contextual generic calls, saved
  contracts, exact feature compatibility, transactional failure, clone/rerun
  behavior, invalidation and independence from read/retain effects. A transitive
  propagation regression verifies unmarked outer structs, enum payloads and
  closure captures keep the exact originating inner qualifier NodeId; no marker
  is synthesized on an outer AST definition.
- Existing parser, resolver, typing and ownership fixtures use the migrated
  syntax, exercising their original behaviors under the new representation.
