use super::*;
fn observe(f: &mut Fixture, publisher: &mut EvolvingResourcePublisher) -> StoragePointId {
    let source = EvolvingFlowPoint {
        body: crate::body_typer::BodyKey {
            declaration: NodeId::new(0),
            arguments: vec![],
        },
        block: BlockId(0),
        instruction: Some(0),
        node: NodeId::new(0),
        activation: f.state.activation(),
        when: f.state.reachable(),
        calls: vec![],
        mode: EvolvingFlowMode::Running,
    };
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    publisher.observe(&engine, &mut f.state, &source).unwrap()
}
fn selected(f: &mut Fixture, value: EvolvingTransition, when: GuardId) -> OwnershipPosition {
    value
        .value
        .guarded_values(&mut f.state.guards, when)
        .unwrap()[0]
        .1
        .as_ref()
        .unwrap()
        .clone()
}

#[test]
fn dirty_publication_preserves_both_targets_and_restitution_without_environment_rows() {
    let mut f = Fixture::new();
    let [a, b, x] = [f.label(0), f.label(1), f.label(2)];
    let pa = f.birth(a, &ValueShape::leaf(f.scalar));
    let pb = f.birth(b, &ValueShape::leaf(f.scalar));
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    f.state.bind_slot(SlotId(1), Some(b)).unwrap();
    let mut publisher = EvolvingResourcePublisher::default();
    observe(&mut f, &mut publisher);
    let g = f.state.guards.new_predicate();
    let other = f.state.guards.not(g).unwrap();
    let all = f.state.guards.truth();
    f.state.set_reachable(g).unwrap();
    let acquired = f.acquire(Region::whole(a), x, ACQUIRE);
    let px = selected(&mut f, acquired, g);
    f.state.set_reachable(other).unwrap();
    let acquired = f.acquire(Region::whole(b), x, ACQUIRE);
    let py = selected(&mut f, acquired, other);
    f.state.set_reachable(all).unwrap();
    f.state.bind_slot(SlotId(2), Some(x)).unwrap();
    let borrowed = observe(&mut f, &mut publisher);
    f.restore(Region::whole(x));
    let restored = observe(&mut f, &mut publisher);
    let changes = publisher.change_count();
    for _ in 0..50 {
        f.operation(&Operation::Access {
            source: Region::whole(a),
            write: false,
        });
        observe(&mut f, &mut publisher);
    }
    assert_eq!(publisher.change_count(), changes);
    let resources = publisher.finish(f.state.guards.save_proof(), &mut f.state, &f.ids, &f.types);
    assert_eq!(
        resources
            .predecessor
            .at(&resources.guards, &px, borrowed, g)
            .unwrap(),
        vec![(g, &SavedPredecessor::Owner(pa.clone()))]
    );
    assert_eq!(
        resources
            .predecessor
            .at(&resources.guards, &py, borrowed, other)
            .unwrap(),
        vec![(other, &SavedPredecessor::Owner(pb.clone()))]
    );
    assert!(
        resources
            .available
            .at(&resources.guards, &pa, borrowed, g)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        resources
            .available
            .at(&resources.guards, &pa, restored, all)
            .unwrap(),
        vec![(all, &())]
    );
    assert!(
        resources
            .predecessor
            .at(&resources.guards, &px, restored, all)
            .unwrap()
            .is_empty()
    );
    assert!(
        resources
            .slots
            .at(
                &resources.guards,
                &(ActivationId::from_index(0), SlotId(2)),
                restored,
                all
            )
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_child_loan_invalidates_saved_whole_availability_until_restitution() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let shape = ValueShape {
        ty: f.tuple,
        children: BTreeMap::from([
            (Component::Index(0), ValueShape::leaf(f.scalar)),
            (Component::Index(1), ValueShape::leaf(f.scalar)),
        ]),
        opaque: false,
    };
    let root = f.birth(a, &shape);
    let mut publisher = EvolvingResourcePublisher::default();
    observe(&mut f, &mut publisher);
    let acquired = f.acquire(Region::whole(a).component(Component::Index(0)), b, ACQUIRE);
    let all = f.state.guards.truth();
    let holder = selected(&mut f, acquired, all);
    let borrowed = observe(&mut f, &mut publisher);
    f.restore(Region::whole(b));
    let restored = observe(&mut f, &mut publisher);
    let resources = publisher.finish(f.state.guards.save_proof(), &mut f.state, &f.ids, &f.types);
    let all = resources.guards.truth();
    assert!(
        resources
            .available
            .at(&resources.guards, &root, borrowed, all)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        resources
            .available
            .at(&resources.guards, &root, restored, all)
            .unwrap(),
        vec![(all, &())]
    );
    let mut original = root.clone();
    original.path.push(Component::Index(0));
    assert_eq!(
        resources.storage.mask_origins(&holder, borrowed).unwrap(),
        vec![(all, original)]
    );
    let mut unaffected = root.clone();
    unaffected.path.push(Component::Index(1));
    assert_eq!(
        resources
            .available
            .at(&resources.guards, &unaffected, borrowed, all)
            .unwrap(),
        vec![(all, &())]
    );
}

#[test]
fn saved_cfg_events_publish_guarded_slots_and_ended_scopes_directly() {
    let mut f = Fixture::new();
    let (code, shapes) = super::flow_tests::choice(&mut f, false);
    let effects = EffectTable::default();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let entry = engine.body_entry_evolving(&code, &shapes).unwrap();
    let activation = entry.state.activation();
    let mut join = None;
    let mut runner = EvolvingFlowRunner::new(
        &effects,
        |_engine: &Engine<'_>,
         _state: &mut EvolvingScopeState,
         point: &EvolvingFlowPoint,
         saved: StoragePointId,
         event: EvolvingFlowEvent| {
            if point.block == BlockId(3)
                && point.instruction == Some(0)
                && matches!(event, EvolvingFlowEvent::Before)
            {
                join = Some(saved);
            }
            Ok(())
        },
    );
    let proof = runner.run(&mut engine, &code, entry.state).unwrap();
    drop(runner);
    let resources = proof.resources;
    let all = resources.guards.truth();
    let join = join.unwrap();
    let slots = resources
        .slots
        .at(&resources.guards, &(activation, SlotId(3)), join, all)
        .unwrap();
    assert_eq!(slots.len(), 2);
    assert!(!resources.guards.compatible(slots[0].0, slots[1].0).unwrap());
    for (guard, slot) in slots {
        let SavedSlotValue::Owned(position) = slot else {
            panic!("owned acquisition")
        };
        assert_eq!(
            resources
                .predecessor
                .at(&resources.guards, position, join, guard)
                .unwrap()
                .len(),
            1
        );
    }
    let end = resources.points.last().unwrap().id;
    assert!(
        resources
            .scopes
            .at(&resources.guards, &activation, end, all)
            .unwrap()
            .is_empty()
    );
    assert!(
        resources
            .slots
            .at(&resources.guards, &(activation, SlotId(3)), end, all)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn partial_scope_exit_removes_local_constant_slots_and_preserves_explicit_constant_exports() {
    let mut f = Fixture::new();
    let symbol = f
        .symbols
        .declare(
            f.symbols.root_scope(),
            "N",
            crate::symbol::SymbolKind::Constant,
            NodeId::new(0),
        )
        .unwrap();
    let value = ConstantValue {
        origin: ConstantOrigin::Symbol(symbol),
        ty: f.scalar,
    };
    let root = f.state.activation();
    let child = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    f.state
        .enter_scope(&f.symbols, child, f.state.cursor().clone())
        .unwrap();
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .bind_constant_evolving(&mut f.state, SlotId(0), value)
        .unwrap();
    engine
        .bind_constant_evolving(&mut f.state, SlotId(1), value)
        .unwrap();
    let mut publisher = EvolvingResourcePublisher::default();
    observe(&mut f, &mut publisher);
    let g = f.state.guards.new_predicate();
    let other = f.state.guards.not(g).unwrap();
    f.state.set_reachable(g).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_leave_instruction_evolving(&mut f.state, Some(SlotId(1)))
        .unwrap();
    assert!(matches!(
        cursor
            .next(&mut engine, &mut f.state, &EffectTable::default())
            .unwrap(),
        SettlementEvent::Done {
            scope: Some(ScopeSettlement::Pending { .. }),
            ..
        }
    ));
    let partial = observe(&mut f, &mut publisher);
    f.state.set_reachable(other).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_leave_instruction_evolving(&mut f.state, None)
        .unwrap();
    assert!(matches!(
        cursor
            .next(&mut engine, &mut f.state, &EffectTable::default())
            .unwrap(),
        SettlementEvent::Done {
            scope: Some(ScopeSettlement::Complete { .. }),
            ..
        }
    ));
    let finished = observe(&mut f, &mut publisher);
    let resources = publisher.finish(f.state.guards.save_proof(), &mut f.state, &f.ids, &f.types);
    assert!(
        resources
            .slots
            .at(&resources.guards, &(root, SlotId(0)), partial, g)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        resources
            .slots
            .at(&resources.guards, &(root, SlotId(0)), partial, other)
            .unwrap(),
        vec![(other, &SavedSlotValue::Constant(value))]
    );
    assert_eq!(
        resources
            .slots
            .at(&resources.guards, &(root, SlotId(1)), partial, g)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        resources
            .slots
            .at(&resources.guards, &(root, SlotId(1)), finished, g)
            .unwrap(),
        vec![(g, &SavedSlotValue::Constant(value))]
    );
    assert!(
        resources
            .slots
            .at(&resources.guards, &(root, SlotId(1)), finished, other)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn saved_receiver_fields_survive_rebinding_and_end_only_on_the_consumed_guard() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let pa = f.birth(a, &ValueShape::leaf(f.scalar));
    f.birth(b, &ValueShape::leaf(f.scalar));
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    let node = NodeId::new(77);
    let place = Place::whole(SlotId(0));
    let mut publisher = EvolvingResourcePublisher::default();
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let captured = engine
        .capture_receiver_evolving(&mut f.state, &place, node)
        .unwrap();
    let frozen = observe(&mut f, &mut publisher);
    f.state.bind_slot(SlotId(0), Some(b)).unwrap();
    let rebound = observe(&mut f, &mut publisher);
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    let g = f.state.guards.new_predicate();
    let ng = f.state.guards.not(g).unwrap();
    f.state.set_reachable(g).unwrap();
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .take_receiver_evolving(&mut f.state, &place, node)
        .unwrap();
    let consumed = observe(&mut f, &mut publisher);
    let resources = publisher.finish(f.state.guards.save_proof(), &mut f.state, &f.ids, &f.types);
    let namespace = f.state.activation();
    let key = (namespace, node);
    let all = resources.guards.truth();
    for point in [frozen, rebound] {
        assert_eq!(
            resources
                .receiver_positions
                .at(&resources.guards, &key, point, all)
                .unwrap(),
            vec![(all, &pa)]
        );
    }
    let address = captured
        .storage
        .guarded_values(&mut f.state.guards, all)
        .unwrap()[0]
        .1
        .unwrap();
    assert_eq!(
        resources
            .receiver_storage
            .at(&resources.guards, &key, consumed, ng)
            .unwrap(),
        vec![(ng, &address)]
    );
    assert!(
        resources
            .receiver_regions
            .at(&resources.guards, &key, consumed, g)
            .unwrap()
            .is_empty()
    );
    assert!(
        resources
            .receiver_positions
            .at(&resources.guards, &key, consumed, g)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn saved_place_reader_requires_one_shared_witness_for_point_slot_and_selection() {
    let mut f = Fixture::new();
    let a = f.label(0);
    let shape = ValueShape {
        ty: f.tuple,
        children: BTreeMap::from([(Component::Index(0), ValueShape::leaf(f.scalar))]),
        opaque: false,
    };
    f.birth(a, &shape);
    let namespace = f.state.activation();
    let g = f.state.guards.new_predicate();
    let h = f.state.guards.new_predicate();
    let different = f.state.guards.xor(g, h).unwrap();
    let node = NodeId::new(78);
    f.state.set_reachable(h).unwrap();
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    f.state.set_reachable(different).unwrap();
    f.state
        .save_projection(node, Some(Component::Index(0)))
        .unwrap();
    f.state.set_reachable(g).unwrap();
    let mut publisher = EvolvingResourcePublisher::default();
    let point = observe(&mut f, &mut publisher);
    let resources = publisher.finish(f.state.guards.save_proof(), &mut f.state, &f.ids, &f.types);
    let all = resources.guards.truth();
    let place = Place {
        slot: SlotId(0),
        path: vec![Projection::Saved(node)],
    };
    assert!(
        resources
            .place_at(namespace, &place, point, all)
            .unwrap()
            .is_empty()
    );
    assert!(
        resources
            .storage_at(namespace, &place, point, all)
            .unwrap()
            .is_empty()
    );
    let whole = resources
        .place_at(namespace, &Place::whole(SlotId(0)), point, all)
        .unwrap();
    assert_eq!(whole.len(), 1);
    assert!(
        whole[0]
            .condition
            .covered_by(&resources.guards, &[g])
            .unwrap()
    );
    assert!(
        !whole[0]
            .condition
            .covered_by(&resources.guards, &[different])
            .unwrap()
    );
}

#[test]
fn saved_place_reader_preserves_field_holes_and_current_read_contract() {
    let mut f = Fixture::new();
    let [a, loan] = [f.label(0), f.label(1)];
    let shape = ValueShape {
        ty: f.tuple,
        children: BTreeMap::from([
            (Component::Index(0), ValueShape::leaf(f.scalar)),
            (Component::Index(1), ValueShape::leaf(f.scalar)),
        ]),
        opaque: false,
    };
    let root = f.birth(a, &shape);
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    let mut publisher = EvolvingResourcePublisher::default();
    observe(&mut f, &mut publisher);
    let contract = crate::types::ParameterContract {
        read: true,
        ..ACQUIRE
    };
    f.acquire(
        Region::whole(a).component(Component::Index(0)),
        loan,
        contract,
    );
    f.state.bind_slot(SlotId(1), Some(loan)).unwrap();
    let borrowed = observe(&mut f, &mut publisher);
    f.restore(Region::whole(loan));
    let ended = observe(&mut f, &mut publisher);
    let resources = publisher.finish(f.state.guards.save_proof(), &mut f.state, &f.ids, &f.types);
    let all = resources.guards.truth();
    let namespace = f.state.activation();
    let fields = resources
        .place_at(namespace, &Place::whole(SlotId(1)), borrowed, all)
        .unwrap();
    assert_eq!(fields.len(), 1);
    let SavedSlotValue::Owned(position) = &fields[0].value else {
        panic!("owned loan")
    };
    assert!(
        resources
            .read_at(position, borrowed, &fields[0].condition)
            .unwrap()
    );
    assert!(
        !resources
            .read_at(&root, borrowed, &fields[0].condition)
            .unwrap()
    );
    assert_eq!(
        resources
            .storage_at(
                namespace,
                &Place::whole(SlotId(0)).component(Component::Index(1)),
                borrowed,
                all
            )
            .unwrap()
            .len(),
        1
    );
    assert!(
        resources
            .place_at(namespace, &Place::whole(SlotId(1)), ended, all)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn physical_lifetime_reader_keeps_masked_storage_and_conditional_coexistence_exact() {
    let mut f = Fixture::new();
    let [base, loan, left, right] = [f.label(0), f.label(1), f.label(2), f.label(3)];
    let original = f.birth(base, &ValueShape::leaf(f.scalar));
    f.acquire(Region::whole(base), loan, ACQUIRE);
    let g = f.state.guards.new_predicate();
    let other = f.state.guards.not(g).unwrap();
    let all = f.state.guards.truth();
    f.state.set_reachable(g).unwrap();
    let a = f.birth(left, &ValueShape::leaf(f.scalar));
    f.state.set_reachable(other).unwrap();
    let b = f.birth(right, &ValueShape::leaf(f.scalar));
    f.state.set_reachable(all).unwrap();
    let mut publisher = EvolvingResourcePublisher::default();
    let point = observe(&mut f, &mut publisher);
    f.restore(Region::whole(loan));
    f.operation(&Operation::Finalize {
        source: Region::whole(base),
    });
    let ended = observe(&mut f, &mut publisher);
    let resources = publisher.finish(f.state.guards.save_proof(), &mut f.state, &f.ids, &f.types);
    let resources = std::sync::Arc::new(resources);
    let descriptors = std::sync::Arc::new(vec![]);
    let body = GuardedBodyProof {
        materialized_constants: Default::default(),
        identity_namespace: f.ids.namespace(),
        models: vec![],
        loop_closures: vec![],
        suspensions: vec![],
        metadata: Default::default(),
        callbacks: Default::default(),
        cancellation_callbacks: Default::default(),
        storage: GuardedStorage::new(
            resources.clone(),
            descriptors.clone(),
            &[],
            &[],
            &[],
            &f.ids,
        ),
        key: crate::body_typer::BodyKey {
            declaration: NodeId::new(0),
            arguments: vec![],
        },
        root_returns: vec![],
        entry: EntryResources::default(),
        predicates: vec![],
        continuing: all,
        visited: 0,
        resources,
        events: Default::default(),
        steps: vec![],
        descriptors,
        calls: vec![],
        cleanups: vec![],
        collected: vec![],
        contract_frontier: false,
    };
    let resources = &body.resources;
    let query = crate::ownership::guarded_lifetimes::GuardedLifetimes::new(&body);
    assert!(
        resources
            .available
            .at(&resources.guards, &original, point, all)
            .unwrap()
            .is_empty()
    );
    assert!(query.may_live(original.address, point, all).unwrap());
    assert!(!query.may_live(original.address, ended, all).unwrap());
    assert!(query.may_live(a.address, point, all).unwrap());
    assert!(query.may_live(b.address, point, all).unwrap());
    assert!(!query.may_coexist(a.address, b.address, point, all).unwrap());
    assert!(
        query
            .may_coexist(original.address, a.address, point, all)
            .unwrap()
    );
    assert!(
        query
            .may_coexist(original.address, b.address, point, all)
            .unwrap()
    );
    assert!(
        !query
            .may_coexist(original.address, a.address, point, other)
            .unwrap()
    );
    assert!(
        !query
            .may_coexist(original.address, a.address, ended, all)
            .unwrap()
    );
}

#[test]
fn saved_callable_source_names_follow_the_original_boundary_after_slot_rebinding() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let shape = ValueShape {
        ty: f.tuple,
        children: BTreeMap::from([
            (Component::Index(0), ValueShape::leaf(f.scalar)),
            (Component::Index(1), ValueShape::leaf(f.scalar)),
        ]),
        opaque: false,
    };
    let root = f.birth(a, &shape);
    f.birth(b, &shape);
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    let mut publisher = EvolvingResourcePublisher::default();
    let original = observe(&mut f, &mut publisher);
    f.state.bind_slot(SlotId(0), Some(b)).unwrap();
    let rebound = observe(&mut f, &mut publisher);
    let resources = publisher.finish(f.state.guards.save_proof(), &mut f.state, &f.ids, &f.types);
    let all = resources.guards.truth();
    let mut child = root.clone();
    child.path.push(Component::Index(1));
    let source = resources.sources_at(&child, original, all).unwrap();
    assert_eq!(source.len(), 1);
    assert_eq!(
        source[0].value,
        (
            f.state.call_activation(),
            Place::whole(SlotId(0)).component(Component::Index(1))
        )
    );
    assert!(
        resources
            .sources_at(&child, rebound, all)
            .unwrap()
            .is_empty()
    );
    assert_eq!(resources.sources_at(&child, original, all).unwrap(), source);
}

#[test]
fn a_conditional_scope_covers_only_its_live_resources_and_not_unrelated_holds() {
    let mut f = Fixture::new();
    let always = f.state.guards.truth();
    let outside = f.label(0);
    let outer = f.birth(outside, &ValueShape::leaf(f.scalar));
    let g = f.state.guards.new_predicate();
    f.state.set_reachable(g).unwrap();
    let child = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    f.state
        .enter_scope(
            &f.symbols,
            child,
            InstructionCursor {
                block: BlockId(1),
                instruction: 0,
            },
        )
        .unwrap();
    let activation = f.state.activation();
    let local = f.label(1);
    let inner = f.birth(local, &ValueShape::leaf(f.scalar));
    f.state.set_reachable(always).unwrap();
    let mut publisher = EvolvingResourcePublisher::default();
    let point = observe(&mut f, &mut publisher);
    let resources = std::sync::Arc::new(publisher.finish(
        f.state.guards.save_proof(),
        &mut f.state,
        &f.ids,
        &f.types,
    ));
    let storage = GuardedStorage::new(
        resources,
        std::sync::Arc::new(vec![]),
        &[],
        &[],
        &[],
        &f.ids,
    );
    assert!(storage.is_live(inner.address, point));
    assert!(!storage.frames(point).iter().any(|(_, a)| *a == activation));
    assert!(storage.lifetime_within_scope(inner.address, point, child, activation, &[]));
    assert!(!storage.lifetime_within_scope(outer.address, point, child, activation, &[]));
    // A caller lease outliving the child must prevent the same placement even
    // when the ordinary resource membership is confined to that child.
    let root = f.state.frames[0].activation;
    assert!(!storage.lifetime_within_scope(inner.address, point, child, activation, &[root]));
}

#[test]
fn local_fields_match_the_finite_oracle_across_correlated_loans_and_scope_exits() {
    use super::super::publication_oracle::RecordedResourcePublisher;
    fn save(
        f: &mut Fixture,
        local: &mut EvolvingResourcePublisher,
        oracle: &mut RecordedResourcePublisher,
    ) -> (StoragePointId, StoragePointId) {
        let source = EvolvingFlowPoint {
            body: crate::body_typer::BodyKey {
                declaration: NodeId::new(0),
                arguments: vec![],
            },
            block: BlockId(0),
            instruction: Some(0),
            node: NodeId::new(0),
            activation: f.state.activation(),
            when: f.state.reachable(),
            calls: vec![],
            mode: EvolvingFlowMode::Running,
        };
        let dirty = f.state.changed.clone();
        let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
        let old = oracle.observe(&engine, &mut f.state, &source).unwrap();
        f.state.changed = dirty;
        let new = local.observe(&engine, &mut f.state, &source).unwrap();
        (old, new)
    }
    let mut f = Fixture::new();
    let [a, b, x, y] = [f.label(0), f.label(1), f.label(2), f.label(3)];
    f.birth(a, &ValueShape::leaf(f.scalar));
    f.birth(b, &ValueShape::leaf(f.scalar));
    f.state.bind_slot(SlotId(0), Some(a)).unwrap();
    f.state.bind_slot(SlotId(1), Some(b)).unwrap();
    let mut local = EvolvingResourcePublisher::default();
    let mut oracle = RecordedResourcePublisher::default();
    let mut points = vec![save(&mut f, &mut local, &mut oracle)];
    let g = f.state.guards.new_predicate();
    let other = f.state.guards.not(g).unwrap();
    let all = f.state.guards.truth();
    for (guard, label, source) in [(g, x, a), (other, x, b)] {
        f.state.set_reachable(guard).unwrap();
        f.acquire(Region::whole(source), label, ACQUIRE);
    }
    f.state.set_reachable(all).unwrap();
    f.state.bind_slot(SlotId(2), Some(x)).unwrap();
    points.push(save(&mut f, &mut local, &mut oracle));
    f.state.set_reachable(g).unwrap();
    f.acquire(
        Region::whole(x),
        y,
        ParameterContract {
            read: true,
            ..ACQUIRE
        },
    );
    f.state.bind_slot(SlotId(3), Some(y)).unwrap();
    f.state.set_reachable(all).unwrap();
    points.push(save(&mut f, &mut local, &mut oracle));
    f.state.set_reachable(g).unwrap();
    f.restore(Region::whole(y));
    f.state.set_reachable(all).unwrap();
    f.restore(Region::whole(x));
    points.push(save(&mut f, &mut local, &mut oracle));
    let child = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    f.state
        .enter_scope(&f.symbols, child, f.state.cursor().clone())
        .unwrap();
    let symbol = f
        .symbols
        .declare(
            f.symbols.root_scope(),
            "C",
            crate::symbol::SymbolKind::Constant,
            NodeId::new(0),
        )
        .unwrap();
    let constant = ConstantValue {
        origin: ConstantOrigin::Symbol(symbol),
        ty: f.scalar,
    };
    Engine::new(&mut f.ids, &f.symbols, &f.types)
        .bind_constant_evolving(&mut f.state, SlotId(40), constant)
        .unwrap();
    points.push(save(&mut f, &mut local, &mut oracle));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut cursor = engine
        .begin_leave_instruction_evolving(&mut f.state, Some(SlotId(40)))
        .unwrap();
    assert!(matches!(
        cursor
            .next(&mut engine, &mut f.state, &EffectTable::default())
            .unwrap(),
        SettlementEvent::Done { .. }
    ));
    points.push(save(&mut f, &mut local, &mut oracle));
    let old = oracle.finish(f.state.guards.save_proof());
    let new = local.finish(f.state.guards.save_proof(), &mut f.state, &f.ids, &f.types);
    macro_rules! compare {($($field:ident),* $(,)?)=>{$(
        for &(before,after) in &points {
            let keys=old.$field.keys().chain(new.$field.keys()).collect::<std::collections::BTreeSet<_>>();
            for key in keys {
                let a=old.$field.at(&old.guards,key,before,all).unwrap();
                let b=new.$field.at(&new.guards,key,after,all).unwrap();
                assert_eq!(a.len(),b.len(),"noncanonical {} at {} key {:?}: {:?} / {:?}",stringify!($field),before.ordinal(),key,a,b);
                for (from,to) in [(&a,&b),(&b,&a)] {for (guard,value) in from {
                    let same=to.iter().filter(|(_,v)|v==value).map(|(g,_)|*g).collect::<Vec<_>>();
                    assert!(new.guards.all_imply_any(&[*guard],&same).unwrap(),"{} mismatch at {} key {:?}: {:?} / {:?}",stringify!($field),before.ordinal(),key,a,b);
                }}
            }
        }
    )*};}
    compare!(
        scopes,
        slots,
        declarations,
        initializing,
        ownership_regions,
        opaque,
        insertions,
        projections,
        receiver_regions,
        receiver_positions,
        receiver_storage,
        storage,
        bounds,
        initialized,
        active,
        available,
        read,
        predecessor,
        children,
        alternatives,
        constants,
        lengths,
        incoming,
        contents,
        booleans,
        tags
    );
}

#[test]
fn local_views_do_not_invent_fields_before_their_first_update_or_on_other_positions() {
    let mut f = Fixture::new();
    let a = f.label(0);
    let b = f.label(1);
    let pa = f.birth(a, &ValueShape::leaf(f.scalar));
    let pb = f.birth(b, &ValueShape::leaf(f.scalar));
    let selection = f.ids.fresh_selection(NodeId::new(700));
    let mut publisher = EvolvingResourcePublisher::default();
    let before = observe(&mut f, &mut publisher);
    f.state
        .update_structural(
            pa.clone(),
            StructuralField::Insertion(selection),
            ConditionalFact::known(StructuralValue::Insertion(Some(Component::Index(77)))),
        )
        .unwrap();
    let after = observe(&mut f, &mut publisher);
    let resources = publisher.finish(f.state.guards.save_proof(), &mut f.state, &f.ids, &f.types);
    let all = resources.guards.truth();
    assert!(
        resources
            .insertions
            .at(&resources.guards, &(pa.clone(), selection), before, all)
            .unwrap()
            .is_empty()
    );
    assert!(
        resources
            .insertions
            .at(&resources.guards, &(pb.clone(), selection), after, all)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        resources
            .insertions
            .at(&resources.guards, &(pa.clone(), selection), after, all)
            .unwrap(),
        vec![(all, &Component::Index(77))]
    );
}

#[test]
fn incremental_link_checks_reject_a_position_retargeted_away_from_its_existing_stack() {
    let mut f = Fixture::new();
    let a = f.label(0);
    let b = f.label(1);
    let pa = f.birth(a, &ValueShape::leaf(f.scalar));
    let pb = f.birth(b, &ValueShape::leaf(f.scalar));
    let mut publisher = EvolvingResourcePublisher::default();
    observe(&mut f, &mut publisher);
    f.state
        .update_structural(
            pa.clone(),
            StructuralField::Region,
            ConditionalFact::known(StructuralValue::Region(Some(StackRegion::whole(
                pb.address,
            )))),
        )
        .unwrap();
    let source = EvolvingFlowPoint {
        body: crate::body_typer::BodyKey {
            declaration: NodeId::new(0),
            arguments: vec![],
        },
        block: BlockId(0),
        instruction: Some(0),
        node: NodeId::new(0),
        activation: f.state.activation(),
        when: f.state.reachable(),
        calls: vec![],
        mode: EvolvingFlowMode::Running,
    };
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert_eq!(
        publisher.observe(&engine, &mut f.state, &source),
        Err(ValidationError::InvalidLink(pa))
    );
}

#[test]
fn loop_equations_distinguish_memberships_even_when_storage_is_unchanged() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let carrier = f.birth(a, &ValueShape::leaf(f.tuple));
    let member = f.birth(b, &ValueShape::leaf(f.scalar));
    let mut publisher = EvolvingResourcePublisher::default();
    let before = observe(&mut f, &mut publisher);

    // Vary just the membership column. Storage, slots and the owner stacks
    // are identical at both observations and cannot establish equality.
    f.state
        .update_structural(
            carrier,
            StructuralField::Resource(StackRegion::whole(member.address)),
            ConditionalFact::known(StructuralValue::Resource(Some(member))),
        )
        .unwrap();
    let after = observe(&mut f, &mut publisher);
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(
        publisher
            .boundary_equation(&engine, &mut f.state, before, after, &[])
            .unwrap()
            .is_none()
    );
    assert!(
        publisher
            .relational_boundary_equation(&engine, &mut f.state, before, after, before, &[])
            .unwrap()
            .is_none()
    );
}

#[test]
fn direct_component_storage_tracks_conditional_replacement_across_reverse_visits() {
    let mut f = Fixture::new();
    let a = f.label(0);
    let shape = ValueShape {
        ty: f.tuple,
        children: BTreeMap::from([
            (Component::Index(0), ValueShape::leaf(f.scalar)),
            (Component::Index(1), ValueShape::leaf(f.scalar)),
        ]),
        opaque: false,
    };
    let root = f.birth(a, &shape);
    let mut field = root.clone();
    field.path.push(Component::Index(0));
    let mut sibling = root.clone();
    sibling.path.push(Component::Index(1));
    let original = |f: &Fixture, p: &OwnershipPosition| {
        let fact = f.state.structural(p, StructuralField::Storage);
        let Some(StructuralValue::Storage(Some(address))) = fact.as_known() else {
            panic!("expected an initialized field")
        };
        *address
    };
    let first = original(&f, &field);
    let unchanged = original(&f, &sibling);
    let second = f.ids.fresh_address(f.scalar);
    let yes = f.state.guards.new_predicate();
    let no = f.state.guards.not(yes).unwrap();
    let all = f.state.guards.truth();
    let mut publisher = EvolvingResourcePublisher::default();
    let before = observe(&mut f, &mut publisher);
    f.state.set_reachable(yes).unwrap();
    f.state
        .update_structural(
            field.clone(),
            StructuralField::Storage,
            ConditionalFact::known(StructuralValue::Storage(Some(second))),
        )
        .unwrap();
    f.state.set_reachable(all).unwrap();
    let after = observe(&mut f, &mut publisher);
    let next = observe(&mut f, &mut publisher);
    let saved = publisher.finish(f.state.guards.save_proof(), &mut f.state, &f.ids, &f.types);
    let storage = |p, at, guard| saved.storage.at(&saved.guards, p, at, guard).unwrap();
    for at in [next, after, before, after] {
        assert_eq!(storage(&sibling, at, all), vec![(all, &unchanged)]);
        if at == before {
            assert_eq!(storage(&field, at, all), vec![(all, &first)]);
        } else {
            assert_eq!(storage(&field, at, no), vec![(no, &first)]);
            assert_eq!(storage(&field, at, yes), vec![(yes, &second)]);
            assert_eq!(storage(&field, at, all).len(), 2);
        }
        let warm = storage(&field, at, all);
        saved.storage.clear_query_answers();
        assert_eq!(warm, storage(&field, at, all));
    }
    let foreign = GuardArena::new();
    assert!(
        saved
            .storage
            .at(&saved.guards, &field, next, foreign.falsehood())
            .is_err()
    );
}

#[test]
fn mask_origins_preserve_the_guarded_bottom_and_immediate_restitution() {
    let mut f = Fixture::new();
    let [a, b, x, y] = [f.label(0), f.label(1), f.label(2), f.label(3)];
    let pa = f.birth(a, &ValueShape::leaf(f.scalar));
    let pb = f.birth(b, &ValueShape::leaf(f.scalar));
    let g = f.state.guards.new_predicate();
    let other = f.state.guards.not(g).unwrap();
    let all = f.state.guards.truth();
    let mut publisher = EvolvingResourcePublisher::default();
    observe(&mut f, &mut publisher);
    f.state.set_reachable(g).unwrap();
    let first = f.acquire(Region::whole(a), x, ACQUIRE);
    let mid = selected(&mut f, first, g);
    f.state.set_reachable(other).unwrap();
    f.acquire(Region::whole(b), x, ACQUIRE);
    f.state.set_reachable(all).unwrap();
    let last = f.acquire(Region::whole(x), y, ACQUIRE);
    let ya = selected(&mut f, last.clone(), g);
    let yb = selected(&mut f, last, other);
    let live = observe(&mut f, &mut publisher);
    f.restore(Region::whole(y));
    let after = observe(&mut f, &mut publisher);
    let r = publisher.finish(f.state.guards.save_proof(), &mut f.state, &f.ids, &f.types);
    assert_eq!(r.storage.mask_origins(&ya, live).unwrap(), vec![(g, pa)]);
    assert_eq!(
        r.storage.mask_origins(&yb, live).unwrap(),
        vec![(other, pb)]
    );
    assert_eq!(
        r.predecessor.at(&r.guards, &ya, live, g).unwrap(),
        vec![(g, &SavedPredecessor::Owner(mid))]
    );
    assert!(r.storage.mask_origins(&ya, after).unwrap().is_empty());
}

#[test]
fn mask_origins_follow_a_selected_field_through_its_masked_container() {
    let mut f = Fixture::new();
    let [a, b, x] = [f.label(0), f.label(1), f.label(2)];
    let shape = ValueShape {
        ty: f.tuple,
        children: BTreeMap::from([
            (Component::Index(0), ValueShape::leaf(f.scalar)),
            (Component::Index(1), ValueShape::leaf(f.scalar)),
        ]),
        opaque: false,
    };
    let mut root = f.birth(a, &shape);
    let mut publisher = EvolvingResourcePublisher::default();
    observe(&mut f, &mut publisher);
    f.acquire(Region::whole(a), b, ACQUIRE);
    let field = f.acquire(Region::whole(b).component(Component::Index(0)), x, ACQUIRE);
    let all = f.state.guards.truth();
    let holder = selected(&mut f, field, all);
    let point = observe(&mut f, &mut publisher);
    let r = publisher.finish(f.state.guards.save_proof(), &mut f.state, &f.ids, &f.types);
    root.path.push(Component::Index(0));
    assert_ne!(root.address, holder.address);
    assert_eq!(
        r.storage.mask_origins(&holder, point).unwrap(),
        vec![(all, root)]
    );
}
