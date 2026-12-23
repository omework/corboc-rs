# Ownership validation — terminal resource-query optimization

## Observed result

The unchanged full hex package completes the normal source-to-native pipeline.
Ownership validation changes from **106.235465 s to 92.855644 s**, saving
**13.379821 s (12.59%)** in this diagnostic pair. Against the older 103.862621 s
observation, it is 11.006977 s lower (10.60%). The immediate comparison is profile
85, whose compiler source differs only in `src/ownership/guard.rs`.

This is a useful first reduction, not a resolution of the ownership latency issue.
One sampled pair does not establish a repeatable exact percentage. The stage
still takes approximately 93 seconds. No memory-planning optimization is included.

| Stage or operation | Before seconds | After seconds |
| --- | ---: | ---: |
| Ownership validation | 106.235465 | 92.855644 |
| Saved callee graph application, exclusive | 70.024507 | 60.481033 |
| Initial state-function application, exclusive | 5.841068 | 4.969015 |
| Memory planning | 198.519206 | 200.143780 |
| Complete compilation | 331.412892 | 320.253108 |

Call-graph and state-function times are nested inside ownership, not additional
to it. The complete command takes **320.726487 s**; peak RSS is **262.98 MiB**.
The resulting native binary actually exits **42** and retains the exact baseline
SHA-256: `5a08fde2e391ad51d16c5bfe8476367f73e2090003dfe850b2061ac0594a39a8`.

## Where the ownership time goes

The saved late-ownership samples from profiles 84 and 85 agree:

| Sample window | Main-thread samples | In ongoing resource publication | In guarded-value queries |
| --- | ---: | ---: | ---: |
| Profile 84 | 3,903 | 76.74% | 49.53% |
| Profile 85 | 3,917 | 76.54% | 47.72% |
| Profile 86, earlier window | 3,913 | 76.34% | 41.53% |

These families overlap and must not be added. They describe only five-second
windows, not exact percentages of an entire stage. The after-run ownership window
starts approximately 20 seconds into ownership rather than 70 seconds, so its
percentages are not a controlled same-source comparison.

`EvolvingResourcePublisher` records guarded facts as primitives execute. Its work
is charged to body/call evaluation. It is distinct from the final
`ownership.publication` timer, which only saves the completed resource into
Program and remains below one millisecond. Likewise, graph-application timing
includes proof recording; it is not pure CFG dispatch overhead.

The attribution tool parses the main-thread tree, computes exclusive weights as
parent samples minus direct children and checks their sum against the root.
Family membership counts a sample once even with recursion. Actual method-prefix
matching avoids confusing generic caller-type names with executing frames.

## Change

The existing `ConditionalFact::guarded_values` query built visited/order/incoming
DAG traversal tables even for terminal queries. It now:

1. Checks the fact domain and reachable-guard validity in the original order.
2. Returns no values immediately when reach is false.
3. Returns the original known value with the exact query guard when the fact is
   already known and reach is non-false.
4. Uses the original shared-node algorithm for conditional nonterminal facts.

This removes unnecessary traversal scaffolding. It creates no ownership cache,
new state representation, callable contract, instruction snapshot or alternative
validator. The exact guards, original value references and all successful proof
observations remain. No cleanup, restitution, construction, return or cancellation
witness is removed and no analysis/resource budget is changed.

[The patch](86-terminal-query-change.diff) was verified against profile 85's source
SHA-256. The recorded compiler source manifests differ in this file alone,
including its two regression tests. Stage/callee timer call counts remain
identical and all **192 spans** close. Native output identity is verified.

## Verification

- **All 1,512 library tests pass**, with zero ignored or filtered tests. This
  includes the existing finite guard/conjunction/ownership oracles, source-driven
  analysis, memory consumers and two new terminal-query regressions.
- New tests retain original value identity and exact guards, and reject foreign
  facts under local false reach, foreign true/false query guards and invalid node
  IDs. Local unreachable conditional queries remain empty.
- Native retention/forwarding/cleanup/restitution and suspended-parent cancellation
  regressions both pass.
- The full unchanged hex success/error/empty/unchanged-output assertions execute
  in the generated native binary and exit 42.

[Commands and full test logs](86-terminal-query-verification.json).

## Remaining ownership work

Ongoing proof recording and guarded-resource queries remain prominent in the
sampled window. More complex call applications still traverse callee graphs in
caller contexts; this change does not implement the approved main-first,
contract-only producer. The producer being measured remains dependency-first
with initial state functions. General boundary/proof composition remains explicit
implementation work, not permission to skip body conformance or fabricate results.

Further optimization should target repeated resource-query work using the exact
saved identities and guards. For example, the publisher currently visits the same
structural field under the same guard first for generic flags and again for typed
non-flag data. This source-level duplication is a candidate for investigation;
no additional change to that path is included in this measurement. Unrelated
language/API questions remain in the deferred discussion document.

## Method and artifacts

Both runs use identical original full-client/module/Result hashes, debug Rust
compiler/native build profiles, host and tool versions. Source/compiler hashes
are checked before and after the run. No other compilation/test job runs during
the measurement. Both have two external five-second stack samples at a requested
1 ms interval, included in wall time. The ownership sample moves earlier; memory
sampling stays approximately 14 seconds into its stage. Normal variance and
sampling perturbation remain. No shortened fixture or native hex substitution
is used; all existing SDK-related compile/link attempts remain in the logs.

- [After timing/provenance](86-full-hex-terminal-query-stage-times.json)
- [After diagnostic log](86-full-hex-terminal-query-stage-times.stderr.log)
- [Machine-readable comparison](86-ownership-terminal-query-comparison.json)
- [Sample commands and active-stage coordinates](86-full-hex-samples.json)
- [Attribution tool](86-attribute-ownership-sample.py)
- [Baseline 84 attribution](86-ownership-attribution-baseline84.json)
- [Baseline 85 attribution](86-ownership-attribution-baseline85.json)
- [After attribution](86-ownership-attribution-after.json)
- [After ownership sampled stacks](86-full-hex-ownership.demangled.txt)

Reproduce the full stage measurement with the already built debug compiler:

```sh
python3 docs/measurements/80-time-hex-stages.py \
  --output docs/measurements/86-full-hex-terminal-query-stage-times.json
```

Sampling is external to this collector; its actual commands are saved separately.
