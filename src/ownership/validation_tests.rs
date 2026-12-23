mod assignment;
mod can_be;
mod compact;
mod computation;
mod constants;
mod construction;
mod deferred;
mod enum_finalizers;
mod finalizers;
mod read_types;
mod regions;
mod sequences;
use super::*;
use crate::{
    ast::{BuiltinTypeKind, NodeId, ScopeId},
    symbol::SymbolTable,
    types::{ParameterContract, Type, TypeId, TypeTable},
};
use std::collections::BTreeMap;

const TEMP: ParameterContract = ParameterContract {
    send: false,
    read: false,
    retain: false,
};
const READ: ParameterContract = ParameterContract {
    send: false,
    read: true,
    retain: false,
};
const RETAIN: ParameterContract = ParameterContract {
    send: false,
    read: false,
    retain: true,
};

struct Harness {
    ids: OwnershipIdentities,
    symbols: SymbolTable,
    types: TypeTable,
    state: PathState,
    scalar: TypeId,
    text: TypeId,
    pair: TypeId,
    child: ScopeId,
}
impl Harness {
    fn new() -> Self {
        let mut symbols = SymbolTable::new();
        let child = symbols.create_scope(symbols.root_scope()).unwrap();
        let mut types = TypeTable::new();
        let scalar = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let text = types.intern(Type::Builtin(BuiltinTypeKind::Str)).unwrap();
        let pair = types.intern(Type::Tuple(vec![text, text])).unwrap();
        let state = PathState::new(&symbols);
        Self {
            ids: OwnershipIdentities::new(),
            symbols,
            types,
            state,
            scalar,
            text,
            pair,
            child,
        }
    }
    fn label(&mut self) -> LabelId {
        self.ids.fresh_label(LabelOrigin::Temporary(NodeId::new(0)))
    }
    fn apply(&mut self, op: Operation) -> Result<Transition, ValidationError> {
        Engine::new(&mut self.ids, &self.symbols, &self.types).apply(&mut self.state, &op)
    }
    fn create(&mut self, ty: TypeId) -> LabelId {
        let label = self.label();
        self.apply(Operation::Create {
            destination: label,
            shape: ValueShape::leaf(ty),
        })
        .unwrap();
        label
    }
    fn pair(&mut self) -> LabelId {
        let label = self.label();
        self.apply(Operation::Create {
            destination: label,
            shape: ValueShape {
                opaque: false,
                ty: self.pair,
                children: BTreeMap::from([
                    (Component::Index(0), ValueShape::leaf(self.text)),
                    (Component::Index(1), ValueShape::leaf(self.text)),
                ]),
            },
        })
        .unwrap();
        label
    }
    fn take(&mut self, source: Region, contract: ParameterContract) -> LabelId {
        let destination = self.label();
        self.apply(Operation::Transfer {
            source,
            destination,
            contract,
        })
        .unwrap();
        destination
    }
    fn access(&mut self, label: LabelId) -> Result<Transition, ValidationError> {
        self.apply(Operation::Access {
            source: Region::whole(label),
            write: false,
        })
    }
    fn finalize(&mut self, label: LabelId) -> Result<Transition, ValidationError> {
        self.apply(Operation::Finalize {
            source: Region::whole(label),
        })
    }
    fn assert_rollback(&mut self, operation: Operation) -> ValidationError {
        let state = self.state.clone();
        let ids = format!("{:?}", self.ids);
        let error = self.apply(operation).unwrap_err();
        assert_eq!(self.state, state);
        assert_eq!(format!("{:?}", self.ids), ids);
        error
    }

    fn exit(&mut self, survivors: &[Survivor]) -> Result<BoundaryEffect, ValidationError> {
        Engine::new(&mut self.ids, &self.symbols, &self.types)
            .exit_scope(&mut self.state, survivors)
    }
}

#[test]
fn validated_scalar_copy_creates_independent_storage_without_inheriting_debt() {
    let mut h = Harness::new();
    let a = h.create(h.scalar);
    let b = h.take(Region::whole(a), TEMP);
    let copied = h.label();
    h.apply(Operation::Copy {
        source: Region::whole(b),
        destination: copied,
    })
    .unwrap();
    let b_position = h.access(b).unwrap().value.unwrap();
    let copy_position = h.access(copied).unwrap().value.unwrap();
    assert_ne!(b_position.address, copy_position.address);
    assert_eq!(
        h.state.position(&copy_position).unwrap().possession(),
        &Possession::Definitive
    );
    assert_eq!(h.state.obligations().len(), 1);
    assert!(matches!(h.access(a), Err(ValidationError::Inactive(_))));
    h.finalize(b).unwrap();
    h.access(a).unwrap();
    h.access(copied).unwrap();
}

#[test]
fn transfer_chain_masks_predecessors_and_restores_in_order_without_cleanup() {
    let mut h = Harness::new();
    let a = h.create(h.text);
    let b = h.take(Region::whole(a), TEMP);
    let c = h.take(Region::whole(b), TEMP);
    assert!(h.access(a).is_err());
    assert!(h.access(b).is_err());
    h.access(c).unwrap();
    let actions = h.finalize(c).unwrap().actions;
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].kind, ActionKind::Restore);
    h.access(b).unwrap();
    h.finalize(b).unwrap();
    h.access(a).unwrap();
    assert!(h.state.obligations().is_empty());
}

#[test]
fn partial_acquisitions_preserve_siblings_and_restore_only_the_selected_marks() {
    let mut h = Harness::new();
    let a = h.pair();
    let first = h.take(Region::whole(a).component(Component::Index(0)), TEMP);
    let second = h.take(Region::whole(a).component(Component::Index(1)), TEMP);
    assert!(matches!(h.access(a), Err(ValidationError::Unavailable(_))));
    h.finalize(first).unwrap();
    h.apply(Operation::Access {
        source: Region::whole(a).component(Component::Index(0)),
        write: true,
    })
    .unwrap();
    assert!(h.access(a).is_err());
    h.finalize(second).unwrap();
    h.access(a).unwrap();
}

#[test]
fn read_restrictions_propagate_through_unannotated_nested_acquisitions() {
    let mut h = Harness::new();
    let a = h.pair();
    let b = h.take(Region::whole(a), READ);
    let c = h.take(Region::whole(b).component(Component::Index(0)), TEMP);
    h.access(c).unwrap();
    assert!(matches!(
        h.assert_rollback(Operation::Access {
            source: Region::whole(c),
            write: true
        }),
        ValidationError::ReadOnly(_)
    ));
    h.finalize(c).unwrap();
    h.finalize(b).unwrap();
    h.apply(Operation::Access {
        source: Region::whole(a).component(Component::Index(0)),
        write: true,
    })
    .unwrap();
}

#[test]
fn retained_storage_never_resurrects_the_old_owner_after_destruction() {
    let mut h = Harness::new();
    let a = h.create(h.text);
    let b = h.take(Region::whole(a), RETAIN);
    let actions = h.finalize(b).unwrap().actions;
    assert_eq!(
        actions.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![ActionKind::Clean, ActionKind::Destroy]
    );
    assert!(matches!(h.access(a), Err(ValidationError::Unavailable(_))));
    h.assert_rollback(Operation::Finalize {
        source: Region::whole(a),
    });
}

#[test]
fn retain_cannot_erase_an_existing_debt_or_apply_to_a_partial_region() {
    let mut h = Harness::new();
    let a = h.pair();
    let destination = h.label();
    assert!(matches!(
        h.assert_rollback(Operation::Transfer {
            source: Region::whole(a).component(Component::Index(0)),
            destination,
            contract: RETAIN
        }),
        ValidationError::PartialRetain(_)
    ));
    let b = h.take(Region::whole(a), TEMP);
    let destination = h.label();
    assert!(matches!(
        h.assert_rollback(Operation::Transfer {
            source: Region::whole(b),
            destination,
            contract: RETAIN
        }),
        ValidationError::ExistingObligation(_)
    ));
    assert_eq!(h.state.obligations().len(), 1);
}

#[test]
fn non_scalar_copy_and_duplicate_destinations_fail_without_allocating_or_mutating() {
    let mut h = Harness::new();
    let a = h.create(h.text);
    let destination = h.label();
    assert_eq!(
        h.assert_rollback(Operation::Copy {
            source: Region::whole(a),
            destination
        }),
        ValidationError::NotScalar(h.text)
    );
    h.assert_rollback(Operation::Create {
        destination: a,
        shape: ValueShape::leaf(h.scalar),
    });
    h.access(a).unwrap();
}

#[test]
fn ending_a_temporary_cannot_destroy_its_value_or_restore_an_incomplete_value() {
    let mut h = Harness::new();
    let a = h.pair();
    let b = h.take(Region::whole(a), TEMP);
    h.assert_rollback(Operation::Destroy {
        source: Region::whole(b),
    });
    let c = h.take(Region::whole(b).component(Component::Index(0)), TEMP);
    h.assert_rollback(Operation::Restore {
        source: Region::whole(b),
    });
    h.finalize(c).unwrap();
    h.finalize(b).unwrap();
    h.access(a).unwrap();
}

#[test]
fn composition_moves_existing_possessions_and_finalization_restores_temporary_fields() {
    let mut h = Harness::new();
    let original = h.create(h.text);
    let acquired = h.take(Region::whole(original), TEMP);
    let owned = h.create(h.text);
    let wrapper = h.label();
    h.apply(Operation::Compose {
        destination: wrapper,
        ty: h.pair,
        components: BTreeMap::from([
            (Component::Index(0), Region::whole(acquired)),
            (Component::Index(1), Region::whole(owned)),
        ]),
    })
    .unwrap();
    assert!(h.access(original).is_err());
    assert!(h.access(acquired).is_err());
    assert!(h.access(owned).is_err());
    assert_eq!(h.state.obligations().len(), 1);
    let effects = h.finalize(wrapper).unwrap();
    assert_eq!(
        effects
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Restore)
            .count(),
        1
    );
    assert_eq!(
        effects
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Clean)
            .count(),
        2
    );
    assert_eq!(
        effects
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Destroy)
            .count(),
        2
    );
    h.access(original).unwrap();
    assert!(h.state.obligations().is_empty());
}

#[test]
fn ending_a_temporary_wrapper_restores_it_whole_without_finalizing_its_components() {
    let mut h = Harness::new();
    let original = h.create(h.text);
    let acquired = h.take(Region::whole(original), TEMP);
    let owned = h.create(h.text);
    let wrapper = h.label();
    h.apply(Operation::Compose {
        destination: wrapper,
        ty: h.pair,
        components: BTreeMap::from([
            (Component::Index(0), Region::whole(acquired)),
            (Component::Index(1), Region::whole(owned)),
        ]),
    })
    .unwrap();
    let call = h.take(Region::whole(wrapper), TEMP);
    assert_eq!(h.state.obligations().len(), 2);
    let effects = h.finalize(call).unwrap();
    assert_eq!(effects.actions.len(), 1);
    assert_eq!(effects.actions[0].kind, ActionKind::Restore);
    h.access(wrapper).unwrap();
    assert!(h.access(original).is_err());
    h.finalize(wrapper).unwrap();
    h.access(original).unwrap();
}

#[test]
fn nested_scope_transfers_use_local_views_without_editing_parent_snapshots() {
    let mut h = Harness::new();
    let a = h.pair();
    let parent = h.state.scopes()[0].clone();
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let b = h.take(Region::whole(a).component(Component::Index(0)), TEMP);
    assert_eq!(h.state.scopes()[0], parent);
    assert!(h.access(a).is_err());
    h.finalize(b).unwrap();
    h.access(a).unwrap();
    assert_eq!(h.state.scopes()[0], parent);
}

#[test]
fn dynamic_selection_masks_its_container_and_restores_the_saved_exact_destination() {
    let mut h = Harness::new();
    let container = h.create(h.text);
    let selection = h.ids.fresh_selection(NodeId::new(50));
    h.apply(Operation::Select {
        source: Region::whole(container),
        selection,
        shape: ValueShape::leaf(h.scalar),
    })
    .unwrap();
    let selected = Region::whole(container).component(Component::Selected(selection));
    let acquired = h.take(selected.clone(), TEMP);
    assert!(h.access(container).is_err());
    let effects = h.finalize(acquired).unwrap();
    assert_eq!(
        effects.actions[0].related.as_ref().unwrap().path,
        selected.path
    );
    h.access(container).unwrap();
}

#[test]
fn scalar_copy_from_read_acquisition_has_no_inherited_read_flag() {
    let mut h = Harness::new();
    let a = h.create(h.scalar);
    let b = h.take(Region::whole(a), READ);
    let copied = h.label();
    h.apply(Operation::Copy {
        source: Region::whole(b),
        destination: copied,
    })
    .unwrap();
    h.apply(Operation::Access {
        source: Region::whole(copied),
        write: true,
    })
    .unwrap();
    h.assert_rollback(Operation::Access {
        source: Region::whole(b),
        write: true,
    });
}

#[test]
fn invalid_creation_type_rolls_back_the_entire_transaction() {
    let mut h = Harness::new();
    let destination = h.label();
    let invalid = TypeId::new(1000);
    assert_eq!(
        h.assert_rollback(Operation::Create {
            destination,
            shape: ValueShape::leaf(invalid)
        }),
        ValidationError::InvalidType(invalid)
    );
}

#[test]
fn scope_exit_restores_dependencies_and_destroys_only_ending_definitive_values() {
    let mut h = Harness::new();
    let external = h.create(h.text);
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let first = h.take(Region::whole(external), TEMP);
    let last = h.take(Region::whole(first), TEMP);
    let owned = h.create(h.text);
    let effect = h.exit(&[]).unwrap();
    assert_eq!(
        effect
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Restore)
            .count(),
        2
    );
    assert_eq!(
        effect
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Clean)
            .count(),
        1
    );
    assert_eq!(
        effect
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Destroy)
            .count(),
        1
    );
    h.access(external).unwrap();
    assert!(h.state.lookup(first).is_none());
    assert!(h.state.lookup(last).is_none());
    assert!(h.state.lookup(owned).is_none());
    assert!(h.state.obligations().is_empty());
    assert_eq!(h.state.current_scope(), h.symbols.root_scope());
}

#[test]
fn surviving_definitive_value_is_not_cleaned_at_the_boundary() {
    let mut h = Harness::new();
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let owned = h.create(h.text);
    let other = h.create(h.text);
    let outgoing = h.label();
    let effect = h
        .exit(&[Survivor {
            source: Region::whole(owned),
            destination: outgoing,
        }])
        .unwrap();
    assert_eq!(
        effect
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Clean)
            .count(),
        1
    );
    assert!(
        effect
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Clean)
            .all(|a| a.position != effect.outgoing[0])
    );
    assert!(h.state.lookup(other).is_none());
    h.access(outgoing).unwrap();
    assert_eq!(
        h.state.position(&effect.outgoing[0]).unwrap().possession(),
        &Possession::Definitive
    );
    assert_eq!(
        h.finalize(outgoing)
            .unwrap()
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Clean)
            .count(),
        1
    );
}

#[test]
fn surviving_temporary_value_bypasses_all_dead_intermediate_owners() {
    let mut h = Harness::new();
    let external = h.create(h.text);
    let original = h.access(external).unwrap().value.unwrap();
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let first = h.take(Region::whole(external), TEMP);
    let second = h.take(Region::whole(first), TEMP);
    let outgoing = h.label();
    let effect = h
        .exit(&[Survivor {
            source: Region::whole(second),
            destination: outgoing,
        }])
        .unwrap();
    assert_eq!(
        effect
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Rebase)
            .count(),
        1
    );
    assert_eq!(
        h.state.position(&effect.outgoing[0]).unwrap().possession(),
        &Possession::Temporary(RestitutionTarget { position: original })
    );
    assert!(h.access(external).is_err());
    assert_eq!(h.state.obligations().len(), 1);
    h.finalize(outgoing).unwrap();
    h.access(external).unwrap();
}

#[test]
fn returned_wrapper_preserves_external_field_debt_and_definitive_fields() {
    let mut h = Harness::new();
    let external = h.create(h.text);
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let parameter = h.take(Region::whole(external), TEMP);
    let field = h.take(Region::whole(parameter), TEMP);
    let owned = h.create(h.text);
    let wrapper = h.label();
    h.apply(Operation::Compose {
        destination: wrapper,
        ty: h.pair,
        components: BTreeMap::from([
            (Component::Index(0), Region::whole(field)),
            (Component::Index(1), Region::whole(owned)),
        ]),
    })
    .unwrap();
    let outgoing = h.label();
    let effect = h
        .exit(&[Survivor {
            source: Region::whole(wrapper),
            destination: outgoing,
        }])
        .unwrap();
    assert!(!effect.actions.iter().any(|a| a.kind == ActionKind::Clean));
    assert_eq!(h.state.obligations().len(), 1);
    assert!(h.access(external).is_err());
    let finalized = h.finalize(outgoing).unwrap();
    assert_eq!(
        finalized
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Restore)
            .count(),
        1
    );
    assert_eq!(
        finalized
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Clean)
            .count(),
        2
    );
    h.access(external).unwrap();
}

#[test]
fn escaping_partial_acquisition_rebases_a_temporary_parent_to_its_external_origin() {
    let mut h = Harness::new();
    let external = h.pair();
    let original = h.access(external).unwrap().value.unwrap();
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let parameter = h.take(Region::whole(external), TEMP);
    let field = h.take(
        Region::whole(parameter).component(Component::Index(0)),
        TEMP,
    );
    let outgoing = h.label();
    let effect = h
        .exit(&[Survivor {
            source: Region::whole(field),
            destination: outgoing,
        }])
        .unwrap();
    let mut target = original;
    target.path.push(Component::Index(0));
    assert_eq!(
        h.state.position(&effect.outgoing[0]).unwrap().possession(),
        &Possession::Temporary(RestitutionTarget { position: target })
    );
    assert!(h.access(external).is_err());
    h.apply(Operation::Access {
        source: Region::whole(external).component(Component::Index(1)),
        write: true,
    })
    .unwrap();
    h.finalize(outgoing).unwrap();
    h.access(external).unwrap();
}

#[test]
fn escaping_partial_acquisition_of_a_definitive_local_is_rejected_transactionally() {
    let mut h = Harness::new();
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let local = h.pair();
    let field = h.take(Region::whole(local).component(Component::Index(0)), TEMP);
    let outgoing = h.label();
    let state = h.state.clone();
    let ids = format!("{:?}", h.ids);
    assert!(matches!(
        h.exit(&[Survivor {
            source: Region::whole(field),
            destination: outgoing
        }]),
        Err(ValidationError::EscapingLocalTarget(_))
    ));
    assert_eq!(h.state, state);
    assert_eq!(format!("{:?}", h.ids), ids);
    h.finalize(field).unwrap();
    h.exit(&[]).unwrap();
}

#[test]
fn a_whole_local_value_acquired_by_the_outgoing_value_becomes_definitive() {
    let mut h = Harness::new();
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let local = h.create(h.text);
    let carried = h.take(Region::whole(local), TEMP);
    let outgoing = h.label();
    let effect = h
        .exit(&[Survivor {
            source: Region::whole(carried),
            destination: outgoing,
        }])
        .unwrap();
    assert_eq!(
        h.state.position(&effect.outgoing[0]).unwrap().possession(),
        &Possession::Definitive
    );
    assert!(h.state.obligations().is_empty());
    assert!(effect.actions.iter().any(|a| a.kind == ActionKind::Retain));
    assert!(!effect.actions.iter().any(|a| a.kind == ActionKind::Clean));
}

#[test]
fn dynamic_selected_subfields_keep_the_saved_destination_across_scope_rebasing() {
    let mut h = Harness::new();
    let external = h.create(h.text);
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let parameter = h.take(Region::whole(external), TEMP);
    let selection = h.ids.fresh_selection(NodeId::new(200));
    h.apply(Operation::Select {
        source: Region::whole(parameter),
        selection,
        shape: ValueShape {
            opaque: false,
            ty: h.pair,
            children: BTreeMap::from([
                (Component::Index(0), ValueShape::leaf(h.text)),
                (Component::Index(1), ValueShape::leaf(h.text)),
            ]),
        },
    })
    .unwrap();
    let element = h.take(
        Region::whole(parameter).component(Component::Selected(selection)),
        TEMP,
    );
    let field = h.take(Region::whole(element).component(Component::Index(0)), TEMP);
    let outgoing = h.label();
    h.exit(&[Survivor {
        source: Region::whole(field),
        destination: outgoing,
    }])
    .unwrap();
    assert!(h.access(external).is_err());
    let effects = h.finalize(outgoing).unwrap();
    assert_eq!(
        effects.actions[0].related.as_ref().unwrap().path,
        vec![Component::Selected(selection), Component::Index(0)]
    );
    h.access(external).unwrap();
}

#[test]
fn an_unresolvable_exit_does_not_destroy_other_locals_or_drop_the_frame() {
    let mut h = Harness::new();
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let incomplete = h.pair();
    let _owned = h.create(h.text);
    let address = h.state.lookup(incomplete).unwrap().address;
    let owner = h.state.stack(address).unwrap().stack.active().unwrap().id();
    h.state
        .current_mut()
        .stack_mut(address)
        .unwrap()
        .get_mut(owner)
        .unwrap()
        .tree_mut()
        .mark_unavailable(&[Component::Index(0)], None)
        .unwrap();
    let state = h.state.clone();
    let ids = format!("{:?}", h.ids);
    assert!(h.exit(&[]).is_err());
    assert_eq!(h.state, state);
    assert_eq!(format!("{:?}", h.ids), ids);
}

#[test]
fn explicit_finalization_is_not_scheduled_again_at_scope_exit() {
    let mut h = Harness::new();
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let local = h.create(h.text);
    assert_eq!(
        h.finalize(local)
            .unwrap()
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Clean)
            .count(),
        1
    );
    let effect = h.exit(&[]).unwrap();
    assert!(!effect.actions.iter().any(|a| a.kind == ActionKind::Clean));
    assert!(h.state.lookup(local).is_none());
}

#[test]
fn explicit_possession_boundaries_use_the_same_restitution_engine_without_new_lexical_scopes() {
    let mut h = Harness::new();
    let first = h.create(h.text);
    let second = h.create(h.text);
    let argument = h.take(Region::whole(first), TEMP);
    let other_argument = h.take(Region::whole(second), TEMP);
    let arg_id = h.access(argument).unwrap().value.unwrap().owner;
    let other_id = h.access(other_argument).unwrap().value.unwrap().owner;
    let returned = h.take(Region::whole(argument), TEMP);
    let transition = Engine::new(&mut h.ids, &h.symbols, &h.types)
        .finish_positions(
            &mut h.state,
            &[arg_id, other_id],
            &[Region::whole(returned)],
        )
        .unwrap();
    assert_eq!(h.state.scopes().len(), 1);
    assert!(
        transition
            .actions
            .iter()
            .any(|a| a.kind == ActionKind::Rebase)
    );
    assert!(h.access(first).is_err());
    h.access(second).unwrap();
    h.access(returned).unwrap();
    h.finalize(returned).unwrap();
    h.access(first).unwrap();
}

#[test]
fn possession_boundary_preserves_a_partial_return_and_restores_the_unselected_regions() {
    let mut h = Harness::new();
    let original = h.pair();
    let argument = h.take(Region::whole(original), TEMP);
    let arg_id = h.access(argument).unwrap().value.unwrap().owner;
    let returned = h.take(Region::whole(argument).component(Component::Index(0)), TEMP);
    Engine::new(&mut h.ids, &h.symbols, &h.types)
        .finish_positions(&mut h.state, &[arg_id], &[Region::whole(returned)])
        .unwrap();
    h.apply(Operation::Access {
        source: Region::whole(original).component(Component::Index(1)),
        write: true,
    })
    .unwrap();
    assert!(h.access(original).is_err());
    h.finalize(returned).unwrap();
    h.access(original).unwrap();
}

mod flow {
    use super::*;

    fn located(node: usize, instruction: FlowInstruction) -> LocatedInstruction {
        LocatedInstruction {
            node: NodeId::new(node),
            instruction,
        }
    }
    fn acquire(slot: usize, source: usize, contract: ParameterContract) -> LocatedInstruction {
        located(
            10 + slot,
            FlowInstruction::Bind {
                slot: SlotId(slot),
                origin: LabelOrigin::Temporary(NodeId::new(10 + slot)),
                value: ValueInit::Acquire {
                    source: Place::whole(SlotId(source)),
                    contract,
                },
            },
        )
    }
    fn block(instructions: Vec<LocatedInstruction>, terminator: Terminator) -> FlowBlock {
        FlowBlock {
            instructions,
            terminator,
        }
    }
    fn seed(h: &Harness, bindings: &[(usize, LabelId)]) -> FlowState {
        let mut state = FlowState::new(h.state.clone());
        state.bindings = bindings
            .iter()
            .map(|(slot, label)| (SlotId(*slot), *label))
            .collect();
        state
    }
    fn run(h: &mut Harness, graph: FlowGraph, state: FlowState) -> Result<FlowResult, FlowError> {
        FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types)).run(&graph, state)
    }

    #[test]
    fn a_join_rejects_access_if_any_reachable_incoming_state_consumed_the_value() {
        let mut h = Harness::new();
        let a = h.create(h.text);
        let state = seed(&h, &[(0, a)]);
        let graph = FlowGraph {
            entry: BlockId(0),
            blocks: vec![
                block(
                    vec![],
                    Terminator::Branch {
                        truth: Truth::Unknown,
                        yes: Edge::direct(BlockId(1)),
                        no: Edge::direct(BlockId(2)),
                    },
                ),
                block(
                    vec![
                        acquire(1, 0, RETAIN),
                        located(20, FlowInstruction::Finalize(Place::whole(SlotId(1)))),
                    ],
                    Terminator::Jump(Edge::direct(BlockId(3))),
                ),
                block(vec![], Terminator::Jump(Edge::direct(BlockId(3)))),
                block(
                    vec![located(
                        30,
                        FlowInstruction::Access {
                            source: Place::whole(SlotId(0)),
                            write: false,
                        },
                    )],
                    Terminator::Exit {
                        unwind: 0,
                        value: None,
                    },
                ),
            ],
        };
        let ids = format!("{:?}", h.ids);
        let error = run(&mut h, graph, state).unwrap_err();
        assert_eq!(error.block, BlockId(3));
        assert_eq!(error.node, Some(NodeId::new(30)));
        assert!(matches!(error.error, ValidationError::Unavailable(_)));
        assert_eq!(format!("{:?}", h.ids), ids);
        h.access(a).unwrap();
    }

    #[test]
    fn only_a_proven_unreachable_successor_is_skipped() {
        let mut h = Harness::new();
        let state = seed(&h, &[]);
        let graph = FlowGraph {
            entry: BlockId(0),
            blocks: vec![
                block(
                    vec![],
                    Terminator::Branch {
                        truth: Truth::False,
                        yes: Edge::direct(BlockId(1)),
                        no: Edge::direct(BlockId(2)),
                    },
                ),
                block(
                    vec![located(
                        10,
                        FlowInstruction::Access {
                            source: Place::whole(SlotId(99)),
                            write: false,
                        },
                    )],
                    Terminator::Halt,
                ),
                block(
                    vec![],
                    Terminator::Exit {
                        unwind: 0,
                        value: None,
                    },
                ),
            ],
        };
        let result = run(&mut h, graph, state).unwrap();
        assert_eq!(result.visited_states, 2);
        assert_eq!(result.exits.len(), 1);
        assert!(!result.steps.iter().any(|s| s.block == BlockId(1)));
    }

    #[test]
    fn joined_states_preserve_correlated_return_origins_instead_of_unioning_owners() {
        let mut h = Harness::new();
        let a = h.create(h.text);
        let b = h.create(h.text);
        let state = seed(&h, &[(0, a), (1, b)]);
        let graph = FlowGraph {
            entry: BlockId(0),
            blocks: vec![
                block(
                    vec![],
                    Terminator::Branch {
                        truth: Truth::Unknown,
                        yes: Edge::direct(BlockId(1)),
                        no: Edge::direct(BlockId(2)),
                    },
                ),
                block(
                    vec![acquire(2, 0, TEMP)],
                    Terminator::Jump(Edge::direct(BlockId(3))),
                ),
                block(
                    vec![acquire(2, 1, TEMP)],
                    Terminator::Jump(Edge::direct(BlockId(3))),
                ),
                block(
                    vec![],
                    Terminator::Exit {
                        unwind: 0,
                        value: Some(SlotId(2)),
                    },
                ),
            ],
        };
        let result = run(&mut h, graph, state).unwrap();
        assert_eq!(result.exits.len(), 2);
        let mut targets = vec![];
        for exit in result.exits {
            let region = exit.state.region(&Place::whole(SlotId(2))).unwrap();
            let mut state = exit.state.facts.path;
            let p = Engine::new(&mut h.ids, &h.symbols, &h.types)
                .apply(
                    &mut state,
                    &Operation::Access {
                        source: region.clone(),
                        write: false,
                    },
                )
                .unwrap()
                .value
                .unwrap();
            let Possession::Temporary(target) = state.position(&p).unwrap().possession() else {
                panic!("expected a temporary return");
            };
            targets.push(target.position.owner);
            Engine::new(&mut h.ids, &h.symbols, &h.types)
                .apply(&mut state, &Operation::Finalize { source: region })
                .unwrap();
            for label in [a, b] {
                Engine::new(&mut h.ids, &h.symbols, &h.types)
                    .apply(
                        &mut state,
                        &Operation::Access {
                            source: Region::whole(label),
                            write: false,
                        },
                    )
                    .unwrap();
            }
        }
        assert_ne!(targets[0], targets[1]);
    }

    #[test]
    fn a_loop_checks_the_second_iteration_instead_of_assuming_the_first_is_stable() {
        let mut h = Harness::new();
        let a = h.create(h.text);
        let state = seed(&h, &[(0, a)]);
        let graph = FlowGraph {
            entry: BlockId(0),
            blocks: vec![block(
                vec![
                    located(1, FlowInstruction::EnterScope(h.child)),
                    acquire(1, 0, RETAIN),
                    located(2, FlowInstruction::LeaveScope { carry: None }),
                ],
                Terminator::Jump(Edge::direct(BlockId(0))),
            )],
        };
        let error = run(&mut h, graph, state).unwrap_err();
        assert!(matches!(error.error, ValidationError::Unavailable(_)));
    }

    #[test]
    fn an_infinite_loop_with_repeated_fresh_locals_converges_by_live_graph_equivalence() {
        let mut h = Harness::new();
        let state = seed(&h, &[]);
        let graph = FlowGraph {
            entry: BlockId(0),
            blocks: vec![block(
                vec![
                    located(1, FlowInstruction::EnterScope(h.child)),
                    located(
                        2,
                        FlowInstruction::Bind {
                            slot: SlotId(0),
                            origin: LabelOrigin::Temporary(NodeId::new(2)),
                            value: ValueInit::Fresh(ValueShape::leaf(h.text)),
                        },
                    ),
                    located(3, FlowInstruction::LeaveScope { carry: None }),
                ],
                Terminator::Jump(Edge::direct(BlockId(0))),
            )],
        };
        let result = run(&mut h, graph, state).unwrap();
        assert_eq!(result.visited_states, 1);
        assert!(result.exits.is_empty());
        assert_eq!(
            result
                .steps
                .iter()
                .flat_map(|step| step.actions.iter())
                .filter(|(_, a)| a.kind == ActionKind::Clean)
                .count(),
            1
        );
    }

    #[test]
    fn early_edges_unwind_through_the_shared_boundary_resolver() {
        let mut h = Harness::new();
        let a = h.create(h.text);
        let state = seed(&h, &[(0, a)]);
        let graph = FlowGraph {
            entry: BlockId(0),
            blocks: vec![
                block(
                    vec![
                        located(1, FlowInstruction::EnterScope(h.child)),
                        acquire(1, 0, TEMP),
                    ],
                    Terminator::Branch {
                        truth: Truth::Unknown,
                        yes: Edge {
                            target: BlockId(1),
                            unwind: 1,
                            carry: None,
                        },
                        no: Edge {
                            target: BlockId(0),
                            unwind: 1,
                            carry: None,
                        },
                    },
                ),
                block(
                    vec![located(
                        2,
                        FlowInstruction::Access {
                            source: Place::whole(SlotId(0)),
                            write: false,
                        },
                    )],
                    Terminator::Exit {
                        unwind: 0,
                        value: None,
                    },
                ),
            ],
        };
        let result = run(&mut h, graph, state).unwrap();
        assert_eq!(result.exits.len(), 1);
        assert!(result.exits[0].state.path.obligations().is_empty());
        assert!(
            result
                .steps
                .iter()
                .filter(|s| s.actions.iter().any(|(_, a)| a.kind == ActionKind::Restore))
                .count()
                >= 2
        );
    }

    #[test]
    fn a_non_exiting_scope_still_rejects_invalid_reachable_interior_access() {
        let mut h = Harness::new();
        let a = h.create(h.text);
        let state = seed(&h, &[(0, a)]);
        let graph = FlowGraph {
            entry: BlockId(0),
            blocks: vec![block(
                vec![
                    acquire(1, 0, TEMP),
                    located(
                        2,
                        FlowInstruction::Access {
                            source: Place::whole(SlotId(0)),
                            write: false,
                        },
                    ),
                ],
                Terminator::Jump(Edge::direct(BlockId(0))),
            )],
        };
        assert!(run(&mut h, graph, state).is_err());
    }

    #[test]
    fn input_mutation_effects_participate_in_convergence_without_growing_histories() {
        let mut h = Harness::new();
        let a = h.create(h.scalar);
        let mut state = seed(&h, &[(0, a)]);
        state.inputs.push(h.state.lookup(a).unwrap().address);
        let graph = FlowGraph {
            entry: BlockId(0),
            blocks: vec![block(
                vec![
                    located(
                        1,
                        FlowInstruction::Bind {
                            slot: SlotId(1),
                            origin: LabelOrigin::Temporary(NodeId::new(1)),
                            value: ValueInit::Fresh(ValueShape::leaf(h.scalar)),
                        },
                    ),
                    located(
                        2,
                        FlowInstruction::Write {
                            target: Place::whole(SlotId(0)),
                            source: Place::whole(SlotId(1)),
                        },
                    ),
                    located(3, FlowInstruction::Finalize(Place::whole(SlotId(1)))),
                ],
                Terminator::Jump(Edge::direct(BlockId(0))),
            )],
        };
        let result = run(&mut h, graph, state).unwrap();
        assert_eq!(result.visited_states, 2);
        assert!(
            result
                .prefixes
                .iter()
                .any(|s| s.effects.writes.contains(&InputRegion {
                    parameter: 0,
                    path: vec![]
                }))
        );
    }

    #[test]
    fn a_convergence_resource_limit_is_an_error_and_never_a_successful_proof() {
        let mut h = Harness::new();
        let state = seed(&h, &[]);
        let graph = FlowGraph {
            entry: BlockId(0),
            blocks: vec![
                block(vec![], Terminator::Jump(Edge::direct(BlockId(1)))),
                block(
                    vec![],
                    Terminator::Exit {
                        unwind: 0,
                        value: None,
                    },
                ),
            ],
        };
        let mut runner = FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types));
        runner.max_states = 1;
        assert!(matches!(
            runner.run(&graph, state).unwrap_err().error,
            ValidationError::ImplementationGap(_)
        ));
    }

    fn code(
        h: &mut Harness,
        mutate: bool,
        return_input: bool,
    ) -> (crate::body_typer::BodyKey, EffectTable) {
        use std::{collections::HashMap, sync::Arc};
        let unit = h.types.intern(Type::Unit).unwrap();
        let key = crate::body_typer::BodyKey {
            declaration: NodeId::new(77),
            arguments: vec![],
        };
        let mut instructions = vec![located(1, FlowInstruction::EnterScope(h.child))];
        if mutate {
            instructions.extend([
                located(
                    2,
                    FlowInstruction::Bind {
                        slot: SlotId(1),
                        origin: LabelOrigin::Temporary(NodeId::new(2)),
                        value: ValueInit::Fresh(ValueShape::leaf(h.scalar)),
                    },
                ),
                located(
                    3,
                    FlowInstruction::Write {
                        target: Place::whole(SlotId(0)),
                        source: Place::whole(SlotId(1)),
                    },
                ),
                located(4, FlowInstruction::Finalize(Place::whole(SlotId(1)))),
            ]);
        }
        if return_input {
            instructions.push(acquire(2, 0, TEMP));
        }
        let code = CallableEffects {
            is_async: false,
            key: key.clone(),
            parameter_scope: h.symbols.root_scope(),
            parameters: vec![EffectParameter {
                slot: SlotId(0),
                origin: LabelOrigin::Temporary(NodeId::new(78)),
                ty: h.scalar,
                contract: TEMP,
                descriptor: false,
            }],
            return_type: if return_input { h.scalar } else { unit },
            graph: FlowGraph {
                entry: BlockId(0),
                blocks: vec![block(
                    instructions,
                    Terminator::Exit {
                        unwind: 2,
                        value: return_input.then_some(SlotId(2)),
                    },
                )],
            },
            origins: HashMap::new(),
            captures: vec![],
            return_contract: None,
        };
        let mut table = EffectTable::default();
        table.entries.insert(key.clone(), Arc::new(code));
        (key, table)
    }

    #[test]
    fn contract_replay_preserves_actual_nested_loans_instead_of_copying_a_symbolic_snapshot() {
        use std::sync::Arc;
        let mut h = Harness::new();
        let original = h.create(h.text);
        let loan = h.take(Region::whole(original), TEMP);
        let own = h.create(h.text);
        let wrapper = h.label();
        h.apply(Operation::Compose {
            destination: wrapper,
            ty: h.pair,
            components: BTreeMap::from([
                (Component::Index(0), Region::whole(loan)),
                (Component::Index(1), Region::whole(own)),
            ]),
        })
        .unwrap();
        let (key, mut table) = code(&mut h, false, true);
        let mut callable = table.entries[&key].as_ref().clone();
        callable.parameters[0].ty = h.pair;
        callable.return_type = h.pair;
        let mut trace = EffectTrace {
            steps: callable.graph.blocks[0]
                .instructions
                .iter()
                .cloned()
                .map(TraceStep::Instruction)
                .collect(),
        };
        trace.steps.push(TraceStep::Exit {
            unwind: 2,
            value: Some(SlotId(2)),
        });
        table.entries.insert(key.clone(), Arc::new(callable));
        table.contracts.insert(
            key.clone(),
            EffectContract {
                returns: BTreeMap::from([(
                    "return".into(),
                    ReturningEffect {
                        postcondition_key: super::canonical::key(
                            &seed(&h, &[]).checkpoint(),
                            &h.ids,
                        )
                        .unwrap(),
                        value: Some(SlotId(2)),
                        requirements: Arc::new(trace),
                    },
                )]),
                recursive: true,
                proved: true,
                ..EffectContract::default()
            },
        );
        let state = seed(&h, &[(0, wrapper)]);
        let graph = FlowGraph {
            entry: BlockId(0),
            blocks: vec![block(
                vec![
                    acquire(1, 0, TEMP),
                    located(
                        10,
                        FlowInstruction::Invoke {
                            callee: key,
                            arguments: vec![Place::whole(SlotId(1))],
                            descriptor: None,
                            output: SlotId(3),
                            cleanup: vec![SlotId(1)],
                        },
                    ),
                    located(11, FlowInstruction::Finalize(Place::whole(SlotId(3)))),
                    located(12, FlowInstruction::Finalize(Place::whole(SlotId(0)))),
                ],
                Terminator::Exit {
                    unwind: 0,
                    value: None,
                },
            )],
        };
        let proof = FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types))
            .with_effects(&table)
            .run(&graph, state)
            .unwrap();
        let exit = &proof.exits[0].state;
        let original_owner = exit
            .path
            .lookup(original)
            .unwrap()
            .owners
            .unwrap()
            .stack
            .active()
            .unwrap();
        assert_eq!(original_owner.label(), original);
        assert_eq!(
            original_owner.tree().availability(),
            Availability::Available
        );
        assert!(exit.path.obligations().is_empty());
        assert!(
            proof.exits[0]
                .evidence
                .actions
                .iter()
                .any(|a| a.kind == ActionKind::Restore && a.ty == h.text)
        );
    }

    #[test]
    fn reusable_effect_programs_preserve_activation_boundaries_even_with_the_same_scope_id() {
        let mut h = Harness::new();
        let a = h.create(h.scalar);
        let unrelated = h.create(h.text);
        let (key, effects) = code(&mut h, true, false);
        let state = seed(&h, &[(0, a), (9, unrelated)]);
        let graph = FlowGraph {
            entry: BlockId(0),
            blocks: vec![block(
                vec![
                    acquire(1, 0, TEMP),
                    located(
                        10,
                        FlowInstruction::Invoke {
                            callee: key.clone(),
                            arguments: vec![Place::whole(SlotId(1))],
                            descriptor: None,
                            output: SlotId(2),
                            cleanup: vec![SlotId(1)],
                        },
                    ),
                ],
                Terminator::Exit {
                    unwind: 0,
                    value: None,
                },
            )],
        };
        let result = FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types))
            .with_effects(&effects)
            .run(&graph, state)
            .unwrap();
        assert_eq!(result.exits.len(), 1);
        let mut state = result.exits[0].state.path.clone();
        assert_eq!(state.scopes().len(), 1);
        for label in [a, unrelated] {
            Engine::new(&mut h.ids, &h.symbols, &h.types)
                .apply(
                    &mut state,
                    &Operation::Access {
                        source: Region::whole(label),
                        write: false,
                    },
                )
                .unwrap();
        }
        assert!(result.steps.iter().any(|s| s.context.as_ref() == Some(&key)
            && s.actions.iter().any(|(_, a)| a.kind == ActionKind::Mutate)));
        assert!(
            !result
                .steps
                .iter()
                .flat_map(|s| &s.actions)
                .any(|(_, a)| a.kind == ActionKind::Destroy
                    && a.position == h.access(unrelated).unwrap().value.unwrap())
        );
    }

    #[test]
    fn effect_instantiation_rejects_mutation_through_an_inherited_read_acquisition() {
        let mut h = Harness::new();
        let a = h.create(h.scalar);
        let (key, effects) = code(&mut h, true, false);
        let state = seed(&h, &[(0, a)]);
        let graph = FlowGraph {
            entry: BlockId(0),
            blocks: vec![block(
                vec![
                    acquire(1, 0, READ),
                    located(
                        10,
                        FlowInstruction::Invoke {
                            callee: key,
                            arguments: vec![Place::whole(SlotId(1))],
                            descriptor: None,
                            output: SlotId(2),
                            cleanup: vec![SlotId(1)],
                        },
                    ),
                ],
                Terminator::Exit {
                    unwind: 0,
                    value: None,
                },
            )],
        };
        let error = FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types))
            .with_effects(&effects)
            .run(&graph, state)
            .unwrap_err();
        assert!(matches!(error.error, ValidationError::ReadOnly(_)));
        h.access(a).unwrap();
    }

    #[test]
    fn scalar_returns_stay_temporarily_acquired_until_the_receiving_assignment_copies() {
        let mut h = Harness::new();
        let a = h.create(h.scalar);
        let (key, effects) = code(&mut h, false, true);
        let state = seed(&h, &[(0, a)]);
        let graph = FlowGraph {
            entry: BlockId(0),
            blocks: vec![block(
                vec![
                    acquire(1, 0, TEMP),
                    located(
                        10,
                        FlowInstruction::Invoke {
                            callee: key,
                            arguments: vec![Place::whole(SlotId(1))],
                            descriptor: None,
                            output: SlotId(2),
                            cleanup: vec![SlotId(1)],
                        },
                    ),
                    located(
                        11,
                        FlowInstruction::Bind {
                            slot: SlotId(3),
                            origin: LabelOrigin::Temporary(NodeId::new(11)),
                            value: ValueInit::Copy(Place::whole(SlotId(2))),
                        },
                    ),
                    located(12, FlowInstruction::Finalize(Place::whole(SlotId(2)))),
                ],
                Terminator::Exit {
                    unwind: 0,
                    value: Some(SlotId(3)),
                },
            )],
        };
        let result = FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types))
            .with_effects(&effects)
            .run(&graph, state)
            .unwrap();
        let output = &result.exits[0].state;
        let copied = output.region(&Place::whole(SlotId(3))).unwrap();
        let mut path = output.path.clone();
        let mut engine = Engine::new(&mut h.ids, &h.symbols, &h.types);
        engine
            .apply(
                &mut path,
                &Operation::Access {
                    source: Region::whole(a),
                    write: false,
                },
            )
            .unwrap();
        engine
            .apply(
                &mut path,
                &Operation::Access {
                    source: copied,
                    write: true,
                },
            )
            .unwrap();
        assert!(path.obligations().is_empty());
        assert!(result.steps.iter().any(|s| {
            s.context.is_none()
                && s.actions.iter().any(|(_, action)| {
                    action.kind == ActionKind::Acquire
                        && action.related.as_ref().is_some_and(|source| {
                            source.address == h.state.lookup(a).unwrap().address
                        })
                })
        }));
    }
    #[test]
    fn effectful_clean_replaces_a_field_before_recursive_finalization() {
        use std::sync::Arc;
        let mut h = Harness::new();
        let pair = h.pair();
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
            .children()[&Component::Index(0)]
            .address();
        let (key, mut effects) = code(&mut h, false, false);
        let mut clean = effects.entries[&key].as_ref().clone();
        clean.parameters[0].ty = h.pair;
        clean.graph.blocks[0].instructions.extend([
            located(
                20,
                FlowInstruction::Bind {
                    slot: SlotId(3),
                    origin: LabelOrigin::Temporary(NodeId::new(20)),
                    value: ValueInit::Fresh(ValueShape::leaf(h.text)),
                },
            ),
            located(
                21,
                FlowInstruction::Replace {
                    target: Place::whole(SlotId(0)).component(Component::Index(0)),
                    source: Place::whole(SlotId(3)),
                },
            ),
        ]);
        effects.entries.insert(key.clone(), Arc::new(clean));
        effects.cleanups.insert(h.pair, key);
        let graph = FlowGraph {
            entry: BlockId(0),
            blocks: vec![block(
                vec![located(
                    30,
                    FlowInstruction::Finalize(Place::whole(SlotId(0))),
                )],
                Terminator::Exit {
                    unwind: 0,
                    value: None,
                },
            )],
        };
        let state = seed(&h, &[(0, pair)]);
        let proof = FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types))
            .with_effects(&effects)
            .run(&graph, state)
            .unwrap();
        let destroyed: Vec<_> = proof
            .steps
            .iter()
            .filter(|s| s.calls.is_empty())
            .flat_map(|s| &s.actions)
            .filter(|(_, a)| {
                a.kind == ActionKind::Destroy && !matches!(h.types.get(a.ty), Some(Type::Unit))
            })
            .map(|(_, a)| a.region)
            .collect();
        assert_eq!(destroyed.iter().filter(|&&a| a == original).count(), 1);
        assert!(
            proof
                .steps
                .iter()
                .any(|s| !s.calls.is_empty() && s.context.is_some())
        );
        assert_eq!(destroyed.len(), 4); // old child, replacement, sibling, wrapper
    }

    #[test]
    fn cleanup_branches_are_explored_at_the_same_boundary_transaction() {
        use std::sync::Arc;
        let mut h = Harness::new();
        let pair = h.pair();
        let (key, mut effects) = code(&mut h, false, false);
        let mut clean = effects.entries[&key].as_ref().clone();
        clean.parameters[0].ty = h.pair;
        clean.graph.blocks[0].terminator = Terminator::Branch {
            truth: Truth::Unknown,
            yes: Edge::direct(BlockId(1)),
            no: Edge::direct(BlockId(2)),
        };
        for _ in 0..2 {
            clean.graph.blocks.push(block(
                vec![],
                Terminator::Exit {
                    unwind: 2,
                    value: None,
                },
            ));
        }
        effects.entries.insert(key.clone(), Arc::new(clean));
        effects.cleanups.insert(h.pair, key);
        let graph = FlowGraph {
            entry: BlockId(0),
            blocks: vec![block(
                vec![located(
                    30,
                    FlowInstruction::Finalize(Place::whole(SlotId(0))),
                )],
                Terminator::Exit {
                    unwind: 0,
                    value: None,
                },
            )],
        };
        let state = seed(&h, &[(0, pair)]);
        let proof = FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types))
            .with_effects(&effects)
            .run(&graph, state)
            .unwrap();
        assert_eq!(proof.exits.len(), 1); // equivalent successors converge
        assert_eq!(
            proof
                .steps
                .iter()
                .filter(|s| s.calls.is_empty() && s.instruction == Some(0))
                .count(),
            2
        );
    }

    #[test]
    fn boolean_content_facts_survive_copy_and_write_and_drive_loop_reachability() {
        let mut h = Harness::new();
        let boolean = h
            .types
            .intern(Type::Builtin(BuiltinTypeKind::Bool))
            .unwrap();
        let state = seed(&h, &[]);
        let graph = FlowGraph {
            entry: BlockId(0),
            blocks: vec![
                block(
                    vec![located(
                        0,
                        FlowInstruction::Bind {
                            slot: SlotId(0),
                            origin: LabelOrigin::Temporary(NodeId::new(0)),
                            value: ValueInit::Boolean(ValueShape::leaf(boolean), true),
                        },
                    )],
                    Terminator::Jump(Edge::direct(BlockId(1))),
                ),
                block(
                    vec![],
                    Terminator::TestBoolean {
                        source: Place::whole(SlotId(0)),
                        yes: Edge::direct(BlockId(2)),
                        no: Edge::direct(BlockId(3)),
                    },
                ),
                block(
                    vec![
                        located(
                            1,
                            FlowInstruction::Bind {
                                slot: SlotId(1),
                                origin: LabelOrigin::Temporary(NodeId::new(1)),
                                value: ValueInit::Boolean(ValueShape::leaf(boolean), false),
                            },
                        ),
                        located(
                            2,
                            FlowInstruction::Write {
                                target: Place::whole(SlotId(0)),
                                source: Place::whole(SlotId(1)),
                            },
                        ),
                        located(3, FlowInstruction::Finalize(Place::whole(SlotId(1)))),
                    ],
                    Terminator::Jump(Edge::direct(BlockId(1))),
                ),
                block(
                    vec![],
                    Terminator::Exit {
                        unwind: 0,
                        value: None,
                    },
                ),
            ],
        };
        let proof = FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types))
            .run(&graph, state)
            .unwrap();
        assert_eq!(proof.exits.len(), 1);
        let output = &proof.exits[0].state;
        let address = output
            .path
            .lookup(output.bindings[&SlotId(0)])
            .unwrap()
            .address;
        assert_eq!(output.booleans[&address], 1);
    }
}

#[test]
fn unpack_consumes_a_definitive_wrapper_without_retaining_a_partial_region() {
    let mut h = Harness::new();
    let pair = h.pair();
    let first = h.label();
    let old = h.access(pair).unwrap().value.unwrap();
    let component = h.state.position(&old).unwrap().children()[&Component::Index(0)].address();
    let result = h
        .apply(Operation::Unpack {
            source: Region::whole(pair),
            destinations: BTreeMap::from([(Component::Index(0), first)]),
        })
        .unwrap();
    assert!(matches!(h.access(pair), Err(ValidationError::Inactive(_))));
    let pos = h.access(first).unwrap().value.unwrap();
    assert_eq!(pos.address, component);
    assert_eq!(
        h.state.position(&pos).unwrap().possession(),
        &Possession::Definitive
    );
    assert_eq!(
        result
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Destroy)
            .count(),
        2
    );
    assert!(!result.actions.iter().any(|a| a.kind == ActionKind::Retain));
}

#[test]
fn unpack_a_temporary_wrapper_keeps_exact_component_restitution() {
    let mut h = Harness::new();
    let pair = h.pair();
    let acquired = h.take(Region::whole(pair), TEMP);
    let first = h.label();
    h.apply(Operation::Unpack {
        source: Region::whole(acquired),
        destinations: BTreeMap::from([(Component::Index(0), first)]),
    })
    .unwrap();
    assert!(matches!(
        h.access(acquired),
        Err(ValidationError::Unavailable(_))
    ));
    assert_eq!(h.state.obligations().len(), 2);
    h.apply(Operation::Finalize {
        source: Region::whole(first),
    })
    .unwrap();
    h.apply(Operation::Finalize {
        source: Region::whole(acquired),
    })
    .unwrap();
    h.access(pair).unwrap();
    assert!(h.state.obligations().is_empty());
}

mod bounds;

#[test]
fn partial_boundary_rebase_retargets_available_child_debts_without_losing_outgoing_children() {
    let mut h = Harness::new();
    let x = h.create(h.text);
    let y = h.create(h.text);
    let left = h.take(Region::whole(x), TEMP);
    let right = h.take(Region::whole(y), TEMP);
    let wrapper = h.label();
    h.apply(Operation::Compose {
        destination: wrapper,
        ty: h.pair,
        components: BTreeMap::from([
            (Component::Index(0), Region::whole(left)),
            (Component::Index(1), Region::whole(right)),
        ]),
    })
    .unwrap();
    h.apply(Operation::EnterScope(h.child)).unwrap();
    let acquired = h.take(Region::whole(wrapper), TEMP);
    let selected = h.take(
        Region {
            label: acquired,
            path: vec![Component::Index(0)],
        },
        TEMP,
    );
    let survivor = h.label();
    h.exit(&[Survivor {
        source: Region::whole(selected),
        destination: survivor,
    }])
    .unwrap();
    h.finalize(survivor).unwrap();
    h.access(wrapper).unwrap();
    h.finalize(wrapper).unwrap();
    h.access(x).unwrap();
    h.access(y).unwrap();
    assert!(h.state.obligations().is_empty());
}
