use super::{AddressId, Component, OwnerId, StateError};
use crate::symbol::SymbolId;
use crate::{ast::ScopeId, types::TypeId};
use std::collections::{BTreeMap, BTreeSet};

/// A finite, complete description of statically identifiable components.
/// Leaves also represent opaque/runtime-sized storage and indirect boundaries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValueShape {
    pub ty: TypeId,
    pub children: BTreeMap<Component, ValueShape>,
    /// Recursive semantic boundary whose contained finalization is not yet
    /// represented. It is not equivalent to a known empty value.
    pub opaque: bool,
}

impl ValueShape {
    /// An inline address field needs its exact resource attachment when a
    /// containing value crosses a call. Never follow the indirect target here.
    pub(super) fn contains_address(&self, types: &crate::types::TypeTable) -> bool {
        matches!(types.get(self.ty), Some(crate::types::Type::Address(_)))
            || self
                .children
                .values()
                .any(|child| child.contains_address(types))
    }

    pub fn leaf(ty: TypeId) -> Self {
        Self {
            ty,
            children: BTreeMap::new(),
            opaque: false,
        }
    }
    pub fn opaque(ty: TypeId) -> Self {
        Self {
            opaque: true,
            ..Self::leaf(ty)
        }
    }
}

/// A stable logical position, independent of vector offsets or source names.
/// `scope` is the owner's origin scope, even when its state is overlaid locally.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OwnershipPosition {
    pub scope: ScopeId,
    pub owner: OwnerId,
    pub address: AddressId,
    pub path: Vec<Component>,
}

/// Exact predecessor destination. A Selected component refers to the saved
/// selection, while a conservative availability mark may cover its container.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RestitutionTarget {
    pub position: OwnershipPosition,
}

/// One authoritative relation per possession; no separate mutable debt copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Possession {
    Definitive,
    Temporary(RestitutionTarget),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Available,
    Partial,
    Transferred,
}

impl PartialEq<Availability> for super::CanBe<Availability> {
    fn eq(&self, other: &Availability) -> bool {
        self.as_known() == Some(other)
    }
}

/// Value lifetime state, separate from active/suspended ownership access.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Initialization {
    Uninitialized,
    Initialized,
    Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PositionState {
    Uninitialized,
    PartiallyInitialized,
    Initialized,
    Suspended,
    Ended,
    Inaccessible,
}

/// Saved ownership of inserted elements lives in the ordinary child mirrors.
/// This record distinguishes those exact positions from an incoming prefix
/// whose runtime contents are represented by its instantiated input contract.
/// It is compiler evidence, not the physical sequence descriptor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SequenceContents {
    incoming_elements: Option<u64>,
    inserted: Vec<StoredElement>,
}

/// A saved insertion instance and its position in the ordinary child map.
/// The child's tree is the sole source of possession/restitution information.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoredElement {
    pub selection: super::SelectionId,
    pub component: Component,
}

impl SequenceContents {
    pub fn incoming_elements(&self) -> Option<u64> {
        self.incoming_elements
    }

    /// Positions in insertion order, each naming one existing child tree.
    pub fn inserted(&self) -> &[StoredElement] {
        &self.inserted
    }
}

/// Complete mirror of one owner region. Availability is cached at each ancestor.
/// State edits below record facts, not permission to perform language operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnershipTree {
    facts: super::Shared<PositionFacts>,
}
/// Reduced facts for one structural position. No declaration/type events or
/// acquisition history: only current state and outstanding relationships.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PositionFacts {
    address: AddressId,
    bounds: super::PositionBounds,
    state: super::CanBe<Availability>,
    initialization: Initialization,
    initializing: bool,
    initialized_elements: Option<u64>,
    sequence_contents: Option<SequenceContents>,
    unavailable: bool,
    transfer: Option<OwnershipPosition>,
    possession: Possession,
    read: bool,
    opaque: bool,
    alternatives: Option<BTreeSet<SymbolId>>,
    children: super::Shared<BTreeMap<Component, OwnershipTree>>,
}

impl std::ops::Deref for OwnershipTree {
    type Target = PositionFacts;
    fn deref(&self) -> &PositionFacts {
        &self.facts
    }
}
impl std::ops::DerefMut for OwnershipTree {
    fn deref_mut(&mut self) -> &mut PositionFacts {
        &mut self.facts
    }
}
impl OwnershipTree {
    pub(super) fn new(address: AddressId, children: BTreeMap<Component, Self>) -> Self {
        let state = if children
            .values()
            .any(|child| child.state != Availability::Available)
        {
            Availability::Partial
        } else {
            Availability::Available
        };
        Self {
            facts: PositionFacts {
                address,
                bounds: super::PositionBounds::unknown(address),
                state: super::CanBe::known(state),
                initialization: Initialization::Initialized,
                initializing: false,
                initialized_elements: None,
                sequence_contents: None,
                unavailable: false,
                transfer: None,
                possession: Possession::Definitive,
                read: false,
                opaque: false,
                alternatives: None,
                children: children.into(),
            }
            .into(),
        }
    }

    /// Sharing identity of compiler facts only; never a source alias test.
    pub fn shares_facts_with(&self, other: &Self) -> bool {
        self.facts.shares_with(&other.facts)
    }
    pub fn address(&self) -> AddressId {
        self.address
    }
    pub fn bounds(&self) -> super::PositionBounds {
        self.bounds
    }
    pub(super) fn set_bounds(
        &mut self,
        path: &[Component],
        bounds: super::PositionBounds,
    ) -> Result<(), StateError> {
        self.edit(path, |node| node.bounds = bounds)
    }
    pub fn availability(&self) -> Availability {
        // The concrete kernel receives one exact cofactor. Mixed summaries live
        // in ConditionalPositionFacts and cannot be installed in this private cell.
        *self
            .state
            .as_known()
            .expect("a concrete ownership cofactor has one availability")
    }
    pub fn availability_cases(&self) -> &super::CanBe<Availability> {
        &self.state
    }

    /// Reserved storage is being initialized and cannot be published yet.
    pub fn is_initializing(&self) -> bool {
        self.initializing
    }
    pub(super) fn set_initializing(
        &mut self,
        path: &[Component],
        active: bool,
    ) -> Result<(), StateError> {
        self.edit(path, |n| n.initializing = active)
    }
    /// Known initialized length; None represents a runtime sequence extent.
    pub fn initialized_elements(&self) -> Option<u64> {
        self.initialized_elements
    }
    pub fn sequence_contents(&self) -> Option<&SequenceContents> {
        self.sequence_contents.as_ref()
    }

    pub(super) fn record_insertion(
        &mut self,
        path: &[Component],
        component: Component,
        selection: super::SelectionId,
        initialized_elements: Option<u64>,
    ) -> Result<(), StateError> {
        self.edit(path, |node| {
            let incoming_elements = node.initialized_elements;
            let contents = node
                .sequence_contents
                .get_or_insert_with(|| SequenceContents {
                    incoming_elements,
                    inserted: vec![],
                });
            contents.inserted.push(StoredElement {
                selection,
                component,
            });
            node.initialized_elements = initialized_elements;
            // Element count is not a byte extent or an authorization to access
            // capacity. The planner/backend must supply checked physical bounds.
            node.bounds.bounds.end = None;
        })
    }
    pub(super) fn set_initialized_elements(
        &mut self,
        path: &[Component],
        length: Option<u64>,
    ) -> Result<(), StateError> {
        self.edit(path, |n| n.initialized_elements = length)
    }
    pub fn initialization(&self) -> Initialization {
        self.initialization
    }
    pub fn position_state(&self) -> PositionState {
        match self.initialization {
            Initialization::Uninitialized
                if self.children.values().any(|n| {
                    n.initialization != Initialization::Uninitialized
                        || n.position_state() == PositionState::PartiallyInitialized
                }) =>
            {
                PositionState::PartiallyInitialized
            }
            Initialization::Uninitialized => PositionState::Uninitialized,
            Initialization::Ended => PositionState::Ended,
            Initialization::Initialized if self.unavailable && self.transfer.is_some() => {
                PositionState::Suspended
            }
            Initialization::Initialized if self.unavailable => PositionState::Inaccessible,
            Initialization::Initialized => PositionState::Initialized,
        }
    }
    pub(super) fn set_initialization(
        &mut self,
        path: &[Component],
        state: Initialization,
    ) -> Result<(), StateError> {
        self.edit(path, |n| n.initialization = state)
    }
    pub(super) fn reserve(&mut self) {
        for child in self.children.values_mut() {
            child.reserve();
        }
        self.initialization = Initialization::Uninitialized;
        self.recompute();
    }
    pub fn transfer(&self) -> Option<&OwnershipPosition> {
        self.transfer.as_ref()
    }
    pub fn possession(&self) -> &Possession {
        &self.possession
    }
    /// Stored value/input restriction. Intrinsic nominal read lives in TypeTable;
    /// Engine::effective_read combines both with initialization state.
    pub fn is_read(&self) -> bool {
        self.read
    }
    pub fn is_opaque(&self) -> bool {
        self.opaque
    }
    pub(super) fn set_opaque(
        &mut self,
        path: &[Component],
        opaque: bool,
    ) -> Result<(), StateError> {
        self.edit(path, |n| n.opaque = opaque)
    }
    pub fn alternatives(&self) -> Option<&BTreeSet<SymbolId>> {
        self.alternatives.as_ref()
    }

    pub fn set_alternatives(
        &mut self,
        path: &[Component],
        alternatives: BTreeSet<SymbolId>,
    ) -> Result<(), StateError> {
        self.edit(path, |node| node.alternatives = Some(alternatives))
    }
    pub fn children(&self) -> &BTreeMap<Component, Self> {
        &self.children
    }

    pub fn at(&self, path: &[Component]) -> Option<&Self> {
        let mut node = self;
        for component in path {
            node = node.children.get(component)?;
        }
        Some(node)
    }

    /// A transferred ancestor blocks descendants even if their own marks remain
    /// Available. Partial ancestors still permit individually available children.
    pub fn effective_availability(&self, path: &[Component]) -> Result<Availability, StateError> {
        let mut node = self;
        let mut blocked = node.state == Availability::Transferred;
        for component in path {
            node = node
                .children
                .get(component)
                .ok_or_else(|| StateError::UnknownPath(path.to_vec()))?;
            blocked |= node.state == Availability::Transferred;
        }
        Ok(if blocked {
            Availability::Transferred
        } else {
            node.availability()
        })
    }

    /// Stored ancestor restrictions only; use Engine::effective_read for the
    /// complete type-aware query.
    pub fn effective_read(&self, path: &[Component]) -> Result<bool, StateError> {
        let mut node = self;
        let mut read = node.read;
        for component in path {
            node = node
                .children
                .get(component)
                .ok_or_else(|| StateError::UnknownPath(path.to_vec()))?;
            read |= node.read;
        }
        Ok(read)
    }

    /// Record a direct unavailable mark. None represents consumption/destruction,
    /// not absence of state. The transition engine will validate such changes.
    pub fn mark_unavailable(
        &mut self,
        path: &[Component],
        transfer: Option<OwnershipPosition>,
    ) -> Result<(), StateError> {
        self.edit(path, |node| {
            node.unavailable = true;
            node.transfer = transfer;
        })
    }

    /// Clears only this direct mark. Other missing components remain unavailable.
    pub fn clear_unavailable(&mut self, path: &[Component]) -> Result<(), StateError> {
        self.edit(path, |node| {
            node.unavailable = false;
            node.transfer = None;
        })
    }

    pub fn set_possession(
        &mut self,
        path: &[Component],
        possession: Possession,
    ) -> Result<(), StateError> {
        self.edit(path, |node| node.possession = possession)
    }

    pub fn set_read(&mut self, path: &[Component], read: bool) -> Result<(), StateError> {
        self.edit(path, |node| node.read = read)
    }

    fn edit(&mut self, path: &[Component], edit: impl FnOnce(&mut Self)) -> Result<(), StateError> {
        // Check the entire path first so malformed edits are transactional.
        if self.at(path).is_none() {
            return Err(StateError::UnknownPath(path.to_vec()));
        }
        self.edit_known(path, edit);
        Ok(())
    }

    pub(super) fn replace(
        &mut self,
        path: &[Component],
        replacement: Self,
    ) -> Result<(), StateError> {
        self.edit(path, |node| *node = replacement)
    }

    pub(super) fn insert(
        &mut self,
        path: &[Component],
        component: Component,
        child: Self,
    ) -> Result<(), StateError> {
        self.edit(path, |node| {
            node.children.insert(component, child);
        })
    }

    pub(super) fn remove_component(
        &mut self,
        path: &[Component],
        component: Component,
    ) -> Result<(), StateError> {
        self.edit(path, |node| {
            node.children.remove(&component);
        })
    }

    fn edit_known(&mut self, path: &[Component], edit: impl FnOnce(&mut Self)) {
        if let Some((head, tail)) = path.split_first() {
            self.children.get_mut(head).unwrap().edit_known(tail, edit);
        } else {
            edit(self);
        }
        self.recompute();
    }
    fn recompute(&mut self) {
        if self.initialization == Initialization::Uninitialized
            && !self.children.is_empty()
            && self.children.values().all(|n| {
                n.initialization == Initialization::Initialized
                    && n.state == Availability::Available
            })
        {
            self.initialization = Initialization::Initialized;
        }
        self.state = super::CanBe::known(
            if self.unavailable
                || self.initialization == Initialization::Ended
                || (self.initialization == Initialization::Uninitialized
                    && self.children.is_empty())
            {
                Availability::Transferred
            } else if self.initialization == Initialization::Uninitialized {
                Availability::Partial
            } else if self.children.iter().any(|(component, child)| {
                !matches!(component,Component::Interval(r, _) if r.is_empty())
                    && child.state != Availability::Available
            }) {
                Availability::Partial
            } else {
                Availability::Available
            },
        );
    }

    /// Metadata can disappear only when it contains no live acquisition or pin,
    /// including an empty descendant that masks no bytes.
    pub(super) fn is_free_view(&self) -> bool {
        self.nodes().all(|node| {
            node.availability() == Availability::Available
                && node.transfer().is_none()
                && matches!(node.possession(), Possession::Definitive)
        })
    }

    pub fn nodes(&self) -> impl Iterator<Item = &Self> {
        let mut pending = vec![self];
        std::iter::from_fn(move || {
            let node = pending.pop()?;
            pending.extend(node.children.values().rev());
            Some(node)
        })
    }

    pub(super) fn obligations<'a>(
        &'a self,
        root: &OwnershipPosition,
        descend: bool,
        result: &mut Vec<super::RestitutionObligation<'a>>,
    ) {
        if let Possession::Temporary(target) = &self.possession {
            result.push(super::RestitutionObligation {
                holder: root.clone(),
                target,
            });
        }
        // A suspended/transferred region keeps its own predecessor obligation,
        // but the receiving mirror carries the region's contained possessions.
        if !descend || self.state == Availability::Transferred {
            return;
        }
        for (&component, child) in &self.children {
            let mut position = root.clone();
            position.path.push(component);
            child.obligations(&position, true, result);
        }
    }
}
