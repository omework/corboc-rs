# Numeric value validation

`NumericValidator::validate(&mut Program)` requires completed value typing. It
reads already stored IntegerLiteral.digits, FloatLiteral.spelling, source spans,
parent IDs, selected TypeIds and the explicit Program target. It invokes no
preceding pass, lexer, parser or AST builder.

Integer limits use the selected fixed-width signed/unsigned type. Direct unary
minus and negative patterns allow the signed minimum magnitude, such as
`-128:i8`, while positive `128:i8` is rejected. Parsing magnitudes through u128
also rejects arbitrarily long overflowing spellings. This is literal validation;
arithmetic constant execution/overflow is a separate concern.

usize/isize use the explicit target architecture. The currently supported
X86_64 and Aarch64 targets both use 64-bit pointer integers. Without a target,
these literals retain a `PendingNumeric::Target` obligation; the host platform is
never substituted. Missing expression type information remains explicitly pending.
Configuration counts and size metadata are not mistaken for expression literals.

Floats parse the saved decimal spelling into the selected IEEE f32/f64 width.
Non-finite overflow is rejected; finite rounding and underflow follow that numeric
representation. The AST spelling is retained and is never replaced with a rounded
string or a recomputed source location.

`Program::numeric_values()` / `Program::typing().numeric_values()` expose validated
NumericValue records and pending obligations. Errors preserve all previously
published resources. Rerunning is deterministic and any upstream value publication
clears numeric output. Tests cover integer limits, signed minima, large magnitudes,
f32/f64 width differences, explicit target handling, source locations and staging.

## Parsed numeric payload

NumericValue now saves `literal: NumericLiteralValue` alongside its existing
node/type/negative metadata. Integer(u64) is the validated magnitude, including
the direct signed-minimum magnitude. F32(u32)/F64(u64) retain the already parsed
selected-width IEEE bits. [Constant evaluation](51-constant-evaluation.md)
consumes these payloads without reparsing AST spellings. Concrete generic bodies
keep their own numeric payloads; the frontend's earlier range rules are unchanged.
