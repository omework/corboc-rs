use super::*;

impl Harness {
    fn named(&mut self, ty: TypeId) -> LabelId {
        let symbol = self
            .symbols
            .declare(
                self.symbols.root_scope(),
                format!("value{}", self.symbols.symbols().len()),
                crate::symbol::SymbolKind::Variable,
                NodeId::new(0),
            )
            .unwrap();
        let destination = self.ids.fresh_label(LabelOrigin::Binding(symbol));
        let shape = if ty == self.pair {
            ValueShape {
                ty,
                opaque: false,
                children: BTreeMap::from([
                    (Component::Index(0), ValueShape::leaf(self.text)),
                    (Component::Index(1), ValueShape::leaf(self.text)),
                ]),
            }
        } else {
            ValueShape::leaf(ty)
        };
        self.apply(Operation::Create { destination, shape })
            .unwrap();
        destination
    }
}

fn reserve(h: &mut Harness, ty: TypeId) -> LabelId {
    let symbol = h
        .symbols
        .declare(
            h.symbols.root_scope(),
            format!("slot{}", h.symbols.symbols().len()),
            crate::symbol::SymbolKind::Variable,
            NodeId::new(0),
        )
        .unwrap();
    let destination = h.ids.fresh_label(LabelOrigin::Binding(symbol));
    let shape = if ty == h.pair {
        ValueShape {
            ty,
            opaque: false,
            children: BTreeMap::from([
                (Component::Index(0), ValueShape::leaf(h.text)),
                (Component::Index(1), ValueShape::leaf(h.text)),
            ]),
        }
    } else {
        ValueShape::leaf(ty)
    };
    h.apply(Operation::Reserve { destination, shape }).unwrap();
    destination
}
fn assign(target: Region, source: LabelId, effect: AssignmentEffect) -> Operation {
    Operation::Assign {
        target: AssignmentTarget::Position(target),
        source: Region::whole(source),
        effect,
    }
}
fn status(h: &mut Harness, target: &Region) -> PositionState {
    Engine::new(&mut h.ids, &h.symbols, &h.types)
        .position_state(&h.state, target)
        .unwrap()
}

#[test]
fn definitive_assignment_consumes_source_and_temporary_assignment_restores_only_its_predecessor() {
    let mut h = Harness::new();
    let a = h.named(h.text);
    let b = {
        let ty = h.text;
        reserve(&mut h, ty)
    };
    let c = {
        let ty = h.text;
        reserve(&mut h, ty)
    };
    h.apply(assign(Region::whole(b), a, AssignmentEffect::Definitive))
        .unwrap();
    assert_eq!(status(&mut h, &Region::whole(a)), PositionState::Ended);
    h.apply(assign(Region::whole(c), b, AssignmentEffect::Temporary))
        .unwrap();
    assert_eq!(status(&mut h, &Region::whole(b)), PositionState::Suspended);
    h.finalize(c).unwrap();
    h.access(b).unwrap();
    assert_eq!(status(&mut h, &Region::whole(a)), PositionState::Ended);
    h.finalize(b).unwrap();
    assert_eq!(status(&mut h, &Region::whole(a)), PositionState::Ended);
}

#[test]
fn scalar_definitive_assignment_copies_and_temporary_assignment_acquires() {
    let mut h = Harness::new();
    let a = h.named(h.scalar);
    let b = {
        let ty = h.scalar;
        reserve(&mut h, ty)
    };
    let result = h
        .apply(assign(Region::whole(b), a, AssignmentEffect::Definitive))
        .unwrap();
    assert!(result.actions.iter().any(|a| a.kind == ActionKind::Copy));
    h.access(a).unwrap();
    assert_ne!(
        h.state.lookup(a).unwrap().address,
        h.state.lookup(b).unwrap().address
    );
    let c = {
        let ty = h.scalar;
        reserve(&mut h, ty)
    };
    h.apply(assign(Region::whole(c), a, AssignmentEffect::Temporary))
        .unwrap();
    assert_eq!(
        h.state.lookup(a).unwrap().address,
        h.state.lookup(c).unwrap().address
    );
    assert_eq!(status(&mut h, &Region::whole(a)), PositionState::Suspended);
    h.finalize(c).unwrap();
    h.access(a).unwrap();
}

#[test]
fn every_initialized_destination_rejects_temporary_overwrite_atomically() {
    let mut h = Harness::new();
    let pair = h.named(h.pair);
    let target = h.named(h.text);
    let source = h.named(h.text);
    for destination in [
        Region::whole(target),
        Region::whole(pair).component(Component::Index(0)),
        Region::whole(pair).component(Component::Index(1)),
    ] {
        let error = h.assert_rollback(assign(
            destination.clone(),
            source,
            AssignmentEffect::Temporary,
        ));
        assert_eq!(
            error,
            ValidationError::DestinationState {
                target: destination,
                state: PositionState::Initialized
            }
        );
    }
}

#[test]
fn suspension_and_consumption_never_turn_destinations_into_empty_slots() {
    let mut h = Harness::new();
    let a = h.named(h.text);
    let receiver = h.take(Region::whole(a), TEMP);
    let source = h.named(h.text);
    assert!(matches!(
        h.assert_rollback(assign(
            Region::whole(a),
            source,
            AssignmentEffect::Temporary
        )),
        ValidationError::DestinationState {
            state: PositionState::Suspended,
            ..
        }
    ));
    h.finalize(receiver).unwrap();
    let target = {
        let ty = h.text;
        reserve(&mut h, ty)
    };
    h.apply(assign(
        Region::whole(target),
        a,
        AssignmentEffect::Definitive,
    ))
    .unwrap();
    assert!(matches!(
        h.assert_rollback(assign(
            Region::whole(a),
            source,
            AssignmentEffect::Temporary
        )),
        ValidationError::DestinationState {
            state: PositionState::Ended,
            ..
        }
    ));
    let missing = h.label();
    assert!(matches!(
        h.assert_rollback(assign(
            Region::whole(missing),
            source,
            AssignmentEffect::Temporary
        )),
        ValidationError::UnknownLabel(_)
    ));
}

#[test]
fn temporary_initialization_of_a_reserved_component_records_its_exact_debt() {
    let mut h = Harness::new();
    let source = h.named(h.text);
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let ty = h.pair;
    let target = reserve(&mut h, ty);
    let first = Region::whole(target).component(Component::Index(0));
    assert_eq!(status(&mut h, &first), PositionState::Uninitialized);
    h.apply(assign(first, source, AssignmentEffect::Temporary))
        .unwrap();
    assert_eq!(h.state.obligations().len(), 1);
    let effect = Engine::new(&mut h.ids, &h.symbols, &h.types)
        .exit_scope(&mut h.state, &[])
        .unwrap();
    assert!(effect.actions.iter().any(|a| a.kind == ActionKind::Restore));
    assert!(effect.actions.iter().any(|a| a.kind == ActionKind::Release));
    assert!(!effect.actions.iter().any(|a| a.kind == ActionKind::Clean));
    h.access(source).unwrap();
}

#[test]
fn completing_a_reserved_aggregate_enables_the_normal_finalizer() {
    let mut h = Harness::new();
    let a = h.named(h.text);
    let b = h.named(h.text);
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let ty = h.pair;
    let target = reserve(&mut h, ty);
    h.apply(assign(
        Region::whole(target).component(Component::Index(0)),
        a,
        AssignmentEffect::Temporary,
    ))
    .unwrap();
    h.apply(assign(
        Region::whole(target).component(Component::Index(1)),
        b,
        AssignmentEffect::Definitive,
    ))
    .unwrap();
    h.access(target).unwrap();
    Engine::new(&mut h.ids, &h.symbols, &h.types)
        .exit_scope(&mut h.state, &[])
        .unwrap();
    h.access(a).unwrap();
    assert_eq!(status(&mut h, &Region::whole(b)), PositionState::Ended);
}

#[test]
fn partial_permanent_assignment_and_erasure_of_an_existing_debt_are_rejected() {
    let mut h = Harness::new();
    let pair = h.named(h.pair);
    let ty = h.text;
    let target = reserve(&mut h, ty);
    let partial = Operation::Assign {
        target: AssignmentTarget::Position(Region::whole(target)),
        source: Region::whole(pair).component(Component::Index(0)),
        effect: AssignmentEffect::Definitive,
    };
    assert!(matches!(
        h.assert_rollback(partial),
        ValidationError::PartialRetain(_)
    ));
    let loan = h.take(Region::whole(pair).component(Component::Index(0)), TEMP);
    assert!(matches!(
        h.assert_rollback(assign(
            Region::whole(target),
            loan,
            AssignmentEffect::Definitive
        )),
        ValidationError::ExistingObligation(_)
    ));
}

#[test]
fn indexed_composite_assignment_replaces_the_original_selected_position() {
    let mut h = Harness::new();
    let pair = h.named(h.pair);
    let source = h.named(h.text);
    let target = Region::whole(pair).component(Component::Index(0));
    let original = h
        .state
        .lookup(pair)
        .unwrap()
        .owners
        .unwrap()
        .stack
        .active()
        .unwrap()
        .tree()
        .at(&[Component::Index(0)])
        .unwrap()
        .address();
    let receipt = h.take(target.clone(), TEMP);
    let result = h
        .apply(Operation::Assign {
            target: AssignmentTarget::Acquired(Region::whole(receipt)),
            source: Region::whole(source),
            effect: AssignmentEffect::Definitive,
        })
        .unwrap();
    h.access(pair).unwrap();
    assert_eq!(status(&mut h, &Region::whole(source)), PositionState::Ended);
    assert_eq!(
        result
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Destroy && a.region == original)
            .count(),
        1
    );
    assert!(
        result
            .actions
            .iter()
            .any(|a| a.kind == ActionKind::Rebind && a.position.path == target.path)
    );
    assert!(matches!(
        h.assert_rollback(assign(target, source, AssignmentEffect::Temporary)),
        ValidationError::DestinationState {
            state: PositionState::Initialized,
            ..
        }
    ));
}

#[test]
fn saved_dynamic_selection_is_kept_until_indexed_replacement_finishes() {
    let mut h = Harness::new();
    let pair = h.named(h.pair);
    let source = h.named(h.text);
    let saved = h.ids.fresh_selection(NodeId::new(71));
    h.apply(Operation::Select {
        source: Region::whole(pair),
        selection: saved,
        shape: ValueShape::leaf(h.text),
    })
    .unwrap();
    let selected = Region::whole(pair).component(Component::Selected(saved));
    let receipt = h.take(selected.clone(), TEMP);
    let result = h
        .apply(Operation::Assign {
            target: AssignmentTarget::Acquired(Region::whole(receipt)),
            source: Region::whole(source),
            effect: AssignmentEffect::Definitive,
        })
        .unwrap();
    h.access(pair).unwrap();
    assert!(
        result
            .actions
            .iter()
            .any(|a| a.kind == ActionKind::Rebind && a.position.path == selected.path)
    );
}

#[test]
fn a_computed_or_read_only_index_result_is_not_a_writable_selected_position() {
    let mut h = Harness::new();
    let pair = h.named(h.pair);
    let source = h.named(h.text);
    let computed = h.named(h.text);
    let operation = |receipt| Operation::Assign {
        target: AssignmentTarget::Acquired(Region::whole(receipt)),
        source: Region::whole(source),
        effect: AssignmentEffect::Definitive,
    };
    assert!(matches!(
        h.assert_rollback(operation(computed)),
        ValidationError::NotAssignmentPlace(_)
    ));
    let read = h.take(Region::whole(pair).component(Component::Index(0)), READ);
    assert!(matches!(
        h.assert_rollback(operation(read)),
        ValidationError::ReadOnly(_)
    ));
}

#[test]
fn a_fresh_result_and_an_anonymous_receipt_do_not_invent_a_restitution_origin() {
    let mut h = Harness::new();
    let fresh = h.create(h.text);
    let ty = h.text;
    let destination = reserve(&mut h, ty);
    assert!(matches!(
        h.assert_rollback(assign(
            Region::whole(destination),
            fresh,
            AssignmentEffect::Temporary
        )),
        ValidationError::NoRestitutionOrigin(_)
    ));
    let anonymous = h.take(Region::whole(fresh), TEMP);
    assert!(matches!(
        h.assert_rollback(assign(
            Region::whole(destination),
            anonymous,
            AssignmentEffect::Temporary
        )),
        ValidationError::NoRestitutionOrigin(_)
    ));
}

#[test]
fn a_returned_acquisition_keeps_its_existing_origin_when_installed() {
    let mut h = Harness::new();
    let source = h.named(h.text);
    let returned = h.take(Region::whole(source), TEMP);
    let ty = h.text;
    let target = reserve(&mut h, ty);
    let debt = h.state.obligations()[0].target.position.clone();
    h.apply(assign(
        Region::whole(target),
        returned,
        AssignmentEffect::Produced,
    ))
    .unwrap();
    assert_eq!(h.state.obligations().len(), 1);
    assert_eq!(h.state.obligations()[0].target.position, debt);
    h.finalize(target).unwrap();
    h.access(source).unwrap();
}

#[test]
fn permanent_assignment_of_an_owned_aggregate_preserves_its_component_loans() {
    let mut h = Harness::new();
    let external = h.named(h.text);
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let loan = h.take(Region::whole(external), TEMP);
    let own = h.named(h.text);
    let aggregate = h.label();
    h.apply(Operation::Compose {
        destination: aggregate,
        ty: h.pair,
        components: BTreeMap::from([
            (Component::Index(0), Region::whole(loan)),
            (Component::Index(1), Region::whole(own)),
        ]),
    })
    .unwrap();
    let ty = h.pair;
    let target = reserve(&mut h, ty);
    h.apply(assign(
        Region::whole(target),
        aggregate,
        AssignmentEffect::Definitive,
    ))
    .unwrap();
    assert_eq!(h.state.obligations().len(), 1);
    assert_eq!(
        h.state
            .lookup(target)
            .unwrap()
            .owners
            .unwrap()
            .stack
            .active()
            .unwrap()
            .tree()
            .possession(),
        &Possession::Definitive
    );
    Engine::new(&mut h.ids, &h.symbols, &h.types)
        .exit_scope(&mut h.state, &[])
        .unwrap();
    h.access(external).unwrap();
}

#[test]
fn restoring_an_outer_aggregate_rebases_loans_exposed_by_its_new_field() {
    let mut h = Harness::new();
    let aggregate = h.named(h.pair);
    let value = h.named(h.text);
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let aggregate_parameter = h.take(Region::whole(aggregate), TEMP);
    let value_parameter = h.take(Region::whole(value), TEMP);
    let returned = h.take(Region::whole(value_parameter), TEMP);
    h.apply(assign(
        Region::whole(aggregate_parameter).component(Component::Index(0)),
        returned,
        AssignmentEffect::Produced,
    ))
    .unwrap();
    Engine::new(&mut h.ids, &h.symbols, &h.types)
        .exit_scope(&mut h.state, &[])
        .unwrap();
    h.access(aggregate).unwrap();
    assert_eq!(h.state.obligations().len(), 1);
    assert_eq!(
        h.state.obligations()[0].target.position.owner,
        h.state
            .lookup(value)
            .unwrap()
            .owners
            .unwrap()
            .stack
            .active()
            .unwrap()
            .id()
    );
    h.finalize(aggregate).unwrap();
    h.access(value).unwrap();
}

#[test]
fn a_partially_constructed_value_is_not_an_empty_destination() {
    let mut h = Harness::new();
    let external = h.named(h.text);
    let replacement = h.named(h.pair);
    let ty = h.pair;
    let target = reserve(&mut h, ty);
    h.apply(assign(
        Region::whole(target).component(Component::Index(0)),
        external,
        AssignmentEffect::Temporary,
    ))
    .unwrap();
    assert_eq!(
        status(&mut h, &Region::whole(target)),
        PositionState::PartiallyInitialized
    );
    assert!(matches!(
        h.assert_rollback(assign(
            Region::whole(target),
            replacement,
            AssignmentEffect::Temporary
        )),
        ValidationError::DestinationState {
            state: PositionState::PartiallyInitialized,
            ..
        }
    ));
    h.apply(assign(
        Region::whole(target),
        replacement,
        AssignmentEffect::Definitive,
    ))
    .unwrap();
    h.access(external).unwrap();
    h.access(target).unwrap();
}

#[test]
fn nested_partial_construction_restores_initialized_grandchildren() {
    let mut h = Harness::new();
    let external = h.named(h.text);
    let ty = h.types.intern(Type::Tuple(vec![h.pair, h.text])).unwrap();
    let shape = ValueShape {
        ty,
        opaque: false,
        children: BTreeMap::from([
            (
                Component::Index(0),
                ValueShape {
                    ty: h.pair,
                    opaque: false,
                    children: BTreeMap::from([
                        (Component::Index(0), ValueShape::leaf(h.text)),
                        (Component::Index(1), ValueShape::leaf(h.text)),
                    ]),
                },
            ),
            (Component::Index(1), ValueShape::leaf(h.text)),
        ]),
    };
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let target = h.label();
    h.apply(Operation::Reserve {
        destination: target,
        shape,
    })
    .unwrap();
    h.apply(assign(
        Region::whole(target)
            .component(Component::Index(0))
            .component(Component::Index(0)),
        external,
        AssignmentEffect::Temporary,
    ))
    .unwrap();
    let effect = Engine::new(&mut h.ids, &h.symbols, &h.types)
        .exit_scope(&mut h.state, &[])
        .unwrap();
    h.access(external).unwrap();
    assert_eq!(
        effect
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Release)
            .count(),
        2
    );
    assert!(!effect.actions.iter().any(|a| a.kind == ActionKind::Clean));
}

#[test]
fn a_named_acquisition_cannot_be_disguised_as_a_produced_result() {
    let mut h = Harness::new();
    let source = h.named(h.text);
    let ty = h.text;
    let borrowed = reserve(&mut h, ty);
    let target = reserve(&mut h, ty);
    h.apply(assign(
        Region::whole(borrowed),
        source,
        AssignmentEffect::Temporary,
    ))
    .unwrap();
    assert!(matches!(
        h.assert_rollback(assign(
            Region::whole(target),
            borrowed,
            AssignmentEffect::Produced
        )),
        ValidationError::NotProducedValue(_)
    ));
}
