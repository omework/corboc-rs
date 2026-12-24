//! Persistent conditional owner stacks. The top derives masking; no independent
//! masked flag or mutable predecessor record exists in this representation.
use super::{
    GuardArena, GuardError, GuardId, InputRegion, OwnerId, PredicateId, guard::ConditionalFact,
};
use std::{
    collections::HashMap,
    hash::Hash,
    sync::atomic::{AtomicUsize, Ordering},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StackId {
    arena: usize,
    node: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StackError {
    Guard(GuardError),
    ForeignStack,
    NotActive,
    DuplicateOwner,
}
impl From<GuardError> for StackError {
    fn from(value: GuardError) -> Self {
        Self::Guard(value)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Node<E> {
    Empty,
    Input(InputRegion),
    Push {
        owner: E,
        below: StackId,
    },
    Choice {
        predicate: PredicateId,
        yes: StackId,
        no: StackId,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConditionalTop<E> {
    Empty,
    Input(InputRegion),
    Owner(E),
}

/// Shared immutable nodes; only scope-local root handles evolve. A Push may sit
/// directly above a conditional tail, so reading its top does not inspect that
/// tail or distribute the push across predecessor alternatives.
#[derive(Debug)]
pub struct ConditionalStacks<E = OwnerId> {
    id: usize,
    domain: GuardId,
    nodes: Vec<Node<E>>,
    unique: HashMap<Node<E>, StackId>,
    tops: HashMap<StackId, ConditionalFact<ConditionalTop<E>>>,
    membership: HashMap<(StackId, E), GuardId>,
    active: HashMap<(StackId, E), GuardId>,
}
pub(crate) type StackQueryCache<E> = (
    HashMap<StackId, ConditionalFact<ConditionalTop<E>>>,
    HashMap<(StackId, E), GuardId>,
    HashMap<(StackId, E), GuardId>,
);
impl<E: Clone + Eq + Hash> ConditionalStacks<E> {
    /// Immutable graph only; inspection dumps do not serialize query caches.
    pub(crate) fn saved_structure(&self) -> impl std::fmt::Debug + '_
    where
        E: std::fmt::Debug,
    {
        (&self.id, &self.domain, &self.nodes)
    }
    pub(crate) fn take_query_cache(&mut self) -> StackQueryCache<E> {
        (
            std::mem::take(&mut self.tops),
            std::mem::take(&mut self.membership),
            std::mem::take(&mut self.active),
        )
    }
    pub(crate) fn restore_query_cache(&mut self, cache: StackQueryCache<E>) {
        (self.tops, self.membership, self.active) = cache;
    }
    pub fn new(guards: &GuardArena) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .expect("stack arena identity overflow");
        let empty = StackId { arena: id, node: 0 };
        Self {
            id,
            domain: guards.truth(),
            nodes: vec![Node::Empty],
            unique: [(Node::Empty, empty)].into(),
            tops: HashMap::new(),
            membership: HashMap::new(),
            active: HashMap::new(),
        }
    }
    pub(crate) fn possible_predecessors(&self) -> Vec<super::SavedPredecessor> {
        let mut values = vec![super::SavedPredecessor::Definitive];
        for node in &self.nodes {
            match node {
                Node::Input(input) => values.push(super::SavedPredecessor::Input(input.clone())),
                Node::Push { owner, .. } => {
                    let _ = owner;
                }
                _ => {}
            }
        }
        values
    }
    /// Common case with no branches. A choice requires guarded resolution
    /// even if a single owner sits above both alternatives.
    pub(crate) fn linear_origin(&self, mut stack: StackId) -> Option<&E> {
        self.check(stack).ok()?;
        let mut origin = None;
        loop {
            match &self.nodes[stack.node] {
                Node::Empty | Node::Input(_) => return origin,
                Node::Choice { .. } => return None,
                Node::Push { owner, below } => {
                    origin = Some(owner);
                    stack = *below;
                }
            }
        }
    }

    /// Identity candidates for reverse lookup. The bool marks owners that
    /// can occur below another push. Never use these edges as proof of
    /// membership or of a predecessor on a particular guard.
    pub(crate) fn member_candidates(&self, root: StackId) -> Vec<(&E, bool)> {
        let mut pending = vec![(root, false)];
        let mut seen = std::collections::HashSet::new();
        let mut result = Vec::new();
        while let Some((id, covered)) = pending.pop() {
            if !seen.insert((id, covered)) {
                continue;
            }
            match &self.nodes[id.node] {
                Node::Empty | Node::Input(_) => {}
                Node::Push { owner, below } => {
                    result.push((owner, covered));
                    pending.push((*below, true));
                }
                Node::Choice { yes, no, .. } => {
                    pending.push((*yes, covered));
                    pending.push((*no, covered));
                }
            }
        }
        result
    }

    fn check(&self, id: StackId) -> Result<(), StackError> {
        if id.arena != self.id || id.node >= self.nodes.len() {
            Err(StackError::ForeignStack)
        } else {
            Ok(())
        }
    }
    fn check_guards(&self, guards: &GuardArena) -> Result<(), StackError> {
        guards.is_true(self.domain)?;
        Ok(())
    }
    fn intern(&mut self, node: Node<E>) -> StackId {
        if let Some(&id) = self.unique.get(&node) {
            return id;
        }
        let id = StackId {
            arena: self.id,
            node: self.nodes.len(),
        };
        self.nodes.push(node.clone());
        self.unique.insert(node, id);
        id
    }
    pub fn empty(&self) -> StackId {
        StackId {
            arena: self.id,
            node: 0,
        }
    }
    pub fn input(&mut self, region: InputRegion) -> StackId {
        self.intern(Node::Input(region))
    }
    pub fn push(
        &mut self,
        guards: &mut GuardArena,
        below: StackId,
        owner: E,
    ) -> Result<StackId, StackError> {
        let always = guards.truth();
        self.push_when(guards, below, owner, always)
    }
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }
    fn first(&self, root: StackId) -> Option<PredicateId> {
        match &self.nodes[root.node] {
            Node::Choice { predicate, .. } => Some(*predicate),
            _ => None,
        }
    }
    fn under(&self, root: StackId, predicate: PredicateId, yes: bool) -> StackId {
        match &self.nodes[root.node] {
            Node::Choice {
                predicate: p,
                yes: a,
                no: b,
            } if *p == predicate => {
                if yes {
                    *a
                } else {
                    *b
                }
            }
            _ => root,
        }
    }
    fn branch(&mut self, predicate: PredicateId, yes: StackId, no: StackId) -> StackId {
        if yes == no {
            yes
        } else {
            self.intern(Node::Choice { predicate, yes, no })
        }
    }
    pub fn select(
        &mut self,
        guards: &GuardArena,
        condition: GuardId,
        yes: StackId,
        no: StackId,
    ) -> Result<StackId, StackError> {
        self.check_guards(guards)?;
        self.check(yes)?;
        self.check(no)?;
        guards.is_true(condition)?;
        fn visit<E: Clone + Eq + Hash>(
            stacks: &mut ConditionalStacks<E>,
            guards: &GuardArena,
            g: GuardId,
            a: StackId,
            b: StackId,
            cache: &mut HashMap<(GuardId, StackId, StackId), StackId>,
        ) -> StackId {
            if guards.is_true(g).unwrap() {
                return a;
            }
            if guards.is_false(g).unwrap() {
                return b;
            }
            if a == b {
                return a;
            }
            if let Some(&root) = cache.get(&(g, a, b)) {
                return root;
            }
            let (gp, gy, gn) = guards.decision(g).unwrap().unwrap();
            let predicate = std::iter::once(gp)
                .chain(stacks.first(a))
                .chain(stacks.first(b))
                .min()
                .unwrap();
            let (gy, gn) = if predicate == gp { (gy, gn) } else { (g, g) };
            let yes = visit(
                stacks,
                guards,
                gy,
                stacks.under(a, predicate, true),
                stacks.under(b, predicate, true),
                cache,
            );
            let no = visit(
                stacks,
                guards,
                gn,
                stacks.under(a, predicate, false),
                stacks.under(b, predicate, false),
                cache,
            );
            let root = stacks.branch(predicate, yes, no);
            cache.insert((g, a, b), root);
            root
        }
        Ok(visit(self, guards, condition, yes, no, &mut HashMap::new()))
    }
    pub fn push_when(
        &mut self,
        guards: &mut GuardArena,
        root: StackId,
        owner: E,
        when: GuardId,
    ) -> Result<StackId, StackError> {
        self.check(root)?;
        self.check_guards(guards)?;
        if guards.is_false(when)? {
            return Ok(root);
        }
        let present = self.contains_when(guards, root, &owner)?;
        let overlap = guards.and(when, present)?;
        if !guards.is_false(overlap)? {
            return Err(StackError::DuplicateOwner);
        }
        let pushed = self.intern(Node::Push { owner, below: root });
        self.select(guards, when, pushed, root)
    }
    /// Presence anywhere in a predecessor chain, including a masked entry.
    /// The result is one guard, not a list of possible chains.
    pub fn contains_when(
        &mut self,
        guards: &mut GuardArena,
        root: StackId,
        owner: &E,
    ) -> Result<GuardId, StackError> {
        self.check(root)?;
        self.check_guards(guards)?;
        self.owner_condition(guards, root, owner, false)
    }
    /// A Boolean query over the immutable owner DAG. Do not construct a second
    /// multi-terminal resource fact only to immediately extract its predicate.
    fn owner_condition(
        &mut self,
        guards: &mut GuardArena,
        root: StackId,
        owner: &E,
        top_only: bool,
    ) -> Result<GuardId, StackError> {
        let key = (root, owner.clone());
        let cache = if top_only {
            &self.active
        } else {
            &self.membership
        };
        if let Some(&value) = cache.get(&key) {
            return Ok(value);
        }
        let value = match self.nodes[root.node].clone() {
            Node::Empty | Node::Input(_) => guards.falsehood(),
            Node::Push { owner: top, below } => {
                if &top == owner {
                    guards.truth()
                } else if top_only {
                    guards.falsehood()
                } else {
                    self.owner_condition(guards, below, owner, false)?
                }
            }
            Node::Choice { predicate, yes, no } => {
                let a = self.owner_condition(guards, yes, owner, top_only)?;
                let b = self.owner_condition(guards, no, owner, top_only)?;
                let condition = guards.variable(predicate)?;
                guards.select(condition, a, b)?
            }
        };
        let cache = if top_only {
            &mut self.active
        } else {
            &mut self.membership
        };
        cache.insert(key, value);
        Ok(value)
    }

    pub fn top(
        &mut self,
        guards: &mut GuardArena,
        root: StackId,
    ) -> Result<ConditionalFact<ConditionalTop<E>>, StackError> {
        self.check(root)?;
        self.check_guards(guards)?;
        if let Some(value) = self.tops.get(&root) {
            return Ok(value.clone());
        }
        let value = match self.nodes[root.node].clone() {
            Node::Empty => ConditionalFact::known(ConditionalTop::Empty),
            Node::Input(region) => ConditionalFact::known(ConditionalTop::Input(region)),
            Node::Push { owner, .. } => ConditionalFact::known(ConditionalTop::Owner(owner)),
            Node::Choice { predicate, yes, no } => {
                let a = self.top(guards, yes)?;
                let b = self.top(guards, no)?;
                let condition = guards.variable(predicate)?;
                ConditionalFact::select(guards, condition, &a, &b)?
            }
        };
        self.tops.insert(root, value.clone());
        Ok(value)
    }
    pub fn active_when(
        &mut self,
        guards: &mut GuardArena,
        root: StackId,
        owner: &E,
    ) -> Result<GuardId, StackError> {
        self.check(root)?;
        self.check_guards(guards)?;
        self.owner_condition(guards, root, owner, true)
    }

    /// Query the predecessor of an active entry without popping anything.
    /// The common validator uses the answer to validate restitution/destination
    /// lifetime; Empty and an external input obligation remain distinct.
    pub fn predecessor(
        &mut self,
        guards: &mut GuardArena,
        root: StackId,
        owner: &E,
        when: GuardId,
    ) -> Result<ConditionalFact<ConditionalTop<E>>, StackError> {
        self.predecessor_selected(guards, root, owner, when, true)
    }
    /// Inspect an existing predecessor link below a masking entry. This grants
    /// no access and never changes the stack; origin/lifetime proofs need the
    /// relation even when a temporary holder masks its predecessor.
    pub fn member_predecessor(
        &mut self,
        guards: &mut GuardArena,
        root: StackId,
        owner: &E,
        when: GuardId,
    ) -> Result<ConditionalFact<ConditionalTop<E>>, StackError> {
        self.predecessor_selected(guards, root, owner, when, false)
    }

    /// Visit each distinct member and its guarded predecessor once as a
    /// resource. Shared tails accumulate incoming guards; no chain/world list
    /// is materialized, including for masked predecessors.
    pub fn entries(
        &mut self,
        guards: &mut GuardArena,
        root: StackId,
        when: GuardId,
    ) -> Result<Vec<(E, GuardId, ConditionalFact<ConditionalTop<E>>)>, StackError> {
        self.check(root)?;
        self.check_guards(guards)?;
        let mut pending = vec![(root, when)];
        let mut seen: HashMap<StackId, GuardId> = HashMap::new();
        let mut indexes: HashMap<E, usize> = HashMap::new();
        let mut result: Vec<(E, GuardId, ConditionalFact<ConditionalTop<E>>)> = vec![];
        while let Some((node, arriving)) = pending.pop() {
            let previous = seen.get(&node).copied().unwrap_or(guards.falsehood());
            let not_seen = guards.not(previous)?;
            let delta = guards.and(arriving, not_seen)?;
            if guards.is_false(delta)? {
                continue;
            }
            seen.insert(node, guards.or(previous, delta)?);
            match self.nodes[node.node].clone() {
                Node::Empty | Node::Input(_) => {}
                Node::Push { owner, below } => {
                    let predecessor = self.top(guards, below)?;
                    let index = *indexes.entry(owner.clone()).or_insert_with(|| {
                        let index = result.len();
                        result.push((
                            owner,
                            guards.falsehood(),
                            ConditionalFact::known(ConditionalTop::Empty),
                        ));
                        index
                    });
                    let entry = &mut result[index];
                    entry.1 = guards.or(entry.1, delta)?;
                    entry.2 = ConditionalFact::select(guards, delta, &predecessor, &entry.2)?;
                    pending.push((below, delta));
                }
                Node::Choice { predicate, yes, no } => {
                    let condition = guards.variable(predicate)?;
                    let opposite = guards.not(condition)?;
                    pending.push((no, guards.and(delta, opposite)?));
                    pending.push((yes, guards.and(delta, condition)?));
                }
            }
        }
        Ok(result)
    }
    fn predecessor_selected(
        &mut self,
        guards: &mut GuardArena,
        root: StackId,
        owner: &E,
        when: GuardId,
        require_active: bool,
    ) -> Result<ConditionalFact<ConditionalTop<E>>, StackError> {
        let permitted = if require_active {
            self.active_when(guards, root, owner)?
        } else {
            self.contains_when(guards, root, owner)?
        };
        if !guards.implies(when, permitted)? {
            return Err(StackError::NotActive);
        }
        fn visit<E: Clone + Eq + Hash>(
            stacks: &mut ConditionalStacks<E>,
            guards: &mut GuardArena,
            root: StackId,
            owner: &E,
            cache: &mut HashMap<StackId, ConditionalFact<ConditionalTop<E>>>,
        ) -> Result<ConditionalFact<ConditionalTop<E>>, StackError> {
            if let Some(saved) = cache.get(&root) {
                return Ok(saved.clone());
            }
            let value = match stacks.nodes[root.node].clone() {
                Node::Push { owner: top, below } if &top == owner => stacks.top(guards, below)?,
                Node::Push { below, .. } => visit(stacks, guards, below, owner, cache)?,
                Node::Choice { predicate, yes, no } => {
                    let yes = visit(stacks, guards, yes, owner, cache)?;
                    let no = visit(stacks, guards, no, owner, cache)?;
                    let condition = guards.variable(predicate)?;
                    ConditionalFact::select(guards, condition, &yes, &no)?
                }
                // This arm is unreachable under `when`; preserving a neutral
                // value outside it does not manufacture an active predecessor.
                _ => ConditionalFact::known(ConditionalTop::Empty),
            };
            cache.insert(root, value.clone());
            Ok(value)
        }
        visit(self, guards, root, owner, &mut HashMap::new())
    }
    fn edit_member(
        &mut self,
        guards: &mut GuardArena,
        root: StackId,
        owner: &E,
        replacement: Option<&E>,
        cache: &mut HashMap<StackId, StackId>,
    ) -> StackId {
        if let Some(&saved) = cache.get(&root) {
            return saved;
        }
        let next = match self.nodes[root.node].clone() {
            Node::Push { owner: top, below } if &top == owner => match replacement {
                Some(value) => self.intern(Node::Push {
                    owner: value.clone(),
                    below,
                }),
                None => below,
            },
            Node::Push { owner: top, below } => {
                let below = self.edit_member(guards, below, owner, replacement, cache);
                self.intern(Node::Push { owner: top, below })
            }
            Node::Choice { predicate, yes, no } => {
                let yes = self.edit_member(guards, yes, owner, replacement, cache);
                let no = self.edit_member(guards, no, owner, replacement, cache);
                // Removing a Push can reveal an earlier predicate in its tail.
                // Reorder/cofactor that revealed root instead of nesting an
                // unnormalized Choice and losing predicate correlations.
                let condition = guards.variable(predicate).unwrap();
                self.select(guards, condition, yes, no).unwrap()
            }
            _ => root,
        };
        cache.insert(root, next);
        next
    }
    /// Primitive caller still checks integrity, contracts, cleanup and lifetime.
    /// This operation validates selected active ownership and changes the stack;
    /// it does not pretend a failed restitution is destruction.
    pub fn pop_when(
        &mut self,
        guards: &mut GuardArena,
        root: StackId,
        owner: &E,
        when: GuardId,
    ) -> Result<StackId, StackError> {
        self.check(root)?;
        self.check_guards(guards)?;
        if guards.is_false(when)? {
            return Ok(root);
        }
        let active = self.active_when(guards, root, owner)?;
        if !guards.implies(when, active)? {
            return Err(StackError::NotActive);
        }
        let popped = self.edit_member(guards, root, owner, None, &mut HashMap::new());
        self.select(guards, when, popped, root)
    }
    /// Relabel the selected active possession without changing its predecessor
    /// chain. Definitive eligibility and binding consumption remain engine checks.
    pub fn relabel_when(
        &mut self,
        guards: &mut GuardArena,
        root: StackId,
        owner: &E,
        replacement: &E,
        when: GuardId,
    ) -> Result<StackId, StackError> {
        self.relabel_selected(guards, root, owner, replacement, when, true)
    }
    /// Retarget a logical position anywhere in its chain. Whole-value movement
    /// can retarget a contained zero-byte predecessor while a loan is above it.
    /// Eligibility and destination lifetime are still shared engine checks.
    pub fn relabel_member_when(
        &mut self,
        guards: &mut GuardArena,
        root: StackId,
        owner: &E,
        replacement: &E,
        when: GuardId,
    ) -> Result<StackId, StackError> {
        self.relabel_selected(guards, root, owner, replacement, when, false)
    }
    fn relabel_selected(
        &mut self,
        guards: &mut GuardArena,
        root: StackId,
        owner: &E,
        replacement: &E,
        when: GuardId,
        require_active: bool,
    ) -> Result<StackId, StackError> {
        self.check(root)?;
        self.check_guards(guards)?;
        if guards.is_false(when)? {
            return Ok(root);
        }
        let active = if require_active {
            self.active_when(guards, root, owner)?
        } else {
            self.contains_when(guards, root, owner)?
        };
        if !guards.implies(when, active)? {
            return Err(StackError::NotActive);
        }
        if owner != replacement {
            let present = self.contains_when(guards, root, replacement)?;
            let overlap = guards.and(when, present)?;
            if !guards.is_false(overlap)? {
                return Err(StackError::DuplicateOwner);
            }
        }
        let changed = self.edit_member(guards, root, owner, Some(replacement), &mut HashMap::new());
        self.select(guards, when, changed, root)
    }
    /// Boundary edit after the shared resolver proves an ending predecessor can
    /// be bypassed. Surviving tops and their remaining conditional tails stay
    /// in place. This method supplies no escape/cleanup permission by itself.
    pub fn bypass_when(
        &mut self,
        guards: &mut GuardArena,
        root: StackId,
        owner: &E,
        when: GuardId,
    ) -> Result<StackId, StackError> {
        self.check(root)?;
        self.check_guards(guards)?;
        if guards.is_false(when)? {
            return Ok(root);
        }
        let present = self.contains_when(guards, root, owner)?;
        if !guards.implies(when, present)? {
            return Err(StackError::NotActive);
        }
        let changed = self.edit_member(guards, root, owner, None, &mut HashMap::new());
        self.select(guards, when, changed, root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conditional_push_pop_derives_masking_and_retains_independent_choices() {
        let mut guards = GuardArena::new();
        let g = guards.new_predicate();
        let h = guards.new_predicate();
        let mut stacks = ConditionalStacks::new(&guards);
        let empty = stacks.empty();
        let a = stacks.push(&mut guards, empty, 'a').unwrap();
        let b = stacks.push(&mut guards, empty, 'b').unwrap();
        let c = stacks.push(&mut guards, empty, 'c').unwrap();
        let d = stacks.push(&mut guards, empty, 'd').unwrap();
        let not_g = guards.not(g).unwrap();
        let not_h = guards.not(h).unwrap();
        let ax = stacks.push_when(&mut guards, a, 'x', g).unwrap();
        let bx = stacks.push_when(&mut guards, b, 'x', not_g).unwrap();
        let cy = stacks.push_when(&mut guards, c, 'y', h).unwrap();
        let dy = stacks.push_when(&mut guards, d, 'y', not_h).unwrap();
        assert_eq!(stacks.active_when(&mut guards, ax, &'a').unwrap(), not_g);
        assert_eq!(stacks.active_when(&mut guards, bx, &'b').unwrap(), g);
        assert_eq!(stacks.pop_when(&mut guards, ax, &'x', g).unwrap(), a);
        assert_eq!(stacks.pop_when(&mut guards, bx, &'x', not_g).unwrap(), b);
        assert_eq!(stacks.active_when(&mut guards, cy, &'y').unwrap(), h);
        assert_eq!(stacks.active_when(&mut guards, dy, &'y').unwrap(), not_h);
        assert_eq!(stacks.pop_when(&mut guards, cy, &'y', h).unwrap(), c);
        assert_eq!(stacks.pop_when(&mut guards, dy, &'y', not_h).unwrap(), d);
        assert!(stacks.node_count() < 20);
    }
    #[test]
    fn common_top_does_not_distribute_over_a_conditional_predecessor() {
        let mut guards = GuardArena::new();
        let g = guards.new_predicate();
        let mut stacks = ConditionalStacks::new(&guards);
        let empty = stacks.empty();
        let a = stacks.push(&mut guards, empty, 'a').unwrap();
        let b = stacks.push(&mut guards, empty, 'b').unwrap();
        let previous = stacks.select(&guards, g, a, b).unwrap();
        let top = stacks.push(&mut guards, previous, 'z').unwrap();
        assert_eq!(
            stacks.top(&mut guards, top).unwrap().as_known(),
            Some(&ConditionalTop::Owner('z'))
        );
        let always = guards.truth();
        assert_eq!(
            stacks.pop_when(&mut guards, top, &'z', always).unwrap(),
            previous
        );
    }
    #[test]
    fn many_independent_decisions_allocate_linear_stack_nodes_not_worlds() {
        let mut guards = GuardArena::new();
        let mut stacks = ConditionalStacks::<usize>::new(&guards);
        let empty = stacks.empty();
        let mut roots = vec![];
        for i in 0..24 {
            let g = guards.new_predicate();
            let a = stacks.push(&mut guards, empty, i * 3).unwrap();
            let b = stacks.push(&mut guards, empty, i * 3 + 1).unwrap();
            let not_g = guards.not(g).unwrap();
            let left = stacks.push_when(&mut guards, a, i * 3 + 2, g).unwrap();
            let right = stacks.push_when(&mut guards, b, i * 3 + 2, not_g).unwrap();
            roots.push((g, not_g, a, b, left, right, i * 3 + 2));
        }
        assert!(stacks.node_count() <= 24 * 6 + 1);
        assert!(guards.node_count() <= 24 * 2 + 2);
        for (g, not_g, a, b, left, right, owner) in roots {
            assert_eq!(stacks.pop_when(&mut guards, left, &owner, g).unwrap(), a);
            assert_eq!(
                stacks.pop_when(&mut guards, right, &owner, not_g).unwrap(),
                b
            );
        }
    }
    #[test]
    fn unknown_input_is_not_empty_and_a_masked_owner_cannot_be_popped() {
        let mut guards = GuardArena::new();
        let mut stacks = ConditionalStacks::new(&guards);
        let input = InputRegion {
            parameter: 0,
            path: vec![],
        };
        let tail = stacks.input(input.clone());
        assert_eq!(
            stacks.top(&mut guards, tail).unwrap().as_known(),
            Some(&ConditionalTop::Input(input))
        );
        let top = stacks.push(&mut guards, tail, 'x').unwrap();
        let always = guards.truth();
        assert_eq!(
            stacks.pop_when(&mut guards, top, &'a', always),
            Err(StackError::NotActive)
        );
        assert_eq!(
            stacks.pop_when(&mut guards, top, &'x', always).unwrap(),
            tail
        );
        let mut other = ConditionalStacks::new(&guards);
        assert_eq!(
            other.push(&mut guards, top, 'z'),
            Err(StackError::ForeignStack)
        );
        let foreign = GuardArena::new();
        assert_eq!(
            stacks.select(&foreign, foreign.truth(), top, tail),
            Err(StackError::Guard(GuardError::ForeignDomain))
        );
    }
    #[test]
    fn duplicate_entries_are_rejected_only_where_their_presence_overlaps() {
        let mut guards = GuardArena::new();
        let g = guards.new_predicate();
        let not_g = guards.not(g).unwrap();
        let mut stacks = ConditionalStacks::new(&guards);
        let empty = stacks.empty();
        let root = stacks.push_when(&mut guards, empty, 'a', g).unwrap();
        assert_eq!(
            stacks.push_when(&mut guards, root, 'a', g),
            Err(StackError::DuplicateOwner)
        );
        assert_eq!(
            stacks.push(&mut guards, root, 'a'),
            Err(StackError::DuplicateOwner)
        );
        let both = stacks.push_when(&mut guards, root, 'a', not_g).unwrap();
        assert_eq!(
            stacks.active_when(&mut guards, both, &'a').unwrap(),
            guards.truth()
        );
        let above = stacks.push(&mut guards, both, 'b').unwrap();
        let always = guards.truth();
        assert_eq!(
            stacks.relabel_when(&mut guards, above, &'b', &'a', always),
            Err(StackError::DuplicateOwner)
        );
    }
    #[test]
    fn relabel_then_end_does_not_resurrect_a_consumed_source_or_erase_external_restitution() {
        let mut guards = GuardArena::new();
        let g = guards.new_predicate();
        let not_g = guards.not(g).unwrap();
        let mut stacks = ConditionalStacks::new(&guards);
        let input = InputRegion {
            parameter: 0,
            path: vec![],
        };
        for tail in [stacks.empty(), stacks.input(input.clone())] {
            let source = stacks.push(&mut guards, tail, 'a').unwrap();
            let moved = stacks
                .relabel_when(&mut guards, source, &'a', &'b', g)
                .unwrap();
            assert_eq!(stacks.active_when(&mut guards, moved, &'a').unwrap(), not_g);
            assert_eq!(stacks.active_when(&mut guards, moved, &'b').unwrap(), g);
            let ended = stacks.pop_when(&mut guards, moved, &'b', g).unwrap();
            assert_eq!(stacks.active_when(&mut guards, ended, &'a').unwrap(), not_g);
            assert_eq!(
                stacks.contains_when(&mut guards, ended, &'b').unwrap(),
                guards.falsehood()
            );
            assert_eq!(ended, stacks.select(&guards, g, tail, source).unwrap());
            let acquired = stacks.push_when(&mut guards, ended, 'x', not_g).unwrap();
            assert_eq!(
                stacks.pop_when(&mut guards, acquired, &'x', not_g).unwrap(),
                ended
            );
        }
    }
    #[test]
    fn boundary_bypass_preserves_a_common_survivor_and_the_exact_external_tail() {
        let mut guards = GuardArena::new();
        let g = guards.new_predicate();
        let mut stacks = ConditionalStacks::new(&guards);
        let input = InputRegion {
            parameter: 2,
            path: vec![super::super::Component::Index(1)],
        };
        let incoming = stacks.input(input.clone());
        let local = stacks.push(&mut guards, incoming, 'a').unwrap();
        let empty = stacks.empty();
        let other = stacks.push(&mut guards, empty, 'b').unwrap();
        let previous = stacks.select(&guards, g, local, other).unwrap();
        let survivor = stacks.push(&mut guards, previous, 'x').unwrap();
        let bypassed = stacks.bypass_when(&mut guards, survivor, &'a', g).unwrap();
        assert_eq!(
            stacks.active_when(&mut guards, bypassed, &'x').unwrap(),
            guards.truth()
        );
        assert_eq!(
            stacks.contains_when(&mut guards, bypassed, &'a').unwrap(),
            guards.falsehood()
        );
        let always = guards.truth();
        let predecessor = stacks
            .predecessor(&mut guards, bypassed, &'x', always)
            .unwrap();
        assert_eq!(
            predecessor
                .predicate(&mut guards, |p| *p == ConditionalTop::Input(input.clone()))
                .unwrap(),
            g
        );
        let restored = stacks
            .pop_when(&mut guards, bypassed, &'x', always)
            .unwrap();
        let expected = stacks.select(&guards, g, incoming, other).unwrap();
        assert_eq!(restored, expected);
    }
    #[test]
    fn guarded_stack_edits_match_independent_concrete_oracles_after_revealing_hidden_choices() {
        let mut guards = GuardArena::new();
        let g = guards.new_predicate();
        let h = guards.new_predicate();
        let k = guards.new_predicate();
        let gh = guards.xor(g, h).unwrap();
        let mut stacks = ConditionalStacks::<usize>::new(&guards);
        let mut root = stacks.empty();
        // Concrete assignments are a small independent test oracle only. The
        // implementation's push/pop/bypass operations use no such case vector.
        let assignments: Vec<Vec<bool>> = (0..8)
            .map(|bits| (0..3).map(|b| bits & (1 << b) != 0).collect())
            .collect();
        let mut oracle: Vec<Vec<usize>> = vec![vec![]; 8];
        for owner in 0..24 {
            let when = [g, h, k, gh, guards.truth()][owner % 5];
            root = stacks.push_when(&mut guards, root, owner, when).unwrap();
            for (values, stack) in assignments.iter().zip(&mut oracle) {
                if guards.evaluate(when, values).unwrap() {
                    stack.push(owner);
                }
            }
            if owner % 3 == 2 {
                let old = owner - 1;
                let active = stacks.active_when(&mut guards, root, &old).unwrap();
                root = stacks.pop_when(&mut guards, root, &old, active).unwrap();
                for stack in &mut oracle {
                    if stack.last() == Some(&old) {
                        stack.pop();
                    }
                }
            }
            if owner % 4 == 3 {
                let old = owner - 2;
                let present = stacks.contains_when(&mut guards, root, &old).unwrap();
                let when = guards.and(present, g).unwrap();
                root = stacks.bypass_when(&mut guards, root, &old, when).unwrap();
                for (values, stack) in assignments.iter().zip(&mut oracle) {
                    if guards.evaluate(when, values).unwrap() {
                        stack.retain(|entry| *entry != old);
                    }
                }
            }
            let top = stacks.top(&mut guards, root).unwrap();
            for (values, stack) in assignments.iter().zip(&oracle) {
                let expected = stack
                    .last()
                    .copied()
                    .map_or(ConditionalTop::Empty, ConditionalTop::Owner);
                let equal = top
                    .predicate(&mut guards, |value| *value == expected)
                    .unwrap();
                assert!(
                    guards.evaluate(equal, values).unwrap(),
                    "after owner {owner}, assignment {values:?}"
                );
            }
        }
        let count = stacks.node_count();
        let never = guards.falsehood();
        assert_eq!(
            stacks.push_when(&mut guards, root, 99, never).unwrap(),
            root
        );
        assert_eq!(
            stacks.pop_when(&mut guards, root, &99, never).unwrap(),
            root
        );
        assert_eq!(
            stacks.bypass_when(&mut guards, root, &99, never).unwrap(),
            root
        );
        assert_eq!(stacks.node_count(), count);
    }
    #[test]
    fn member_retargeting_preserves_the_active_loan_and_its_conditional_predecessor() {
        let mut guards = GuardArena::new();
        let g = guards.new_predicate();
        let not_g = guards.not(g).unwrap();
        let mut stacks = ConditionalStacks::new(&guards);
        let empty = stacks.empty();
        let original = stacks.push(&mut guards, empty, 'a').unwrap();
        let loan = stacks.push(&mut guards, original, 'x').unwrap();
        let replaced = stacks
            .relabel_member_when(&mut guards, loan, &'a', &'b', g)
            .unwrap();
        let always = guards.truth();
        assert_eq!(
            stacks.active_when(&mut guards, replaced, &'x').unwrap(),
            always
        );
        let predecessor = stacks
            .predecessor(&mut guards, replaced, &'x', always)
            .unwrap();
        assert_eq!(
            predecessor
                .predicate(&mut guards, |p| *p == ConditionalTop::Owner('b'))
                .unwrap(),
            g
        );
        assert_eq!(
            predecessor
                .predicate(&mut guards, |p| *p == ConditionalTop::Owner('a'))
                .unwrap(),
            not_g
        );
        let restored = stacks
            .pop_when(&mut guards, replaced, &'x', always)
            .unwrap();
        assert_eq!(stacks.active_when(&mut guards, restored, &'b').unwrap(), g);
        assert_eq!(
            stacks.active_when(&mut guards, restored, &'a').unwrap(),
            not_g
        );
        assert_eq!(
            stacks.relabel_member_when(&mut guards, loan, &'a', &'x', always),
            Err(StackError::DuplicateOwner)
        );
    }
    #[test]
    fn direct_owner_queries_match_top_and_keep_independent_masks_as_guards() {
        let mut guards = GuardArena::new();
        let mut stacks = ConditionalStacks::<usize>::new(&guards);
        let mut root = stacks.empty();
        let mut conditions = vec![];
        for owner in 0..40 {
            let when = guards.new_predicate();
            conditions.push(when);
            root = stacks.push_when(&mut guards, root, owner, when).unwrap();
        }
        let nodes = stacks.node_count();
        let mut no_later = guards.truth();
        for owner in (0..40).rev() {
            let expected = guards.and(conditions[owner], no_later).unwrap();
            assert_eq!(
                stacks.active_when(&mut guards, root, &owner).unwrap(),
                expected
            );
            assert_eq!(
                stacks.contains_when(&mut guards, root, &owner).unwrap(),
                conditions[owner]
            );
            let absent = guards.not(conditions[owner]).unwrap();
            no_later = guards.and(no_later, absent).unwrap();
        }
        assert_eq!(stacks.node_count(), nodes);
        assert!(
            stacks.tops.is_empty(),
            "Boolean queries must not materialize top-value facts"
        );
        // This is a polynomial bound on Boolean algebra work for this family,
        // not the compiler's independent 4096 control-frontier budget. Forty
        // optional owners represent 2^40 chains with shared stack nodes.
        assert!(
            guards.node_count() < 40_usize.pow(3),
            "{} Boolean nodes",
            guards.node_count()
        );
        assert!(stacks.active.len() <= 40 * nodes);
        assert!(stacks.membership.len() <= 40 * nodes);
        let top = stacks.top(&mut guards, root).unwrap();
        for owner in 0..40 {
            let oracle = top
                .predicate(&mut guards, |t| *t == ConditionalTop::Owner(owner))
                .unwrap();
            assert_eq!(
                stacks.active_when(&mut guards, root, &owner).unwrap(),
                oracle
            );
        }
    }
}
