//! Region relationships shared by projection, access, copy and acquisition.
//! An index is a captured component coordinate, never a proof of disjointness
//! merely because another evaluation received a different selection identity.
use super::*;
use crate::types::Type;

#[derive(Clone, Copy)]
enum Coordinates {
    Element(Option<u64>),
    Bytes(Option<ByteRange>),
    Other,
}

impl Engine<'_> {
    fn coordinates(&self, component: Component) -> Coordinates {
        match component {
            Component::Index(index) => Coordinates::Element(Some(index)),
            Component::Interval(range, _) => Coordinates::Bytes(Some(range)),
            Component::Selected(selection) | Component::Element(selection) => {
                match self.ids.selection_region(selection) {
                    Some(SelectionRegion::Element(index)) => Coordinates::Element(index),
                    Some(SelectionRegion::Bytes(range)) => Coordinates::Bytes(range),
                    None => Coordinates::Element(None),
                }
            }
            _ => Coordinates::Other,
        }
    }

    pub(super) fn check_region_pair(
        &self,
        tree: &OwnershipTree,
        left: Component,
        right: Component,
    ) -> Result<(), ValidationError> {
        let a = self.coordinates(left);
        let b = self.coordinates(right);
        if matches!(a, Coordinates::Bytes(Some(r)) if r.is_empty())
            || matches!(b, Coordinates::Bytes(Some(r)) if r.is_empty())
        {
            return Ok(());
        }
        if left == right {
            return Err(ValidationError::OverlappingRegions);
        }
        let overlap = match (a, b) {
            (Coordinates::Other, Coordinates::Other) => Some(false),
            (Coordinates::Element(Some(a)), Coordinates::Element(Some(b))) => Some(a == b),
            (Coordinates::Bytes(Some(a)), Coordinates::Bytes(Some(b))) => Some(a.overlaps(b)),
            (Coordinates::Element(Some(index)), Coordinates::Bytes(Some(range)))
            | (Coordinates::Bytes(Some(range)), Coordinates::Element(Some(index))) => {
                let byte_storage = matches!(self.types.get(self.type_of(tree)?),
                    Some(Type::Sequence(element)) if matches!(self.types.get(*element), Some(Type::Builtin(crate::ast::BuiltinTypeKind::U8))));
                byte_storage.then_some(range.start <= index && index < range.end)
            }
            _ => None,
        };
        match overlap {
            Some(false) => Ok(()),
            Some(true) => Err(ValidationError::OverlappingRegions),
            None => Err(ValidationError::ImplementationGap(
                "runtime region-disjointness check required for captured selections".into(),
            )),
        }
    }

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
            && tree.children().keys().any(|component| {
                matches!(component, Component::Element(_))
                    || (index.is_none() && matches!(component, Component::Index(_)))
            })
        {
            return Err(ValidationError::ImplementationGap(
                "dynamic sequence selection requires the exact stored item identity".into(),
            ));
        }
        if tree.initialized_elements() == Some(0) {
            return Err(ValidationError::Bounds(BoundsError::OutOfBounds));
        }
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
