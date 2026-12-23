use super::*;

fn constant(h: &mut Harness) -> ConstantValue {
    let symbol = h
        .symbols
        .declare(
            h.symbols.root_scope(),
            "TEXT",
            crate::symbol::SymbolKind::Constant,
            NodeId::new(1),
        )
        .unwrap();
    ConstantValue {
        origin: ConstantOrigin::Symbol(symbol),
        ty: h.text,
    }
}

#[test]
fn immutable_reads_have_no_owner_address_or_restitution_effect() {
    let mut h = Harness::new();
    let constant = constant(&mut h);
    let before = h.state.clone();
    let ids = format!("{:?}", h.ids);
    for _ in 0..3 {
        let result = h
            .apply(Operation::AccessOperand {
                source: Operand::Constant(constant),
                write: false,
            })
            .unwrap();
        assert!(result.actions.is_empty() && result.value.is_none());
    }
    assert_eq!(h.state, before);
    assert_eq!(format!("{:?}", h.ids), ids);
    assert_eq!(
        h.assert_rollback(Operation::AccessOperand {
            source: Operand::Constant(constant),
            write: true
        }),
        ValidationError::ConstantReadOnly(constant)
    );
}

#[test]
fn explicit_materialization_creates_independent_definitive_values() {
    let mut h = Harness::new();
    let constant = constant(&mut h);
    let mut addresses = vec![];
    for _ in 0..2 {
        let label = h.label();
        let made = h
            .apply(Operation::Materialize {
                source: constant,
                destination: label,
                shape: ValueShape::leaf(h.text),
            })
            .unwrap();
        let position = made.value.unwrap();
        assert!(
            made.actions
                .iter()
                .any(|a| a.kind == ActionKind::Materialize && a.constant == Some(constant))
        );
        let tree = h.state.position(&position).unwrap();
        addresses.push(tree.address());
        assert_eq!(*tree.possession(), Possession::Definitive);
        assert!(!tree.is_read());
        let actions = h.finalize(label).unwrap().actions;
        assert_eq!(
            actions
                .iter()
                .filter(|a| a.kind == ActionKind::Destroy)
                .count(),
            1
        );
    }
    assert_ne!(addresses[0], addresses[1]);
    assert!(h.state.obligations().is_empty());
    h.apply(Operation::AccessOperand {
        source: Operand::Constant(constant),
        write: false,
    })
    .unwrap();
}

#[test]
fn invalid_constant_materialization_is_transactional() {
    let mut h = Harness::new();
    let symbol = h
        .symbols
        .declare(
            h.symbols.root_scope(),
            "variable",
            crate::symbol::SymbolKind::Variable,
            NodeId::new(1),
        )
        .unwrap();
    let value = ConstantValue {
        origin: ConstantOrigin::Symbol(symbol),
        ty: h.text,
    };
    let destination = h.label();
    assert_eq!(
        h.assert_rollback(Operation::Materialize {
            source: value,
            destination,
            shape: ValueShape::leaf(h.text)
        }),
        ValidationError::InvalidConstant(value)
    );
}

#[test]
fn scalar_constant_assignment_uses_the_recorded_index_destination() {
    let mut h = Harness::new();
    let ConstantOrigin::Symbol(symbol) = constant(&mut h).origin else {
        unreachable!()
    };
    let value = ConstantValue {
        origin: ConstantOrigin::Symbol(symbol),
        ty: h.scalar,
    };
    let original = h.create(h.scalar);
    let receipt = h.take(Region::whole(original), TEMP);
    let mut state = FlowState::new(h.state.clone());
    state.bindings.insert(SlotId(0), receipt);
    state.bind_constant(SlotId(1), value);
    let graph = FlowGraph {
        entry: BlockId(0),
        blocks: vec![FlowBlock {
            instructions: vec![LocatedInstruction {
                node: NodeId::new(1),
                instruction: FlowInstruction::Assign {
                    target: Place::whole(SlotId(0)),
                    source: Place::whole(SlotId(1)),
                    effect: AssignmentEffect::Definitive,
                    acquired: true,
                },
            }],
            terminator: Terminator::Exit {
                unwind: 0,
                value: None,
            },
        }],
    };
    let proof = FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types))
        .run(&graph, state)
        .unwrap();
    let state = &proof.exits[0].state;
    let owner = state
        .path
        .lookup(original)
        .unwrap()
        .owners
        .unwrap()
        .stack
        .active()
        .unwrap();
    assert_eq!(owner.label(), original);
    assert!(state.path.obligations().is_empty());
    assert!(
        proof.exits[0]
            .evidence
            .actions
            .iter()
            .any(|a| a.kind == ActionKind::Mutate && a.position == owner.position())
    );
    assert_eq!(state.constants[&SlotId(1)].0, value);
}

#[test]
fn assigning_an_unevaluated_constant_forgets_the_old_boolean_content() {
    let mut h = Harness::new();
    let boolean = h
        .types
        .intern(Type::Builtin(BuiltinTypeKind::Bool))
        .unwrap();
    let ConstantOrigin::Symbol(symbol) = constant(&mut h).origin else {
        unreachable!()
    };
    let value = ConstantValue {
        origin: ConstantOrigin::Symbol(symbol),
        ty: boolean,
    };
    let target = h.create(boolean);
    let address = h.state.lookup(target).unwrap().address;
    let mut state = FlowState::new(h.state.clone());
    state.bindings.insert(SlotId(0), target);
    state.bind_constant(SlotId(1), value);
    state.booleans.insert(address, 2);
    let graph = FlowGraph {
        entry: BlockId(0),
        blocks: vec![
            FlowBlock {
                instructions: vec![LocatedInstruction {
                    node: NodeId::new(1),
                    instruction: FlowInstruction::Assign {
                        target: Place::whole(SlotId(0)),
                        source: Place::whole(SlotId(1)),
                        effect: AssignmentEffect::Definitive,
                        acquired: false,
                    },
                }],
                terminator: Terminator::TestBoolean {
                    source: Place::whole(SlotId(0)),
                    yes: Edge::direct(BlockId(1)),
                    no: Edge::direct(BlockId(2)),
                },
            },
            FlowBlock {
                instructions: vec![],
                terminator: Terminator::Exit {
                    unwind: 0,
                    value: None,
                },
            },
            FlowBlock {
                instructions: vec![],
                terminator: Terminator::Exit {
                    unwind: 0,
                    value: None,
                },
            },
        ],
    };
    let proof = FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types))
        .run(&graph, state)
        .unwrap();
    assert_eq!(proof.exits.len(), 2);
}

#[test]
fn compiler_layout_constants_share_read_materialization_and_rollback_primitives() {
    let mut h = Harness::new();
    let ty = h
        .types
        .intern(Type::Builtin(BuiltinTypeKind::Usize))
        .unwrap();
    let query = crate::types::TypeLayoutQuery {
        target: h.pair,
        property: crate::ast::LayoutProperty::Size,
    };
    let value = ConstantValue {
        origin: ConstantOrigin::TypeLayout(query),
        ty,
    };
    let before = h.state.clone();
    assert!(
        h.apply(Operation::AccessOperand {
            source: Operand::Constant(value),
            write: false
        })
        .unwrap()
        .actions
        .is_empty()
    );
    assert_eq!(h.state, before);
    assert_eq!(
        h.assert_rollback(Operation::AccessOperand {
            source: Operand::Constant(value),
            write: true
        }),
        ValidationError::ConstantReadOnly(value)
    );
    let destination = h.label();
    let made = h
        .apply(Operation::Materialize {
            source: value,
            destination,
            shape: ValueShape::leaf(ty),
        })
        .unwrap();
    assert!(
        made.actions
            .iter()
            .any(|a| a.kind == ActionKind::Materialize && a.constant == Some(value))
    );
    assert!(h.state.obligations().is_empty());
    for invalid in [
        ConstantValue {
            ty: h.text,
            ..value
        },
        ConstantValue {
            origin: ConstantOrigin::TypeLayout(crate::types::TypeLayoutQuery {
                target: TypeId::new(999),
                ..query
            }),
            ty,
        },
    ] {
        assert_eq!(
            h.assert_rollback(Operation::AccessOperand {
                source: Operand::Constant(invalid),
                write: false
            }),
            ValidationError::InvalidConstant(invalid)
        );
    }
}

#[test]
fn specialized_constant_origins_require_a_matching_concrete_namespace() {
    let mut h = Harness::new();
    let root = h.symbols.root_scope();
    let namespace = h.symbols.create_scope(root).unwrap();
    let owner = h
        .symbols
        .declare(
            root,
            "Generic",
            crate::symbol::SymbolKind::Struct,
            NodeId::new(0),
        )
        .unwrap();
    h.symbols.attach_member_scope(owner, namespace);
    let symbol = h
        .symbols
        .declare(
            namespace,
            "VALUE",
            crate::symbol::SymbolKind::Constant,
            NodeId::new(1),
        )
        .unwrap();
    let ty = h
        .types
        .intern(Type::Struct {
            symbol: owner,
            arguments: vec![h.scalar],
        })
        .unwrap();
    let value = ConstantValue {
        origin: ConstantOrigin::SpecializedSymbol { symbol, owner: ty },
        ty: h.scalar,
    };
    let before = h.state.clone();
    h.apply(Operation::AccessOperand {
        source: Operand::Constant(value),
        write: false,
    })
    .unwrap();
    assert_eq!(h.state, before);
    assert_eq!(
        h.assert_rollback(Operation::AccessOperand {
            source: Operand::Constant(value),
            write: true
        }),
        ValidationError::ConstantReadOnly(value)
    );
    let label = h.label();
    let made = h
        .apply(Operation::Materialize {
            source: value,
            destination: label,
            shape: ValueShape::leaf(h.scalar),
        })
        .unwrap();
    assert!(made.actions.iter().any(|a| a.constant == Some(value)));
    for wrong_owner in [h.scalar, TypeId::new(999)] {
        let invalid = ConstantValue {
            origin: ConstantOrigin::SpecializedSymbol {
                symbol,
                owner: wrong_owner,
            },
            ty: h.scalar,
        };
        assert_eq!(
            h.assert_rollback(Operation::AccessOperand {
                source: Operand::Constant(invalid),
                write: false
            }),
            ValidationError::InvalidConstant(invalid)
        );
    }
}
