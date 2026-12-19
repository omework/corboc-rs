# Primitive-input scheduling and the parser growth regressions

## Observed failure

Two ordinary inputs caused pathological CST construction before Program or type
analysis: a generic function with longer parameter names and the migrated IPv4
source. The former exceeded 5 GiB; the latter exceeded 6 GiB in about 48 seconds
before its test processes were stopped. This established excessive work/memory,
not a mathematical proof of nontermination.

```corbo
use std::Error;
struct Reason {}
struct Unused {}
#(type:T)
fn wrap(reason:retain T,cause:retain Error) Error {
    return Error::new(reason,cause);
}
fn f(reason:retain Reason,cause:retain Error) Error {
    return wrap<Reason>(reason,cause);
}
```

This is a parser fixture only. Cumulative Error APIs are now deferred, so successful
parsing of this input is not a claim that it type-checks or executes.

## Shared fix

The scheduler filtered named tree inputs using expected_productions, but sent
raw character/word inputs to every waiting syntax branch. Nullable/completed
matcher alternatives can survive a lookahead token without accepting it. Feeding
unrelated primitive inputs then appended them to distinct branch input histories
and generated unnecessary continuation copies.

Matcher::accepts_primitive reports whether a live path can accept a primitive
input. Terminal and special-character leaves check their existing predicates;
production-name leaves await their completed lower-stage nodes. OneOf, Group,
Optional, Repeated and Except compose the same prediction. Nullable successors
remain reachable in groups and across repetition boundaries. Prediction changes
no matcher, source buffer or completed CST.

Nonlexical parser branches now schedule raw inputs only when this prediction
accepts them, just as tree inputs already require an expected production name.
Lexical constructions retain their stopping lookahead and maximal-token handling.
Completed alternatives are still published independently. This adds no grammar
priority, source rewrite, greedy choice, alternate parser or acceptance budget.

## Verification and limits

The exact longer generic reproduction and the complete actual IPv4 source now
parse and preserve their original text. The 35-test parser run containing both
completed in 6.84 seconds on the development machine. Additional regressions
cover nullable primitive successors and reject unrelated skipped characters.
Existing ambiguity, recursive syntax, aliases, trivia and source-transaction tests
remain enabled. Native IPv4 package coverage uses the unmodified installed source
through the ordinary check/build/run driver.

These are regression results, not a linear-time guarantee for arbitrary EBNF.
The parser still preserves genuine alternatives and may report ambiguity. External
execution limits used while diagnosing the failure are not compiler behavior.
