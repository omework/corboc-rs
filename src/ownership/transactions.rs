//! Rollback for the common transition kernel: changed label/stack entries and
//! scope pushes/pops only. No draft PathState or complete fact map is retained.
use super::*;
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

#[derive(Clone, Default)]
pub(super) struct JournalLink {
    pub journal: Weak<RefCell<PathJournal>>,
    pub frame: Option<ActivationId>,
}
impl std::fmt::Debug for JournalLink {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("JournalLink")
    }
}
impl PartialEq for JournalLink {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Eq for JournalLink {}
#[derive(Debug)]
enum Edit {
    Label(ActivationId, LabelId, Option<AddressId>),
    Stack(ActivationId, AddressId, Option<OwnerStack>),
    Push(ActivationId),
    Pop(ScopeFrame),
}
#[derive(Default, Debug)]
pub(super) struct PathJournal {
    edits: Vec<Edit>,
    marks: Vec<usize>,
}
#[derive(Clone, Default)]
pub(super) struct JournalHandle(Option<Rc<RefCell<PathJournal>>>);
impl std::fmt::Debug for JournalHandle {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("JournalHandle")
    }
}
impl PartialEq for JournalHandle {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Eq for JournalHandle {}
pub(super) struct PathTransaction {
    mark: usize,
    depth: usize,
    activation: usize,
}

impl ScopeOwnership {
    fn record(
        &self,
        same: impl Fn(&Edit, ActivationId) -> bool,
        edit: impl FnOnce(ActivationId) -> Edit,
    ) {
        let Some(journal) = self.journal.journal.upgrade() else {
            return;
        };
        let Some(frame) = self.journal.frame else {
            return;
        };
        let mut journal = journal.borrow_mut();
        let Some(&mark) = journal.marks.last() else {
            return;
        };
        if journal.edits[mark..].iter().any(|old| same(old, frame)) {
            return;
        }
        journal.edits.push(edit(frame));
    }
    pub(super) fn record_label(&self, label: LabelId) {
        self.record(
            |old, frame| matches!(old, Edit::Label(f,key,_) if *f == frame && *key == label),
            |frame| Edit::Label(frame, label, self.labels.get(&label).copied()),
        );
    }
    pub(super) fn record_stack(&self, address: AddressId) {
        self.record(
            |old, frame| matches!(old, Edit::Stack(f,key,_) if *f == frame && *key == address),
            |frame| Edit::Stack(frame, address, self.owners.get(&address).cloned()),
        );
    }
    pub(super) fn replace_label(&mut self, label: LabelId, address: AddressId) {
        self.record_label(label);
        self.labels.insert(label, address);
    }
    pub(super) fn remove_label(&mut self, label: LabelId) {
        self.record_label(label);
        self.labels.remove(&label);
    }
}
impl Clone for PathState {
    fn clone(&self) -> Self {
        // A child context has its own transaction journal. Immutable resource
        // headers may stay shared; its first mutable access installs its own
        // journal link before changing any entry.
        Self {
            scopes: self.scopes.clone(),
            next_activation: self.next_activation,
            journal: JournalHandle::default(),
        }
    }
}
impl PathState {
    pub(super) fn journal_link(&self, activation: ActivationId) -> JournalLink {
        self.journal
            .0
            .as_ref()
            .map(|journal| JournalLink {
                journal: Rc::downgrade(journal),
                frame: Some(activation),
            })
            .unwrap_or_default()
    }

    fn attach_journal(&mut self) {
        let journal = self.journal.0.as_ref().unwrap();
        for frame in self.scopes.iter_mut() {
            frame.ownership.journal = JournalLink {
                journal: Rc::downgrade(journal),
                frame: Some(frame.activation()),
            };
        }
    }
    pub(super) fn begin_transaction(&mut self) -> PathTransaction {
        if self.journal.0.is_none() {
            self.journal.0 = Some(Rc::new(RefCell::new(PathJournal::default())));
        }
        self.attach_journal();
        let mut journal = self.journal.0.as_ref().unwrap().borrow_mut();
        let mark = journal.edits.len();
        let depth = journal.marks.len();
        journal.marks.push(mark);
        PathTransaction {
            mark,
            depth,
            activation: self.next_activation,
        }
    }
    fn close_transaction(&mut self, token: &PathTransaction) {
        let mut journal = self
            .journal
            .0
            .as_ref()
            .expect("active path journal")
            .borrow_mut();
        assert_eq!(
            journal.marks.len(),
            token.depth + 1,
            "path transactions close in nesting order"
        );
        assert_eq!(journal.marks.pop(), Some(token.mark));
        if journal.marks.is_empty() {
            journal.edits.clear();
        }
    }
    pub(super) fn commit_transaction(&mut self, token: PathTransaction) {
        self.close_transaction(&token);
    }
    pub(super) fn rollback_transaction(&mut self, token: PathTransaction) {
        loop {
            let edit = {
                let mut journal = self.journal.0.as_ref().unwrap().borrow_mut();
                if journal.edits.len() == token.mark {
                    None
                } else {
                    journal.edits.pop()
                }
            };
            let Some(edit) = edit else { break };
            match edit {
                Edit::Label(frame, label, old) => {
                    let frame = self
                        .scopes
                        .iter_mut()
                        .find(|f| f.activation() == frame)
                        .expect("rollback frame");
                    match old {
                        Some(a) => {
                            frame.ownership.labels.insert(label, a);
                        }
                        None => {
                            frame.ownership.labels.remove(&label);
                        }
                    }
                }
                Edit::Stack(frame, address, old) => {
                    let frame = self
                        .scopes
                        .iter_mut()
                        .find(|f| f.activation() == frame)
                        .expect("rollback frame");
                    match old {
                        Some(stack) => {
                            frame.ownership.owners.insert(address, stack);
                        }
                        None => {
                            frame.ownership.owners.remove(&address);
                        }
                    }
                }
                Edit::Push(activation) => {
                    assert_eq!(self.scopes.pop().unwrap().activation(), activation);
                }
                Edit::Pop(frame) => self.scopes.push(frame),
            }
        }
        self.next_activation = token.activation;
        self.close_transaction(&token);
    }
    pub(super) fn record_push(&self, activation: ActivationId) {
        if let Some(journal) = &self.journal.0 {
            let mut journal = journal.borrow_mut();
            if !journal.marks.is_empty() {
                journal.edits.push(Edit::Push(activation));
            }
        }
    }
    pub(super) fn pop_scope(&mut self) -> ScopeFrame {
        let frame = self.scopes.pop().unwrap();
        if let Some(journal) = &self.journal.0 {
            let mut journal = journal.borrow_mut();
            if !journal.marks.is_empty() {
                journal.edits.push(Edit::Pop(frame.clone()));
            }
        }
        frame
    }
    pub(super) fn attach_new_frame(&mut self) {
        if let Some(journal) = &self.journal.0 {
            let frame = self.scopes.last_mut().unwrap();
            frame.ownership.journal = JournalLink {
                journal: Rc::downgrade(journal),
                frame: Some(frame.activation()),
            };
        }
    }
    /// A cleanup call resumes the same parent activations. Merge only settled
    /// entry edits, keeping the parent's active primitive transaction intact.
    pub(super) fn settle_context(&mut self, incoming: PathState) -> Result<(), ValidationError> {
        if self.scopes.len() != incoming.scopes.len()
            || self
                .scopes
                .iter()
                .zip(incoming.scopes.iter())
                .any(|(a, b)| a.activation() != b.activation() || a.scope() != b.scope())
        {
            return Err(ValidationError::ImplementationGap(
                "cleanup changed the parent activation context".into(),
            ));
        }
        for (frame, incoming) in self.scopes.iter_mut().zip(incoming.scopes.iter()) {
            let labels: std::collections::BTreeSet<_> = frame
                .ownership
                .labels
                .keys()
                .chain(incoming.ownership.labels.keys())
                .copied()
                .collect();
            for label in labels {
                let old = frame.ownership.labels.get(&label).copied();
                let new = incoming.ownership.labels.get(&label).copied();
                if old != new {
                    frame.ownership.record_label(label);
                    match new {
                        Some(a) => {
                            frame.ownership.labels.insert(label, a);
                        }
                        None => {
                            frame.ownership.labels.remove(&label);
                        }
                    }
                }
            }
            let addresses: std::collections::BTreeSet<_> = frame
                .ownership
                .owners
                .keys()
                .chain(incoming.ownership.owners.keys())
                .copied()
                .collect();
            for address in addresses {
                let old = frame.ownership.owners.get(&address);
                let new = incoming.ownership.owners.get(&address);
                if old != new {
                    frame.ownership.record_stack(address);
                    match new {
                        Some(stack) => {
                            frame.ownership.owners.insert(address, stack.clone());
                        }
                        None => {
                            frame.ownership.owners.remove(&address);
                        }
                    }
                }
            }
        }
        self.next_activation = self.next_activation.max(incoming.next_activation);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ast::{BuiltinTypeKind, NodeId},
        symbol::SymbolTable,
        types::{Type, TypeTable},
    };
    fn context(
        count: usize,
    ) -> (
        OwnershipIdentities,
        SymbolTable,
        TypeTable,
        PathState,
        Vec<OwnershipPosition>,
    ) {
        let symbols = SymbolTable::new();
        let mut types = TypeTable::new();
        let ty = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let mut ids = OwnershipIdentities::new();
        let mut state = PathState::new(&symbols);
        let positions = (0..count)
            .map(|_| {
                let destination = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(0)));
                Engine::new(&mut ids, &symbols, &types)
                    .apply(
                        &mut state,
                        &Operation::Create {
                            destination,
                            shape: ValueShape::leaf(ty),
                        },
                    )
                    .unwrap()
                    .value
                    .unwrap()
            })
            .collect();
        (ids, symbols, types, state, positions)
    }
    fn read(state: &mut PathState, p: &OwnershipPosition, value: bool) {
        state
            .current_mut()
            .stack_mut(p.address)
            .unwrap()
            .get_mut(p.owner)
            .unwrap()
            .tree_mut()
            .set_read(&[], value)
            .unwrap();
    }
    #[test]
    fn one_changed_stack_among_many_variables_has_one_rollback_entry() {
        let (_, _, _, mut state, positions) = context(128);
        let before = state.clone();
        let transaction = state.begin_transaction();
        for value in [true, false, true] {
            read(&mut state, &positions[0], value);
        }
        assert_eq!(state.journal.0.as_ref().unwrap().borrow().edits.len(), 1);
        assert!(state.position(&positions[0]).unwrap().is_read());
        state.rollback_transaction(transaction);
        assert_eq!(state, before);
        assert!(state.journal.0.as_ref().unwrap().borrow().edits.is_empty());
    }
    #[test]
    fn nested_commit_is_reversible_and_inner_rollback_preserves_outer_edits() {
        let (_, _, _, mut state, positions) = context(2);
        let before = state.clone();
        let outer = state.begin_transaction();
        read(&mut state, &positions[0], true);
        let failed = state.begin_transaction();
        read(&mut state, &positions[0], false);
        read(&mut state, &positions[1], true);
        state.rollback_transaction(failed);
        assert!(state.position(&positions[0]).unwrap().is_read());
        assert!(!state.position(&positions[1]).unwrap().is_read());
        let inner = state.begin_transaction();
        read(&mut state, &positions[1], true);
        state.commit_transaction(inner);
        state.rollback_transaction(outer);
        assert_eq!(state, before);
    }
    #[test]
    fn scope_pop_and_child_context_settlement_keep_the_parent_transaction() {
        let (mut ids, mut symbols, types, mut state, positions) = context(1);
        let child = symbols.create_scope(symbols.root_scope()).unwrap();
        state.enter_scope(&symbols, child).unwrap();
        let before = state.clone();
        let outer = state.begin_transaction();
        let mut incoming = state.clone();
        // Child work cannot append to the suspended parent's undo log.
        incoming
            .materialize_stack(positions[0].address)
            .unwrap()
            .get_mut(positions[0].owner)
            .unwrap()
            .tree_mut()
            .set_read(&[], true)
            .unwrap();
        assert!(state.journal.0.as_ref().unwrap().borrow().edits.is_empty());
        state.settle_context(incoming).unwrap();
        assert!(state.position(&positions[0]).unwrap().is_read());
        Engine::new(&mut ids, &symbols, &types)
            .exit_scope(&mut state, &[])
            .unwrap();
        assert_eq!(state.current_scope(), symbols.root_scope());
        state.rollback_transaction(outer);
        assert_eq!(state, before);
        assert!(!state.position(&positions[0]).unwrap().is_read());
    }
    #[test]
    fn definitive_initialization_rebinding_rolls_back_the_previous_label_mapping() {
        let (mut ids, symbols, types, mut state, positions) = context(1);
        let source = ids.owner_label(positions[0].owner).unwrap();
        let target = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(1)));
        let ty = ids.address(positions[0].address).unwrap().ty;
        Engine::new(&mut ids, &symbols, &types)
            .apply(
                &mut state,
                &Operation::Reserve {
                    destination: target,
                    shape: ValueShape::leaf(ty),
                },
            )
            .unwrap();
        let before = state.clone();
        let ids_before = format!("{ids:?}");
        let id_transaction = ids.checkpoint();
        let outer = state.begin_transaction();
        Engine::new(&mut ids, &symbols, &types)
            .apply(
                &mut state,
                &Operation::Assign {
                    target: AssignmentTarget::Position(Region::whole(target)),
                    source: Region::whole(source),
                    effect: AssignmentEffect::Definitive,
                },
            )
            .unwrap();
        assert_ne!(
            state.lookup(target).unwrap().address,
            before.lookup(target).unwrap().address
        );
        state.rollback_transaction(outer);
        ids.rollback(id_transaction);
        assert_eq!(state, before);
        assert_eq!(format!("{ids:?}"), ids_before);
    }
}
