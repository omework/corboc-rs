//! Region relationships shared by projection, access, copy and acquisition.
//! An index is a captured component coordinate, never a proof of disjointness
//! merely because another evaluation received a different selection identity.
use super::*;
use crate::types::Type;

/// Empty interval selections have a live identity/restitution link but cover
/// no bytes of their parent. Shared by overlap and current-availability queries.
pub(crate) fn component_is_empty(
    ids: &impl identities::PositionIdentities,
    component: Component,
) -> bool {
    match component {
        Component::Interval(range, _) => range.is_empty(),
        Component::Selected(selection) | Component::Element(selection) => {
            matches!(ids.selection_region(selection), Some(SelectionRegion::Bytes(Some(range))) if range.is_empty())
        }
        _ => false,
    }
}

impl OwnershipIdentities {
    /// The same logical coordinate drives disjointness and exact byte requests.
    /// A dynamic index with no numeric proof can overlap any nonempty request.
    pub(crate) fn component_selection(&self, component: Component) -> Option<SelectionRegion> {
        match component {
            Component::Index(index) => Some(SelectionRegion::Element(Some(index))),
            Component::Interval(range, _) => Some(SelectionRegion::Bytes(Some(range))),
            Component::Selected(selection) | Component::Element(selection) => Some(
                self.selection_region(selection)
                    .unwrap_or(SelectionRegion::Element(None)),
            ),
            _ => None,
        }
    }
}

impl Engine<'_> {
    #[cfg(test)]
    pub(super) fn check_region_pair(
        &self,
        tree: &OwnershipTree,
        left: Component,
        right: Component,
    ) -> Result<(), ValidationError> {
        self.check_region_pair_type(self.type_of(tree)?, left, right)
    }

    /// The region relationship is independent of the current-state container.
    /// Both concrete and guarded primitive queries use this exact rule.
    pub(super) fn check_region_pair_type(
        &self,
        parent_type: crate::types::TypeId,
        left: Component,
        right: Component,
    ) -> Result<(), ValidationError> {
        let a = self.ids.component_selection(left);
        let b = self.ids.component_selection(right);
        if component_is_empty(self.ids, left) || component_is_empty(self.ids, right) {
            return Ok(());
        }
        if left == right {
            return Err(ValidationError::OverlappingRegions);
        }
        let overlap = match (a, b) {
            (None, None) => Some(false),
            (Some(SelectionRegion::Element(Some(a))), Some(SelectionRegion::Element(Some(b)))) => {
                Some(a == b)
            }
            (Some(SelectionRegion::Bytes(Some(a))), Some(SelectionRegion::Bytes(Some(b)))) => {
                Some(a.overlaps(b))
            }
            (
                Some(SelectionRegion::Element(Some(index))),
                Some(SelectionRegion::Bytes(Some(range))),
            )
            | (
                Some(SelectionRegion::Bytes(Some(range))),
                Some(SelectionRegion::Element(Some(index))),
            ) => {
                let byte_storage = matches!(self.types.get(parent_type),
                    Some(Type::Sequence(element)) if matches!(self.types.get(*element), Some(Type::Builtin(crate::ast::BuiltinTypeKind::U8))));
                byte_storage.then_some(range.start <= index && index < range.end)
            }
            _ => None,
        };
        match overlap {
            Some(false) => Ok(()),
            Some(true) => Err(ValidationError::OverlappingRegions),
            None => Err(ValidationError::UnprovenDisjointness),
        }
    }

    #[cfg(test)]
    pub(super) fn check_sibling_regions(
        &self,
        tree: &OwnershipTree,
        requested: Component,
    ) -> Result<(), ValidationError> {
        for (&component, child) in tree.children() {
            if component != requested && child.availability() != Availability::Available {
                self.check_region_pair(tree, requested, component)?;
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn selection_parent<'s>(
        &self,
        state: &'s PathState,
        source: &Region,
    ) -> Result<(OwnershipPosition, &'s OwnershipTree), ValidationError> {
        let owner = state
            .lookup(source.label)
            .and_then(|v| v.owners)
            .and_then(|v| v.stack.active())
            .filter(|o| o.label() == source.label)
            .ok_or_else(|| ValidationError::Inactive(source.clone()))?;
        if owner.tree().effective_availability(&source.path)? == Availability::Transferred {
            return Err(ValidationError::Unavailable(source.clone()));
        }
        let mut tree = owner.tree();
        for component in &source.path {
            self.check_sibling_regions(tree, *component)?;
            tree = tree
                .children()
                .get(component)
                .ok_or_else(|| StateError::UnknownPath(source.path.clone()))?;
        }
        if tree.is_initializing() || tree.initialization() != Initialization::Initialized {
            return Err(ValidationError::InitializationInProgress(source.clone()));
        }
        let mut position = owner.position();
        position.path = source.path.clone();
        Ok((position, tree))
    }

    /// A read acquisition cannot change stored ownership facts. Drop only free
    /// metadata introduced by that ending acquisition, preserving predecessor
    /// selections still used by a surrounding expression/assignment.
    #[cfg(test)]
    pub(super) fn prune_read_projections(
        tree: &mut OwnershipTree,
        predecessor: &OwnershipTree,
    ) -> Result<(), StateError> {
        fn collect(
            tree: &OwnershipTree,
            old: Option<&OwnershipTree>,
            path: &mut Vec<Component>,
            remove: &mut Vec<Vec<Component>>,
        ) {
            for (&component, child) in tree.children() {
                let prior = old.and_then(|node| node.children().get(&component));
                path.push(component);
                if prior.is_none()
                    && matches!(component, Component::Selected(_) | Component::Interval(..))
                    && child.is_free_view()
                {
                    remove.push(path.clone());
                } else {
                    collect(child, prior, path, remove);
                }
                path.pop();
            }
        }
        let mut remove = vec![];
        collect(tree, Some(predecessor), &mut vec![], &mut remove);
        for mut path in remove {
            let component = path.pop().unwrap();
            tree.remove_component(&path, component)?;
        }
        Ok(())
    }

    /// Finish an evaluated scalar lvalue after its write. This drops only an
    /// unused projection record, never a stored element, value or acquisition.
    /// Predecessor receipts can still belong to an enclosing expression.
    #[cfg(test)]
    pub(super) fn finish_scalar_projection(
        &self,
        state: &mut PathState,
        position: &OwnershipPosition,
    ) -> Result<(), ValidationError> {
        let Some(Component::Selected(_)) = position.path.last() else {
            return Ok(());
        };
        let Some(tree) = state.position(position) else {
            return Ok(());
        };
        if !self.is_scalar(self.type_of(tree)?) || !tree.is_free_view() {
            return Ok(());
        }
        let mut root = position.clone();
        root.path.clear();
        let root_tree = state
            .position(&root)
            .ok_or_else(|| ValidationError::DanglingTarget(root.clone()))?;
        for depth in 0..position.path.len() {
            if let Some(node) = root_tree.at(&position.path[..depth])
                && let Possession::Temporary(origin) = node.possession()
            {
                let mut prior = origin.position.clone();
                prior.path.extend_from_slice(&position.path[depth..]);
                if state.position(&prior).is_some() {
                    return Ok(());
                }
            }
        }
        let mut parent = position.path.clone();
        let component = parent.pop().unwrap();
        self.owner_tree_mut(state, position)?
            .remove_component(&parent, component)?;
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn select_element(
        &mut self,
        state: &mut PathState,
        source: &Region,
        index: Option<u64>,
        selection: SelectionId,
        shape: &ValueShape,
    ) -> Result<Transition, ValidationError> {
        self.ids
            .record_selection_region(selection, SelectionRegion::Element(index))?;
        let (position, tree) = self.selection_parent(state, source)?;
        let Some(Type::Sequence(element)) = self.types.get(self.type_of(tree)?) else {
            return Err(ValidationError::InvalidType(self.type_of(tree)?));
        };
        if *element != shape.ty {
            return Err(ValidationError::TypeMismatch {
                expected: *element,
                actual: shape.ty,
            });
        }
        let scalar = self.is_scalar(*element);
        // A stored child is its actual identity and may carry nested debts.
        // Until conditional identities are represented, never substitute a
        // default shape for an ambiguously selected stored composite.
        if !scalar
            && (index.is_none()
                || tree
                    .children()
                    .keys()
                    .any(|component| matches!(component, Component::Element(_))))
        {
            return Err(ValidationError::ImplementationGap(
                "dynamic sequence selection requires the exact stored item identity".into(),
            ));
        }
        // Dynamic coordinates require the saved checked-address operation even
        // when this abstract path has a known empty extent. A surrounding
        // runtime guard may make the access unreachable. Known literal indices
        // are checked below; never invent numeric bounds for a runtime index.
        let byte_storage = matches!(
            self.types.get(*element),
            Some(Type::Builtin(crate::ast::BuiltinTypeKind::U8))
        );
        let bounds = if byte_storage {
            index
                .map(|index| {
                    let end = index.checked_add(1).ok_or(BoundsError::Overflow)?;
                    tree.bounds().narrow(ByteRange::new(index, end)?)
                })
                .transpose()
                .map_err(ValidationError::Bounds)?
        } else {
            None
        };
        if let Some(index) = index {
            index
                .checked_add(1)
                .ok_or(ValidationError::Bounds(BoundsError::Overflow))?;
            if tree.initialized_elements().is_some_and(|len| index >= len) {
                return Err(ValidationError::Bounds(BoundsError::OutOfBounds));
            }
        }
        let component = index.and_then(|index| {
            if tree.children().contains_key(&Component::Index(index)) { return Some(Component::Index(index)); }
            tree.children().keys().find(|component| matches!(component, Component::Selected(s) if self.ids.selection_region(*s) == Some(SelectionRegion::Element(Some(index))))).copied()
        }).unwrap_or(Component::Selected(selection));
        self.check_sibling_regions(tree, component)?;
        if let Some(child) = tree.children().get(&component) {
            if child.availability() == Availability::Transferred {
                return Err(ValidationError::OverlappingRegions);
            }
        } else {
            let mut child = self.ids.component_tree(tree.address(), component, shape)?;
            if let Some(bounds) = bounds {
                child.set_bounds(&[], bounds)?;
            }
            self.owner_tree_mut(state, &position)?
                .insert(&source.path, component, child)?;
        }
        let mut selected = position;
        selected.path.push(component);
        let child = state.position(&selected).unwrap();
        Ok(Transition {
            actions: vec![self.action(ActionKind::SaveSelection, selected.clone(), None, child)?],
            value: Some(selected),
        })
    }
}
