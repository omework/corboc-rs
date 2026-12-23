use super::{
    AddressId, LabelId, OwnerId, OwnershipPosition, OwnershipTree, RestitutionTarget, StateError,
};
use crate::{ast::ScopeId, symbol::SymbolTable};
use std::collections::HashMap;

/// One active analysis frame in a path; distinct from lexical ScopeId.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActivationId(usize);
impl ActivationId {
    pub(super) const fn from_index(index: usize) -> Self {
        Self(index)
    }
    pub fn index(self) -> usize {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner {
    pub(super) id: OwnerId,
    pub(super) scope: ScopeId,
    pub(super) label: LabelId,
    pub(super) tree: OwnershipTree,
    pub(super) activation: Option<ActivationId>,
}

impl Owner {
    pub(super) fn new(id: OwnerId, scope: ScopeId, label: LabelId, tree: OwnershipTree) -> Self {
        Self {
            id,
            scope,
            label,
            tree,
            activation: None,
        }
    }
    pub fn id(&self) -> OwnerId {
        self.id
    }
    pub fn label(&self) -> LabelId {
        self.label
    }
    pub fn scope(&self) -> ScopeId {
        self.scope
    }
    pub fn activation(&self) -> Option<ActivationId> {
        self.activation
    }
    pub fn tree(&self) -> &OwnershipTree {
        &self.tree
    }
    pub fn tree_mut(&mut self) -> &mut OwnershipTree {
        &mut self.tree
    }
    pub fn position(&self) -> OwnershipPosition {
        OwnershipPosition {
            scope: self.scope,
            owner: self.id,
            address: self.tree.address(),
            path: vec![],
        }
    }
}

/// Oldest suspended owner first, active owner last. An empty stack is an explicit
/// unavailable view, not an instruction to fall back to an ancestor scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnerStack {
    address: AddressId,
    entries: super::Shared<Vec<Owner>>,
}

impl OwnerStack {
    pub fn new(address: AddressId) -> Self {
        Self {
            address,
            entries: Default::default(),
        }
    }
    pub fn address(&self) -> AddressId {
        self.address
    }
    pub fn entries(&self) -> &[Owner] {
        &self.entries
    }
    pub fn active(&self) -> Option<&Owner> {
        self.entries.last()
    }
    pub fn get(&self, owner: OwnerId) -> Option<&Owner> {
        self.entries.iter().find(|entry| entry.id == owner)
    }
    pub fn get_mut(&mut self, owner: OwnerId) -> Option<&mut Owner> {
        self.entries.iter_mut().find(|entry| entry.id == owner)
    }
    pub fn push(&mut self, owner: Owner) -> Result<(), StateError> {
        if self.get(owner.id).is_some() {
            return Err(StateError::DuplicateOwner(owner.id));
        }
        if self.address != owner.tree.address() {
            return Err(StateError::StackAddressMismatch {
                expected: self.address,
                actual: owner.tree.address(),
            });
        }
        self.entries.push(owner);
        Ok(())
    }
    /// Removal uses stable identity, never an externally retained vector index.
    /// Restitution/liveness checks belong to the future transition engine.
    pub fn remove(&mut self, owner: OwnerId) -> Option<Owner> {
        let index = self.entries.iter().position(|entry| entry.id == owner)?;
        Some(self.entries.remove(index))
    }

    pub(super) fn prepend(&mut self, owner: Owner) -> Result<(), StateError> {
        self.push(owner)?;
        self.entries.rotate_right(1);
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScopeOwnership {
    pub(super) journal: super::transactions::JournalLink,
    pub(super) labels: super::Shared<HashMap<LabelId, AddressId>>,
    pub(super) owners: super::Shared<HashMap<AddressId, OwnerStack>>,
}

impl ScopeOwnership {
    /// Label -> active typed storage position, including its current byte bounds.
    pub fn address_range(&self, label: LabelId) -> Option<super::PositionBounds> {
        let owner = self.owners.get(self.labels.get(&label)?)?.active()?;
        (owner.label() == label).then(|| owner.tree().bounds())
    }
    pub fn labels(&self) -> &HashMap<LabelId, AddressId> {
        &self.labels
    }
    pub fn owners(&self) -> &HashMap<AddressId, OwnerStack> {
        &self.owners
    }
    pub fn stack_mut(&mut self, address: AddressId) -> Option<&mut OwnerStack> {
        self.record_stack(address);
        self.owners.get_mut(&address)
    }
    /// A new binding instance needs a fresh LabelId; existing associations survive
    /// suspension and are never silently overwritten on rebinding.
    pub fn bind(&mut self, label: LabelId, address: AddressId) -> Result<(), StateError> {
        if self.labels.contains_key(&label) {
            return Err(StateError::LabelAlreadyBound(label));
        }
        self.record_label(label);
        self.labels.insert(label, address);
        Ok(())
    }
    pub fn set_stack(&mut self, address: AddressId, stack: OwnerStack) -> Result<(), StateError> {
        if stack.address() != address {
            return Err(StateError::StackAddressMismatch {
                expected: address,
                actual: stack.address(),
            });
        }
        self.record_stack(address);
        self.owners.insert(address, stack);
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeFrame {
    pub(super) scope: ScopeId,
    pub(super) ownership: super::Shared<ScopeOwnership>,
    pub(super) activation: ActivationId,
}

impl ScopeFrame {
    fn new(scope: ScopeId, activation: ActivationId) -> Self {
        Self {
            scope,
            ownership: Default::default(),
            activation,
        }
    }
    pub fn scope(&self) -> ScopeId {
        self.scope
    }
    pub fn ownership(&self) -> &ScopeOwnership {
        &self.ownership
    }
    pub fn activation(&self) -> ActivationId {
        self.activation
    }
}

/// Read-only projection of authoritative per-node restitution relations. This is
/// not another independently mutable obligation table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestitutionObligation<'a> {
    pub holder: OwnershipPosition,
    pub target: &'a RestitutionTarget,
}

#[derive(Clone, Copy, Debug)]
pub struct StackView<'a> {
    pub scope: ScopeId,
    pub stack: &'a OwnerStack,
}

#[derive(Clone, Copy, Debug)]
pub struct LabelView<'a> {
    pub binding_scope: ScopeId,
    pub address: AddressId,
    pub owners: Option<StackView<'a>>,
}

/// One execution path through existing semantic scopes. Clones share immutable
/// current facts; edits detach the affected scope/map/stack/tree so saved
/// predecessors and sibling paths remain independent. No past-state chain is
/// stored in these facts; lexical scope metadata is not copied.
#[derive(Debug, PartialEq, Eq)]
pub struct PathState {
    pub(super) journal: super::transactions::JournalHandle,
    pub(super) scopes: super::Shared<Vec<ScopeFrame>>,
    pub(super) next_activation: usize,
}

impl PathState {
    /// `symbols` can be Program::symbols(); no parser/resolver invocation occurs.
    pub fn new(symbols: &SymbolTable) -> Self {
        Self {
            journal: Default::default(),
            scopes: vec![ScopeFrame::new(symbols.root_scope(), ActivationId(0))].into(),
            next_activation: 1,
        }
    }
    pub fn scopes(&self) -> &[ScopeFrame] {
        &self.scopes
    }
    pub fn current_scope(&self) -> ScopeId {
        self.scopes.last().unwrap().scope
    }
    /// Saved next frame identity, for consumers correlating validated call evidence.
    pub fn next_activation_id(&self) -> ActivationId {
        ActivationId(self.next_activation)
    }
    pub fn current_activation(&self) -> ActivationId {
        self.scopes.last().unwrap().activation
    }
    pub fn current(&self) -> &ScopeOwnership {
        &self.scopes.last().unwrap().ownership
    }
    pub fn current_mut(&mut self) -> &mut ScopeOwnership {
        let journal = self.journal_link(self.current_activation());
        let frame = self.scopes.last_mut().unwrap();
        frame.ownership.journal = journal;
        &mut frame.ownership
    }

    /// Enter only a child in the existing lexical hierarchy, not a second tree.
    pub fn enter_scope(&mut self, symbols: &SymbolTable, scope: ScopeId) -> Result<(), StateError> {
        let semantic = symbols
            .scope(scope)
            .ok_or(StateError::InvalidScope(scope))?;
        let parent = self.current_scope();
        if semantic.parent != Some(parent) {
            return Err(StateError::NotChildScope { scope, parent });
        }
        self.push_scope(scope);
        Ok(())
    }

    fn push_scope(&mut self, scope: ScopeId) {
        let activation = ActivationId(self.next_activation);
        self.next_activation += 1;
        self.record_push(activation);
        self.scopes.push(ScopeFrame::new(scope, activation));
        self.attach_new_frame();
    }

    pub(super) fn enter_effect_scope(
        &mut self,
        symbols: &SymbolTable,
        scope: ScopeId,
    ) -> Result<(), StateError> {
        symbols
            .scope(scope)
            .ok_or(StateError::InvalidScope(scope))?;
        self.push_scope(scope);
        Ok(())
    }

    pub fn stack(&self, address: AddressId) -> Option<StackView<'_>> {
        self.scopes.iter().rev().find_map(|frame| {
            frame.ownership.owners.get(&address).map(|stack| StackView {
                scope: frame.scope,
                stack,
            })
        })
    }

    /// Resolves identity and authoritative stack. It does not assert that this
    /// label is active: suspended labels still resolve to their original address.
    pub fn address_range(&self, label: LabelId) -> Option<super::PositionBounds> {
        let owner = self.lookup(label)?.owners?.stack.active()?;
        (owner.label() == label).then(|| owner.tree().bounds())
    }
    pub fn lookup(&self, label: LabelId) -> Option<LabelView<'_>> {
        self.scopes.iter().rev().find_map(|frame| {
            let &address = frame.ownership.labels.get(&label)?;
            Some(LabelView {
                binding_scope: frame.scope,
                address,
                owners: self.stack(address),
            })
        })
    }

    /// Independent local overlay of the complete inherited view. In particular,
    /// partial marks, nested restitution links and owner identities are preserved.
    pub fn materialize_stack(&mut self, address: AddressId) -> Result<&mut OwnerStack, StateError> {
        if !self.current().owners.contains_key(&address) {
            let stack = self
                .stack(address)
                .ok_or(StateError::MissingStack(address))?
                .stack
                .clone();
            self.current_mut().set_stack(address, stack)?;
        }
        Ok(self.current_mut().stack_mut(address).unwrap())
    }

    /// Resolves a recorded predecessor, which may be suspended. This deliberately
    /// differs from access lookup: a local stack may link to an ancestor owner.
    /// Missing/dead positions remain missing, without name/type/AST rediscovery.
    pub fn position(&self, position: &OwnershipPosition) -> Option<&OwnershipTree> {
        self.scopes.iter().rev().find_map(|frame| {
            let stack = frame.ownership.owners.get(&position.address)?;
            let owner = stack.get(position.owner)?;
            if owner.scope != position.scope {
                return None;
            }
            owner.tree.at(&position.path)
        })
    }

    /// Enumerate recorded obligations, including those of suspended predecessor
    /// owners. An overlaid logical owner contributes only its closest view; a new
    /// recipient's stack does not erase its ancestor predecessor's existing debt.
    pub fn obligations(&self) -> Vec<RestitutionObligation<'_>> {
        let mut seen = std::collections::HashSet::new();
        let mut active = HashMap::new();
        for frame in self.scopes.iter().rev() {
            for (&address, stack) in &frame.ownership.owners {
                active
                    .entry(address)
                    .or_insert_with(|| stack.active().map(Owner::id));
            }
        }
        let mut result = vec![];
        for frame in self.scopes.iter().rev() {
            for stack in frame.ownership.owners.values() {
                for owner in stack.entries() {
                    if !seen.insert(owner.id) {
                        continue;
                    }
                    let descend = active[&owner.tree.address()] == Some(owner.id);
                    owner
                        .tree
                        .obligations(&owner.position(), descend, &mut result);
                }
            }
        }
        result
    }
}
