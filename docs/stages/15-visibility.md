# Module visibility

Implementation: [resolver/visibility.rs](../../src/resolver/visibility.rs),
[paths.rs](../../src/resolver/paths.rs) and
[imports.rs](../../src/resolver/imports.rs).

## Stored declaration metadata

Every resolved `Symbol` records its defining `ModuleId` and AST `Visibility`.
Functions, structs, enums, constants, fields and methods retain their explicit
`pub` status. Enum variants inherit the owning enum's visibility. Module
namespace symbols are public; module registration currently has no visibility
syntax of its own. Local bindings and generic parameters default to private.

The symbol retains a direct link to the original AST declaration. Visibility
metadata is derived from that AST during resolution, without rebuilding syntax.

## Access rule

A private declaration is accessible throughout its defining module, including
from another type or function in that module. A different module requires a
public declaration. Parent, child and sibling modules receive no special access
to one another's private names.

For `Foo::get`, the resolver checks both the owning type and the member. A public
method does not expose a private owner. A public owner does not expose a private
method. Qualified paths check every intermediate namespace entry and never fall
back to outer scopes after a missing or inaccessible member.

Imports apply the same checks to each path segment before creating a binding.
The current import grammar has no public/re-export form: an imported binding
remains private to its importing module. Its canonical target can still be
public in a different module. Binding-origin node IDs preserve that distinction,
so `bridge::helper` cannot bypass the privacy of `bridge`'s import merely because
the original `helper` declaration was public.

Generic annotation arguments also pass access checks before their kind and
source-order checks. [Named-type lookup](16-named-types.md) applies these checks
to ordinary type paths as well. Receiver-dependent dot access requires later
type analysis; the retained metadata lets that pass apply the same module rule
once it knows the selected member.

## Diagnostics and publication

`PrivateSymbol { name, declaration }` identifies an inaccessible declaration.
For a private import alias, `declaration` points to the introducing import path;
otherwise it points to the canonical AST declaration. The diagnostic's `node_id`
and `span` identify the usage that attempted access. Module identity is available
through `Program::module_of` because source spans are file-local.

Accessibility errors prevent publication of all draft analysis, following the
resolver's transactional contract. Raw symbol-table lookup remains a storage
operation and does not itself enforce visibility.

## Tests

[visibility.rs](../../src/resolver/tests/visibility.rs) covers same-module private
members, cross-module owner/member checks, private top-level declarations, public
enum variants, private import aliases, module boundaries and transactional errors.

```sh
cargo test resolver::tests::visibility
```
