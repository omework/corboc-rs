//! Finite numeric oracle for direct lifetime queries. The production planner
//! never caches or reconstructs these complete maps inside placement searches.
use super::*;

#[test]
fn fallback_scope_reuse_requires_the_exact_reservation_members() {
    let p = super::super::tests::planned("fn main(){let a=1;let b=2;let c=3;}");
    let body = p.memory().unwrap().bodies().next().unwrap();
    let ids: Vec<_> = body.addresses.keys().copied().collect();
    let scope = body.reservations.iter().find_map(|r| r.scope).unwrap();
    let checked = fallback::Fallback::Scoped {
        values: ids[..2].to_vec(),
        scope,
    };
    assert_eq!(checked.scope_for(&ids[..2]), Some(scope));
    assert_eq!(checked.scope_for(&ids[..1]), None);
    assert_eq!(checked.scope_for(&ids[..3]), None);
    assert_eq!(checked.scope_for(&ids[1..3]), None);
    assert_eq!(fallback::Fallback::Done.scope_for(&ids[..2]), None);
    assert_eq!(fallback::Fallback::Pending.scope_for(&ids[..2]), None);
}

#[test]
fn missing_placements_match_exhaustive_search_with_partial_and_complete_maps() {
    let p = super::super::tests::planned(concat!(
        "struct Item{n:i64;new(n:i64){self.n=n;}}",
        "fn make()Item{return Item::new(1);}",
        "fn main(){let value=make();let n=value.n;}"
    ));
    let memory = p.memory().unwrap();
    let policies = ScopedPolicies::new(&p, &memory.policies);
    let info = &Planning::walked(&p);
    let mut children = 0;
    for body in info.bodies() {
        let source = &info.source.bodies[&body.effects.key];
        let (_, state) = flow::walk(&p, info, source, &policies).unwrap();
        let mut pass = Pass::new(&p, info, &memory.layouts, &policies, body, true, state);
        pass.settle().unwrap();
        children += pass.parents.len();
        let candidates: BTreeSet<_> = body
            .state
            .storage
            .resource_ids()
            .chain(pass.births.keys().copied())
            .chain(pass.hold_frames.keys().copied())
            .filter(|&id| pass.lifetime_points.iter().any(|&p| pass.live_at(id, p)))
            .chain(pass.parents.keys().copied())
            .collect();
        let mut mapped = BTreeMap::new();
        for &id in &candidates {
            let expected = candidates
                .iter()
                .copied()
                .filter(|a| !mapped.contains_key(a));
            assert!(pass.missing_placements(&mapped).into_iter().eq(expected));
            mapped.insert(
                id,
                StoragePlace {
                    base: StorageBase::Result,
                    offset: 0,
                },
            );
        }
        assert!(pass.missing_placements(&mapped).is_empty());
    }
    assert!(children > 0);
}

/// Reference the original observation lists, including repeated mentions, so
/// this oracle detects lost intermediate, exit or cancellation coordinates.
fn repeated_observations(body: &PlannedFlow) -> Vec<StoragePointId> {
    body.state
        .steps
        .iter()
        .flat_map(|step| std::iter::once(before_point(step)).chain(after_points(step)))
        .chain(body.state.bindings.points.iter().map(|point| point.id))
        .chain(body.state.storage.exits.iter().map(|exit| exit.point))
        .chain(
            body.state
                .storage
                .suspensions
                .iter()
                .flat_map(|suspension| {
                    std::iter::once(suspension.point).chain(suspension.destruction.iter().copied())
                }),
        )
        .filter(|&point| body.state.storage.is_runtime_observation(point))
        .collect()
}

fn assert_deduplicated_parent_queries_preserve_evidence(source: &str) {
    let mut p = super::super::tests::typed(source);
    MemoryPlanner::new().plan(&mut p).unwrap();
    let memory = p.memory().unwrap();
    let policies = ScopedPolicies::new(&p, &memory.policies);
    let info = &Planning::walked(&p);
    let mut relationships = 0;
    let mut intermediate_points = 0;
    for body in info.bodies() {
        let observations = repeated_observations(body);
        let expected_points: HashSet<_> = observations.iter().copied().collect();
        assert!(observations.len() > expected_points.len());
        let mut expected_parents: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
        // Finite test-only oracle: the old calculation queried parents for
        // every occurrence before deduplicating the observation IDs.
        for &point in &observations {
            for (child, parent) in body.state.storage.parents(point) {
                expected_parents.entry(child).or_default().insert(parent);
            }
        }
        relationships += expected_parents.values().map(BTreeSet::len).sum::<usize>();
        let boundaries: HashSet<_> = body
            .state
            .steps
            .iter()
            .flat_map(|step| std::iter::once(before_point(step)).chain(after_points(step)))
            .collect();
        intermediate_points += expected_points.difference(&boundaries).count();

        let source = &info.source.bodies[&body.effects.key];
        let (_, state) = flow::walk(&p, info, source, &policies).unwrap();
        let mut pass = Pass::new(&p, info, &memory.layouts, &policies, body, true, state);
        pass.settle().unwrap();
        assert_eq!(pass.lifetime_points.len(), expected_points.len());
        assert_eq!(
            pass.lifetime_points.iter().copied().collect::<HashSet<_>>(),
            expected_points
        );
        assert!(
            pass.lifetime_points
                .windows(2)
                .all(|pair| pair[0].ordinal() < pair[1].ordinal())
        );
        assert_eq!(pass.parents, expected_parents);
    }
    assert!(relationships > 0, "exercise actual component relationships");
    assert!(intermediate_points > 0, "retain non-boundary observations");
}

#[test]
fn deduplicated_parent_queries_preserve_conditional_nested_and_zero_sized_components() {
    assert_deduplicated_parent_queries_preserve_evidence(concat!(
        "struct Empty{new(){}}",
        "struct Leaf{empty:Empty;value:i64;new(){self.empty=Empty::new();self.value=1;}}",
        "enum Choice{Left(Leaf),Right(Leaf)}",
        "fn make(flag:read bool)Choice{",
        "if flag{return Choice::Left(Leaf::new());}return Choice::Right(Leaf::new());}",
        "fn run(flag:read bool){let value=make(flag);let pair=(Leaf::new(),Empty::new());}"
    ));
}

#[test]
fn deduplicated_parent_queries_preserve_call_exit_and_cancellation_observations() {
    assert_deduplicated_parent_queries_preserve_evidence(concat!(
        "struct Data{value:i64;new(){self.value=1;}}",
        "async fn leaf(value:Data){yield;}",
        "async fn work(value:Data){let task=leaf(value);yield;task.await;}",
        "fn main(){let value=Data::new();let task=work(value);}"
    ));
}

#[test]
fn direct_lifetime_queries_match_the_numeric_projection_for_nested_calls_and_suspension() {
    let mut p = super::super::tests::typed(concat!(
        "struct Data{value:i64;new(){self.value=1;}}",
        "async fn leaf(value:Data){yield;}",
        "async fn work(value:Data){let task=leaf(value);yield;task.await;}",
        "fn main(){let value=Data::new();let task=work(value);}"
    ));
    MemoryPlanner::new().plan(&mut p).unwrap();
    let memory = p.memory().unwrap();
    let policies = ScopedPolicies::new(&p, &memory.policies);
    let info = &Planning::walked(&p);
    let mut observed_holds = 0;
    for body in info.bodies() {
        let source = &info.source.bodies[&body.effects.key];
        let (_, state) = flow::walk(&p, info, source, &policies).unwrap();
        let mut pass = Pass::new(&p, info, &memory.layouts, &policies, body, true, state);
        pass.settle().unwrap();
        observed_holds += pass.hold_frames.len();
        let plan = memory.body(&body.effects.key).unwrap();
        let addresses: BTreeSet<_> = body
            .state
            .storage
            .resource_ids()
            .chain(pass.births.keys().copied())
            .chain(pass.hold_frames.keys().copied())
            .collect();
        // The flow can visit points out of order. Compare exact runtime
        // coordinates after including late holds and cancellation lifetimes.
        for &a in &addresses {
            for &b in &addresses {
                let expected: HashSet<_> = pass
                    .lifetime_points
                    .iter()
                    .copied()
                    .filter(|&p| pass.live_at(a, p) && pass.live_at(b, p))
                    .collect();
                assert_eq!(
                    pass.simultaneous_points(a, b).collect::<HashSet<_>>(),
                    expected
                );
            }
        }
        for &point in &pass.lifetime_points {
            let expected = pass.physical_snapshot(point);
            for &address in &addresses {
                assert_eq!(
                    pass.live_at(address, point),
                    expected.live.contains(&address)
                );
                for &(child, (parent, _)) in &expected.parents {
                    assert!(body.state.storage.has_parent(child, parent, point));
                }
            }
            for reservation in &plan.reservations {
                let expected_held = expected.live.iter().any(|a| {
                    plan.addresses.get(a).is_some_and(|place| {
                        reservation_base(place, &plan.addresses, &mut BTreeSet::new())
                            == Some(reservation.id)
                    })
                });
                let values = pass.reservation_values(reservation.id, &plan.addresses);
                assert_eq!(pass.any_live_at(point, &values), expected_held);
            }
        }
    }
    assert!(
        observed_holds > 0,
        "the fixture must exercise opened future storage pins"
    );
}

#[test]
fn edge_mutations_match_exhaustive_liveness_in_both_directions() {
    let p = super::super::tests::planned(concat!(
        "struct Item{n:i64;new(n:i64){self.n=n;}}",
        "fn choose(flag:bool)Item{let a=Item::new(1);let b=Item::new(2);if flag{return a;}return b;}",
        "fn run(flag:bool){let a=choose(flag);{let b:=a;}if flag{let c=Item::new(3);}}"
    ));
    let memory = p.memory().unwrap();
    let policies = ScopedPolicies::new(&p, &memory.policies);
    let info = &Planning::walked(&p);
    let mut edges = 0;
    for body in info.bodies() {
        let source = &info.source.bodies[&body.effects.key];
        let (_, state) = flow::walk(&p, info, source, &policies).unwrap();
        let mut pass = Pass::new(&p, info, &memory.layouts, &policies, body, true, state);
        pass.settle().unwrap();
        let index = &pass.lifetimes;
        let mut previous = None;
        for &point in &pass.lifetime_points {
            let expected = pass.physical_snapshot(point);
            assert_eq!(
                index.storage.live(index.id(point)).collect::<BTreeSet<_>>(),
                expected.live
            );
            assert_eq!(index.frames(point), expected.frames);
            assert!(index.touched(point, point).next().is_none());
            if let Some((old, ref state)) = previous {
                let state: &Snapshot = state;
                for (a, b, from, to) in [
                    (old, point, state, &expected),
                    (point, old, &expected, state),
                ] {
                    let touched = index.touched(a, b).collect::<BTreeSet<_>>();
                    assert!(
                        from.live
                            .symmetric_difference(&to.live)
                            .all(|address| touched.contains(address))
                    );
                    assert_eq!(
                        index.linked(a, b),
                        to.parents.difference(&from.parents).copied().collect()
                    );
                    edges += 1;
                }
            }
            previous = Some((point, expected));
        }
    }
    assert!(edges > 0);
}

#[test]
fn flow_cursor_preserves_storage_and_slot_guards_across_branch_and_loop_seeks() {
    use crate::ownership::{Place, SavedSlotValue};
    let p = super::super::tests::planned(concat!(
        "struct Pair{a:i64;b:i64;new(){self.a=1;self.b=2;}}",
        "fn work(p:Pair,n:i64,flag:read bool){while n>0{",
        "if flag {let x:=p.a;x+=1;}else{let y:=p.b;y+=1;}n-=1;}}",
        "fn main(){let p=Pair::new();work(p,2,true);}"
    ));
    let memory = p.memory().unwrap();
    let policies = ScopedPolicies::new(&p, &memory.policies);
    let info = &Planning::walked(&p);
    let mut backward = false;
    let mut selected = false;
    for body in info.bodies() {
        let source = &info.source.bodies[&body.effects.key];
        let (walked, state) = flow::walk(&p, info, source, &policies).unwrap();
        assert!(Arc::ptr_eq(&source.bindings, &walked.state.bindings));
        let r = &source.bindings;
        let mut previous = None;
        for &point in &state.lifetime_points {
            let at = state.lifetimes.id(point);
            backward |= previous.is_some_and(|prior| at.0 < prior);
            previous = Some(at.0);
            let actual = &state.lifetimes.storage;
            let expected = occupancy(&body.state.storage, point);
            assert_eq!(actual.live(at).collect::<BTreeSet<_>>(), expected.live);
            let links = actual
                .parent_relations()
                .map(|(c, p, k)| (c, (p, k)))
                .filter(|&link| actual.has_link(at, link))
                .collect::<BTreeSet<_>>();
            assert_eq!(links, expected.parents);
            let saved = &r.points[point.ordinal()];
            let candidates = r
                .slots
                .position_slots(saved.namespace, point)
                .collect::<BTreeSet<_>>();
            for &(namespace, slot) in r.slots.keys() {
                if namespace != saved.namespace {
                    continue;
                }
                let roots = r
                    .place_at(namespace, &Place::whole(slot), point, saved.source.when)
                    .unwrap();
                if roots
                    .iter()
                    .any(|root| matches!(root.value, SavedSlotValue::Owned(_)))
                {
                    selected = true;
                    assert!(candidates.contains(&slot));
                }
            }
        }
    }
    assert!(
        backward && selected,
        "exercise non-linear order and active slots"
    );
}

#[test]
fn direct_interval_writes_match_every_physical_boundary_including_cancellation() {
    let mut total = 0;
    let mut pinned = false;
    for source in [
        concat!(
            "struct Leaf{n:i64;new(n:i64){self.n=n;}}",
            "struct Pair{a:Leaf;b:Leaf;new(){self.a=Leaf::new(1);self.b=Leaf::new(2);}}",
            "fn work(p:Pair,flag:read bool){if flag{let x:=p.a;x.n+=1;}",
            "else{let y:=p.b;y.n+=2;}p.a=Leaf::new(3);}",
            "fn main(){let p=Pair::new();work(p,true);}"
        ),
        concat!(
            "enum Choice{Left(i64),Right(i64)}",
            "fn choose(flag:bool)Choice{if flag{return Choice::Left(1);}return Choice::Right(2);}",
            "fn run(flag:bool){let c=choose(flag);c=Choice::Right(3);}"
        ),
        concat!(
            "struct Data{value:i64;new(){self.value=1;}}",
            "async fn leaf(value:Data){yield;}",
            "async fn work(value:Data){let task=leaf(value);yield;task.await;}",
            "fn main(){let value=Data::new();let task=work(value);}"
        ),
    ] {
        let p = super::super::tests::planned(source);
        let memory = p.memory().unwrap();
        let policies = ScopedPolicies::new(&p, &memory.policies);
        let info = &Planning::walked(&p);
        for body in info.bodies() {
            let code = &info.source.bodies[&body.effects.key];
            let (walked, state) = flow::walk(&p, info, code, &policies).unwrap();
            let index = &state.lifetimes;
            let mut visits = 0;
            for saved in &code.bindings.points {
                let Some(at) = index.lookup(saved.id) else {
                    assert!(!saved.runtime);
                    continue;
                };
                visits += 1;
                let expected = occupancy(&walked.state.storage, saved.id);
                pinned |= !expected.pins.is_empty();
                assert_eq!(index.frames(saved.id), expected.frames);
                assert_eq!(index.pins(saved.id), expected.pins);
                assert_eq!(
                    index.storage.live(at).collect::<BTreeSet<_>>(),
                    expected.live
                );
                let links = index
                    .storage
                    .parent_relations()
                    .map(|(child, parent, component)| (child, (parent, component)))
                    .filter(|&key| index.storage.has_link(at, key))
                    .collect::<BTreeSet<_>>();
                assert_eq!(links, expected.parents);
            }
            assert_eq!(visits, index.storage.points().len());
            total += visits;
        }
    }
    assert!(total > 0 && pinned);
}
