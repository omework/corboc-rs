use super::*;

#[test]
fn ending_lookup_tracks_conditional_labels_and_restitution_targets() {
    let mut f = Fixture::new();
    let [a, b, loan] = [f.label(0), f.label(1), f.label(2)];
    let pa = f.birth(a, &ValueShape::leaf(f.scalar));
    let pb = f.birth(b, &ValueShape::leaf(f.scalar));
    let yes = f.state.guards.new_predicate();
    let no = f.state.guards.not(yes).unwrap();
    let all = f.state.guards.truth();
    f.state.set_reachable(yes).unwrap();
    let first = f
        .acquire(Region::whole(a), loan, ACQUIRE)
        .value
        .values()
        .into_iter()
        .find_map(|p| p.clone())
        .unwrap();
    f.state.set_reachable(no).unwrap();
    let second = f
        .acquire(Region::whole(b), loan, ACQUIRE)
        .value
        .values()
        .into_iter()
        .find_map(|p| p.clone())
        .unwrap();
    f.state.set_reachable(all).unwrap();
    assert_eq!(
        f.state.labels_for([first.owner, second.owner]),
        [loan].into()
    );
    // The receiving identifier spans both branches. Its two positions
    // have different addresses and must both be reachable by that owner.
    assert_eq!(first.owner, second.owner);
    assert_ne!(first.address, second.address);
    let ra = StackRegion::whole(pa.address);
    let rb = StackRegion::whole(pb.address);
    assert_eq!(
        f.state.link_regions([pa.owner], LinkRole::Target).unwrap(),
        [ra.clone()].into()
    );
    assert_eq!(
        f.state.link_regions([pb.owner], LinkRole::Target).unwrap(),
        [rb.clone()].into()
    );
    assert!(
        f.state
            .link_regions([first.owner], LinkRole::Target)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        f.state
            .link_regions([first.owner], LinkRole::HolderOrTarget)
            .unwrap(),
        [ra, rb.clone()].into()
    );
    f.state.set_reachable(yes).unwrap();
    f.restore(Region::whole(loan));
    assert_eq!(
        f.state
            .link_regions([first.owner], LinkRole::HolderOrTarget)
            .unwrap(),
        [rb.clone()].into()
    );
    assert_eq!(f.state.labels_for([second.owner]), [loan].into());
    assert_eq!(
        f.state
            .link_regions([pa.owner, pb.owner], LinkRole::Target)
            .unwrap(),
        [rb].into()
    );
    f.state.set_reachable(no).unwrap();
    f.restore(Region::whole(loan));
    assert!(f.state.labels_for([first.owner]).is_empty());
    assert!(
        f.state
            .link_regions([pa.owner, pb.owner], LinkRole::Target)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn failed_outer_edit_restores_activation_labels_projection_and_stack_edges() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let p = f.birth(a, &ValueShape::leaf(f.scalar));
    let q = f.ids.owner_position(f.state.scope(), b, p.address).unwrap();
    let selection = Component::Selected(f.ids.fresh_selection(NodeId::new(4)));
    let region = StackRegion::whole(p.address);
    let activation = f.state.activation();
    let before = f.state.by_activation[&activation].clone();
    let result: Result<(), EvolvingError> = f.state.transaction(|s| {
        s.transaction(|s| {
            s.register_owner_origin(q.owner, activation)?;
            s.declare(
                b,
                ConditionalFact::known(EncounteredBinding::Position {
                    position: q.clone(),
                    region: region.clone(),
                }),
            )?;
            s.update_structural(
                p.clone(),
                StructuralField::Child(selection),
                ConditionalFact::known(StructuralValue::Flag(true)),
            )?;
            let old = s.stack(&region).unwrap();
            let top = s.stacks.push(&mut s.guards, old, q.clone())?;
            s.update_stack(region.clone(), top)?;
            Ok::<_, EvolvingError>(())
        })?;
        assert!(s.by_activation[&activation].contains(&q.owner));
        assert_eq!(s.labels_for([q.owner]), [b].into());
        assert_eq!(s.selection_parents(Some(selection)), [p.clone()].into());
        assert_eq!(
            s.link_regions([p.owner], LinkRole::Target)?,
            [region.clone()].into()
        );
        Err(EvolvingError::ForeignScope)
    });
    assert_eq!(result, Err(EvolvingError::ForeignScope));
    assert_eq!(f.state.by_activation[&activation], before);
    assert!(f.state.labels_for([q.owner]).is_empty());
    assert!(f.state.selection_parents(Some(selection)).is_empty());
    assert!(
        f.state
            .link_regions([p.owner], LinkRole::Target)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        f.state
            .link_regions([p.owner], LinkRole::HolderOrTarget)
            .unwrap(),
        [region].into()
    );
}

#[test]
fn unrelated_invalid_link_is_checked_exactly_on_its_bad_guard() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let p = f.birth(a, &ValueShape::leaf(f.scalar));
    let q = f.birth(b, &ValueShape::leaf(f.scalar));
    let bad = f.state.guards.new_predicate();
    let good = f.state.guards.not(bad).unwrap();
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(
        f.state
            .link_regions([q.owner], LinkRole::Target)
            .unwrap()
            .is_empty()
    );
    f.state.set_reachable(bad).unwrap();
    f.state
        .update_structural(
            p.clone(),
            StructuralField::Region,
            ConditionalFact::known(StructuralValue::Region(Some(StackRegion::whole(q.address)))),
        )
        .unwrap();
    f.state.set_reachable(good).unwrap();
    engine
        .evolving_relationships(&mut f.state, [q.owner], LinkRole::Target)
        .unwrap();
    f.state.set_reachable(bad).unwrap();
    assert!(
        matches!(engine.evolving_relationships(&mut f.state,[q.owner],LinkRole::Target),
        Err(ValidationError::InvalidLink(ref target)) if target==&p)
    );
    f.state
        .update_structural(
            p.clone(),
            StructuralField::Region,
            ConditionalFact::known(StructuralValue::Region(Some(StackRegion::whole(p.address)))),
        )
        .unwrap();
    assert!(
        f.state
            .link_regions([q.owner], LinkRole::Target)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn selection_lookup_uses_the_complete_component_and_activated_overlay() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let p = f.birth(a, &ValueShape::leaf(f.scalar));
    let q = f.birth(b, &ValueShape::leaf(f.scalar));
    let key = Component::Selected(f.ids.fresh_selection(NodeId::new(4)));
    let other = Component::Selected(f.ids.fresh_selection(NodeId::new(4)));
    for (parent, component) in [(&p, key), (&q, other)] {
        f.state
            .update_structural(
                parent.clone(),
                StructuralField::Child(component),
                ConditionalFact::known(StructuralValue::Flag(true)),
            )
            .unwrap();
    }
    assert_eq!(f.state.selection_parents(Some(key)), [p.clone()].into());
    let child = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    f.state
        .enter_scope(&f.symbols, child, f.state.cursor().clone())
        .unwrap();
    f.state
        .update_structural(
            q.clone(),
            StructuralField::Child(key),
            ConditionalFact::known(StructuralValue::Flag(true)),
        )
        .unwrap();
    let when = f.state.guards.truth();
    let stopped = f.state.guards.falsehood();
    f.state
        .settle_child_outputs(&HashSet::new(), &HashSet::new(), when, stopped)
        .unwrap();
    assert_eq!(
        f.state.selection_parents(Some(key)),
        [p.clone(), q.clone()].into()
    );
    f.state
        .update_structural(
            p.clone(),
            StructuralField::Child(key),
            ConditionalFact::known(StructuralValue::Flag(false)),
        )
        .unwrap();
    assert_eq!(f.state.selection_parents(Some(key)), [q].into());
}
