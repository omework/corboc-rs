# Standard library migration and pipeline integration

## Contract

Std is ordinary Corbo source in `stdlib/src`; this is integration work, not a
new compiler pass. PackageGraph selects the source tree through --stdlib-dir,
CORBO_STDLIB_DIR or installed share/corbo/stdlib/src discovery. Module loading
parses each imported source with the existing grammar/parser and retains its CST,
AST and source map. The driver runs resolution, typing, ownership, memory,
constants, backend IR, C++ emission and native compilation in their usual order.

No type spelling introduces a native representation. Vector, String and A must
be ordinary declarations using approved source forms and explicit resource
contracts. Native ABI metadata remains separate from Corbo layouts and symbolic
ownership addresses. Stored layouts use T::SIZE/T::ALIGN and the compiler ABI.

## Implemented source batch

`std::num::min_i64` uses explicit return statements and existing temporary argument
contracts. The two text error enums use comma-separated ordinary unit variants.
`std::time::Duration` stores u64 nanoseconds, uses the dedicated new constructor,
static factories and self: read access. Millisecond/second conversions use checked
multiplication, not native casts or unchecked arithmetic. Duration was separated
from the reference's clock-dependent time module. Clock/Instant are implemented;
Timer/wait/sleep now use the shared finite repeated-result proof (Stage 70),
with native success and failure-propagation coverage.

The reference source has 107 files, including cryptography, compression, networking
and platform backends. [The complete migration ledger](../../stdlib/MIGRATION.md)
records all of them and distinguishes completed APIs from partially ported files.
The [stdlib README](../../stdlib/README.md) lists only implemented public APIs.
The sibling project's historical documents are not compiler specifications.

## Native boundary blocker

The selected interface is native @c/@c++/@asm blocks under unchecked, with addrof
and valueof<T>. Address bindings enter C++ as constant pointers; native code stays
visible in std source. The compiler generates ABI glue and validates the checked
side of the boundary. [Stage 65](65-native-blocks.md) records the current supported
pipeline and remaining execution work. No alternate source compiler is used.

Remaining sequence construction and external dependency contracts still require
their shared representations. Native text does not authorize implicit storage
moves, hidden allocations or dropped restitution obligations. The old implementation
is a reference, not permission to reintroduce its type-name magic or memcpy of
live Corbo aggregates. See [the external strategy](../../EXTERNAL_DEPENDENCIES.md)
and [the runtime boundary](52-native-runtime.md).

The whole constant ownership/materialization policy is **provisional and to be
challenged**, including program-lifetime literal byte storage.

## Tests

`tests/packages.rs::migrated_std_modules_use_the_shared_source_to_binary_pipeline`
loads the actual std tree through the normal CLI, checks and builds an importing
application, and runs its native executable. Assertions cover argument restitution,
duration conversions and all declared text error variants.
`migrated_std_duration_preserves_checked_overflow` builds a separate application
and verifies fatal arithmetic failure rather than wrapping. These are source
integration tests; they do not inject AST or executable IR fixtures.

The initial two integration tests pass on macOS/arm64. This is not a claim that
the entire reference std has been ported, parsed or executed.

## IPv4 numeric construction

std::net::ipv4 supplies Addr::new(a,b,c,d), SocketAddr::new(ip,port), ipv4_bits,
port and from_parts. Stored fields are ordinary u32/u16 Corbo components with the
compiler ABI. Visible native scalar conversions pack/decompose octets; they neither
copy native aggregates nor depend on host byte order. Native address operands stay
constant pointer bindings under unchecked. Ordinary qualifiers preserve inputs.

The package regression imports the actual whole module and runs check/build/native
execution, covering asymmetric octets, all-one/zero addresses, zero/max ports and
input reuse. Parsing text is still pending the shared sequence access interface;
no stub parse method or alternate compiler path is installed. Cumulative Error and
implicit from are deferred as documented in Stage 68.

std::net additionally supplies ordinary SocketError variants (Os(i64),
AddressInUse, ConnectionRefused, DatagramTooLarge) and Datagram metadata. The
visible native scalar decoder preserves the reference's (ip << 16) | port format.
Count conversion checks usize representability; no native aggregate is copied.
Its actual-module check/build/run regression covers all error variants, byte
counts and decoded zero/asymmetric/broadcast peers. No socket I/O is claimed.

## Darwin descriptor batch

After Timer integration, std::sys::unix::native ports stats/seek/close/sync_all
and unsupported_permissions. POSIX native structs are local C++ ABI resources;
there is no copy of a native aggregate into a Corbo value. Tuple outputs use
ordinary Corbo scalar storage through constant addrof pointer bindings. Narrowing
of i64 descriptors and origins is checked before invoking platform APIs. Close
executes once; full sync preserves Darwin F_FULLFSYNC and EINTR retry.

The actual-source check/build/run test creates a native temporary descriptor,
checks metadata/permissions and start/current/end offsets, closes it and checks
native errors afterward. The module is conditional on Darwin. open/read/write,
path validation and other targets remain pending; this is a partial file port.

## Byte comparison batch

std::bytes::content_eq uses ordinary read `[u8]` parameters, approved len queries
and checked scalar indexing. Its actual-source package regression runs check,
emit-cpp, build and the binary, covering empty/equal data, all mismatch positions,
different lengths, narrowed capacities and receiver restitution. The compiler
does not implement the comparison algorithm. [Stage 75](75-sequence-execution.md)
documents the shared finite append/index backend and queries that unblock it.

The hex candidate remains incomplete: replay expansion and isolated repeated-result
placement are distinct tracked blockers. The complete failing client is retained;
passing byte comparison does not imply encoding or collection completion.

## Binary byte/bool candidate after compact proof measurement

Migration resumed after [Stage 78](78-compact-ownership-evidence.md)'s unchanged
full hex measurement. The byte and canonical boolean read/write candidate uses
ordinary sequence calls and scalar assignments. Its module checks, but a guarded
read on known empty input is rejected at ownership: length/comparison relationships
are not retained with its indexed access requirement. OWN-011 records this shared
proof gap. The candidate and complete failed client remain in
[the reproduction directory](../reproducers/std-binary/README.md), outside installed
std. A default driver test preserves the diagnostic/no-artifact boundary; the full
native expectation is explicitly ignored. No source-to-binary API completion is
claimed for this candidate.
