# 40 — Dedicated constructors

## Scope and syntax

This implements the dedicated construction phase in [CONSTRUCTOR.md](../../CONSTRUCTOR.md).
Type-level `read` is implemented in [Stage 41](41-type-read.md); existing
parameter contracts and inline `!send` keep their established meaning.

```corbo
struct Config {
    port: u16;
    new(port: u16) {
        self.port = port;
    }
}
fn run() {
    let config = Config::new(8080);
}
```

[The grammar](../../src/corbo.ebnf) introduces:

```ebnf
NEW = "new";
constructor_definition
    = [ PUB ], NEW, LEFT_PARENT, FUNCTION_PARAMS, RIGHT_PARENT, bloc;
```

Constructors occur in struct bodies. They have no `fn`, explicit receiver,
async modifier, return annotation or constructor-specific generic annotation.
Struct generic parameters are visible in their parameters/body; invocation can
use `Holder<str>::new(value)`. There is no implicit default constructor or
constructor overload set. Duplicate declarations are namespace errors.

`new` is reserved at identifier-use boundaries: functions, methods, parameters,
locals, fields, patterns, paths and other ordinary identifiers exclude `NEW`.
The lexical `NAME` recognizer still describes raw spelling. A type-qualified
reference may contain `NEW` for invocation or a constructor callable value;
`value.new()` is rejected. Longer names such as `newer` remain identifiers.
The parser uses grammar exclusions, not a hardcoded constructor keyword check.

Visibility follows the existing rules: omission means access throughout the
defining module; cross-module invocation requires a public type and `pub new`.
Named constructors, independent constructor generics, enum constructors and
fallible-constructor semantics are not introduced. Existing enum variants retain
their ordinary construction interfaces.

## AST and semantic resources

[ConstructorDefinition](../../src/ast/declarations.rs) is a dedicated
`StructMember::Constructor`, independent of MethodDefinition. It retains its
source CST, keyword, visibility, parameters and body. Its implicit
`WholeSelfParameter` reuses the `NEW` token as its source origin, without
fabricating a CST production or changing the source. Normal Program indexing
assigns each component stable node/scope IDs.

[Symbol resolution](../../src/resolver/declarations.rs) registers a distinct
`SymbolKind::Constructor` in the struct member namespace and creates its callable
scope under the type's lexical/generic context. The implicit self binding is local
to that scope. Parameters, fields, names, imports and privacy use existing resolution.

[Type resolution](../../src/type_resolver.rs) publishes both:

- A normal FunctionSignature for callable arguments/contracts, with no external
  receiver and the constructed nominal type as its semantic result.
- A dedicated ConstructorSignature containing declaration identity, constructed
  type and the internal self binding/type.

`Program::constructor_of(node_id)` reads this saved resource. Callable inference,
static member resolution and generic substitution reuse the ordinary machinery;
concrete generic bodies are validated in their saved BodyKey contexts. A
constructor is identified through its explicit representation, never by searching
for a method named `new`.

The body may finish normally or use `return;`. Both mean successful completion
of self. An explicit returned value is rejected during body typing, including
`return self;`. A non-unit trailing expression is rejected. Ordinary nested
closures retain their own return semantics. Await/yield remain restricted to
async bodies; a constructor is synchronous and may call ordinary helpers.

## Shared initialization primitive

[CompleteInitialization](../../src/ownership/engine.rs) is a shared operation on
an existing ownership region, mirrored by a flow instruction and an ordered
action. It contains no constructor, AST or source-pattern checks.

The operation checks that every required component is initialized and available.
It can complete known empty structural values, including empty structs and Unit,
but cannot manufacture an uninitialized scalar or opaque recursive value. Ended
positions cannot be revived. A suspended acquisition is not treated as an empty
slot. The operation retains addresses, owners, read restrictions and exact
restitution links. Engine transactionality rolls back state/identity/action
publication when any requirement fails.

Existing initialization state and complete semantic shapes remain authoritative.
There is no second constructor ownership table or constructor-specific
implementation of exclusivity, retain or restitution.

## Lowering and lifecycle

[Ownership lowering](../../src/ownership/lowering.rs) reads the saved construction
signature and concrete layout, then emits:

1. `Reserve` and `BeginInitialization` for the implicit self position in the
   callable activation.
2. The ordinary body operations: assignments, temporary acquisitions, calls,
   branches and scope boundaries.
3. `CompleteInitialization` at each reachable successful exit.
4. An ordinary outgoing self value through the shared return/boundary machinery.

Required fields start uninitialized. Field reads and whole-self use require
availability; assigning an initialized component uses the existing replacement
rules. [CORE-07](../../RULES_REVISION.md) requires definitive field ownership
from initialization onward. The shared [field check](92-definitive-fields.md)
rejects `self.field := input` and produced values with external restitution
obligations before installation. Constructor completion cannot erase a debt. The provisional constant
policy remains **to be challenged** and is unchanged by construction.

All reachable successful exits are checked. Infinite paths do not manufacture a
successful result, and unreachable initialization cannot repair an earlier exit.
Existing finalization accounts for initialized components of incomplete storage;
no user-facing fallible-constructor convention is inferred from that mechanism.
Completed values use ordinary clean/destruction, async storage and send checks.
Stage 41 adds an explicit unpublished initialization phase and intrinsic read
qualification; completion closes that phase before ordinary use.

Reservation and completion actions, source IDs, shapes and ownership proofs are
available to later memory planning. The returned object keeps its logical storage
identity through relocation; no second instance is manufactured solely to return
self. Physical placement into final destinations, allocation optimization and
code generation remain backend work. This pass makes no physical placement claim.

## Publication and tests

No later stage invokes an earlier resolver/builder to recover construction data.
Type/ownership publication remains transactional; rerunning a stage preserves the
AST, and upstream publication invalidates dependent resources. Program clones
retain independent prior resources.

- [AST/grammar tests](../../src/ast/builder/tests.rs): explicit constructor nodes,
  implicit-self source origin, reserved keyword and rejected legacy forms.
- [Primitive tests](../../src/ownership/validation_tests/construction.rs): all
  required fields, failed-operation rollback, suspended acquisitions, empty values
  and rejection of uninitialized or ended scalar storage.
- [Integration tests](../../src/ownership/constructor_tests.rs): successful and
  missing initialization, early exits, uninitialized access/escape, external read
  and retain contracts, rejected temporary fields, nested/generic construction, module
  visibility, cleanup, async/send integration and resource invalidation.

Full regression: **850 unit tests and 2 doctests pass**, including 177 ownership
tests. Changed Rust modules pass targeted rustfmt checks; Markdown links/fences
and `git diff --check` pass.
