use super::*;
use crate::{
    ast::{BuiltinTypeKind, NodeId},
    types::{ParameterContract, Type, TypeId, TypeTable},
};
use std::collections::BTreeMap;
#[path = "assignment_tests.rs"]
mod assignment_tests;
#[path = "binding_tests.rs"]
mod binding_tests;
#[path = "boundary_tests.rs"]
mod boundary_tests;
#[path = "callable_tests.rs"]
mod callable_tests;
#[path = "cancellation_tests.rs"]
mod cancellation_tests;
#[path = "changes_tests.rs"]
mod changes_tests;
#[path = "declared_returns_tests.rs"]
mod declared_returns_tests;
#[path = "ending_instruction_tests.rs"]
mod ending_instruction_tests;
#[path = "evaluated_tests.rs"]
mod evaluated_tests;
#[path = "exit_index_tests.rs"]
mod exit_index_tests;
#[path = "finalization_tests.rs"]
mod finalization_tests;
#[path = "../evolving_flow_tests.rs"]
mod flow_tests;
#[path = "instruction_cursor_tests.rs"]
mod instruction_cursor_tests;
#[path = "instructions_tests.rs"]
mod instructions_tests;
#[path = "operands_tests.rs"]
mod operands_tests;
#[path = "operation_tests.rs"]
mod operation_tests;
#[path = "membership_tests.rs"]
mod membership_tests;
#[path = "publication_tests.rs"]
mod publication_tests;
#[path = "sequence_tests.rs"]
mod sequence_tests;
#[path = "settlement_tests.rs"]
mod settlement_tests;
#[path = "unpack_tests.rs"]
mod unpack_tests;
#[path = "values_tests.rs"]
mod values_tests;

const ACQUIRE: ParameterContract = ParameterContract {
    retain: false,
    read: false,
    send: false,
};

struct Fixture {
    symbols: SymbolTable,
    types: TypeTable,
    ids: OwnershipIdentities,
    state: EvolvingScopeState,
    scalar: TypeId,
    tuple: TypeId,
}
impl Fixture {
    fn new() -> Self {
        let symbols = SymbolTable::new();
        let mut types = TypeTable::new();
        let scalar = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let tuple = types.intern(Type::Tuple(vec![scalar, scalar])).unwrap();
        let state = EvolvingScopeState::new(&symbols);
        Self {
            symbols,
            types,
            ids: OwnershipIdentities::new(),
            state,
            scalar,
            tuple,
        }
    }
    fn label(&mut self, n: usize) -> LabelId {
        self.ids.fresh_label(LabelOrigin::Temporary(NodeId::new(n)))
    }
    fn birth(&mut self, label: LabelId, shape: &ValueShape) -> OwnershipPosition {
        let made = self.operation(&Operation::Create {
            destination: label,
            shape: shape.clone(),
        });
        made.value
            .guarded_values(&mut self.state.guards, self.state.reachable)
            .unwrap()[0]
            .1
            .as_ref()
            .unwrap()
            .clone()
    }
    fn acquire(
        &mut self,
        source: Region,
        destination: LabelId,
        contract: ParameterContract,
    ) -> EvolvingTransition {
        self.operation(&Operation::Transfer {
            source,
            destination,
            contract,
        })
    }
    fn restore(&mut self, source: Region) -> EvolvingTransition {
        self.operation(&Operation::Restore { source })
    }
    fn operation(&mut self, operation: &Operation) -> EvolvingTransition {
        let mut engine = Engine::new(&mut self.ids, &self.symbols, &self.types);
        let mut cursor = engine
            .begin_operation_evolving(&mut self.state, operation)
            .unwrap();
        let mut actions = vec![];
        loop {
            match cursor
                .next(&mut engine, &mut self.state, &EffectTable::default())
                .unwrap()
            {
                OperationEvent::Effect(FinalizationEvent::Action(action)) => actions.push(action),
                OperationEvent::Done { value, .. } => return EvolvingTransition { value, actions },
                event => panic!("a callback must be executed: {event:?}"),
            }
        }
    }
    fn predecessor(
        &mut self,
        p: &OwnershipPosition,
    ) -> ConditionalFact<ConditionalTop<OwnershipPosition>> {
        let mut result = ConditionalFact::known(ConditionalTop::Empty);
        let regions = self.state.structural(p, StructuralField::Region);
        for (under, region) in regions
            .guarded_values(&mut self.state.guards, self.state.reachable)
            .unwrap()
        {
            let StructuralValue::Region(Some(region)) = region else {
                panic!("missing region on the selected guard")
            };
            let root = self.state.stack(region).unwrap();
            let predecessor = self
                .state
                .stacks
                .predecessor(&mut self.state.guards, root, p, under)
                .unwrap();
            result =
                ConditionalFact::select(&self.state.guards, under, &predecessor, &result).unwrap();
        }
        result
    }
    fn available(&mut self, p: &OwnershipPosition) -> GuardId {
        self.state.position_available_when(p, &self.ids).unwrap()
    }
}
fn position(value: &EvolvingTransition) -> OwnershipPosition {
    value.value.as_known().unwrap().as_ref().unwrap().clone()
}

#[test]
fn definitive_transfer_then_temporary_acquisition_restores_only_the_current_owner() {
    let mut f = Fixture::new();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    let first = f.birth(a, &ValueShape::leaf(f.scalar));
    let retained = position(&f.acquire(
        Region::whole(a),
        b,
        ParameterContract {
            retain: true,
            ..ACQUIRE
        },
    ));
    let loan = position(&f.acquire(
        Region::whole(b),
        c,
        ParameterContract {
            retain: false,
            read: false,
            send: false,
        },
    ));
    assert_eq!(
        f.predecessor(&loan).as_known(),
        Some(&ConditionalTop::Owner(retained.clone()))
    );
    let restored = f.restore(Region::whole(c));
    assert_eq!(
        restored.actions[0].related.as_known(),
        Some(&Some(retained.clone()))
    );
    assert_eq!(f.available(&retained), f.state.guards.truth());
    assert_eq!(f.available(&first), f.state.guards.falsehood());
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(matches!(
        engine.restore_evolving(&mut f.state, &Region::whole(b)),
        Err(ValidationError::NoRestitution(_))
    ));
    assert_eq!(f.available(&retained), f.state.guards.truth());
    assert!(matches!(
        f.state.binding(a).unwrap().as_known(),
        Some(EncounteredBinding::Consumed)
    ));
}

#[test]
fn moving_a_read_loan_keeps_its_original_predecessor_and_restitution_releases_read() {
    let mut f = Fixture::new();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    f.acquire(
        Region::whole(a),
        b,
        ParameterContract {
            read: true,
            ..ACQUIRE
        },
    );
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let moved = position(
        &engine
            .move_evolving(&mut f.state, &Region::whole(b), c)
            .unwrap(),
    );
    assert_eq!(
        f.predecessor(&moved).as_known(),
        Some(&ConditionalTop::Owner(original.clone()))
    );
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(matches!(
        engine.resolve_evolving(&mut f.state, &Region::whole(c), true),
        Err(ValidationError::ReadOnly(_))
    ));
    f.restore(Region::whole(c));
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .resolve_evolving(&mut f.state, &Region::whole(a), true)
        .unwrap();
}

#[test]
fn whole_acquisition_renames_children_without_creating_child_restitution_debts() {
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
    let original = f.birth(a, &shape);
    let loan = position(&f.acquire(
        Region::whole(a),
        b,
        ParameterContract {
            retain: false,
            read: false,
            send: false,
        },
    ));
    for i in 0..2 {
        let mut child = loan.clone();
        child.path.push(Component::Index(i));
        assert_eq!(
            f.predecessor(&child).as_known(),
            Some(&ConditionalTop::Empty)
        );
    }
    assert_eq!(
        f.predecessor(&loan).as_known(),
        Some(&ConditionalTop::Owner(original.clone()))
    );
    f.restore(Region::whole(b));
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn composed_child_preserves_its_external_debt_across_whole_transfers() {
    let mut f = Fixture::new();
    let [a, b, c, d, e] = [f.label(0), f.label(1), f.label(2), f.label(3), f.label(4)];
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    f.acquire(
        Region::whole(a),
        b,
        ParameterContract {
            retain: false,
            read: false,
            send: false,
        },
    );
    f.birth(c, &ValueShape::leaf(f.scalar));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let aggregate = position(
        &engine
            .compose_evolving(
                &mut f.state,
                d,
                f.tuple,
                &BTreeMap::from([
                    (Component::Index(0), Region::whole(b)),
                    (Component::Index(1), Region::whole(c)),
                ]),
            )
            .unwrap(),
    );
    let loan = position(&f.acquire(
        Region::whole(d),
        e,
        ParameterContract {
            retain: false,
            read: false,
            send: false,
        },
    ));
    let mut field = loan.clone();
    field.path.push(Component::Index(0));
    assert_eq!(
        f.predecessor(&field).as_known(),
        Some(&ConditionalTop::Owner(original.clone()))
    );
    f.restore(Region::whole(e));
    let mut field = aggregate.clone();
    field.path.push(Component::Index(0));
    assert_eq!(
        f.predecessor(&field).as_known(),
        Some(&ConditionalTop::Owner(original.clone()))
    );
    f.restore(Region::whole(d).component(Component::Index(0)));
    assert_eq!(f.available(&original), f.state.guards.truth());
    assert_eq!(f.available(&aggregate), f.state.guards.falsehood());
}

#[test]
fn rejected_retention_rolls_back_ids_bindings_facts_and_stack_roots() {
    let mut f = Fixture::new();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    f.birth(a, &ValueShape::leaf(f.scalar));
    let loan = position(&f.acquire(
        Region::whole(a),
        b,
        ParameterContract {
            retain: false,
            read: false,
            send: false,
        },
    ));
    let before = format!("{:?}", f.ids);
    let predecessor = f.predecessor(&loan);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(matches!(
        engine.transfer_evolving(
            &mut f.state,
            &Region::whole(b),
            c,
            ParameterContract {
                retain: true,
                ..ParameterContract {
                    retain: false,
                    read: false,
                    send: false
                }
            }
        ),
        Err(ValidationError::ExistingObligation(_))
    ));
    assert_eq!(format!("{:?}", f.ids), before);
    assert_eq!(f.predecessor(&loan), predecessor);
    assert!(f.state.binding(c).is_none());
    assert_eq!(f.available(&loan), f.state.guards.truth());
}

#[test]
fn independent_acquisitions_and_restitutions_edit_one_ledger_without_product_states() {
    let mut f = Fixture::new();
    let mut operands = vec![];
    for i in 0..24 {
        let a = f.label(i * 2);
        let b = f.label(i * 2 + 1);
        let p = f.birth(a, &ValueShape::leaf(f.scalar));
        let guard = f.state.guards.new_predicate();
        operands.push((a, b, p, guard));
    }
    for (a, b, _, guard) in &operands {
        f.state.set_reachable(*guard).unwrap();
        f.acquire(Region::whole(*a), *b, ACQUIRE);
    }
    assert_eq!(f.state.encountered_here(), 48);
    assert!(
        f.state.stacks.node_count() < 24 * 8,
        "owner graph must not enumerate 2^24 combinations"
    );
    for (_, b, original, guard) in &operands {
        assert_eq!(f.available(original), f.state.guards.not(*guard).unwrap());
        f.state.set_reachable(*guard).unwrap();
        let restored = f.restore(Region::whole(*b));
        let related = restored.actions[0]
            .related
            .guarded_values(&mut f.state.guards, *guard)
            .unwrap();
        assert_eq!(related, vec![(*guard, &Some(original.clone()))]);
        assert_eq!(f.available(original), f.state.guards.truth());
    }
}

#[test]
fn external_input_restitution_remains_an_explicit_contract_endpoint() {
    let mut f = Fixture::new();
    let a = f.label(0);
    let p = f.birth(a, &ValueShape::leaf(f.scalar));
    let input = InputRegion {
        parameter: 3,
        path: vec![Component::Index(1)],
    };
    let tail = f.state.stacks.input(input.clone());
    let root = f
        .state
        .stacks
        .push(&mut f.state.guards, tail, p.clone())
        .unwrap();
    let region = StackRegion::whole(p.address);
    f.state.update_stack(region.clone(), root).unwrap();
    let restored = f.restore(Region::whole(a));
    assert_eq!(
        restored.actions[0].external.as_known(),
        Some(&Some(input.clone()))
    );
    assert_eq!(restored.actions[0].related.as_known(), Some(&None));
    let root = f.state.stack(&region).unwrap();
    assert_eq!(
        f.state
            .stacks
            .top(&mut f.state.guards, root)
            .unwrap()
            .as_known(),
        Some(&ConditionalTop::Input(input))
    );
    assert!(matches!(
        f.state.binding(a).unwrap().as_known(),
        Some(EncounteredBinding::Ended)
    ));
}

#[test]
fn scalar_copy_and_write_keep_independent_storage_and_no_restitution_link() {
    let mut f = Fixture::new();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    let copied = {
        let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
        engine
            .copy_evolving(&mut f.state, &Region::whole(a), b)
            .unwrap()
    };
    let duplicate = position(&copied);
    assert_ne!(original.address, duplicate.address);
    assert_eq!(
        f.predecessor(&duplicate).as_known(),
        Some(&ConditionalTop::Empty)
    );
    assert_eq!(
        copied.actions[1].copied_from.as_known(),
        Some(&Some(original.address))
    );
    let loan = position(&f.acquire(Region::whole(a), c, ACQUIRE));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let write = engine
        .write_evolving(&mut f.state, &Region::whole(c), &Region::whole(b))
        .unwrap();
    assert_eq!(
        write.actions[1].region.as_known(),
        Some(&Some(original.address))
    );
    assert_eq!(
        write.actions[1].copied_from.as_known(),
        Some(&Some(duplicate.address))
    );
    assert!(matches!(
        engine.write_evolving(&mut f.state, &Region::whole(b), &Region::whole(b)),
        Err(ValidationError::SelfAssignment)
    ));
    assert_eq!(
        f.predecessor(&loan).as_known(),
        Some(&ConditionalTop::Owner(original))
    );
}

#[test]
fn aggregate_copy_is_rejected_without_allocating_or_masking_any_position() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let original = f.birth(a, &ValueShape::leaf(f.tuple));
    let before = format!("{:?}", f.ids);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert_eq!(
        engine.copy_evolving(&mut f.state, &Region::whole(a), b),
        Err(ValidationError::NotScalar(f.tuple))
    );
    assert_eq!(format!("{:?}", f.ids), before);
    assert_eq!(f.available(&original), f.state.guards.truth());
    assert!(f.state.binding(b).is_none());
}

#[test]
fn initialization_of_a_sequence_field_occurs_inside_the_reserved_owner_phase() {
    let mut f = Fixture::new();
    let sequence = f.types.intern(Type::Sequence(f.scalar)).unwrap();
    let ty = f
        .types
        .intern(Type::Tuple(vec![sequence, sequence]))
        .unwrap();
    let a = f.label(0);
    let shape = ValueShape {
        ty,
        children: BTreeMap::from([
            (Component::Index(0), ValueShape::leaf(sequence)),
            (Component::Index(1), ValueShape::leaf(sequence)),
        ]),
        opaque: false,
    };
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let p = position(
        &engine
            .create_evolving(&mut f.state, a, &shape, true)
            .unwrap(),
    );
    let started = engine
        .begin_initialization_evolving(&mut f.state, &Region::whole(a))
        .unwrap();
    assert_eq!(
        started.actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![
            ActionKind::BeginInitialization,
            ActionKind::InitializeSequence,
            ActionKind::InitializeSequence
        ]
    );
    assert!(matches!(
        engine.resolve_evolving(&mut f.state, &Region::whole(a), false),
        Err(ValidationError::InitializationInProgress(_))
    ));
    assert!(matches!(
        engine.begin_initialization_evolving(&mut f.state, &Region::whole(a)),
        Err(ValidationError::DestinationState { .. })
    ));
    engine
        .complete_initialization_evolving(&mut f.state, &Region::whole(a))
        .unwrap();
    for i in 0..2 {
        let mut child = p.clone();
        child.path.push(Component::Index(i));
        assert_eq!(
            f.state
                .structural(&child, StructuralField::InitializedElements)
                .as_known(),
            Some(&StructuralValue::Count(Some(0)))
        );
        assert_eq!(
            f.state
                .position(&child)
                .unwrap()
                .bounds
                .as_known()
                .unwrap()
                .bounds
                .end,
            Some(0)
        );
    }
    assert_eq!(f.available(&p), f.state.guards.truth());
}

#[test]
fn failed_completion_keeps_the_reserved_scalar_uninitialized_and_unreadable() {
    let mut f = Fixture::new();
    let a = f.label(0);
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let p = position(
        &engine
            .create_evolving(&mut f.state, a, &ValueShape::leaf(f.scalar), true)
            .unwrap(),
    );
    engine
        .begin_initialization_evolving(&mut f.state, &Region::whole(a))
        .unwrap();
    assert!(matches!(
        engine.complete_initialization_evolving(&mut f.state, &Region::whole(a)),
        Err(ValidationError::Unavailable(_))
    ));
    assert_eq!(
        f.state.position(&p).unwrap().initialization.as_known(),
        Some(&Initialization::Uninitialized)
    );
    assert_eq!(
        f.state.position(&p).unwrap().initializing,
        f.state.guards.truth()
    );
    assert!(matches!(
        engine.resolve_evolving(&mut f.state, &Region::whole(a), false),
        Err(ValidationError::InitializationInProgress(_))
    ));
}

#[test]
fn disjoint_intervals_acquire_separately_and_overlaps_are_atomic_failures() {
    let mut f = Fixture::new();
    let byte = f.types.intern(Type::Builtin(BuiltinTypeKind::U8)).unwrap();
    let sequence = f.types.intern(Type::Sequence(byte)).unwrap();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    let original = f.birth(a, &ValueShape::leaf(sequence));
    let first = f.ids.fresh_selection(NodeId::new(0));
    let second = f.ids.fresh_selection(NodeId::new(1));
    let overlap = f.ids.fresh_selection(NodeId::new(2));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .bind_bounds_evolving(
            &mut f.state,
            &Region::whole(a),
            ByteRange::new(0, 32).unwrap(),
            ByteRange::new(0, 16).unwrap(),
        )
        .unwrap();
    let low = ByteRange::new(0, 4).unwrap();
    engine
        .interval_evolving(&mut f.state, &Region::whole(a), low, first)
        .unwrap();
    engine
        .transfer_evolving(
            &mut f.state,
            &Region::whole(a).component(Component::Interval(low, first)),
            b,
            ACQUIRE,
        )
        .unwrap();
    let high = ByteRange::new(4, 8).unwrap();
    engine
        .interval_evolving(&mut f.state, &Region::whole(a), high, second)
        .unwrap();
    engine
        .transfer_evolving(
            &mut f.state,
            &Region::whole(a).component(Component::Interval(high, second)),
            c,
            ACQUIRE,
        )
        .unwrap();
    let before = format!("{:?}", engine.ids);
    assert_eq!(
        engine.interval_evolving(
            &mut f.state,
            &Region::whole(a),
            ByteRange::new(3, 5).unwrap(),
            overlap
        ),
        Err(ValidationError::OverlappingRegions)
    );
    assert_eq!(format!("{:?}", engine.ids), before);
    assert_eq!(f.available(&original), f.state.guards.falsehood());
    f.restore(Region::whole(b));
    assert_eq!(f.available(&original), f.state.guards.falsehood());
    f.restore(Region::whole(c));
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn whole_move_retargets_a_live_empty_acquisitions_predecessor_without_reviving_source() {
    let mut f = Fixture::new();
    let byte = f.types.intern(Type::Builtin(BuiltinTypeKind::U8)).unwrap();
    let sequence = f.types.intern(Type::Sequence(byte)).unwrap();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    let original = f.birth(a, &ValueShape::leaf(sequence));
    let selection = f.ids.fresh_selection(NodeId::new(0));
    let interval = ByteRange::new(4, 4).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .bind_bounds_evolving(
            &mut f.state,
            &Region::whole(a),
            ByteRange::new(0, 16).unwrap(),
            ByteRange::new(0, 8).unwrap(),
        )
        .unwrap();
    engine
        .interval_evolving(&mut f.state, &Region::whole(a), interval, selection)
        .unwrap();
    let empty = position(
        &engine
            .transfer_evolving(
                &mut f.state,
                &Region::whole(a).component(Component::Interval(interval, selection)),
                b,
                ACQUIRE,
            )
            .unwrap(),
    );
    assert_eq!(f.available(&original), f.state.guards.truth());
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let moved = position(
        &engine
            .move_evolving(&mut f.state, &Region::whole(a), c)
            .unwrap(),
    );
    let mut target = moved.clone();
    target.path.push(Component::Interval(interval, selection));
    assert_eq!(
        f.predecessor(&empty).as_known(),
        Some(&ConditionalTop::Owner(target.clone()))
    );
    let restored = f.restore(Region::whole(b));
    assert_eq!(restored.actions[0].related.as_known(), Some(&Some(target)));
    assert_eq!(f.available(&moved), f.state.guards.truth());
    assert_eq!(f.available(&original), f.state.guards.falsehood());
}

#[test]
fn a_derived_interval_cannot_recover_capacity_by_rebinding_or_updating_bounds() {
    let mut f = Fixture::new();
    let sequence = f.types.intern(Type::Sequence(f.scalar)).unwrap();
    let a = f.label(0);
    f.birth(a, &ValueShape::leaf(sequence));
    let selection = f.ids.fresh_selection(NodeId::new(0));
    let interval = ByteRange::new(2, 6).unwrap();
    let source = Region::whole(a).component(Component::Interval(interval, selection));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .bind_bounds_evolving(
            &mut f.state,
            &Region::whole(a),
            ByteRange::new(0, 16).unwrap(),
            ByteRange::new(0, 8).unwrap(),
        )
        .unwrap();
    let p = position(
        &engine
            .interval_evolving(&mut f.state, &Region::whole(a), interval, selection)
            .unwrap(),
    );
    assert_eq!(
        engine.update_bounds_evolving(&mut f.state, &source, ByteRange::new(0, 8).unwrap()),
        Err(ValidationError::Bounds(BoundsError::OutOfBounds))
    );
    assert_eq!(
        engine.bind_bounds_evolving(
            &mut f.state,
            &source,
            ByteRange::new(0, 16).unwrap(),
            ByteRange::new(0, 8).unwrap()
        ),
        Err(ValidationError::Bounds(BoundsError::OutOfBounds))
    );
    assert_eq!(
        f.state
            .position(&p)
            .unwrap()
            .bounds
            .as_known()
            .unwrap()
            .bounds
            .known(),
        Some(interval)
    );
}

#[test]
fn partial_scope_settlement_ends_creator_validity_only_on_the_settled_guard() {
    let mut f = Fixture::new();
    let scope = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    f.state
        .enter_scope(
            &f.symbols,
            scope,
            InstructionCursor {
                block: BlockId(1),
                instruction: 3,
            },
        )
        .unwrap();
    let a = f.label(0);
    let p = f.birth(a, &ValueShape::leaf(f.scalar));
    let g = f.state.guards.new_predicate();
    f.state.set_reachable(g).unwrap();
    // Export bypasses only the container's local-live bookkeeping. The shared
    // primitive must still reject use of its ended creator activation on g.
    let none = f.state.guards.falsehood();
    f.state.settle_child(&[a].into(), none, g).unwrap();
    let not_g = f.state.guards.not(g).unwrap();
    assert_eq!(f.state.owner_live_when(p.owner).unwrap(), not_g);
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .resolve_evolving(&mut f.state, &Region::whole(a), false)
        .unwrap();
    f.state.set_reachable(g).unwrap();
    assert_eq!(
        engine.resolve_evolving(&mut f.state, &Region::whole(a), false),
        Err(ValidationError::DanglingTarget(p))
    );
}

#[test]
fn a_read_acquisition_prunes_only_new_free_projections_on_restitution() {
    let mut f = Fixture::new();
    let sequence = f.types.intern(Type::Sequence(f.scalar)).unwrap();
    let [a, b] = [f.label(0), f.label(1)];
    let original = f.birth(a, &ValueShape::leaf(sequence));
    let loan = position(&f.acquire(
        Region::whole(a),
        b,
        ParameterContract {
            read: true,
            ..ACQUIRE
        },
    ));
    let selection = f.ids.fresh_selection(NodeId::new(0));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let projected = position(
        &engine
            .select_evolving(
                &mut f.state,
                &Region::whole(b),
                selection,
                &ValueShape::leaf(f.scalar),
            )
            .unwrap(),
    );
    engine
        .restore_evolving(&mut f.state, &Region::whole(b))
        .unwrap();
    assert_eq!(
        f.state
            .structural(
                &original,
                StructuralField::Child(Component::Selected(selection))
            )
            .as_known(),
        Some(&StructuralValue::Flag(false))
    );
    assert_eq!(
        f.state
            .structural(
                &loan,
                StructuralField::Child(Component::Selected(selection))
            )
            .as_known(),
        Some(&StructuralValue::Flag(false))
    );
    assert_eq!(
        f.state
            .position(&projected)
            .unwrap()
            .initialization
            .as_known(),
        Some(&Initialization::Ended)
    );
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn read_restitution_preserves_an_empty_descendant_until_its_own_loan_ends() {
    let mut f = Fixture::new();
    let sequence = f.types.intern(Type::Sequence(f.scalar)).unwrap();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    let original = f.birth(a, &ValueShape::leaf(sequence));
    f.acquire(
        Region::whole(a),
        b,
        ParameterContract {
            read: true,
            ..ACQUIRE
        },
    );
    let selection = f.ids.fresh_selection(NodeId::new(0));
    let interval = ByteRange::new(0, 0).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .interval_evolving(&mut f.state, &Region::whole(b), interval, selection)
        .unwrap();
    let empty = position(
        &engine
            .transfer_evolving(
                &mut f.state,
                &Region::whole(b).component(Component::Interval(interval, selection)),
                c,
                ACQUIRE,
            )
            .unwrap(),
    );
    engine
        .restore_evolving(&mut f.state, &Region::whole(b))
        .unwrap();
    let mut target = original.clone();
    target.path.push(Component::Interval(interval, selection));
    assert_eq!(
        f.predecessor(&empty).as_known(),
        Some(&ConditionalTop::Owner(target))
    );
    assert_eq!(
        f.state
            .structural(
                &original,
                StructuralField::Child(Component::Interval(interval, selection))
            )
            .as_known(),
        Some(&StructuralValue::Flag(true))
    );
    f.restore(Region::whole(c));
    assert_eq!(
        f.state
            .structural(
                &original,
                StructuralField::Child(Component::Interval(interval, selection))
            )
            .as_known(),
        Some(&StructuralValue::Flag(false))
    );
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn temporary_origin_traverses_masked_anonymous_holders_but_rejects_fresh_results() {
    let mut f = Fixture::new();
    let symbol = f
        .symbols
        .declare(
            f.symbols.root_scope(),
            "origin",
            crate::symbol::SymbolKind::Variable,
            NodeId::new(0),
        )
        .unwrap();
    let a = f.ids.fresh_label(LabelOrigin::Binding(symbol));
    let [b, c, d] = [f.label(1), f.label(2), f.label(3)];
    f.birth(a, &ValueShape::leaf(f.scalar));
    f.acquire(Region::whole(a), b, ACQUIRE);
    f.acquire(Region::whole(b), c, ACQUIRE);
    f.birth(d, &ValueShape::leaf(f.scalar));
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .check_temporary_source_evolving(&mut f.state, &Region::whole(c))
        .unwrap();
    assert_eq!(
        engine.check_temporary_source_evolving(&mut f.state, &Region::whole(d)),
        Err(ValidationError::NoRestitutionOrigin(Region::whole(d)))
    );
}

#[test]
fn partial_acquisition_uses_the_same_field_debts_and_forbids_retention() {
    let mut f = Fixture::new();
    let root = f.symbols.root_scope();
    let symbol = f
        .symbols
        .declare(
            root,
            "Pair",
            crate::symbol::SymbolKind::Struct,
            NodeId::new(0),
        )
        .unwrap();
    let members = f.symbols.create_scope(root).unwrap();
    f.symbols.attach_member_scope(symbol, members);
    let left = f
        .symbols
        .declare(
            members,
            "left",
            crate::symbol::SymbolKind::Field,
            NodeId::new(1),
        )
        .unwrap();
    let right = f
        .symbols
        .declare(
            members,
            "right",
            crate::symbol::SymbolKind::Field,
            NodeId::new(2),
        )
        .unwrap();
    let base = f
        .types
        .intern(Type::Struct {
            symbol,
            arguments: vec![],
        })
        .unwrap();
    let partial = f
        .types
        .intern(Type::Partial {
            base,
            fields: vec![crate::types::PartialFieldPath { fields: vec![left] }],
        })
        .unwrap();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    let shape = ValueShape {
        ty: base,
        children: BTreeMap::from([
            (Component::Field(left), ValueShape::leaf(f.scalar)),
            (Component::Field(right), ValueShape::leaf(f.scalar)),
        ]),
        opaque: false,
    };
    let original = f.birth(a, &shape);
    let view = ValueShape {
        ty: partial,
        children: BTreeMap::from([(Component::Field(left), ValueShape::leaf(f.scalar))]),
        opaque: false,
    };
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let partial = position(
        &engine
            .acquire_view_evolving(&mut f.state, &Region::whole(a), b, &view, false)
            .unwrap(),
    );
    engine
        .resolve_evolving(
            &mut f.state,
            &Region::whole(a).component(Component::Field(right)),
            false,
        )
        .unwrap();
    assert!(matches!(
        engine.transfer_evolving(
            &mut f.state,
            &Region::whole(b),
            c,
            ParameterContract {
                retain: true,
                ..ACQUIRE
            }
        ),
        Err(ValidationError::PartialRetain(_))
    ));
    let mut child = partial.clone();
    child.path.push(Component::Field(left));
    let mut origin = original.clone();
    origin.path.push(Component::Field(left));
    assert_eq!(
        f.predecessor(&child).as_known(),
        Some(&ConditionalTop::Owner(origin))
    );
    f.restore(Region::whole(b).component(Component::Field(left)));
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn relocation_to_parent_preserves_storage_and_the_loan_after_child_settlement() {
    let mut f = Fixture::new();
    let a = f.label(0);
    let b = f.label(1);
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    let parent = f.state.activation();
    let child = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    f.state
        .enter_scope(
            &f.symbols,
            child,
            InstructionCursor {
                block: BlockId(1),
                instruction: 2,
            },
        )
        .unwrap();
    let acquired = position(&f.acquire(Region::whole(a), b, ACQUIRE));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let relocated = position(
        &engine
            .relocate_evolving(&mut f.state, &Region::whole(b), parent)
            .unwrap(),
    );
    assert_eq!(relocated.address, acquired.address);
    assert_eq!(f.state.owner_activation(relocated.owner), Some(parent));
    let always = f.state.guards.truth();
    f.state.finish_child(&[b].into(), always).unwrap();
    assert_eq!(f.state.suspended_parents(), 0);
    assert_eq!(f.state.owner_live_when(relocated.owner).unwrap(), always);
    assert_eq!(
        f.predecessor(&relocated).as_known(),
        Some(&ConditionalTop::Owner(original.clone()))
    );
    f.restore(Region::whole(b));
    assert_eq!(f.available(&original), always);
}

#[test]
fn scalar_index_reads_reuse_the_same_projection_without_masking_the_sequence() {
    let mut f = Fixture::new();
    let byte = f.types.intern(Type::Builtin(BuiltinTypeKind::U8)).unwrap();
    let sequence = f.types.intern(Type::Sequence(byte)).unwrap();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    let original = f.birth(a, &ValueShape::leaf(sequence));
    let [first, second] = [
        f.ids.fresh_selection(NodeId::new(0)),
        f.ids.fresh_selection(NodeId::new(1)),
    ];
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .bind_bounds_evolving(
            &mut f.state,
            &Region::whole(a),
            ByteRange::new(0, 16).unwrap(),
            ByteRange::new(0, 8).unwrap(),
        )
        .unwrap();
    let selected = position(
        &engine
            .select_element_evolving(
                &mut f.state,
                &Region::whole(a),
                Some(2),
                first,
                &ValueShape::leaf(byte),
            )
            .unwrap(),
    );
    let same = position(
        &engine
            .select_element_evolving(
                &mut f.state,
                &Region::whole(a),
                Some(2),
                second,
                &ValueShape::leaf(byte),
            )
            .unwrap(),
    );
    assert_eq!(same, selected);
    let source = Region {
        label: a,
        path: selected.path.clone(),
    };
    let copied = engine.copy_evolving(&mut f.state, &source, b).unwrap();
    assert_ne!(position(&copied).address, selected.address);
    engine
        .transfer_evolving(&mut f.state, &source, c, ACQUIRE)
        .unwrap();
    assert_eq!(f.available(&original), f.state.guards.falsehood());
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let third = engine.ids.fresh_selection(NodeId::new(2));
    assert!(matches!(
        engine.select_element_evolving(
            &mut f.state,
            &Region::whole(a),
            Some(2),
            third,
            &ValueShape::leaf(byte)
        ),
        Err(ValidationError::OverlappingRegions)
    ));
    f.restore(Region::whole(c));
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn unknown_interval_preserves_storage_origin_without_inventing_numeric_authority() {
    let mut f = Fixture::new();
    let sequence = f.types.intern(Type::Sequence(f.scalar)).unwrap();
    let a = f.label(0);
    let b = f.label(1);
    let original = f.birth(a, &ValueShape::leaf(sequence));
    let selection = f.ids.fresh_selection(NodeId::new(0));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .bind_bounds_evolving(
            &mut f.state,
            &Region::whole(a),
            ByteRange::new(0, 16).unwrap(),
            ByteRange::new(0, 8).unwrap(),
        )
        .unwrap();
    let p = position(
        &engine
            .dynamic_interval_evolving(&mut f.state, &Region::whole(a), selection)
            .unwrap(),
    );
    let bounds = *f.state.position(&p).unwrap().bounds.as_known().unwrap();
    assert_eq!(bounds.storage, original.address);
    assert!(bounds.derived);
    assert_eq!(bounds.bounds.end, None);
    assert_eq!(
        bounds.address_range.known(),
        Some(ByteRange::new(0, 16).unwrap())
    );
    let source = Region::whole(a).component(Component::Selected(selection));
    assert_eq!(
        engine.update_bounds_evolving(&mut f.state, &source, ByteRange::new(0, 8).unwrap()),
        Err(ValidationError::Bounds(BoundsError::OutOfBounds))
    );
    engine
        .transfer_evolving(&mut f.state, &source, b, ACQUIRE)
        .unwrap();
    assert_eq!(f.available(&original), f.state.guards.falsehood());
    f.restore(Region::whole(b));
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn completed_read_type_restricts_children_and_an_external_read_cannot_begin_initialization() {
    let mut f = Fixture::new();
    let root = f.symbols.root_scope();
    let symbol = f
        .symbols
        .declare(
            root,
            "ReadPair",
            crate::symbol::SymbolKind::Struct,
            NodeId::new(0),
        )
        .unwrap();
    let members = f.symbols.create_scope(root).unwrap();
    f.symbols.attach_member_scope(symbol, members);
    let field = f
        .symbols
        .declare(
            members,
            "data",
            crate::symbol::SymbolKind::Field,
            NodeId::new(1),
        )
        .unwrap();
    let ty = f
        .types
        .intern(Type::Struct {
            symbol,
            arguments: vec![],
        })
        .unwrap();
    f.types.declare_read(symbol, NodeId::new(0));
    let sequence = f.types.intern(Type::Sequence(f.scalar)).unwrap();
    let shape = ValueShape {
        ty,
        children: BTreeMap::from([(Component::Field(field), ValueShape::leaf(sequence))]),
        opaque: false,
    };
    let [a, b] = [f.label(0), f.label(1)];
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .create_evolving(&mut f.state, a, &shape, true)
        .unwrap();
    engine
        .begin_initialization_evolving(&mut f.state, &Region::whole(a))
        .unwrap();
    engine
        .complete_initialization_evolving(&mut f.state, &Region::whole(a))
        .unwrap();
    assert!(matches!(
        engine.access_evolving(
            &mut f.state,
            &Region::whole(a).component(Component::Field(field)),
            true
        ),
        Err(ValidationError::ReadOnly(_))
    ));
    let reserved = position(
        &engine
            .create_evolving(&mut f.state, b, &shape, true)
            .unwrap(),
    );
    let mut facts = f.state.position(&reserved).unwrap().clone();
    facts.read = f.state.guards.truth();
    f.state.update_position(reserved.clone(), facts).unwrap();
    assert!(matches!(
        engine.begin_initialization_evolving(&mut f.state, &Region::whole(b)),
        Err(ValidationError::ReadOnly(_))
    ));
    assert_eq!(
        f.state.position(&reserved).unwrap().initializing,
        f.state.guards.falsehood()
    );
}

#[test]
fn one_label_can_be_born_on_disjoint_guards_without_redeclaring_an_ended_binding() {
    let mut f = Fixture::new();
    let [a, b] = [f.label(0), f.label(1)];
    let g = f.state.guards.new_predicate();
    let not_g = f.state.guards.not(g).unwrap();
    f.state.set_reachable(g).unwrap();
    let left = f.birth(a, &ValueShape::leaf(f.scalar));
    f.state.set_reachable(not_g).unwrap();
    let right = f.birth(a, &ValueShape::leaf(f.scalar));
    assert_ne!(left.address, right.address);
    let always = f.state.guards.truth();
    f.state.set_reachable(always).unwrap();
    let acquired = f.acquire(Region::whole(a), b, ACQUIRE);
    assert_eq!(
        acquired
            .value
            .guarded_values(&mut f.state.guards, always)
            .unwrap()
            .len(),
        2
    );
    let related = acquired.actions[0].related.clone();
    assert_eq!(
        related
            .predicate(&mut f.state.guards, |p| p.as_ref() == Some(&left))
            .unwrap(),
        g
    );
    assert_eq!(
        related
            .predicate(&mut f.state.guards, |p| p.as_ref() == Some(&right))
            .unwrap(),
        not_g
    );
    let restored = f.restore(Region::whole(b));
    assert_eq!(restored.actions[0].related, related);
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    engine
        .resolve_evolving(&mut f.state, &Region::whole(a), false)
        .unwrap();
    f.state.set_reachable(g).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert_eq!(
        engine.create_evolving(&mut f.state, b, &ValueShape::leaf(f.scalar), false),
        Err(ValidationError::State(StateError::LabelAlreadyBound(b)))
    );
}

#[test]
fn cached_child_facts_do_not_make_a_consumed_owner_a_restitution_origin() {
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
    let original = f.birth(a, &shape);
    let mut child = original.clone();
    child.path.push(Component::Index(0));
    assert_eq!(
        f.state.position_present_when(&child).unwrap(),
        f.state.guards.truth()
    );
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let moved = position(
        &engine
            .move_evolving(&mut f.state, &Region::whole(a), b)
            .unwrap(),
    );
    assert_eq!(
        f.state.position(&child).unwrap().initialization.as_known(),
        Some(&Initialization::Initialized)
    );
    assert_eq!(
        f.state.position_present_when(&child).unwrap(),
        f.state.guards.falsehood()
    );
    let mut actual = moved;
    actual.path.push(Component::Index(0));
    assert_eq!(
        f.state.position_present_when(&actual).unwrap(),
        f.state.guards.truth()
    );
}

#[test]
fn assignment_restitution_preserves_the_evaluated_projection_until_its_write() {
    let mut f = Fixture::new();
    let byte = f.types.intern(Type::Builtin(BuiltinTypeKind::U8)).unwrap();
    let sequence = f.types.intern(Type::Sequence(byte)).unwrap();
    let [a, b, c] = [f.label(0), f.label(1), f.label(2)];
    f.birth(a, &ValueShape::leaf(sequence));
    f.birth(c, &ValueShape::leaf(byte));
    let selection = f.ids.fresh_selection(NodeId::new(0));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let p = position(
        &engine
            .select_element_evolving(
                &mut f.state,
                &Region::whole(a),
                Some(2),
                selection,
                &ValueShape::leaf(byte),
            )
            .unwrap(),
    );
    let source = Region {
        label: a,
        path: p.path.clone(),
    };
    engine
        .transfer_evolving(&mut f.state, &source, b, ACQUIRE)
        .unwrap();
    let restored = engine
        .restore_evolving_for_assignment(&mut f.state, &Region::whole(b))
        .unwrap();
    assert_eq!(
        restored.actions[0].related.as_known(),
        Some(&Some(p.clone()))
    );
    let write = engine
        .write_evolving(&mut f.state, &source, &Region::whole(c))
        .unwrap();
    assert_eq!(write.actions[1].position.as_known(), Some(&Some(p)));
}

#[test]
fn scope_resumption_keeps_new_owners_of_inherited_bindings_without_an_export_exception() {
    let mut f = Fixture::new();
    let a = f.label(0);
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    let parent = f.state.activation();
    let child = f.symbols.create_scope(f.symbols.root_scope()).unwrap();
    f.state
        .enter_scope(
            &f.symbols,
            child,
            InstructionCursor {
                block: BlockId(0),
                instruction: 1,
            },
        )
        .unwrap();
    let g = f.state.guards.new_predicate();
    f.state.set_reachable(g).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let moved = engine
        .relocate_evolving(&mut f.state, &Region::whole(a), parent)
        .unwrap();
    let moved = moved.value.guarded_values(&mut f.state.guards, g).unwrap()[0]
        .1
        .as_ref()
        .unwrap()
        .clone();
    let always = f.state.guards.truth();
    f.state.set_reachable(always).unwrap();
    f.state.finish_child(&Default::default(), always).unwrap();
    let positions = engine
        .resolve_evolving(&mut f.state, &Region::whole(a), false)
        .unwrap();
    assert_eq!(
        positions
            .predicate(&mut f.state.guards, |p| p.as_ref() == Some(&moved))
            .unwrap(),
        g
    );
    let not_g = f.state.guards.not(g).unwrap();
    assert_eq!(
        positions
            .predicate(&mut f.state.guards, |p| p.as_ref() == Some(&original))
            .unwrap(),
        not_g
    );
    assert!(f.state.position(&moved).is_some());
}

#[test]
fn finishing_a_scalar_projection_preserves_its_predecessor_receipt_until_restitution() {
    let mut f = Fixture::new();
    let sequence = f.types.intern(Type::Sequence(f.scalar)).unwrap();
    let [a, b] = [f.label(0), f.label(1)];
    f.birth(a, &ValueShape::leaf(sequence));
    let selection = f.ids.fresh_selection(NodeId::new(0));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let original = position(
        &engine
            .select_element_evolving(
                &mut f.state,
                &Region::whole(a),
                Some(2),
                selection,
                &ValueShape::leaf(f.scalar),
            )
            .unwrap(),
    );
    let borrowed = position(
        &engine
            .transfer_evolving(&mut f.state, &Region::whole(a), b, ACQUIRE)
            .unwrap(),
    );
    let mut projected = borrowed;
    projected.path.push(Component::Selected(selection));
    engine
        .finish_scalar_projection_evolving(&mut f.state, &projected)
        .unwrap();
    assert_eq!(
        f.state.position_present_when(&projected).unwrap(),
        f.state.guards.truth()
    );
    engine
        .restore_evolving(&mut f.state, &Region::whole(b))
        .unwrap();
    engine
        .finish_scalar_projection_evolving(&mut f.state, &original)
        .unwrap();
    assert_eq!(
        f.state.position_present_when(&original).unwrap(),
        f.state.guards.falsehood()
    );
    engine
        .resolve_evolving(&mut f.state, &Region::whole(a), false)
        .unwrap();
}

#[test]
fn pruning_free_metadata_never_discards_a_live_empty_restitution_link() {
    let mut f = Fixture::new();
    let sequence = f.types.intern(Type::Sequence(f.scalar)).unwrap();
    let [a, b] = [f.label(0), f.label(1)];
    let original = f.birth(a, &ValueShape::leaf(sequence));
    let [first, second] = [
        f.ids.fresh_selection(NodeId::new(0)),
        f.ids.fresh_selection(NodeId::new(1)),
    ];
    let empty = ByteRange::new(0, 0).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let target = position(
        &engine
            .interval_evolving(&mut f.state, &Region::whole(a), empty, first)
            .unwrap(),
    );
    let loan = position(
        &engine
            .transfer_evolving(
                &mut f.state,
                &Region::whole(a).component(Component::Interval(empty, first)),
                b,
                ACQUIRE,
            )
            .unwrap(),
    );
    let free = position(
        &engine
            .interval_evolving(&mut f.state, &Region::whole(a), empty, second)
            .unwrap(),
    );
    engine.prune_selections_evolving(&mut f.state).unwrap();
    assert_eq!(
        f.state.position_present_when(&free).unwrap(),
        f.state.guards.falsehood()
    );
    assert_eq!(
        f.state.position_present_when(&target).unwrap(),
        f.state.guards.truth()
    );
    assert_eq!(
        f.predecessor(&loan).as_known(),
        Some(&ConditionalTop::Owner(target))
    );
    assert_eq!(f.available(&original), f.state.guards.truth());
    f.restore(Region::whole(b));
    assert_eq!(f.available(&original), f.state.guards.truth());
}

#[test]
fn an_uninstantiated_external_endpoint_cannot_erase_a_live_empty_child_loan() {
    let mut f = Fixture::new();
    let sequence = f.types.intern(Type::Sequence(f.scalar)).unwrap();
    let [a, b] = [f.label(0), f.label(1)];
    let root = f.birth(a, &ValueShape::leaf(sequence));
    let tail = f.state.stacks.input(InputRegion {
        parameter: 0,
        path: vec![],
    });
    let external = f
        .state
        .stacks
        .push(&mut f.state.guards, tail, root.clone())
        .unwrap();
    f.state
        .update_stack(StackRegion::whole(root.address), external)
        .unwrap();
    let selection = f.ids.fresh_selection(NodeId::new(0));
    let empty = ByteRange::new(0, 0).unwrap();
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let target = engine
        .interval_evolving(&mut f.state, &Region::whole(a), empty, selection)
        .unwrap();
    let target = position(&target);
    let loan = position(
        &engine
            .transfer_evolving(
                &mut f.state,
                &Region::whole(a).component(Component::Interval(empty, selection)),
                b,
                ACQUIRE,
            )
            .unwrap(),
    );
    assert!(matches!(
        engine.restore_evolving(&mut f.state, &Region::whole(a)),
        Err(ValidationError::InvalidLink(_))
    ));
    assert_eq!(
        f.predecessor(&loan).as_known(),
        Some(&ConditionalTop::Owner(target))
    );
    assert_eq!(f.available(&root), f.state.guards.truth());
    assert!(matches!(
        f.state.binding(a).unwrap().as_known(),
        Some(EncounteredBinding::Position { .. })
    ));
}

#[test]
fn external_whole_restitution_preserves_the_exact_inherited_child_endpoint() {
    let mut f = Fixture::new();
    let a = f.label(0);
    let root = f.birth(a, &ValueShape {
        ty: f.tuple,
        children: BTreeMap::from([
            (Component::Index(0), ValueShape::leaf(f.scalar)),
            (Component::Index(1), ValueShape::leaf(f.scalar)),
        ]), opaque: false,
    });
    for path in [vec![], vec![Component::Index(0)], vec![Component::Index(1)]] {
        let mut position = root.clone(); position.path = path.clone();
        let StructuralValue::Region(Some(region)) = f.state.structural(&position, StructuralField::Region).as_known().unwrap().clone() else { panic!() };
        let input = InputRegion { parameter: 0, path };
        let tail = f.state.stacks.input(input);
        let top = f.state.stacks.push(&mut f.state.guards, tail, position).unwrap();
        f.state.update_stack(region, top).unwrap();
    }
    Engine::new(&mut f.ids, &f.symbols, &f.types)
        .restore_evolving(&mut f.state, &Region::whole(a)).unwrap();
    for path in [vec![], vec![Component::Index(0)], vec![Component::Index(1)]] {
        let mut position = root.clone(); position.path = path.clone();
        let StructuralValue::Region(Some(region)) = f.state.structural(&position, StructuralField::Region).as_known().unwrap().clone() else { panic!() };
        let stack = f.state.stack(&region).unwrap();
        let top = f.state.stacks.top(&mut f.state.guards, stack).unwrap();
        assert_eq!(top.as_known(), Some(&ConditionalTop::Input(InputRegion { parameter: 0, path })));
    }
}

#[test]
fn partial_boundary_copy_retargets_the_holder_without_replaying_its_stale_shadow_children() {
    let mut f = Fixture::new();
    let text = f.types.intern(Type::Builtin(BuiltinTypeKind::Str)).unwrap();
    let inner = f.types.intern(Type::Tuple(vec![text, text])).unwrap();
    let outer = f.types.intern(Type::Tuple(vec![inner, f.scalar])).unwrap();
    let shape = ValueShape {
        ty: outer,
        children: BTreeMap::from([
            (
                Component::Index(0),
                ValueShape {
                    ty: inner,
                    children: BTreeMap::from([
                        (Component::Index(0), ValueShape::leaf(text)),
                        (Component::Index(1), ValueShape::leaf(text)),
                    ]),
                    opaque: false,
                },
            ),
            (Component::Index(1), ValueShape::leaf(f.scalar)),
        ]),
        opaque: false,
    };
    let [a, b, c, d] = [f.label(0), f.label(1), f.label(2), f.label(3)];
    let original = f.birth(a, &shape);
    let borrowed = position(&f.acquire(Region::whole(a), b, ACQUIRE));
    let holder = position(&f.acquire(Region::whole(b).component(Component::Index(0)), c, ACQUIRE));
    let fresh = f.birth(d, &ValueShape::leaf(text));
    let mut engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    let mut assignment = engine
        .begin_assignment_evolving(
            &mut f.state,
            &AssignmentTarget::Position(Region::whole(c).component(Component::Index(0))),
            &Region::whole(d),
            AssignmentEffect::Definitive,
        )
        .unwrap();
    loop {
        match assignment
            .next(&mut engine, &mut f.state, &EffectTable::default())
            .unwrap()
        {
            AssignmentEvent::Effect(FinalizationEvent::Action(_)) => {}
            AssignmentEvent::Done { .. } => break,
            event => panic!("unexpected callback {event:?}"),
        }
    }
    engine
        .copy_evolving_boundary_structure(&mut f.state, &borrowed, &original)
        .unwrap();
    let mut target = original.clone();
    target.path.push(Component::Index(0));
    assert_eq!(
        f.predecessor(&holder).as_known(),
        Some(&ConditionalTop::Owner(target))
    );
    let mut live = holder.clone();
    live.path.push(Component::Index(0));
    assert_eq!(
        f.state
            .structural(&live, StructuralField::Storage)
            .as_known(),
        Some(&StructuralValue::Storage(Some(fresh.address)))
    );
    assert_eq!(f.available(&live), f.state.guards.truth());
}

#[test]
fn one_receiving_binding_shares_its_owner_across_guards_without_losing_read_restrictions() {
    let mut f = Fixture::new();
    let [a, x] = [f.label(0), f.label(1)];
    let original = f.birth(a, &ValueShape::leaf(f.scalar));
    let g = f.state.guards.new_predicate();
    let other = f.state.guards.not(g).unwrap();
    let all = f.state.guards.truth();
    f.state.set_reachable(g).unwrap();
    let read = f.acquire(
        Region::whole(a),
        x,
        ParameterContract {
            read: true,
            ..ACQUIRE
        },
    );
    let first = read.value.guarded_values(&mut f.state.guards, g).unwrap()[0]
        .1
        .as_ref()
        .unwrap()
        .clone();
    f.state.set_reachable(other).unwrap();
    let mutable = f.acquire(Region::whole(a), x, ACQUIRE);
    let second = mutable
        .value
        .guarded_values(&mut f.state.guards, other)
        .unwrap()[0]
        .1
        .as_ref()
        .unwrap()
        .clone();
    assert_eq!(first, second);
    f.state.set_reachable(all).unwrap();
    assert_eq!(
        f.state
            .position_read_when(&first, &f.ids, &f.types)
            .unwrap(),
        g
    );
    assert_eq!(
        f.state.position_available_when(&original, &f.ids).unwrap(),
        f.state.guards.falsehood()
    );
    let engine = Engine::new(&mut f.ids, &f.symbols, &f.types);
    assert!(matches!(
        engine.access_evolving(&mut f.state, &Region::whole(x), true),
        Err(ValidationError::ReadOnly(_))
    ));
    f.restore(Region::whole(x));
    assert_eq!(
        f.state.position_available_when(&original, &f.ids).unwrap(),
        all
    );
    f.operation(&Operation::Access {
        source: Region::whole(a),
        write: true,
    });
}

#[test]
fn literal_projection_creation_records_its_scope_and_waits_for_exact_restitution() {
    let mut f = Fixture::new();
    let byte = f.types.intern(Type::Builtin(BuiltinTypeKind::U8)).unwrap();
    let sequence = f.types.intern(Type::Sequence(byte)).unwrap();
    let [a, b] = [f.label(0), f.label(1)];
    let original = f.birth(a, &ValueShape::leaf(sequence));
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
    let node = NodeId::new(9);
    let selection = f.ids.fresh_selection(node);
    let selected = position(
        &Engine::new(&mut f.ids, &f.symbols, &f.types)
            .interval_evolving(
                &mut f.state,
                &Region::whole(a),
                ByteRange { start: 0, end: 0 },
                selection,
            )
            .unwrap(),
    );
    let component = *selected.path.last().unwrap();
    assert_eq!(
        f.state.projection(node).unwrap().as_known(),
        Some(&Some(component))
    );
    f.acquire(
        Region {
            label: a,
            path: selected.path.clone(),
        },
        b,
        ACQUIRE,
    );
    Engine::new(&mut f.ids, &f.symbols, &f.types)
        .prune_ending_scope_projections_evolving(&mut f.state)
        .unwrap();
    assert_eq!(
        f.state
            .structural(&original, StructuralField::Child(component))
            .as_known(),
        Some(&StructuralValue::Flag(true))
    );
    f.restore(Region::whole(b));
    Engine::new(&mut f.ids, &f.symbols, &f.types)
        .prune_ending_scope_projections_evolving(&mut f.state)
        .unwrap();
    assert_eq!(
        f.state
            .structural(&original, StructuralField::Child(component))
            .as_known(),
        Some(&StructuralValue::Flag(false))
    );
}
