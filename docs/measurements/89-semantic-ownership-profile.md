# Full hex — semantic ownership and memory consumer separation

## Result

The unchanged original client completes the normal source-to-native pipeline and
its actual native program exits **42**. The resulting binary SHA-256 is identical
to the historical full hex binary:
`5a08fde2e391ad51d16c5bfe8476367f73e2090003dfe850b2061ac0594a39a8`.

Ownership now takes **80.279 s**. Physical/executable consumer preparation is
performed in memory planning and takes **14.072 s**.
The remaining dominant ownership cost is **semantic evolution recording**.

## Ownership breakdown

| Work inside ownership | Seconds | Share of ownership |
| --- | ---: | ---: |
| Publishing semantic state evolution | 60.591652 | 75.48% |
| Recording ordered operation witnesses | 0.586831 | 0.73% |
| Other ownership work | 19.100238 | 23.79% |
| Entire ownership stage | 80.278721 | 100% |

The body/finalizer runners emit 43 aggregate rows with
**18,098 observations**. There are 12 ordinary
local body checks. Main alone takes **79.164572 s** and records
**14,519 observations**; its evolution recording takes
**59.854798 s**.

The evolution timer surrounds `EvolvingResourcePublisher::observe_classified`.
The witness timer surrounds the normal ordered event recorder. Other ownership
work includes the actual transition engine, scheduling, argument/return handling,
contract checks, convergence, finalizer verification and publication. It is not a
pure state-mutation microbenchmark. Aggregate recording times are inside ownership
and must not be added to it.

This supports a concrete remaining target: repeated derived-state publication.
The current publisher expands dirty positions through relatives and refreshes all
known positions/slots at scope-context changes, then queries availability, access
restrictions and other conditional fields. These operations remain coupled to the
current ownership contract/convergence representation. The timings establish their
cost; they do not prove a quadratic/exponential bound or count exact DAG revisits.
No optimization of that semantic recorder is included in this change.

## Complete pipeline

| Stage | Seconds |
| --- | ---: |
| Source loading / CST / AST | 20.866813 |
| Symbols | 0.004154 |
| Types | 0.059736 |
| Ownership | 80.278721 |
| Memory, total | 219.103853 |
| ↳ Consumer preparation within memory | 14.072098 |
| ↳ Remaining memory planning | 205.031755 |
| Constant evaluation | 0.004145 |
| Executable backend IR | 0.026784 |
| C++ emission | 0.001130 |
| Native compilation/linking | 5.885698 |
| Complete compilation | 326.253385 |

External command elapsed time is 326.626942 s; peak RSS is
260.22 MiB. Source, compiler, collector and original fixture
hashes are retained in the raw record and checked before/after execution. The run
has 193 balanced timing spans and no production ownership worker spans.

For historical context only, profile 88's one-worker producer reported 96.324 s
ownership, 206.438 s memory and 329.823 s total compilation. It used the earlier
isolated dependency-frontier producer. The current analyzer has been reverted to
sequential components, and this run adds aggregate diagnostic clocks. This is not
a matched revision pair or a statistical speedup claim. Moving approximately
14 seconds between stages does not eliminate that work from the complete build.
Compilation latency remains excessive for this client.

## Preserved boundary and verification

Ownership retains the evolving state, semantic field changes, exact identities,
conditions, source/invocation coordinates, complete return/construction evidence,
loop/recursive certificates and cleanup/cancellation validation. It also retains
native access requirements: they are checked at executed ownership boundaries,
including inherited-read rejection and known-false native branches.

Memory prepares executable entry metadata, operand/construction/view/insertion
recipes, assignment/cleanup operands, physical exit/suspension/capture inventories,
and backend metadata/callback plans. Its consumer views share the successful
semantic prerequisite and guarded resources. Getters do not run ownership, and
no validation, analysis guard, snapshot/case enumeration or native shortcut was
introduced. Original semantic proof/certificate pointers remain unchanged.

- Final library suite: **1,527 passed**, zero failed/ignored.
- Final normal evolving-pipeline suite: **26 passed**.
- Final native-boundary regressions: **5 passed**.
- Final driver timing/native regressions: **2 passed**.
- Broad native run: **124 passed, two existing OWN-063 failures**. That run predates
  the final restoration of the semantic native requirement; the focused native,
  source and library checks above include it. Both selector sources reject with
  identical diagnostics in the saved pre-change and final compilers. They remain
  visible and unchanged; no selector syntax or return-rule workaround was added.
- The complete unchanged hex build and actual native execution succeed with the
  identical binary hash above.

[Verification commands, logs and baseline checks](89-semantic-boundary-verification.json)
record the exact scope. The native-requirement misclassification caught during
refactoring and its fix are recorded in OWN-067 and the original OWN-048 regression.

## Method and artifacts

One sequential normal full build, debug Rust compiler and default release native
profile, on `macOS-27.3-arm64-arm-64bit-Mach-O`. No concurrent test/compiler-build jobs or CPU sampling.
Ordinary stages run in order; the result was not obtained from a separate
validation-only compiler path. Diagnostic rows aggregate per body instead of
printing one timing span per primitive observation.

```sh
env -u CORBO_OWNERSHIP_WORKERS python3 docs/measurements/80-time-hex-stages.py \
  --output docs/measurements/89-semantic-ownership-stage-times.json
```

- [Raw stage timings and provenance](89-semantic-ownership-stage-times.json)
- [Raw timing/observation log](89-semantic-ownership-stage-times.stderr.log)
- [Machine-readable ownership summary](89-semantic-ownership-summary.json)
- [Stage boundary](../stages/84-semantic-ownership-boundary.md)
