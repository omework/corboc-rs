use super::*;

#[test]
fn completion_requires_every_component_and_failed_publication_is_transactional() {
    let mut h = Harness::new();
    let target = h.label();
    h.apply(Operation::Reserve {
        destination: target,
        shape: ValueShape {
            ty: h.pair,
            opaque: false,
            children: BTreeMap::from([
                (Component::Index(0), ValueShape::leaf(h.text)),
                (Component::Index(1), ValueShape::leaf(h.text)),
            ]),
        },
    })
    .unwrap();
    for index in 0..2 {
        h.assert_rollback(Operation::CompleteInitialization {
            source: Region::whole(target),
        });
        let source = h.create(h.text);
        h.apply(Operation::Assign {
            target: AssignmentTarget::Position(
                Region::whole(target).component(Component::Index(index)),
            ),
            source: Region::whole(source),
            effect: AssignmentEffect::Definitive,
        })
        .unwrap();
    }
    let completed = h
        .apply(Operation::CompleteInitialization {
            source: Region::whole(target),
        })
        .unwrap();
    assert!(
        completed
            .actions
            .iter()
            .any(|a| a.kind == ActionKind::CompleteInitialization)
    );
    h.access(target).unwrap();
}

#[test]
fn completion_preserves_loans_and_cannot_confuse_unavailability_with_empty_storage() {
    let mut h = Harness::new();
    let pair = h.pair();
    let held = h.take(Region::whole(pair).component(Component::Index(0)), TEMP);
    h.assert_rollback(Operation::CompleteInitialization {
        source: Region::whole(pair),
    });
    h.finalize(held).unwrap();
    h.apply(Operation::CompleteInitialization {
        source: Region::whole(pair),
    })
    .unwrap();
    h.access(pair).unwrap();
}

#[test]
fn empty_aggregates_can_complete_but_uninitialized_scalars_cannot() {
    let mut h = Harness::new();
    let empty = h.types.intern(Type::Unit).unwrap();
    let target = h.label();
    h.apply(Operation::Reserve {
        destination: target,
        shape: ValueShape::leaf(empty),
    })
    .unwrap();
    assert!(h.access(target).is_err());
    h.apply(Operation::CompleteInitialization {
        source: Region::whole(target),
    })
    .unwrap();
    h.access(target).unwrap();
    let scalar = h.label();
    h.apply(Operation::Reserve {
        destination: scalar,
        shape: ValueShape::leaf(h.scalar),
    })
    .unwrap();
    h.assert_rollback(Operation::CompleteInitialization {
        source: Region::whole(scalar),
    });
    h.finalize(scalar).unwrap();
    h.assert_rollback(Operation::CompleteInitialization {
        source: Region::whole(scalar),
    });
}
