# Stage 103 — Original storage of temporary holders

A temporary acquisition changes the identifier through which a value can
be used. It does not allocate another copy of that value.

```corbo
fn see(v: read i64) {}

fn run(a: i64) {
    {
        let b := a;
        {
            let c := b;
            see(c);
        }
    }
    see(a);
}
```

While resolving the operand of the first call, the planner can go directly
to the storage of `a`. The current holder can be an evaluated argument
temporary. Its name alone would be insufficient to identify the source.
The validator still restitutes the argument to `c`, then `c` to `b` and
finally `b` to `a` at the respective boundaries.

## Lookup and lifetime

Each [planning frame](../../src/memory/planner/flow.rs) has one
[HashMap](../../src/memory/planner/masks.rs) from a holder's resolved
position to its possible original positions. The key contains the scope,
owner identity, address identity and component path. Each answer has a
guard. The table reserves space for the body's known storage positions.
At most one current mapping is kept per key. A second visit updates the
entry in place when the binding changed. The table ends with the frame.

- Resolve on demand for call operands, sequence appends and returned
  positions. Introducing a temporary alone inserts no entry. No runtime
  table, storage reservation or ownership event is created for the lookup.
- The [binding query](../../src/ownership/evolving/local_evolution/query.rs)
  follows the existing stack to the first local owner. At a callable input
  the formal parameter is the local origin. The call binding supplies its
  actual address. Conditional stacks retain the guard of each source.
- For a component in a masked container, follow its enclosing positions
  and keep the selected suffix. A field's actual address can differ from
  the enclosing variable's address. Reuse an original address directly
  only when its guarded rows match the evaluated storage exactly. Otherwise
  keep the selected storage rows. Bounds and availability still belong to the
  evaluated holder.
- Recheck the binding revision on every use. This includes stack edits,
  scope changes and visits in reverse order. A component route can depend
  on a different enclosing owner, so reuse it only at the same point.
  The lookup never grants access or decides whether cleanup can be skipped.

## Verification

The source-driven test follows chained transfers through repeated calls,
restitution, a backward visit and an unused temporary. It checks the table
capacity and the original parameter identity. Publication tests cover
guarded alternatives, a field acquired through a masked aggregate and
the difference between the original position and the immediate restitution
target. Test builds also compare resolved call and append addresses with
direct reads of the committed binding state.

A temporary counter build checked the [full hex client](../reproducers/std-hex/README.md).
Across 12 bodies, 118 operand lookups installed 35 mask mappings. No table
grew. No lookup reused an existing mapping on this workload. The measurement
confirms the capacity estimate for this client and establishes no speedup.

The full suite passed 1,915 tests, including 145 backend tests. The
ordinary compiler and the baseline at `b7f5064` produced byte-identical
native hex executables. Both returned 42.
