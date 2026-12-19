# Explicit errors and deferred cumulative conversions

## Current stage contract

Errors use ordinary declarations, signatures, calls, enum selections and returns.
No compiler stage synthesizes ErrorValue or recognizes a standard Error carrier.
TypeAnalyzer performs the existing type/body/send pipeline without cumulative
source inference. It neither absorbs values nor selects a from method for `?`.

QuestionTyping saves the source enum, success/failure identities and enclosing
propagation target. Failure payload types must agree. Distinct success types use
the existing ownership Unpack/Aggregate/Finish reconstruction of the failure
wrapper; payload addresses and restitution survive. Incompatible failures are a
type diagnostic, even if a compatible method named from is present.

A source-written match and explicit conversion call go through ordinary call
resolution, generic body instantiation, send checking, ownership invocation,
memory planning, backend IR, emission and native compilation. The method name
from has no special status. Error type spelling grants no storage exception.

## Deferred work

Cumulative absorption, the common generated enum, growing inline causal chain,
Error::new(reason,cause), with/of and shared unpublished-result promotion are
recorded in [the design document](../design/error-absorption.md). They are not
current executable features. No linked-cause substitute, hidden allocation or
relocation was introduced. Independent error-set primitive tests are experimental
resource coverage, not source-to-binary claims.

## Verification

Type tests reject implicit conversion despite an available method and reject
undeclared generated types even in the std package. They also verify ordinary
explicit mapping. Native enum tests cover explicit mapping, generic conversion
calls, nested restitution/cleanup and a success branch that never executes the
failure mapping. Package tests import real std Result/Option and ordinary module
errors, exercise compatible propagation and run the generated native binaries.
