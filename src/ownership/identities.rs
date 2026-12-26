use super::{Owner, OwnershipTree, StateError, ValueShape};
use crate::{
    ast::{NodeId, ScopeId},
    symbol::SymbolId,
    types::TypeId,
};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

/// Compiler proof namespace, not a source address or a runtime instance.
/// Zero is the ordinary standalone arena. Parallel body arenas reserve their
/// namespaces before dispatch, so scheduling cannot conflate local indices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct IdentityNamespace(usize);
impl IdentityNamespace {
    pub(super) fn fresh() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        Self(
            NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |next| {
                next.checked_add(1)
            })
            .expect("identity namespace overflow"),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentityImportError {
    DuplicateNamespace(IdentityNamespace),
    StandaloneNamespace,
    OpenTransaction,
    NestedRegistry,
}

macro_rules! identity {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name {
            namespace: IdentityNamespace,
            index: usize,
        }
        impl $name {
            /// Arena-local index. Equality and ordering retain the namespace.
            pub const fn index(self) -> usize {
                self.index
            }
            pub const fn namespace(self) -> IdentityNamespace {
                self.namespace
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
    /// An external typed binding, without an inline payload.
    Target,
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
#[derive(Default)]
pub struct OwnershipIdentities {
    namespace: IdentityNamespace,
    imported: BTreeMap<IdentityNamespace, Arc<OwnershipIdentities>>,
    lookup: Option<Arc<IdentityLookup>>,
    labels: Vec<LabelOrigin>,
    addresses: Vec<Address>,
    components: HashMap<(AddressId, Component), AddressId>,
    selections: Vec<NodeId>,
    selection_regions: HashMap<SelectionId, SelectionRegion>,
    next_owner: usize,
    owner_labels: Vec<LabelId>,
    edits: Vec<IdentityEdit>,
    transactions: Vec<usize>,
}

/// Frozen identity metadata only. It has no allocator, transaction, ledger,
/// ownership flags or mutation API. Workers may read dependency proofs without
/// cloning the global allocator or giving equal local indices equal identities.
#[derive(Debug)]
pub(super) struct IdentityLookup {
    namespace: IdentityNamespace,
    dependency: Option<Arc<IdentityLookup>>,
    imported: BTreeMap<IdentityNamespace, Arc<OwnershipIdentities>>,
    labels: Vec<LabelOrigin>,
    addresses: Vec<Address>,
    selections: Vec<NodeId>,
    selection_regions: HashMap<SelectionId, SelectionRegion>,
    owner_labels: Vec<LabelId>,
}

impl std::fmt::Debug for OwnershipIdentities {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // A rollback may leave a HashMap with a larger capacity. Its bucket
        // order is not identity state; make diagnostics and rollback witnesses
        // deterministic without restoring/copying the complete maps.
        let components: std::collections::BTreeMap<_, _> = self.components.iter().collect();
        let selection_regions: std::collections::BTreeMap<_, _> =
            self.selection_regions.iter().collect();
        out.debug_struct("OwnershipIdentities")
            .field("namespace", &self.namespace)
            .field("imported", &self.imported)
            .field("lookup", &self.lookup)
            .field("labels", &self.labels)
            .field("addresses", &self.addresses)
            .field("components", &components)
            .field("selections", &self.selections)
            .field("selection_regions", &selection_regions)
            .field("next_owner", &self.next_owner)
            .field("owner_labels", &self.owner_labels)
            .field("edits", &self.edits)
            .field("transactions", &self.transactions)
            .finish()
    }
}

#[derive(Debug)]
enum IdentityEdit {
    Component((AddressId, Component), Option<AddressId>),
    Selection(SelectionId, Option<SelectionRegion>),
}

#[must_use = "identity transactions must be committed or rolled back"]
pub(super) struct IdentityCheckpoint {
    namespace: IdentityNamespace,
    labels: usize,
    addresses: usize,
    selections: usize,
    owners: usize,
    edits: usize,
    transaction: usize,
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
        if parent.namespace != self.namespace || self.address(parent).is_none() {
            return Err(StateError::InvalidAddress(parent));
        }
        self.check_tree(child)?;
        self.set_component((parent, component), child.address());
        Ok(())
    }

    pub(super) fn checkpoint(&mut self) -> IdentityCheckpoint {
        // Checkpoints are private, linear (not Clone) tokens. Nesting depth is
        // enough to reject an out-of-order close, without changing allocator
        // state merely because a read-only primitive ran successfully.
        let transaction = self.transactions.len();
        self.transactions.push(transaction);
        IdentityCheckpoint {
            namespace: self.namespace,
            labels: self.labels.len(),
            addresses: self.addresses.len(),
            selections: self.selections.len(),
            owners: self.next_owner,
            edits: self.edits.len(),
            transaction,
        }
    }

    pub(super) fn commit(&mut self, checkpoint: IdentityCheckpoint) {
        assert_eq!(
            checkpoint.namespace, self.namespace,
            "foreign identity transaction"
        );
        assert_eq!(
            self.transactions.pop(),
            Some(checkpoint.transaction),
            "identity transactions close in nesting order"
        );
        if self.transactions.is_empty() {
            self.edits.clear();
        }
    }

    pub(super) fn rollback(&mut self, checkpoint: IdentityCheckpoint) {
        assert_eq!(
            checkpoint.namespace, self.namespace,
            "foreign identity transaction"
        );
        assert_eq!(
            self.transactions.pop(),
            Some(checkpoint.transaction),
            "identity transactions close in nesting order"
        );
        while self.edits.len() > checkpoint.edits {
            match self.edits.pop().unwrap() {
                IdentityEdit::Component(key, old) => match old {
                    Some(value) => {
                        self.components.insert(key, value);
                    }
                    None => {
                        self.components.remove(&key);
                    }
                },
                IdentityEdit::Selection(key, old) => match old {
                    Some(value) => {
                        self.selection_regions.insert(key, value);
                    }
                    None => {
                        self.selection_regions.remove(&key);
                    }
                },
            }
        }
        self.labels.truncate(checkpoint.labels);
        self.addresses.truncate(checkpoint.addresses);
        self.selections.truncate(checkpoint.selections);
        self.next_owner = checkpoint.owners;
        self.owner_labels.truncate(checkpoint.owners);
        if self.transactions.is_empty() {
            self.edits.clear();
        }
    }

    fn set_component(&mut self, key: (AddressId, Component), value: AddressId) {
        let old = self.components.insert(key, value);
        if !self.transactions.is_empty() {
            self.edits.push(IdentityEdit::Component(key, old));
        }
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

    pub(super) fn in_namespace(namespace: IdentityNamespace) -> Self {
        assert_ne!(namespace, IdentityNamespace::default());
        Self {
            namespace,
            ..Self::default()
        }
    }

    pub fn namespace(&self) -> IdentityNamespace {
        self.namespace
    }

    pub(super) fn freeze_lookup(&self) -> Arc<IdentityLookup> {
        assert!(self.transactions.is_empty());
        assert!(
            self.lookup.is_none(),
            "freeze the publication registry, not a worker"
        );
        self.snapshot_metadata()
    }

    /// Immutable metadata only, including the current transaction's identities.
    /// A failed body's draft view is discarded with that body; no allocator is
    /// duplicated and no later pass receives an unvalidated publication.
    pub(super) fn snapshot_metadata(&self) -> Arc<IdentityLookup> {
        Arc::new(IdentityLookup {
            namespace: self.namespace,
            dependency: self.lookup.clone(),
            imported: self.imported.clone(),
            labels: self.labels.clone(),
            addresses: self.addresses.clone(),
            selections: self.selections.clone(),
            selection_regions: self.selection_regions.clone(),
            owner_labels: self.owner_labels.clone(),
        })
    }

    pub(super) fn read_dependencies(&mut self, lookup: Arc<IdentityLookup>) {
        assert!(self.transactions.is_empty());
        assert_ne!(self.namespace, lookup.namespace);
        self.lookup = Some(lookup);
    }

    pub(super) fn finish_body(mut self) -> Self {
        assert!(self.transactions.is_empty());
        self.lookup = None;
        self
    }

    /// Publish an immutable completed body arena. No ID is rebased, copied or
    /// reallocated. A registry never becomes a worker's mutable identity arena.
    pub(super) fn import_body(
        &mut self,
        body: Arc<OwnershipIdentities>,
    ) -> Result<(), IdentityImportError> {
        let namespace = body.namespace;
        if namespace == IdentityNamespace::default() {
            return Err(IdentityImportError::StandaloneNamespace);
        }
        if namespace == self.namespace || self.imported.contains_key(&namespace) {
            return Err(IdentityImportError::DuplicateNamespace(namespace));
        }
        if !self.transactions.is_empty() || !body.transactions.is_empty() {
            return Err(IdentityImportError::OpenTransaction);
        }
        if !body.imported.is_empty() || body.lookup.is_some() {
            return Err(IdentityImportError::NestedRegistry);
        }
        self.imported.insert(namespace, body);
        Ok(())
    }

    /// Always fresh, including repeated execution/rebinding of the same symbol.
    pub fn fresh_label(&mut self, origin: LabelOrigin) -> LabelId {
        let id = LabelId {
            namespace: self.namespace,
            index: self.labels.len(),
        };
        self.labels.push(origin);
        id
    }

    /// Stable origin lookup remains available after an owner has been finalized.
    pub fn owner_label(&self, owner: OwnerId) -> Option<LabelId> {
        if owner.namespace != self.namespace {
            return self
                .imported
                .get(&owner.namespace)
                .and_then(|table| table.owner_label(owner))
                .or_else(|| self.lookup.as_ref()?.owner_label(owner));
        }
        self.owner_labels.get(owner.index).copied()
    }

    pub fn label_origin(&self, label: LabelId) -> Option<LabelOrigin> {
        if label.namespace != self.namespace {
            return self
                .imported
                .get(&label.namespace)
                .and_then(|table| table.label_origin(label))
                .or_else(|| self.lookup.as_ref()?.label_origin(label));
        }
        self.labels.get(label.index).copied()
    }

    /// A captured index/selection, not its runtime value or executable evaluation.
    pub fn fresh_selection(&mut self, origin: NodeId) -> SelectionId {
        let id = SelectionId {
            namespace: self.namespace,
            index: self.selections.len(),
        };
        self.selections.push(origin);
        id
    }

    pub fn selection_origin(&self, selection: SelectionId) -> Option<NodeId> {
        if selection.namespace != self.namespace {
            return self
                .imported
                .get(&selection.namespace)
                .and_then(|table| table.selection_origin(selection))
                .or_else(|| self.lookup.as_ref()?.selection_origin(selection));
        }
        self.selections.get(selection.index).copied()
    }

    pub fn selection_region(&self, selection: SelectionId) -> Option<SelectionRegion> {
        if selection.namespace != self.namespace {
            return self
                .imported
                .get(&selection.namespace)
                .and_then(|table| table.selection_region(selection))
                .or_else(|| self.lookup.as_ref()?.selection_region(selection));
        }
        self.selection_regions.get(&selection).copied()
    }

    pub(super) fn record_selection_region(
        &mut self,
        selection: SelectionId,
        region: SelectionRegion,
    ) -> Result<(), super::ValidationError> {
        if selection.namespace != self.namespace || self.selection_origin(selection).is_none() {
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
        let old = self.selection_regions.insert(selection, region);
        if !self.transactions.is_empty() {
            self.edits.push(IdentityEdit::Selection(selection, old));
        }
        Ok(())
    }

    /// Fresh abstract storage, even for an identical type/allocation site.
    pub fn fresh_address(&mut self, ty: TypeId) -> AddressId {
        let id = AddressId {
            namespace: self.namespace,
            index: self.addresses.len(),
        };
        self.addresses.push(Address { ty, parent: None });
        id
    }

    pub fn address(&self, address: AddressId) -> Option<&Address> {
        if address.namespace != self.namespace {
            return self
                .imported
                .get(&address.namespace)
                .and_then(|table| table.address(address))
                .or_else(|| self.lookup.as_ref()?.address(address));
        }
        self.addresses.get(address.index)
    }

    /// Canonical address for one resolved component of this storage instance.
    pub fn project(
        &mut self,
        parent: AddressId,
        component: Component,
        ty: TypeId,
    ) -> Result<AddressId, StateError> {
        if parent.namespace != self.namespace || self.address(parent).is_none() {
            return Err(StateError::InvalidAddress(parent));
        }
        if let Some(&id) = self.components.get(&(parent, component)) {
            let existing = self.addresses[id.index].ty;
            return if existing == ty {
                Ok(id)
            } else {
                Err(StateError::ConflictingProjectionType {
                    existing,
                    requested: ty,
                })
            };
        }
        let id = self.component_identity(parent, component, ty);
        self.set_component((parent, component), id);
        Ok(id)
    }

    /// The same structural path can be occupied by different logical values
    /// on disjoint guards. A replacement must not inherit a dormant stack.
    /// The parent/path remain explicit; this allocates no physical storage.
    pub(super) fn replacement_tree(
        &mut self,
        parent: AddressId,
        component: Component,
        shape: &ValueShape,
    ) -> Result<OwnershipTree, StateError> {
        if parent.namespace != self.namespace || self.address(parent).is_none() {
            return Err(StateError::InvalidAddress(parent));
        }
        let address = self.component_identity(parent, component, shape.ty);
        Ok(self.tree_at(address, shape))
    }

    fn component_identity(
        &mut self,
        parent: AddressId,
        component: Component,
        ty: TypeId,
    ) -> AddressId {
        let id = AddressId {
            namespace: self.namespace,
            index: self.addresses.len(),
        };
        self.addresses.push(Address {
            ty,
            parent: Some((parent, component)),
        });
        id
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
            self.set_component((address, component), child.address());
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
        if label.namespace != self.namespace || self.label_origin(label).is_none() {
            return Err(StateError::InvalidLabel(label));
        }
        self.check_tree(&tree)?;
        let position = self.owner_position(scope, label, tree.address())?;
        Ok(Owner::new(position.owner, scope, label, tree))
    }

    /// Allocate a logical owner of existing storage without reconstructing a
    /// current tree. The guarded kernel keeps structure in independent fields.
    pub(super) fn owner_position(
        &mut self,
        scope: ScopeId,
        label: LabelId,
        address: AddressId,
    ) -> Result<super::OwnershipPosition, StateError> {
        if label.namespace != self.namespace || self.label_origin(label).is_none() {
            return Err(StateError::InvalidLabel(label));
        }
        if address.namespace != self.namespace || self.address(address).is_none() {
            return Err(StateError::InvalidAddress(address));
        }
        let id = OwnerId {
            namespace: self.namespace,
            index: self.next_owner,
        };
        self.next_owner += 1;
        self.owner_labels.push(label);
        Ok(super::OwnershipPosition {
            scope,
            owner: id,
            address,
            path: vec![],
        })
    }

    fn check_tree(&self, tree: &OwnershipTree) -> Result<(), StateError> {
        // Trees are constructed by this module; validate session-local addresses.
        for node in tree.nodes() {
            if node.address().namespace != self.namespace || self.address(node.address()).is_none()
            {
                return Err(StateError::InvalidAddress(node.address()));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod transaction_tests {
    use super::*;
    use crate::{
        ast::BuiltinTypeKind,
        symbol::SymbolTable,
        types::{Type, TypeTable},
    };

    #[test]
    fn nested_commit_remains_reversible_by_outer_transaction() {
        let mut types = TypeTable::new();
        let ty = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let mut ids = OwnershipIdentities::new();
        let parent = ids.fresh_address(ty);
        let original = ids.tree(&ValueShape::leaf(ty));
        ids.attach_component(parent, Component::Index(0), &original)
            .unwrap();
        let before = ids.addresses.len();
        let outer = ids.checkpoint();
        let replacement = ids.tree(&ValueShape::leaf(ty));
        ids.attach_component(parent, Component::Index(0), &replacement)
            .unwrap();
        let inner = ids.checkpoint();
        let new = ids.project(parent, Component::Index(1), ty).unwrap();
        let selection = ids.fresh_selection(NodeId::new(0));
        ids.record_selection_region(selection, SelectionRegion::Element(Some(1)))
            .unwrap();
        let label = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(0)));
        let scope = SymbolTable::new().root_scope();
        ids.owner(scope, label, replacement).unwrap();
        ids.commit(inner);
        assert_eq!(ids.components[&(parent, Component::Index(1))], new);
        ids.rollback(outer);
        assert_eq!(ids.addresses.len(), before);
        assert_eq!(
            ids.components[&(parent, Component::Index(0))],
            original.address()
        );
        assert!(!ids.components.contains_key(&(parent, Component::Index(1))));
        assert!(ids.selection_origin(selection).is_none());
        assert!(ids.selection_region(selection).is_none());
        assert!(ids.label_origin(label).is_none());
        assert!(ids.owner_labels.is_empty());
        assert!(ids.edits.is_empty());
        assert!(ids.transactions.is_empty());
    }

    #[test]
    fn rollback_restores_overwritten_parent_and_tracks_only_touched_entries() {
        let mut types = TypeTable::new();
        let ty = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let mut ids = OwnershipIdentities::new();
        let parent = ids.fresh_address(ty);
        for i in 0..1024 {
            ids.project(parent, Component::Index(i), ty).unwrap();
        }
        let outer = ids.checkpoint();
        let first = ids.tree(&ValueShape::leaf(ty));
        ids.attach_component(parent, Component::Index(1), &first)
            .unwrap();
        assert_eq!(ids.edits.len(), 1);
        let inner = ids.checkpoint();
        let second = ids.tree(&ValueShape::leaf(ty));
        ids.attach_component(parent, Component::Index(1), &second)
            .unwrap();
        ids.rollback(inner);
        assert_eq!(
            ids.components[&(parent, Component::Index(1))],
            first.address()
        );
        assert_eq!(ids.edits.len(), 1);
        ids.commit(outer);
        assert_eq!(ids.components.len(), 1024);
        assert!(ids.edits.is_empty());
        assert!(ids.transactions.is_empty());
    }
}

#[cfg(test)]
mod isolated_body_tests {
    use super::*;
    use crate::{
        ast::BuiltinTypeKind,
        symbol::SymbolTable,
        types::{Type, TypeTable},
    };

    #[test]
    fn independent_body_indices_remain_distinct_and_publish_without_rebasing() {
        let mut types = TypeTable::new();
        let ty = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let symbols = SymbolTable::new();
        let mut a = OwnershipIdentities::in_namespace(IdentityNamespace::fresh());
        let mut b = OwnershipIdentities::in_namespace(IdentityNamespace::fresh());
        let la = a.fresh_label(LabelOrigin::Temporary(NodeId::new(1)));
        let lb = b.fresh_label(LabelOrigin::Temporary(NodeId::new(2)));
        let aa = a.fresh_address(ty);
        let ab = b.fresh_address(ty);
        let oa = a.owner_position(symbols.root_scope(), la, aa).unwrap();
        let ob = b.owner_position(symbols.root_scope(), lb, ab).unwrap();
        assert_eq!(aa.index(), ab.index());
        assert_eq!(la.index(), lb.index());
        assert_eq!(oa.owner.index(), ob.owner.index());
        assert_ne!(aa, ab);
        assert_ne!(la, lb);
        assert_ne!(oa.owner, ob.owner);
        assert!(a.address(ab).is_none());
        assert!(b.owner_label(oa.owner).is_none());
        let sa = a.fresh_selection(NodeId::new(3));
        let sb = b.fresh_selection(NodeId::new(4));
        a.record_selection_region(sa, SelectionRegion::Element(Some(7)))
            .unwrap();
        b.record_selection_region(sb, SelectionRegion::Element(Some(9)))
            .unwrap();
        let ca = a.project(aa, Component::Index(0), ty).unwrap();
        let cb = b.project(ab, Component::Index(0), ty).unwrap();
        let a = Arc::new(a);
        let b = Arc::new(b);
        let mut registry = OwnershipIdentities::new();
        registry.import_body(a.clone()).unwrap();
        registry.import_body(b.clone()).unwrap();
        assert_eq!(
            registry.address(ca).unwrap().parent,
            Some((aa, Component::Index(0)))
        );
        assert_eq!(
            registry.address(cb).unwrap().parent,
            Some((ab, Component::Index(0)))
        );
        assert_eq!(registry.owner_label(oa.owner), Some(la));
        assert_eq!(registry.owner_label(ob.owner), Some(lb));
        assert_eq!(
            registry.label_origin(lb),
            Some(LabelOrigin::Temporary(NodeId::new(2)))
        );
        assert_eq!(registry.selection_origin(sa), Some(NodeId::new(3)));
        assert_eq!(
            registry.selection_region(sb),
            Some(SelectionRegion::Element(Some(9)))
        );
        assert!(registry.project(aa, Component::Index(1), ty).is_err());
        assert!(
            registry
                .record_selection_region(sa, SelectionRegion::Element(Some(8)))
                .is_err()
        );
        assert_eq!(
            registry.import_body(a),
            Err(IdentityImportError::DuplicateNamespace(aa.namespace()))
        );
    }

    #[test]
    fn failed_body_transactions_cannot_modify_a_sibling_or_publish_early() {
        let mut types = TypeTable::new();
        let ty = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let mut body = OwnershipIdentities::in_namespace(IdentityNamespace::fresh());
        let address = body.fresh_address(ty);
        let before = format!("{body:?}");
        let checkpoint = body.checkpoint();
        body.project(address, Component::Index(0), ty).unwrap();
        body.rollback(checkpoint);
        assert_eq!(format!("{body:?}"), before);
        let mut registry = OwnershipIdentities::new();
        let mut unfinished = OwnershipIdentities::in_namespace(IdentityNamespace::fresh());
        let _checkpoint = unfinished.checkpoint();
        assert_eq!(
            registry.import_body(Arc::new(unfinished)),
            Err(IdentityImportError::OpenTransaction)
        );
        registry.import_body(Arc::new(body)).unwrap();
        assert_eq!(registry.address(address).unwrap().ty, ty);
        assert_eq!(
            registry.import_body(Arc::new(OwnershipIdentities::new())),
            Err(IdentityImportError::StandaloneNamespace)
        );
    }
}

impl IdentityLookup {
    pub(super) fn address(&self, id: AddressId) -> Option<&Address> {
        if id.namespace == self.namespace {
            self.addresses.get(id.index)
        } else {
            self.imported
                .get(&id.namespace)
                .and_then(|table| table.address(id))
                .or_else(|| self.dependency.as_ref()?.address(id))
        }
    }
    fn label_origin(&self, id: LabelId) -> Option<LabelOrigin> {
        if id.namespace == self.namespace {
            self.labels.get(id.index).copied()
        } else {
            self.imported
                .get(&id.namespace)
                .and_then(|table| table.label_origin(id))
                .or_else(|| self.dependency.as_ref()?.label_origin(id))
        }
    }
    fn owner_label(&self, id: OwnerId) -> Option<LabelId> {
        if id.namespace == self.namespace {
            self.owner_labels.get(id.index).copied()
        } else {
            self.imported
                .get(&id.namespace)
                .and_then(|table| table.owner_label(id))
                .or_else(|| self.dependency.as_ref()?.owner_label(id))
        }
    }
    fn selection_origin(&self, id: SelectionId) -> Option<NodeId> {
        if id.namespace == self.namespace {
            self.selections.get(id.index).copied()
        } else {
            self.imported
                .get(&id.namespace)
                .and_then(|table| table.selection_origin(id))
                .or_else(|| self.dependency.as_ref()?.selection_origin(id))
        }
    }
    pub(super) fn selection_region(&self, id: SelectionId) -> Option<SelectionRegion> {
        if id.namespace == self.namespace {
            self.selection_regions.get(&id).copied()
        } else {
            self.imported
                .get(&id.namespace)
                .and_then(|table| table.selection_region(id))
                .or_else(|| self.dependency.as_ref()?.selection_region(id))
        }
    }
}

#[cfg(test)]
mod dependency_lookup_tests {
    use super::*;
    use crate::{
        ast::BuiltinTypeKind,
        types::{Type, TypeTable},
    };
    #[test]
    fn frozen_dependency_metadata_has_no_allocator_and_preserves_old_and_published_ids() {
        let mut types = TypeTable::new();
        let ty = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let mut registry = OwnershipIdentities::new();
        let original = registry.fresh_address(ty);
        let before = registry.freeze_lookup();
        let later = registry.fresh_address(ty);
        assert!(before.address(later).is_none());
        let mut a = OwnershipIdentities::in_namespace(IdentityNamespace::fresh());
        a.read_dependencies(before.clone());
        assert_eq!(a.address(original).unwrap().ty, ty);
        assert!(a.address(later).is_none());
        let local = a.fresh_address(ty);
        assert_eq!(local.index(), original.index());
        assert_ne!(local, original);
        assert!(a.project(original, Component::Index(0), ty).is_err());
        registry.import_body(Arc::new(a.finish_body())).unwrap();
        let mut b = OwnershipIdentities::in_namespace(IdentityNamespace::fresh());
        b.read_dependencies(registry.freeze_lookup());
        assert_eq!(b.address(local).unwrap().ty, ty);
        assert_eq!(b.address(later).unwrap().ty, ty);
        assert!(before.address(local).is_none());
        assert!(b.imported.is_empty());
    }
}

/// Read-only identity metadata, shared by live state and sealed resource queries.
pub(crate) trait PositionIdentities {
    fn address(&self, id: AddressId) -> Option<&Address>;
    fn selection_region(&self, id: SelectionId) -> Option<SelectionRegion>;
}
impl PositionIdentities for OwnershipIdentities {
    fn address(&self, id: AddressId) -> Option<&Address> {
        self.address(id)
    }
    fn selection_region(&self, id: SelectionId) -> Option<SelectionRegion> {
        self.selection_region(id)
    }
}
impl PositionIdentities for IdentityLookup {
    fn address(&self, id: AddressId) -> Option<&Address> {
        self.address(id)
    }
    fn selection_region(&self, id: SelectionId) -> Option<SelectionRegion> {
        self.selection_region(id)
    }
}
