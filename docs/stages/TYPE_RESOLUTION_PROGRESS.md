# Type-resolution completion ledger

This ledger tracks the active implementation loop. A checked pass is implemented
and tested; it does not claim that later passes or generic instantiations have
already been validated. Ownership/availability and control-flow proofs, constant
execution and backend generation remain separate stages.

## Existing completed foundations

- [x] Name and declaration typing; canonical semantic type model.
- [x] Generic kinds, substitutions and known specializations.
- [x] Partial field paths and signature completion for known bases.
- [x] Feature signature checks with explicit dependent obligations.
- [x] Basic expressions and unary/binary builtin operators.
- [x] TypeInfo ownership of type-analysis resources.

## Completed passes

- [x] Receiver-dependent struct fields, partial projections, nominal method selection and source links.
- [x] Callable semantic types, function/method/variant calls and generic argument inference.
- [x] Closure parameters, result inference and callable values.
- [x] Indexing and the supported indexing protocol.
- [x] Range/value iteration, let-condition bindings and enum-pattern bindings.
- [x] Question-expression extraction and propagation type compatibility.
- [x] Builtin capabilities, non-builtin operators and higher-kinded bound implication.
- [x] Integer/float value validation and target-dependent ranges (explicit pending target when absent).
- [x] Assignment/place typing, condition and return consistency.
- [x] Final stage orchestration, completeness diagnostics and end-to-end regression suite.

## Language decisions established during this loop

- An omitted function/method return type means unit: `fn main() {}`.
  Returning a value requires an explicit return type. No new unit keyword.
- `value[index]` uses an index(self, position: usize) method contract, also
  expressible through existing feature/type-constraint annotations.
- Value iteration uses iter/next. The next(self) contract is expressed through
  the existing type-constraint annotation. Ranges use their integer element type.

- [x] Concrete generic bodies, dependent static namespaces and callback context.

## Final boundary

The final completion flag is published only by TypeAnalyzer after its completion
checks succeed. Uninstantiated templates remain templates; each reached concrete
body has its own saved node/symbol maps, facts and diagnostics. Ordinary getter
calls execute no analysis. Ownership/control-flow proofs, constant execution,
cumulative Error handling, layout and backend generation remain separate.

Additional decisions confirmed by the user:

- Reject nominal operators; retain the established builtin operator rules.
- Check generic bodies separately for each concrete instantiation.

Final validation: 651 unit tests and one doctest pass with `cargo test`.
Formatting and documentation links pass; the documented public pipeline and
context-lookup examples compile, and the pipeline example runs successfully. Grammar ambiguities are isolated with narrow/prebuilt AST test fixtures;
this type-resolution work does not change the grammar.
