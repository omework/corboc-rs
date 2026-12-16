use super::*;

fn readonly(h: &mut Harness) -> (TypeId, Component, ValueShape) {
    let symbol = h
        .symbols
        .declare(
            h.symbols.root_scope(),
            "Readonly",
            crate::symbol::SymbolKind::Struct,
            NodeId::new(0),
        )
        .unwrap();
    let scope = h.symbols.create_scope(h.symbols.root_scope()).unwrap();
    h.symbols.attach_member_scope(symbol, scope);
    let field = h
        .symbols
        .declare(
            scope,
            "number",
            crate::symbol::SymbolKind::Field,
            NodeId::new(1),
        )
        .unwrap();
    let ty = h
        .types
        .intern(Type::Struct {
            symbol,
            arguments: vec![],
        })
        .unwrap();
    h.types.declare_read(symbol, NodeId::new(2));
    let component = Component::Field(field);
    (
        ty,
        component,
        ValueShape {
            ty,
            opaque: false,
            children: BTreeMap::from([(component, ValueShape::leaf(h.scalar))]),
        },
    )
}

#[test]
fn initialization_phase_is_explicit_atomic_and_cannot_reopen_completed_read_storage() {
    let mut h = Harness::new();
    let (_, field, shape) = readonly(&mut h);
    let object = h.label();
    h.apply(Operation::Reserve {
        destination: object,
        shape,
    })
    .unwrap();
    h.apply(Operation::BeginInitialization {
        source: Region::whole(object),
    })
    .unwrap();
    for _ in 0..2 {
        let source = h.create(h.scalar);
        h.apply(Operation::Assign {
            target: AssignmentTarget::Position(Region::whole(object).component(field)),
            source: Region::whole(source),
            effect: AssignmentEffect::Definitive,
        })
        .unwrap();
    }
    let destination = h.label();
    assert!(matches!(
        h.assert_rollback(Operation::Transfer {
            source: Region::whole(object),
            destination,
            contract: TEMP
        }),
        ValidationError::InitializationInProgress(_)
    ));
    h.apply(Operation::CompleteInitialization {
        source: Region::whole(object),
    })
    .unwrap();
    assert!(matches!(
        h.assert_rollback(Operation::Access {
            source: Region::whole(object).component(field),
            write: true
        }),
        ValidationError::ReadOnly(_)
    ));
    h.assert_rollback(Operation::BeginInitialization {
        source: Region::whole(object),
    });
    h.access(object).unwrap();
}

#[test]
fn acquisition_inherits_intrinsic_ancestor_read_but_scalar_copy_is_independent() {
    let mut h = Harness::new();
    let (_, field, shape) = readonly(&mut h);
    let object = h.label();
    h.apply(Operation::Create {
        destination: object,
        shape,
    })
    .unwrap();
    let acquired = h.take(Region::whole(object).component(field), TEMP);
    assert!(matches!(
        h.assert_rollback(Operation::Access {
            source: Region::whole(acquired),
            write: true
        }),
        ValidationError::ReadOnly(_)
    ));
    let copy = h.label();
    h.apply(Operation::Copy {
        source: Region::whole(acquired),
        destination: copy,
    })
    .unwrap();
    h.apply(Operation::Access {
        source: Region::whole(copy),
        write: true,
    })
    .unwrap();
    h.finalize(acquired).unwrap();
    assert!(matches!(
        h.assert_rollback(Operation::Access {
            source: Region::whole(object).component(field),
            write: true
        }),
        ValidationError::ReadOnly(_)
    ));
}

#[test]
fn unpacking_a_read_wrapper_cannot_drop_the_nested_read_restriction() {
    let mut h = Harness::new();
    let (readonly, field, _) = readonly(&mut h);
    let partial = h
        .types
        .intern(Type::Partial {
            base: readonly,
            fields: vec![crate::types::PartialFieldPath {
                fields: match field {
                    Component::Field(symbol) => vec![symbol],
                    _ => panic!(),
                },
            }],
        })
        .unwrap();
    let scalar = h.create(h.scalar);
    let wrapper = h.label();
    h.apply(Operation::Compose {
        destination: wrapper,
        ty: partial,
        components: BTreeMap::from([(field, Region::whole(scalar))]),
    })
    .unwrap();
    let extracted = h.label();
    h.apply(Operation::Unpack {
        source: Region::whole(wrapper),
        destinations: BTreeMap::from([(field, extracted)]),
    })
    .unwrap();
    assert!(matches!(
        h.assert_rollback(Operation::Access {
            source: Region::whole(extracted),
            write: true
        }),
        ValidationError::ReadOnly(_)
    ));
}

#[test]
fn unfinished_storage_can_be_finalized_without_publishing_a_complete_value() {
    let mut h = Harness::new();
    let (_, field, shape) = readonly(&mut h);
    let object = h.label();
    h.apply(Operation::Reserve {
        destination: object,
        shape,
    })
    .unwrap();
    h.apply(Operation::BeginInitialization {
        source: Region::whole(object),
    })
    .unwrap();
    let source = h.create(h.scalar);
    h.apply(Operation::Assign {
        target: AssignmentTarget::Position(Region::whole(object).component(field)),
        source: Region::whole(source),
        effect: AssignmentEffect::Definitive,
    })
    .unwrap();
    let actions = h.finalize(object).unwrap().actions;
    assert!(
        !actions
            .iter()
            .any(|a| a.kind == ActionKind::Clean && a.position.path.is_empty())
    );
    assert!(h.access(object).is_err());
}
