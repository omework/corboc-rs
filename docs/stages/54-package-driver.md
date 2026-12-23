# 54 — Package loading, native build commands and check/watch

## Scope and reference

This is compiler tooling and source orchestration. It adapts the package/check/
watch workflow in the sibling `../corboc` repository, especially its README,
`src/packages/`, `src/package_new/`, `src/package_check/` and `src/build_driver/`.
The reference's language, primitive-copy rules, STD and C++20 backend are not
imported. This compiler keeps its own grammar, validation rules, saved stages and
C++17 native runtime. No normative ownership rule changes.

The approved watch scope matches the reference: **`check --watch` only**.
`build --watch` is rejected. Each check is fresh; this is not incremental analysis
or an IDE server. Successful checking does not imply that the current scalar
backend can emit every checked construct.

## Commands

```sh
cargo install --path .
corboc-rs new demo
cd demo
corboc-rs check
corboc-rs check --watch
corboc-rs build
./build/demo

corboc-rs check path/to/package
corboc-rs check path/to/package/src/module/file.crb --watch
corboc-rs check standalone.corbo
corboc-rs build standalone.corbo -o program
corboc-rs build path/to/package -o program
corboc-rs emit-cpp path/to/package -o program.cpp
```

`new NAME` exclusively creates a new child directory containing `package.toml`,
`src/main.crb`, `.gitignore` and README. It refuses existing files or directories,
including empty directories, and does not initialize Git. Names are 1..255-byte
ASCII identifiers; `std` and `runtime` are reserved. A failure after directory
creation reports and retains the partial scaffold. The scaffold's `fn main() {}`
is deliberately valid for this compiler's explicit entry/return contracts.

`check`, `build` and `emit-cpp` accept a file or directory; omission means the
current directory. `.crb` matches the reference; `.corbo` remains accepted for
existing callers. Options can surround the target; `--` terminates options.
Duplicate/unsupported options fail. `-o` belongs to build/emission, `--watch` to
check, and `--cxx EXECUTABLE` to build. `--help` and `--version` are supported.
Status and diagnostics use stderr. `emit-cpp` without `-o` writes only C++ to stdout.

## Manifest and dependency identities

The parser implements the reference's small, strict single-line TOML dialect,
not general TOML. It accepts comments outside strings, bare identifier keys,
single/double quoted nonempty strings, and inline dependency tables. Double
quoted escapes, multiline values and unsupported properties/sections reject.
Literal single quotes permit paths containing backslashes.

```toml
[package]
name = "demo"

[dependencies]
math = { path = "../math" }
codec = { git = "https://example.invalid/codec.git", rev = "0123456789abcdef0123456789abcdef01234567" }

[bin]
name = "demo-program"
```

Only `[package].name`, optional `[bin].name` and `[dependencies]` are supported.
Sections can be reordered; duplicate sections/keys/dependencies reject. An absent
or empty `[bin]` uses the package name. Binary names are portable components of
letters/digits/`_-.`, with at least one letter/digit/underscore, up to 255 bytes;
output paths are supplied with `-o` instead. Native filesystem limits still apply.

Path dependencies resolve relative to the declaring package and use canonical
root identities. The dependency key must match its manifest name. Graph loading
rejects self-dependency names, cycles, conflicting sources for the same global
package name, and more than 64 packages. The graph is retained by `Checked`;
semantic stages receive saved module/package facts, not filesystem callbacks.

Git dependencies require a full 40- or 64-digit commit hash, normalized to lower
case. Branches/tags/floating refs reject. A subprocess receives arguments directly,
never a shell command string. The loader fetches the exact commit into a private
staging directory, verifies the full commit identity, checks it out detached and
publishes a cache entry. URL plus commit identifies the entry. A cache hit verifies
origin, HEAD and a clean tree, including untracked/ignored additions; it does not
fetch again. Hashing the URL only selects a cache directory: identity checks,
not that hash, authorize reuse. Failed fetch workspaces are removed.
`CORBO_CACHE_DIR` selects the cache; the default is `corboc-rs-cache` under the OS
temporary directory. Git and access to a declared remote are required when an
uncached Git dependency is used. Tests use local repositories, not network access.

A pinned checkout cannot use a path dependency or `src` symlink that escapes its
checkout. Symlink entries below source trees are not followed. Manifests must be
regular files; symlink manifests reject rather than creating an unwatched
configuration input. Corbo lock files are watched as configuration inputs; this
change does not introduce a registry, floating-version solver, lock writer or
compiler/STD revision updater.

## Source loading and scopes

`package::load_sources` discovers files before semantic analysis. Directory names
below `src/` form modules, as in the reference: `src/math/a.crb` and
`src/math/b.crb` are companion files in `demo::math`. Root files share `demo`.
File basenames do not introduce module names. Directory components must be
identifiers. Discovery skips hidden entries, node_modules and symlinks, with a
maximum directory depth of 64. File order is deterministic; a selected file comes
first among its companions so its parsing errors are not masked by another file.

Package namespaces are ordinary registered modules, including the root package.
The compilation root is a synthetic namespace, so a package can contain a
declaration with its own name without duplicating declarations or colliding with
its package symbol. Parent namespaces can have empty synthetic roots. The loader
composes existing AST items for companions; it does not concatenate source text,
rewrite identifiers or create replacement declaration bodies. A logical module
container is not claimed to be one physical source file/CST. Each item's retained
CST/span stays unchanged; `SourceMap` maps every indexed node to its physical
path and owned source text. Semantic diagnostics reuse those saved spans/text for
file, line, column, excerpt and caret. Parser diagnostics convert character
offsets to line/column without treating them as UTF-8 byte offsets.

A directory target initially includes all modules of the selected root package.
A package-backed file initially includes its own module/companions. Both follow
imports and qualified paths into required modules/dependencies/STD. A file below
`src/` uses its nearest enclosing manifest; files outside that context are
standalone and do not load unrelated neighboring sources. Libraries need no main
for check. Missing selected files remain explicit required inputs.

Discovery follows syntactic module prefixes and explicit namespace imports,
including grouped imports and target-enabled conditional sections. It does not
resolve types or bind symbols. The ordinary resolver remains authoritative for
missing/ambiguous names, privacy, imports and semantic path meaning. Explicitly
imported namespaces can anchor subsequent imports within the same module; the
existing fixed-point import mechanism handles that uniformly for root and nested
modules. Unrelated source modules are not fully parsed for a focused file check.
Required companions/imports and manifest/filesystem failures can still prevent it.

The loader saves each module's owning package and direct package dependencies in
Program. Resolver namespace-access checks consume those facts. Loading a
transitive dependency for another package does not make it directly importable
by the root. Existing member visibility still applies. These restrictions are
absent for existing callers that register plain modules without a package graph.

## Explicit entry and compilation stages

`Program::entry_module()` selects an existing module. `entry_scope()` reads its
namespace from saved symbols. Package builds select the package root; file builds
select the file's module, which must provide the supported `main`. Existing
single-AST clients default to ModuleId(0). Changing the entry invalidates memory,
constants and backend resources, retaining the AST and type/ownership analysis.
The backend looks up main in this saved scope. Native configuration reads that
scope's saved global datastack policy instead of assuming the synthetic root.

The driver explicitly orchestrates:

```text
manifest/dependency/source loading -> existing CST parser -> AST builder
  -> Program module registration -> symbol resolution -> complete type analysis
  -> ownership validation -> memory planning -> constant evaluation
  -> [check returns here]
  -> executable backend IR -> C++ emission -> native compilation -> publication
```

`check` creates no build directory or native artifacts and invokes no C++ compiler.
Git dependency resolution can populate its cache. Memory/constant checks still
run, including their explicit compiler limitations. No main is required before
backend emission. Getters and individual stages never run their predecessors.
A failed stage cannot expose a partial successful compilation.

## STD and native artifacts

`--stdlib-dir DIR` overrides `CORBO_STDLIB_DIR`, followed by optional installed
`share/corbo/stdlib/src` discovery relative to the canonical executable. STD uses
ordinary `std` module registration and import rules. Unused STD modules are not
fully parsed. Sources must support **this** compiler's language; the sibling STD
is not silently selected or claimed compatible. No STD implementation is ported.

Native builds use `--cxx`, then the executable named by `CXX`, then `c++`. The value
is one executable path, not shell text or a flags string. The C++17/pthread runtime
header and readable source files are embedded at Rust build time with include_str;
there is one maintained runtime source in `stdlib/native/runtime/`. Installed compilers extract
those inputs into a private build workspace and compile emitted C++ with them,
without depending on this checkout, CMake or a separately installed runtime archive.
The existing narrow macOS SDK/TAPI fallback honors explicit SDKROOT and only retries
known installed-SDK format incompatibility, not ordinary compiler/code errors.

The default package artifact is `PACKAGE/build/[bin.name or package.name]`, even
when called from elsewhere. Standalone files default to `FILE_PARENT/build/STEM`.
Windows filename policy adds `.exe`, but native backend emission currently
supports only the existing macOS/Linux x86_64/aarch64 scalar slice. `-o` is relative
to the invoking working directory and requires an existing parent directory.

The driver emits and compiles in a fresh hidden workspace beside the destination.
Only a successful compilation renames its executable onto the destination;
failed checking/compilation leaves an existing executable unchanged. Workspaces
are removed on normal success/error returns. `emit-cpp -o` uses the same atomic
publication pattern. Default build directories are created only after frontend
and backend success. This is not a crash-durable filesystem transaction or a
claim about concurrent builders, malicious filesystem races, or native execution
on untested platforms. Builds never automatically execute user programs.

## Watch representation and transitions

Watch retains the resolved physical target and package/file context across
failures. Removing a manifest cannot silently reinterpret a package-backed file
as standalone. Removing the selected file reports that file until recreation.
Each attempt rereads manifests and updates transitive local dependency/STD roots;
removed dependency trees stop triggering checks, and new/repointed roots join.
Pinned Git working trees are excluded from polling; manifest pin/URL edits trigger
normal resolution. The polling loop does not fetch or follow remote refs.

`Inputs` records canonical directory roots, explicit selected files and immutable
exclusions. `Snapshot` stores exact relevant file bytes/missing/error states in
an ordered map. Overlapping roots merge by path rather than combining cancellable
hashes. This intentionally uses O(total watched source bytes) memory and rereads
contents; it does not rely on mtimes, lengths or a file-event backend. Relevant
files are `.crb`, `.corbo`, package.toml and corbo.lock. Hidden entries,
node_modules, root build/target directories and nested symlink entries are ignored.
Unreadable inputs become scan diagnostics and remain retriable.

`Tracker` captures inputs before package/source reads and keeps the earliest
observation when roots overlap. Edits during a slow check therefore remain
different from its baseline at the next poll. New dependency roots are captured
before reading their sources. Immutable exclusions remove both baseline and
subsequent scan data.

`Debounce` compares polls every 250ms. A changed snapshot must repeat unchanged
on the following poll before another fresh check starts. Rapid saves coalesce;
equal-size edits, atomic replacement, addition/deletion and recovery are detected.
Failures stay in the loop. Watch keeps the original target rather than compiling
the changed dependency as a replacement target. Ctrl-C terminates the process.
Interactive, non-dumb stderr terminals receive visible-screen clearing before
checks; redirected/dumb output remains append-only and scrollback is not erased.

## Stage inspection files

`--dump-stages DIR` on `check`, `emit-cpp` or `build` saves inspection output from
each successful stage in a new `DIR/compile-PID-N/` directory. Each invocation,
including a watch iteration, gets its own directory. The active output directory
is excluded from watch inputs without excluding the user's source directory.

```sh
CORBO_TIMINGS=1 corboc-rs build main.crb -o main --dump-stages target/stage-results
```

`index.tsv` lists the actual stage, source path, file name and byte count. Its
status is running, complete or failed. Stage files and index updates use a
temporary file and rename; failed stages do not get successful result files.
Requested output I/O errors are reported. Without the flag, no files are written.

Saved results cover grammar, per-source CST/AST and source text, the indexed
Program/source map, symbols, complete type resources, ownership results, memory
plans/addresses, constants and executable IR. Memory/constants/IR inspection views
refer to their earlier-stage inputs instead of expanding those inputs again.
These are streamed Debug representations of actual saved resources. The C++ file
contains the exact emitted source. Native output is a byte-for-byte copy of the
executable with its permissions preserved.

The current files are **inspection-only**. They have no decoder, stable interchange
schema or single-stage resume command. Typed checkpoint/reload work was deferred
by the user to focus on profiling; its approved future contract remains in
[the design record](../design/persisted-stage-artifacts.md).

File writing has its own `dump.STAGE` wall-clock spans. Ownership output is
written after successful ownership analysis, outside that analysis timer. Debug
output can be large; keep dump time and disk usage separate from analysis cost.

## Opt-in stage timings

Launch the normal command with `CORBO_TIMINGS=1` to write monotonic wall-clock
observations to stderr. The option is read once per process; without it, no
timing records are written. It changes no stage order, semantic resource,
validation, optimization or artifact-publication rule.

```sh
CORBO_TIMINGS=1 corboc-rs build main.crb -o main
```

`corboc-timing` tab-separated records use this format:

```text
corboc-timing  begin  id  parent_id  stage  start_ns
corboc-timing  end    id  elapsed_ns
```

Zero identifies no parent. IDs are process-unique; nesting is thread-local.
Times are nanosecond duration representations, not a promise of nanosecond
measurement accuracy. A guard closes on ordinary success or failure, so an end
record is not proof of success; compilation diagnostics/status remain authoritative.
Diagnostic write failures do not change the compilation result.

The compilation root includes the normal CLI invocation and disposal of its
completed Program. Children cover package loading; grammar/CST/AST/Program
assembly; symbols; types and their existing subpasses; ownership; memory;
constants; backend IR; C++ emission; and native work. Native children distinguish
setup, generated-program compilation, each runtime source and linking. Retried
SDK builds produce additional observations rather than hiding repeated work.

Inclusive durations contain their child durations. Subtract only direct children
to calculate self wall time; do not sum inclusive parent and child rows as
independent work. Repeated source-file observations can be grouped by stage.
These are elapsed times, including subprocess waits, not CPU-time samples.

### Address construction detail

Set both timing variables for an aggregate breakdown of `memory.addresses`.

```sh
CORBO_TIMINGS=1 CORBO_ADDRESS_TIMINGS=1 corboc-rs build main.crb -o main
```

[AddressProfile](../../src/timing/addresses.rs) accumulates the duration
of repeated queries locally. After address construction succeeds the driver
writes one tab-separated record per phase to stderr, including zero counts.
The five columns are `corboc-address`, phase name, call count, inclusive
nanoseconds and self nanoseconds. A self duration excludes all timed work
nested inside that phase. Summing self durations gives the measured portion
of address construction. The enclosing stage also covers setup, result
publication and diagnostic output.

The detailed rows partition work already inside the normal stage timer.
Keep them separate from the `corboc-timing` span stream. Fine-grained clock
reads have a cost, so use ordinary timing alone for comparisons with older
builds. [Measurement 104](../measurements/104-address-coverage.md) describes
the original query counts and the paired hex measurements.

[Measurement 105](../measurements/105-direct-bindings.md) uses the same
driver. `BindingIndex` counts per-body index construction. A candidate
slot now contributes either one `BindingHits` event or one `Roots` query.
The hit timer counts accesses and does not estimate the time saved.
`RepeatedRoots` and `SymbolStorage` remain visible with zero calls.
Their former work uses the selected roots and guarded storage rows directly.
`Geometry` now spans the visit including publication, so compare the outer
`memory.addresses` timer and individual query counts across versions.

[Measurement 106](../measurements/106-direct-resolution.md) retains these
timer boundaries. `ComponentStorage` includes the storage lookup, condition
resolution and guard filtering. It counts requests even when their answers
reuse a condition from a prior visit. Compare the total time at equal
request counts. Other stage timers include building their local indexes.

The [full hex timing script](../measurements/80-time-hex-stages.py) invokes this
same driver on the original hash-verified fixture. It records compiler/source
hashes, raw nested observations, accounting checks, wall time, peak RSS and the
actual generated binary's exit status. It introduces no separate compiler path.

Coverage verifies opt-in behavior, balanced parent/end records, byte-identical
C++ with timing on/off, normal failure boundaries and absence of artifacts,
individual native units/linking, and execution returning 42.

## Verification

Unit coverage: strict manifests and names; exclusive scaffolds; source/CST/span
provenance; companion and namespace imports; selected-file isolation; dependency
cycles/names/direct access; explicit STD and standalone isolation; entry selection,
policy lookup and invalidation; exact-content/debounce and scan exclusions.

CLI integration coverage: creation, check without a C++ toolchain, legacy emission,
invalid options, default/custom/explicit and standalone native artifacts, runtime
execution, failure publication/workspace cleanup, watch syntax/semantic recovery,
atomic saves, deletion/recreation, transitive local dependency edits, graph refresh,
removed dependency exclusion, manifest deletion/recreation, ignored artifacts,
local pinned Git cache reuse/tamper rejection, and installed STD discovery through
an executable symlink. Module-discovery tests also keep import-alias contexts
separate between modules.

```sh
cargo test
```

The completed run passed 1,002 unit tests, 15 integration tests and 2 doctests.

Native execution and watch integration are exercised on macOS ARM64. Existing
Rust/native regression suites are also run; these checks do not claim new Linux,
Windows or interactive-PTY execution evidence. Aggregate/async emission and std
runtime bindings retain Stage 53's explicit limitations. Constant ownership and
materialization policy remain **provisional, to be challenged**.

See [backend guarantees and build profiles](55-backend-optimizations.md) for
systematic restricted/non-null scalar acquisitions, virtual pointer binding, exception
boundaries, release/debug profiles and explicit target/CPU/tuning selection.
