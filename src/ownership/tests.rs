use super::*;
use crate::{
    ast::{BuiltinTypeKind, NodeId, ScopeId},
    symbol::{SymbolId, SymbolKind, SymbolTable},
    types::{Type, TypeId, TypeTable},
};
use std::collections::BTreeMap;

struct World {
    symbols: SymbolTable,
    root: ScopeId,
    child: ScopeId,
    grandchild: ScopeId,
    sibling: ScopeId,
    left: Component,
    right: Component,
    scalar: TypeId,
    opaque: TypeId,
    shape: ValueShape,
}

impl World {
    fn new() -> Self {
        let mut symbols = SymbolTable::new();
        let root = symbols.root_scope();
        let child = symbols.create_scope(root).unwrap();
        let grandchild = symbols.create_scope(child).unwrap();
        let sibling = symbols.create_scope(root).unwrap();
        let record = symbols
            .declare(root, "Record", SymbolKind::Struct, NodeId::new(0))
            .unwrap();
        let left = Component::Field(
            symbols
                .declare(root, "left", SymbolKind::Field, NodeId::new(1))
                .unwrap(),
        );
        let right = Component::Field(
            symbols
                .declare(root, "right", SymbolKind::Field, NodeId::new(2))
                .unwrap(),
        );
        let mut types = TypeTable::new();
        let scalar = types.intern(Type::Builtin(BuiltinTypeKind::U32)).unwrap();
        let opaque = types.intern(Type::Builtin(BuiltinTypeKind::Str)).unwrap();
        let pair = types.intern(Type::Tuple(vec![scalar, opaque])).unwrap();
        let record = types
            .intern(Type::Struct {
                symbol: record,
                arguments: vec![],
            })
            .unwrap();
        let shape = ValueShape {
            opaque: false,
            ty: record,
            children: BTreeMap::from([
                (
                    left,
                    ValueShape {
                        opaque: false,
                        ty: pair,
                        children: BTreeMap::from([
                            (Component::Index(0), ValueShape::leaf(scalar)),
                            (Component::Index(1), ValueShape::leaf(opaque)),
                        ]),
                    },
                ),
                (right, ValueShape::leaf(scalar)),
            ]),
        };
        Self {
            symbols,
            root,
            child,
            grandchild,
            sibling,
            left,
            right,
            scalar,
            opaque,
            shape,
        }
    }
}

fn install(ids: &mut OwnershipIdentities, state: &mut PathState, shape: &ValueShape) -> Owner {
    let label = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(10)));
    let tree = ids.tree(shape);
    let address = tree.address();
    let owner = ids.owner(state.current_scope(), label, tree).unwrap();
    let mut stack = OwnerStack::new(address);
    stack.push(owner.clone()).unwrap();
    state.current_mut().bind(label, address).unwrap();
    state.current_mut().set_stack(address, stack).unwrap();
    owner
}

#[test]
fn binding_instances_use_resolved_origins_and_fresh_identity() {
    let mut w = World::new();
    let outer = w
        .symbols
        .declare(w.root, "x", SymbolKind::Variable, NodeId::new(3))
        .unwrap();
    let inner = w
        .symbols
        .declare(w.child, "x", SymbolKind::Variable, NodeId::new(4))
        .unwrap();
    let mut ids = OwnershipIdentities::new();
    let a = ids.fresh_label(LabelOrigin::Binding(outer));
    let b = ids.fresh_label(LabelOrigin::Binding(inner));
    let rebound = ids.fresh_label(LabelOrigin::Binding(outer));
    assert_ne!(a, b);
    assert_ne!(a, rebound);
    assert_eq!(ids.label_origin(a), Some(LabelOrigin::Binding(outer)));
    assert_eq!(ids.label_origin(rebound), ids.label_origin(a));
}

#[test]
fn independent_values_have_distinct_storage_with_the_same_type_and_shape() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let a = ids.tree(&w.shape);
    let b = ids.tree(&w.shape);
    assert_ne!(a.address(), b.address());
    assert_ne!(
        a.at(&[w.left]).unwrap().address(),
        b.at(&[w.left]).unwrap().address()
    );
    assert_eq!(ids.address(a.address()).unwrap().ty, w.shape.ty);
    assert_eq!(ids.address(b.address()).unwrap().ty, w.shape.ty);
    assert_eq!(ids.address(a.address()).unwrap().parent, None);
}

#[test]
fn projections_are_canonical_and_preserve_structural_parentage() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let tree = ids.tree(&w.shape);
    let left = tree.at(&[w.left]).unwrap().address();
    let selected = tree.at(&[w.left, Component::Index(0)]).unwrap().address();
    assert_eq!(
        ids.project(left, Component::Index(0), w.scalar),
        Ok(selected)
    );
    assert_eq!(
        ids.address(selected).unwrap().parent,
        Some((left, Component::Index(0)))
    );
    assert_ne!(selected, tree.at(&[w.right]).unwrap().address());
    let before = format!("{ids:?}");
    assert_eq!(
        ids.project(left, Component::Index(0), w.opaque),
        Err(StateError::ConflictingProjectionType {
            existing: w.scalar,
            requested: w.opaque,
        })
    );
    assert_eq!(format!("{ids:?}"), before);
}

#[test]
fn selected_regions_retain_one_evaluation_identity_without_assuming_disjointness() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let container = ids.fresh_address(w.opaque);
    let origin = NodeId::new(30);
    let first = ids.fresh_selection(origin);
    let second = ids.fresh_selection(origin);
    assert_ne!(first, second);
    assert_eq!(ids.selection_origin(first), Some(origin));
    let selected = ids
        .project(container, Component::Selected(first), w.scalar)
        .unwrap();
    assert_eq!(
        ids.project(container, Component::Selected(first), w.scalar),
        Ok(selected)
    );
    assert_eq!(
        ids.address(selected).unwrap().parent,
        Some((container, Component::Selected(first)))
    );
}

#[test]
fn full_mirrors_include_available_components_and_stop_at_opaque_leaves() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let tree = ids.tree(&w.shape);
    assert_eq!(tree.nodes().count(), 5);
    assert!(
        tree.nodes()
            .all(|node| node.availability() == Availability::Available)
    );
    let opaque = tree.at(&[w.left, Component::Index(1)]).unwrap();
    assert!(opaque.children().is_empty());
    assert_eq!(ids.address(opaque.address()).unwrap().ty, w.opaque);
}

#[test]
fn partial_marks_propagate_and_independent_missing_regions_survive_restoration() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let mut tree = ids.tree(&w.shape);
    let nested = [w.left, Component::Index(0)];
    tree.mark_unavailable(&nested, None).unwrap();
    tree.mark_unavailable(&[w.right], None).unwrap();
    assert_eq!(tree.availability(), Availability::Partial);
    assert_eq!(
        tree.at(&[w.left]).unwrap().availability(),
        Availability::Partial
    );
    assert_eq!(
        tree.effective_availability(&[w.left, Component::Index(1)]),
        Ok(Availability::Available)
    );
    tree.clear_unavailable(&nested).unwrap();
    assert_eq!(
        tree.at(&[w.left]).unwrap().availability(),
        Availability::Available
    );
    assert_eq!(tree.availability(), Availability::Partial);
    assert_eq!(
        tree.at(&[w.right]).unwrap().availability(),
        Availability::Transferred
    );
    tree.clear_unavailable(&[w.right]).unwrap();
    assert_eq!(tree.availability(), Availability::Available);
}

#[test]
fn transferred_ancestors_block_children_and_clearing_does_not_erase_nested_marks() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let mut tree = ids.tree(&w.shape);
    tree.mark_unavailable(&[w.left], None).unwrap();
    let child = [w.left, Component::Index(1)];
    assert_eq!(
        tree.at(&child).unwrap().availability(),
        Availability::Available
    );
    assert_eq!(
        tree.effective_availability(&child),
        Ok(Availability::Transferred)
    );
    tree.mark_unavailable(&[w.left, Component::Index(0)], None)
        .unwrap();
    tree.clear_unavailable(&[w.left]).unwrap();
    assert_eq!(
        tree.at(&[w.left]).unwrap().availability(),
        Availability::Partial
    );
    assert_eq!(
        tree.effective_availability(&child),
        Ok(Availability::Available)
    );
}

#[test]
fn inherited_read_flags_are_effective_on_descendants_but_not_independent_values() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let mut tree = ids.tree(&w.shape);
    tree.set_read(&[w.left], true).unwrap();
    assert_eq!(
        tree.effective_read(&[w.left, Component::Index(0)]),
        Ok(true)
    );
    assert_eq!(tree.effective_read(&[w.right]), Ok(false));
    tree.set_read(&[], true).unwrap();
    tree.set_read(&[w.left], false).unwrap();
    assert_eq!(
        tree.effective_read(&[w.left, Component::Index(0)]),
        Ok(true)
    );
    let independent = ids.tree(&ValueShape::leaf(w.scalar));
    assert_eq!(independent.effective_read(&[]), Ok(false));
    assert_eq!(independent.possession(), &Possession::Definitive);
}

#[test]
fn malformed_tree_edits_leave_marks_relations_and_restrictions_unchanged() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let mut tree = ids.tree(&w.shape);
    tree.mark_unavailable(&[w.right], None).unwrap();
    let before = tree.clone();
    let missing = [w.left, Component::Index(99)];
    let expected = Err(StateError::UnknownPath(missing.to_vec()));
    assert_eq!(tree.mark_unavailable(&missing, None), expected);
    assert_eq!(tree.clear_unavailable(&missing), expected);
    assert_eq!(
        tree.set_possession(&missing, Possession::Definitive),
        expected
    );
    assert_eq!(tree.set_read(&missing, true), expected);
    assert_eq!(
        tree.effective_availability(&missing),
        Err(StateError::UnknownPath(missing.to_vec()))
    );
    assert_eq!(tree, before);
}

#[test]
fn stack_order_and_stable_positions_survive_compaction() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let mut state = PathState::new(&w.symbols);
    let first = install(&mut ids, &mut state, &w.shape);
    let root = first.tree().address();
    let mut later = vec![];
    for _ in 0..2 {
        let label = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(20)));
        let owner = ids.owner(w.root, label, first.tree().clone()).unwrap();
        state
            .current_mut()
            .stack_mut(root)
            .unwrap()
            .push(owner.clone())
            .unwrap();
        later.push(owner);
    }
    let mut last_position = later[1].position();
    last_position.path = vec![w.left, Component::Index(1)];
    let expected_address = state.position(&last_position).unwrap().address();
    let stack = state.current_mut().stack_mut(root).unwrap();
    assert_eq!(
        stack.entries().iter().map(Owner::id).collect::<Vec<_>>(),
        vec![first.id(), later[0].id(), later[1].id()]
    );
    assert_eq!(stack.remove(later[0].id()), Some(later[0].clone()));
    assert_eq!(stack.active().unwrap().id(), later[1].id());
    assert_eq!(
        state.position(&last_position).unwrap().address(),
        expected_address
    );
}

#[test]
fn invalid_stack_updates_and_duplicate_bindings_are_transactional() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let mut state = PathState::new(&w.symbols);
    let first = install(&mut ids, &mut state, &w.shape);
    let other = install(&mut ids, &mut state, &ValueShape::leaf(w.scalar));
    let address = first.tree().address();
    let stack = state.current_mut().stack_mut(address).unwrap();
    let before = stack.clone();
    assert_eq!(
        stack.push(first.clone()),
        Err(StateError::DuplicateOwner(first.id()))
    );
    assert!(matches!(
        stack.push(other.clone()),
        Err(StateError::StackAddressMismatch { .. })
    ));
    assert_eq!(*stack, before);
    let before = state.clone();
    assert!(matches!(
        state
            .current_mut()
            .set_stack(address, OwnerStack::new(other.tree().address())),
        Err(StateError::StackAddressMismatch { .. })
    ));
    assert_eq!(
        state
            .current_mut()
            .bind(first.label(), other.tree().address()),
        Err(StateError::LabelAlreadyBound(first.label()))
    );
    assert_eq!(state, before);
    let mut empty = OwnerStack::new(address);
    assert!(matches!(
        empty.push(other),
        Err(StateError::StackAddressMismatch { .. })
    ));
    assert!(empty.entries().is_empty());
}

#[test]
fn entering_a_scope_reuses_the_existing_hierarchy_and_starts_with_empty_maps() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let mut state = PathState::new(&w.symbols);
    let owner = install(&mut ids, &mut state, &w.shape);
    state.enter_scope(&w.symbols, w.child).unwrap();
    assert!(state.current().labels().is_empty());
    assert!(state.current().owners().is_empty());
    let inherited = state.lookup(owner.label()).unwrap();
    assert_eq!(inherited.binding_scope, w.root);
    assert_eq!(inherited.owners.unwrap().scope, w.root);
    assert_eq!(inherited.address, owner.tree().address());
    assert_eq!(state.scopes()[1].scope(), w.child);
}

#[test]
fn invalid_or_non_child_scope_entries_leave_the_entire_path_unchanged() {
    let w = World::new();
    let mut state = PathState::new(&w.symbols);
    let before = state.clone();
    assert_eq!(
        state.enter_scope(&w.symbols, w.grandchild),
        Err(StateError::NotChildScope {
            scope: w.grandchild,
            parent: w.root
        })
    );
    let invalid = ScopeId::new(100);
    assert_eq!(
        state.enter_scope(&w.symbols, invalid),
        Err(StateError::InvalidScope(invalid))
    );
    assert_eq!(state, before);
    state.enter_scope(&w.symbols, w.child).unwrap();
    let before = state.clone();
    assert_eq!(
        state.enter_scope(&w.symbols, w.sibling),
        Err(StateError::NotChildScope {
            scope: w.sibling,
            parent: w.child
        })
    );
    assert_eq!(state, before);
}

#[test]
fn a_local_recipient_stack_masks_an_ancestor_without_removing_its_binding_or_target() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let mut state = PathState::new(&w.symbols);
    let first = install(&mut ids, &mut state, &w.shape);
    let address = first.tree().address();
    state.enter_scope(&w.symbols, w.child).unwrap();
    let label = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(40)));
    let mut tree = first.tree().clone();
    let target = RestitutionTarget {
        position: first.position(),
    };
    tree.set_possession(&[], Possession::Temporary(target.clone()))
        .unwrap();
    let recipient = ids.owner(w.child, label, tree).unwrap();
    let mut stack = OwnerStack::new(address);
    stack.push(recipient.clone()).unwrap();
    state.current_mut().bind(label, address).unwrap();
    state.current_mut().set_stack(address, stack).unwrap();
    assert_eq!(state.lookup(first.label()).unwrap().address, address);
    let view = state.lookup(first.label()).unwrap().owners.unwrap();
    assert_eq!(view.scope, w.child);
    assert_eq!(view.stack.active().unwrap().id(), recipient.id());
    assert_ne!(view.stack.active().unwrap().label(), first.label());
    assert_eq!(state.position(&target.position), Some(first.tree()));
    assert_eq!(
        state.obligations(),
        vec![RestitutionObligation {
            holder: recipient.position(),
            target: &target
        }]
    );
}

#[test]
fn materialization_preserves_inherited_partial_state_and_logical_owner_identity() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let mut state = PathState::new(&w.symbols);
    let owner = install(&mut ids, &mut state, &w.shape);
    let address = owner.tree().address();
    state
        .current_mut()
        .stack_mut(address)
        .unwrap()
        .get_mut(owner.id())
        .unwrap()
        .tree_mut()
        .mark_unavailable(&[w.left, Component::Index(0)], None)
        .unwrap();
    let parent = state.scopes()[0].clone();
    state.enter_scope(&w.symbols, w.child).unwrap();
    let local = state
        .materialize_stack(address)
        .unwrap()
        .get_mut(owner.id())
        .unwrap();
    assert_eq!(local.id(), owner.id());
    assert_eq!(local.scope(), w.root);
    assert_eq!(local.tree().availability(), Availability::Partial);
    local.tree_mut().mark_unavailable(&[w.right], None).unwrap();
    assert_eq!(state.scopes()[0], parent);
    state.enter_scope(&w.symbols, w.grandchild).unwrap();
    let view = state.lookup(owner.label()).unwrap().owners.unwrap();
    assert_eq!(view.scope, w.child);
    assert_eq!(
        view.stack
            .active()
            .unwrap()
            .tree()
            .at(&[w.right])
            .unwrap()
            .availability(),
        Availability::Transferred
    );
}

#[test]
fn explicit_empty_and_consumed_local_views_never_fall_back_to_available_ancestors() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let mut state = PathState::new(&w.symbols);
    let owner = install(&mut ids, &mut state, &w.shape);
    let address = owner.tree().address();
    state.enter_scope(&w.symbols, w.child).unwrap();
    state
        .materialize_stack(address)
        .unwrap()
        .get_mut(owner.id())
        .unwrap()
        .tree_mut()
        .mark_unavailable(&[], None)
        .unwrap();
    assert_eq!(
        state
            .lookup(owner.label())
            .unwrap()
            .owners
            .unwrap()
            .stack
            .active()
            .unwrap()
            .tree()
            .availability(),
        Availability::Transferred
    );
    state
        .current_mut()
        .set_stack(address, OwnerStack::new(address))
        .unwrap();
    state.enter_scope(&w.symbols, w.grandchild).unwrap();
    let view = state.lookup(owner.label()).unwrap().owners.unwrap();
    assert_eq!(view.scope, w.child);
    assert!(view.stack.active().is_none());
    assert_eq!(
        state.scopes()[0].ownership().owners()[&address]
            .active()
            .unwrap()
            .tree()
            .availability(),
        Availability::Available
    );
    assert!(state.materialize_stack(address).unwrap().active().is_none());
}

#[test]
fn missing_materialization_is_an_error_without_creating_a_tombstone() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let mut state = PathState::new(&w.symbols);
    let untracked = ids.fresh_address(w.scalar);
    let before = state.clone();
    assert_eq!(
        state.materialize_stack(untracked),
        Err(StateError::MissingStack(untracked))
    );
    assert_eq!(state, before);
}

#[test]
fn path_forks_have_independent_maps_stacks_mirrors_and_fresh_allocation_events() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let mut initial = PathState::new(&w.symbols);
    let owner = install(&mut ids, &mut initial, &w.shape);
    initial.enter_scope(&w.symbols, w.child).unwrap();
    let mut left = initial.clone();
    let mut right = initial.clone();
    left.materialize_stack(owner.tree().address())
        .unwrap()
        .get_mut(owner.id())
        .unwrap()
        .tree_mut()
        .mark_unavailable(&[w.left], None)
        .unwrap();
    let a = install(&mut ids, &mut left, &ValueShape::leaf(w.scalar));
    let b = install(&mut ids, &mut right, &ValueShape::leaf(w.scalar));
    assert_ne!(a.id(), b.id());
    assert_ne!(a.label(), b.label());
    assert_ne!(a.tree().address(), b.tree().address());
    assert!(right.lookup(a.label()).is_none());
    assert!(initial.lookup(b.label()).is_none());
    assert_eq!(
        right
            .stack(owner.tree().address())
            .unwrap()
            .stack
            .active()
            .unwrap()
            .tree()
            .availability(),
        Availability::Available
    );
    assert!(initial.current().owners().is_empty());
    assert!(format!("{left:#?}").contains("Partial"));
}

#[test]
fn component_obligations_have_exact_targets_separate_from_conservative_marks() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let mut state = PathState::new(&w.symbols);
    let source = install(&mut ids, &mut state, &w.shape);
    let receiver = install(&mut ids, &mut state, &w.shape);
    let selection = ids.fresh_selection(NodeId::new(80));
    let mut exact = source.position();
    exact.path = vec![w.left, Component::Index(1), Component::Selected(selection)];
    let target = RestitutionTarget {
        position: exact.clone(),
    };
    let mut recipient_position = receiver.position();
    recipient_position.path = vec![w.right];
    state
        .current_mut()
        .stack_mut(receiver.tree().address())
        .unwrap()
        .get_mut(receiver.id())
        .unwrap()
        .tree_mut()
        .set_possession(&[w.right], Possession::Temporary(target.clone()))
        .unwrap();
    state
        .current_mut()
        .stack_mut(source.tree().address())
        .unwrap()
        .get_mut(source.id())
        .unwrap()
        .tree_mut()
        .mark_unavailable(
            &[w.left, Component::Index(1)],
            Some(recipient_position.clone()),
        )
        .unwrap();
    let obligations = state.obligations();
    assert_eq!(
        obligations,
        vec![RestitutionObligation {
            holder: recipient_position,
            target: &target
        }]
    );
    assert_eq!(obligations[0].target.position, exact);
    assert!(state.position(&exact).is_none()); // runtime destination, not a static mirror child
    assert_eq!(ids.selection_origin(selection), Some(NodeId::new(80)));
    let source = state
        .stack(source.tree().address())
        .unwrap()
        .stack
        .active()
        .unwrap();
    assert_eq!(source.tree().availability(), Availability::Partial);
    assert_eq!(
        source
            .tree()
            .at(&[w.left, Component::Index(1)])
            .unwrap()
            .transfer(),
        Some(&obligations[0].holder)
    );
}

#[test]
fn overlays_do_not_duplicate_debts_or_lose_debts_of_distinct_predecessors() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let mut state = PathState::new(&w.symbols);
    let source = install(&mut ids, &mut state, &w.shape);
    let previous = install(&mut ids, &mut state, &w.shape);
    let first_target = RestitutionTarget {
        position: previous.position(),
    };
    state
        .current_mut()
        .stack_mut(source.tree().address())
        .unwrap()
        .get_mut(source.id())
        .unwrap()
        .tree_mut()
        .set_possession(&[], Possession::Temporary(first_target.clone()))
        .unwrap();
    state.enter_scope(&w.symbols, w.child).unwrap();
    state.materialize_stack(source.tree().address()).unwrap();
    assert_eq!(state.obligations().len(), 1);
    let second_target = RestitutionTarget {
        position: source.position(),
    };
    let label = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(90)));
    let mut tree = source.tree().clone();
    tree.set_possession(&[], Possession::Temporary(second_target.clone()))
        .unwrap();
    let recipient = ids.owner(w.child, label, tree).unwrap();
    let mut stack = OwnerStack::new(source.tree().address());
    stack.push(recipient.clone()).unwrap();
    state
        .current_mut()
        .set_stack(source.tree().address(), stack)
        .unwrap();
    let obligations = state.obligations();
    assert_eq!(obligations.len(), 2);
    assert!(obligations.contains(&RestitutionObligation {
        holder: source.position(),
        target: &first_target
    }));
    assert!(obligations.contains(&RestitutionObligation {
        holder: recipient.position(),
        target: &second_target
    }));
}

#[test]
fn missing_positions_are_not_recovered_by_matching_labels_or_storage() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let mut state = PathState::new(&w.symbols);
    let owner = install(&mut ids, &mut state, &w.shape);
    let mut invalid = owner.position();
    invalid.scope = w.child;
    assert!(state.position(&invalid).is_none());
    invalid = owner.position();
    invalid.path = vec![Component::Field(SymbolId::new(999))];
    assert!(state.position(&invalid).is_none());
    state
        .current_mut()
        .stack_mut(owner.tree().address())
        .unwrap()
        .remove(owner.id())
        .unwrap();
    assert!(state.position(&owner.position()).is_none());
    assert!(
        state
            .lookup(owner.label())
            .unwrap()
            .owners
            .unwrap()
            .stack
            .active()
            .is_none()
    );
}

#[test]
fn mixed_nested_possessions_keep_independent_targets_and_definitive_components() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let mut state = PathState::new(&w.symbols);
    let first = install(&mut ids, &mut state, &ValueShape::leaf(w.scalar));
    let second = install(&mut ids, &mut state, &ValueShape::leaf(w.opaque));
    let aggregate = install(&mut ids, &mut state, &w.shape);
    let first_target = RestitutionTarget {
        position: first.position(),
    };
    let second_target = RestitutionTarget {
        position: second.position(),
    };
    let tree = state
        .current_mut()
        .stack_mut(aggregate.tree().address())
        .unwrap()
        .get_mut(aggregate.id())
        .unwrap()
        .tree_mut();
    tree.set_possession(
        &[w.left, Component::Index(0)],
        Possession::Temporary(first_target.clone()),
    )
    .unwrap();
    tree.set_possession(
        &[w.left, Component::Index(1)],
        Possession::Temporary(second_target.clone()),
    )
    .unwrap();
    assert_eq!(tree.possession(), &Possession::Definitive);
    assert_eq!(
        tree.at(&[w.right]).unwrap().possession(),
        &Possession::Definitive
    );
    let obligations = state.obligations();
    assert_eq!(obligations.len(), 2);
    let mut a = aggregate.position();
    a.path = vec![w.left, Component::Index(0)];
    let mut b = aggregate.position();
    b.path = vec![w.left, Component::Index(1)];
    assert!(obligations.contains(&RestitutionObligation {
        holder: a,
        target: &first_target
    }));
    assert!(obligations.contains(&RestitutionObligation {
        holder: b,
        target: &second_target
    }));
}

#[test]
fn composition_preserves_existing_region_identity_links_restrictions_and_marks() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let mut state = PathState::new(&w.symbols);
    let source = install(&mut ids, &mut state, &w.shape);
    let target = RestitutionTarget {
        position: source.position(),
    };
    let mut captured = source.tree().clone();
    captured
        .set_possession(&[], Possession::Temporary(target.clone()))
        .unwrap();
    captured.set_read(&[], true).unwrap();
    captured.mark_unavailable(&[w.right], None).unwrap();
    let owned = ids.tree(&ValueShape::leaf(w.scalar));
    let owned_address = owned.address();
    let aggregate = ids
        .compose(
            w.shape.ty,
            BTreeMap::from([(w.left, captured.clone()), (w.right, owned)]),
        )
        .unwrap();
    assert_ne!(aggregate.address(), source.tree().address());
    assert_eq!(aggregate.at(&[w.left]), Some(&captured));
    assert_eq!(aggregate.at(&[w.right]).unwrap().address(), owned_address);
    assert_eq!(aggregate.availability(), Availability::Partial);
    assert_eq!(
        ids.project(aggregate.address(), w.left, w.shape.ty),
        Ok(source.tree().address())
    );
    assert_eq!(ids.address(source.tree().address()).unwrap().parent, None);
    assert_eq!(
        aggregate.effective_read(&[w.left, w.left, Component::Index(0)]),
        Ok(true)
    );
    assert_eq!(aggregate.effective_read(&[w.right]), Ok(false));
    let label = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(100)));
    let owner = ids.owner(w.root, label, aggregate).unwrap();
    let address = owner.tree().address();
    let mut stack = OwnerStack::new(address);
    stack.push(owner.clone()).unwrap();
    state.current_mut().set_stack(address, stack).unwrap();
    let mut holder = owner.position();
    holder.path = vec![w.left];
    assert!(state.obligations().contains(&RestitutionObligation {
        holder,
        target: &target
    }));
}

#[test]
fn suspended_mirrors_do_not_duplicate_contained_obligations_of_the_active_owner() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let mut state = PathState::new(&w.symbols);
    let previous = install(&mut ids, &mut state, &ValueShape::leaf(w.scalar));
    let source = install(&mut ids, &mut state, &w.shape);
    let nested_path = vec![w.left, Component::Index(0)];
    let nested_target = RestitutionTarget {
        position: previous.position(),
    };
    let source_tree = state
        .current_mut()
        .stack_mut(source.tree().address())
        .unwrap()
        .get_mut(source.id())
        .unwrap()
        .tree_mut();
    source_tree
        .set_possession(&nested_path, Possession::Temporary(nested_target.clone()))
        .unwrap();
    let mut tree = source_tree.clone();
    let root_target = RestitutionTarget {
        position: source.position(),
    };
    tree.set_possession(&[], Possession::Temporary(root_target.clone()))
        .unwrap();
    let label = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(110)));
    let recipient = ids.owner(w.root, label, tree).unwrap();
    state
        .current_mut()
        .stack_mut(source.tree().address())
        .unwrap()
        .push(recipient.clone())
        .unwrap();
    let obligations = state.obligations();
    assert_eq!(obligations.len(), 2);
    assert!(obligations.contains(&RestitutionObligation {
        holder: recipient.position(),
        target: &root_target
    }));
    let mut holder = recipient.position();
    holder.path = nested_path;
    assert!(obligations.contains(&RestitutionObligation {
        holder,
        target: &nested_target
    }));
}

#[test]
fn transferred_subtrees_carry_their_contained_obligations_in_the_receiving_mirror() {
    let w = World::new();
    let mut ids = OwnershipIdentities::new();
    let mut state = PathState::new(&w.symbols);
    let previous = install(&mut ids, &mut state, &ValueShape::leaf(w.scalar));
    let source = install(&mut ids, &mut state, &w.shape);
    let nested_target = RestitutionTarget {
        position: previous.position(),
    };
    let source_tree = state
        .current_mut()
        .stack_mut(source.tree().address())
        .unwrap()
        .get_mut(source.id())
        .unwrap()
        .tree_mut();
    source_tree
        .set_possession(
            &[w.left, Component::Index(0)],
            Possession::Temporary(nested_target.clone()),
        )
        .unwrap();
    let mut tree = source_tree.at(&[w.left]).unwrap().clone();
    let mut region = source.position();
    region.path = vec![w.left];
    let root_target = RestitutionTarget { position: region };
    tree.set_possession(&[], Possession::Temporary(root_target.clone()))
        .unwrap();
    let address = tree.address();
    let label = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(120)));
    let recipient = ids.owner(w.root, label, tree).unwrap();
    source_tree
        .mark_unavailable(&[w.left], Some(recipient.position()))
        .unwrap();
    let mut stack = OwnerStack::new(address);
    stack.push(recipient.clone()).unwrap();
    state.current_mut().set_stack(address, stack).unwrap();
    let obligations = state.obligations();
    assert_eq!(obligations.len(), 2);
    assert!(obligations.contains(&RestitutionObligation {
        holder: recipient.position(),
        target: &root_target
    }));
    let mut holder = recipient.position();
    holder.path = vec![Component::Index(0)];
    assert!(obligations.contains(&RestitutionObligation {
        holder,
        target: &nested_target
    }));
}
