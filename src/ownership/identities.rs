use super::{Owner, OwnershipTree, StateError, ValueShape};
use crate::{
    ast::{NodeId, ScopeId},
    symbol::SymbolId,
    types::TypeId,
};
use std::collections::HashMap;

macro_rules! identity {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(usize);
        impl $name {
            pub const fn index(self) -> usize {
                self.0
            }
        }
    };
}

identity!(LabelId);
identity!(AddressId);
identity!(OwnerId);
identity!(SelectionId);

/// Saved evaluated selection coordinates. None is a runtime value captured at
/// selection, not permission to assume two selection events are disjoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SelectionRegion {
    Element(Option<u64>),
    Bytes(Option<super::ByteRange>),
}

/// Diagnostic/source origin, not the identity of an individual binding instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LabelOrigin {
    Binding(SymbolId),
    Temporary(NodeId),
}

/// Resolved components; no source spelling or re-evaluated index expressions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Component {
    Field(SymbolId),
    Index(u64),
    Interval(super::ByteRange, SelectionId),
    /// One payload region in a mutually exclusive alternative.
    Alternative(SymbolId, u64),
    /// One saved runtime selection event. Not a proof that two selections differ.
    Selected(SelectionId),
    /// One inserted element at a saved runtime index. Unlike Selected, this
    /// is stored containment, not a temporary projection to prune on restore.
    Element(SelectionId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub ty: TypeId,
    /// Original storage projection, not the current containing owner. Composition
    /// can place an existing region in another aggregate without changing its ID.
    pub parent: Option<(AddressId, Component)>,
}

/// One allocator per analysis, shared across path forks. Deliberately not Clone:
/// cloning a path must not duplicate the allocator and reuse live instance IDs.
/// All IDs and supplied semantic IDs belong to the same compilation/session.
#[derive(Debug, Default)]
pub struct OwnershipIdentities {
    labels: Vec<LabelOrigin>,
    addresses: Vec<Address>,
    components: HashMap<(AddressId, Component), AddressId>,
    selections: Vec<NodeId>,
    selection_regions: HashMap<SelectionId, SelectionRegion>,
    next_owner: usize,
    owner_labels: Vec<LabelId>,
}

pub(super) struct IdentityCheckpoint {
    labels: usize,
    addresses: usize,
    selections: usize,
    owners: usize,
    components: HashMap<(AddressId, Component), AddressId>,
    selection_regions: HashMap<SelectionId, SelectionRegion>,
}

impl OwnershipIdentities {
    /// Attach an existing value identity to another structural position. This
    /// changes containment only; no new payload identity or storage is created.
    pub(super) fn attach_component(
        &mut self,
        parent: AddressId,
        component: Component,
        child: &OwnershipTree,
    ) -> Result<(), StateError> {
        if self.address(parent).is_none() {
            return Err(StateError::InvalidAddress(parent));
        }
        self.check_tree(child)?;
        self.components.insert((parent, component), child.address());
        Ok(())
    }

    pub(super) fn checkpoint(&self) -> IdentityCheckpoint {
        IdentityCheckpoint {
            labels: self.labels.len(),
            addresses: self.addresses.len(),
            selections: self.selections.len(),
            owners: self.next_owner,
            components: self.components.clone(),
            selection_regions: self.selection_regions.clone(),
        }
    }

    pub(super) fn rollback(&mut self, checkpoint: IdentityCheckpoint) {
        self.labels.truncate(checkpoint.labels);
        self.addresses.truncate(checkpoint.addresses);
        self.selections.truncate(checkpoint.selections);
        self.next_owner = checkpoint.owners;
        self.owner_labels.truncate(checkpoint.owners);
        self.components = checkpoint.components;
        self.selection_regions = checkpoint.selection_regions;
    }

    pub(super) fn component_tree(
        &mut self,
        parent: AddressId,
        component: Component,
        shape: &ValueShape,
    ) -> Result<OwnershipTree, StateError> {
        let address = self.project(parent, component, shape.ty)?;
        Ok(self.tree_at(address, shape))
    }
    pub fn new() -> Self {
        Self::default()
    }

    /// Always fresh, including repeated execution/rebinding of the same symbol.
    pub fn fresh_label(&mut self, origin: LabelOrigin) -> LabelId {
        let id = LabelId(self.labels.len());
        self.labels.push(origin);
        id
    }

    /// Stable origin lookup remains available after an owner has been finalized.
    pub fn owner_label(&self, owner: OwnerId) -> Option<LabelId> {
        self.owner_labels.get(owner.0).copied()
    }

    pub fn label_origin(&self, label: LabelId) -> Option<LabelOrigin> {
        self.labels.get(label.0).copied()
    }

    /// A captured index/selection, not its runtime value or executable evaluation.
    pub fn fresh_selection(&mut self, origin: NodeId) -> SelectionId {
        let id = SelectionId(self.selections.len());
        self.selections.push(origin);
        id
    }

    pub fn selection_origin(&self, selection: SelectionId) -> Option<NodeId> {
        self.selections.get(selection.0).copied()
    }

    pub fn selection_region(&self, selection: SelectionId) -> Option<SelectionRegion> {
        self.selection_regions.get(&selection).copied()
    }

    pub(super) fn record_selection_region(
        &mut self,
        selection: SelectionId,
        region: SelectionRegion,
    ) -> Result<(), super::ValidationError> {
        if self.selection_origin(selection).is_none() {
            return Err(super::ValidationError::ImplementationGap(
                "unknown saved selection".into(),
            ));
        }
        if self
            .selection_regions
            .get(&selection)
            .is_some_and(|old| *old != region)
        {
            return Err(super::ValidationError::ImplementationGap(
                "a captured selection cannot be reevaluated".into(),
            ));
        }
        self.selection_regions.insert(selection, region);
        Ok(())
    }

    /// Fresh abstract storage, even for an identical type/allocation site.
    pub fn fresh_address(&mut self, ty: TypeId) -> AddressId {
        let id = AddressId(self.addresses.len());
        self.addresses.push(Address { ty, parent: None });
        id
    }

    pub fn address(&self, address: AddressId) -> Option<&Address> {
        self.addresses.get(address.0)
    }

    /// Canonical address for one resolved component of this storage instance.
    pub fn project(
        &mut self,
        parent: AddressId,
        component: Component,
        ty: TypeId,
    ) -> Result<AddressId, StateError> {
        if self.address(parent).is_none() {
            return Err(StateError::InvalidAddress(parent));
        }
        if let Some(&id) = self.components.get(&(parent, component)) {
            let existing = self.addresses[id.0].ty;
            return if existing == ty {
                Ok(id)
            } else {
                Err(StateError::ConflictingProjectionType {
                    existing,
                    requested: ty,
                })
            };
        }
        let id = AddressId(self.addresses.len());
        self.addresses.push(Address {
            ty,
            parent: Some((parent, component)),
        });
        self.components.insert((parent, component), id);
        Ok(id)
    }

    /// Builds every supplied static component. Opaque/indirect values are leaves;
    /// shape extraction from resolved types belongs to later AST integration.
    pub fn tree(&mut self, shape: &ValueShape) -> OwnershipTree {
        let address = self.fresh_address(shape.ty);
        self.tree_at(address, shape)
    }

    /// Assemble existing component mirrors under fresh aggregate storage without
    /// copying their value identities, restrictions or restitution relationships.
    /// This records composition; it does not validate acquisition/exclusivity.
    pub fn compose(
        &mut self,
        ty: TypeId,
        children: std::collections::BTreeMap<Component, OwnershipTree>,
    ) -> Result<OwnershipTree, StateError> {
        for child in children.values() {
            self.check_tree(child)?;
        }
        let address = self.fresh_address(ty);
        for (&component, child) in &children {
            self.components
                .insert((address, component), child.address());
        }
        Ok(OwnershipTree::new(address, children))
    }

    fn tree_at(&mut self, address: AddressId, shape: &ValueShape) -> OwnershipTree {
        let children = shape
            .children
            .iter()
            .map(|(&component, child)| {
                let id = self
                    .project(address, component, child.ty)
                    .expect("a fresh shape has a consistent component type");
                (component, self.tree_at(id, child))
            })
            .collect();
        let mut tree = OwnershipTree::new(address, children);
        tree.set_opaque(&[], shape.opaque).expect("new root");
        tree
    }

    /// Allocates a logical ownership position; overlays clone this record without
    /// allocating a second identity. This does not perform an acquisition.
    pub fn owner(
        &mut self,
        scope: ScopeId,
        label: LabelId,
        tree: OwnershipTree,
    ) -> Result<Owner, StateError> {
        if self.label_origin(label).is_none() {
            return Err(StateError::InvalidLabel(label));
        }
        self.check_tree(&tree)?;
        let id = OwnerId(self.next_owner);
        self.next_owner += 1;
        self.owner_labels.push(label);
        Ok(Owner::new(id, scope, label, tree))
    }

    fn check_tree(&self, tree: &OwnershipTree) -> Result<(), StateError> {
        // Trees are constructed by this module; validate session-local addresses.
        for node in tree.nodes() {
            if self.address(node.address()).is_none() {
                return Err(StateError::InvalidAddress(node.address()));
            }
        }
        Ok(())
    }
}
