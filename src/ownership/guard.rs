//! Shared predicate graphs for the evolving scope state. Decisions are created
//! from value predicates, never by assigning bit patterns to execution cases.
#[path = "guard_proof.rs"]
mod proof;
#[path = "guard_query.rs"]
mod query;
pub use proof::{GuardDecision, GuardProof};
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GuardId {
    domain: usize,
    node: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PredicateId {
    domain: usize,
    index: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuardError {
    ForeignDomain,
    InvalidNode,
    UnboundPredicate(PredicateId),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum BooleanOp {
    And,
    Or,
    Xor,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Node {
    False,
    True,
    Test {
        predicate: PredicateId,
        yes: usize,
        no: usize,
    },
}

/// One canonical graph per ownership analysis. A node is a predicate or a
/// boolean result, not a full ownership state or an execution assignment.
#[derive(Debug)]
pub struct GuardArena {
    domain: usize,
    predicates: usize,
    nodes: Vec<Node>,
    unique: HashMap<(PredicateId, usize, usize), usize>,
    binary: HashMap<(BooleanOp, usize, usize), usize>,
    negated: HashMap<usize, usize>,
    selected: HashMap<(usize, usize, usize), usize>,
    derived: Arc<std::sync::Mutex<query::DerivedGuards>>,
}
impl Default for GuardArena {
    fn default() -> Self {
        Self::new()
    }
}
impl GuardArena {
    pub fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let domain = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .expect("guard domain identity overflow");
        Self {
            domain,
            predicates: 0,
            nodes: vec![Node::False, Node::True],
            unique: HashMap::new(),
            binary: HashMap::new(),
            negated: HashMap::new(),
            selected: HashMap::new(),
            derived: Arc::new(std::sync::Mutex::new(query::DerivedGuards::default())),
        }
    }
    fn handle(&self, node: usize) -> GuardId {
        GuardId {
            domain: self.domain,
            node,
        }
    }
    fn check(&self, guard: GuardId) -> Result<usize, GuardError> {
        if guard.domain != self.domain {
            return Err(GuardError::ForeignDomain);
        }
        if guard.node >= self.nodes.len() {
            return Err(GuardError::InvalidNode);
        }
        Ok(guard.node)
    }
    pub fn truth(&self) -> GuardId {
        self.handle(1)
    }
    pub fn falsehood(&self) -> GuardId {
        self.handle(0)
    }
    pub fn is_false(&self, guard: GuardId) -> Result<bool, GuardError> {
        Ok(self.check(guard)? == 0)
    }
    pub fn is_true(&self, guard: GuardId) -> Result<bool, GuardError> {
        Ok(self.check(guard)? == 1)
    }
    pub fn new_predicate(&mut self) -> GuardId {
        let predicate = PredicateId {
            domain: self.domain,
            index: self.predicates,
        };
        self.predicates = self
            .predicates
            .checked_add(1)
            .expect("predicate identity overflow");
        let node = self.intern(predicate, 1, 0);
        self.handle(node)
    }
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }
    pub fn predicate_count(&self) -> usize {
        self.predicates
    }
    pub(super) fn decision(
        &self,
        guard: GuardId,
    ) -> Result<Option<(PredicateId, GuardId, GuardId)>, GuardError> {
        Ok(match self.nodes[self.check(guard)?] {
            Node::Test { predicate, yes, no } => {
                Some((predicate, self.handle(yes), self.handle(no)))
            }
            _ => None,
        })
    }
    pub(super) fn variable(&mut self, predicate: PredicateId) -> Result<GuardId, GuardError> {
        if predicate.domain != self.domain {
            return Err(GuardError::ForeignDomain);
        }
        if predicate.index >= self.predicates {
            return Err(GuardError::InvalidNode);
        }
        let node = self.intern(predicate, 1, 0);
        Ok(self.handle(node))
    }
    fn intern(&mut self, predicate: PredicateId, yes: usize, no: usize) -> usize {
        if yes == no {
            return yes;
        }
        if let Some(&node) = self.unique.get(&(predicate, yes, no)) {
            return node;
        }
        let node = self.nodes.len();
        self.nodes.push(Node::Test { predicate, yes, no });
        self.unique.insert((predicate, yes, no), node);
        node
    }
    fn first(&self, node: usize) -> Option<PredicateId> {
        match self.nodes[node] {
            Node::Test { predicate, .. } => Some(predicate),
            _ => None,
        }
    }
    fn under(&self, node: usize, predicate: PredicateId, yes: bool) -> usize {
        match self.nodes[node] {
            Node::Test {
                predicate: p,
                yes: a,
                no: b,
            } if p == predicate => {
                if yes {
                    a
                } else {
                    b
                }
            }
            _ => node,
        }
    }
    fn apply(&mut self, op: BooleanOp, mut a: usize, mut b: usize) -> usize {
        if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        match op {
            BooleanOp::And => {
                if a == 0 || b == 0 {
                    return 0;
                }
                if a == 1 {
                    return b;
                }
                if a == b {
                    return a;
                }
            }
            BooleanOp::Or => {
                if a == 1 || b == 1 {
                    return 1;
                }
                if a == 0 {
                    return b;
                }
                if a == b {
                    return a;
                }
            }
            BooleanOp::Xor => {
                if a == b {
                    return 0;
                }
                if a == 0 {
                    return b;
                }
            }
        }
        if let Some(&node) = self.binary.get(&(op, a, b)) {
            return node;
        }
        let predicate = self
            .first(a)
            .into_iter()
            .chain(self.first(b))
            .min()
            .expect("nonconstant boolean operation");
        let yes = self.apply(
            op,
            self.under(a, predicate, true),
            self.under(b, predicate, true),
        );
        let no = self.apply(
            op,
            self.under(a, predicate, false),
            self.under(b, predicate, false),
        );
        let node = self.intern(predicate, yes, no);
        self.binary.insert((op, a, b), node);
        node
    }
    fn binary(&mut self, op: BooleanOp, a: GuardId, b: GuardId) -> Result<GuardId, GuardError> {
        let a = self.check(a)?;
        let b = self.check(b)?;
        let node = self.apply(op, a, b);
        Ok(self.handle(node))
    }
    pub fn and(&mut self, a: GuardId, b: GuardId) -> Result<GuardId, GuardError> {
        self.binary(BooleanOp::And, a, b)
    }
    pub fn or(&mut self, a: GuardId, b: GuardId) -> Result<GuardId, GuardError> {
        self.binary(BooleanOp::Or, a, b)
    }
    pub fn xor(&mut self, a: GuardId, b: GuardId) -> Result<GuardId, GuardError> {
        self.binary(BooleanOp::Xor, a, b)
    }
    pub fn not(&mut self, guard: GuardId) -> Result<GuardId, GuardError> {
        let guard = self.check(guard)?;
        fn visit(arena: &mut GuardArena, node: usize) -> usize {
            if node < 2 {
                return 1 - node;
            }
            if let Some(&other) = arena.negated.get(&node) {
                return other;
            }
            let Node::Test { predicate, yes, no } = arena.nodes[node] else {
                unreachable!()
            };
            let yes = visit(arena, yes);
            let no = visit(arena, no);
            let other = arena.intern(predicate, yes, no);
            arena.negated.insert(node, other);
            arena.negated.insert(other, node);
            other
        }
        let node = visit(self, guard);
        Ok(self.handle(node))
    }
    pub fn select(
        &mut self,
        condition: GuardId,
        yes: GuardId,
        no: GuardId,
    ) -> Result<GuardId, GuardError> {
        let condition = self.check(condition)?;
        let yes = self.check(yes)?;
        let no = self.check(no)?;
        fn visit(arena: &mut GuardArena, g: usize, a: usize, b: usize) -> usize {
            if g == 1 || a == b {
                return a;
            }
            if g == 0 {
                return b;
            }
            if a == 1 && b == 0 {
                return g;
            }
            if let Some(&known) = arena.selected.get(&(g, a, b)) {
                return known;
            }
            // Cofactor the three existing Boolean equations directly. Expanding
            // (g & a) | (!g & b) first creates unused intermediate equations.
            let predicate = [arena.first(g), arena.first(a), arena.first(b)]
                .into_iter()
                .flatten()
                .min()
                .expect("nonconstant conditional");
            let yes = visit(
                arena,
                arena.under(g, predicate, true),
                arena.under(a, predicate, true),
                arena.under(b, predicate, true),
            );
            let no = visit(
                arena,
                arena.under(g, predicate, false),
                arena.under(a, predicate, false),
                arena.under(b, predicate, false),
            );
            let node = arena.intern(predicate, yes, no);
            arena.selected.insert((g, a, b), node);
            node
        }
        let node = visit(self, condition, yes, no);
        Ok(self.handle(node))
    }

    /// Bind one formal predicate only where its actual operand is present.
    /// Outside that guard the equation imposes no constraint.
    pub(super) fn bind_when(
        &mut self,
        under: GuardId,
        formal: GuardId,
        actual: GuardId,
    ) -> Result<GuardId, GuardError> {
        let opposite = self.not(actual)?;
        let same = self.select(formal, actual, opposite)?;
        self.select(under, same, self.truth())
    }

    pub fn implies(&mut self, premise: GuardId, conclusion: GuardId) -> Result<bool, GuardError> {
        let inverse = self.not(conclusion)?;
        let counterexample = self.and(premise, inverse)?;
        self.is_false(counterexample)
    }
    #[cfg(test)]
    pub(super) fn evaluate(&self, guard: GuardId, values: &[bool]) -> Result<bool, GuardError> {
        let mut node = self.check(guard)?;
        loop {
            match self.nodes[node] {
                Node::False => return Ok(false),
                Node::True => return Ok(true),
                Node::Test { predicate, yes, no } => {
                    node = if *values.get(predicate.index).ok_or(GuardError::InvalidNode)? {
                        yes
                    } else {
                        no
                    };
                }
            }
        }
    }
}

/// One conditional resource field, not a conditional map of complete states.
#[derive(Debug, PartialEq, Eq)]
pub struct ConditionalFact<T> {
    domain: Option<usize>,
    root: Arc<ValueNode<T>>,
}
#[derive(Debug, PartialEq, Eq)]
enum ValueNode<T> {
    Known(T),
    Test {
        predicate: PredicateId,
        yes: ConditionalFact<T>,
        no: ConditionalFact<T>,
    },
}
impl<T> Clone for ConditionalFact<T> {
    fn clone(&self) -> Self {
        Self {
            domain: self.domain,
            root: self.root.clone(),
        }
    }
}
impl<T> ConditionalFact<T> {
    pub fn known(value: T) -> Self {
        Self {
            domain: None,
            root: Arc::new(ValueNode::Known(value)),
        }
    }
    pub fn as_known(&self) -> Option<&T> {
        match self.root.as_ref() {
            ValueNode::Known(value) => Some(value),
            _ => None,
        }
    }
    fn first(&self) -> Option<PredicateId> {
        match self.root.as_ref() {
            ValueNode::Test { predicate, .. } => Some(*predicate),
            _ => None,
        }
    }
    fn under(&self, predicate: PredicateId, yes: bool) -> &Self {
        match self.root.as_ref() {
            ValueNode::Test {
                predicate: p,
                yes: a,
                no: b,
            } if *p == predicate => {
                if yes {
                    a
                } else {
                    b
                }
            }
            _ => self,
        }
    }
    /// Constant-time equality for unchanged persistent field handles.
    pub(crate) fn same_node(&self, other: &Self) -> bool {
        self.domain == other.domain && self.pointer() == other.pointer()
    }
    /// Identity candidates only; this deliberately exposes no permission guard.
    pub(crate) fn values(&self) -> Vec<&T> {
        let mut pending = vec![self];
        let mut seen = std::collections::HashSet::new();
        let mut values = vec![];
        while let Some(fact) = pending.pop() {
            if !seen.insert(fact.pointer()) {
                continue;
            }
            match fact.root.as_ref() {
                ValueNode::Known(value) => values.push(value),
                ValueNode::Test { yes, no, .. } => {
                    pending.push(yes);
                    pending.push(no);
                }
            }
        }
        values
    }
    fn pointer(&self) -> usize {
        Arc::as_ptr(&self.root) as usize
    }
    fn check(&self, arena: &GuardArena) -> Result<(), GuardError> {
        if self.domain.is_some_and(|d| d != arena.domain) {
            Err(GuardError::ForeignDomain)
        } else {
            Ok(())
        }
    }
}
impl<T: Eq> ConditionalFact<T> {
    fn branch(predicate: PredicateId, mut yes: Self, mut no: Self) -> Self {
        yes.domain = Some(predicate.domain);
        no.domain = Some(predicate.domain);
        if yes.pointer() == no.pointer() || yes == no {
            return yes;
        }
        Self {
            domain: Some(predicate.domain),
            root: Arc::new(ValueNode::Test { predicate, yes, no }),
        }
    }
    pub fn select(
        arena: &GuardArena,
        condition: GuardId,
        yes: &Self,
        no: &Self,
    ) -> Result<Self, GuardError> {
        yes.check(arena)?;
        no.check(arena)?;
        arena.check(condition)?;
        fn visit<T: Eq>(
            arena: &GuardArena,
            g: GuardId,
            a: &ConditionalFact<T>,
            b: &ConditionalFact<T>,
            cache: &mut HashMap<(usize, usize, usize), ConditionalFact<T>>,
        ) -> ConditionalFact<T> {
            if g.node == 1 {
                return a.clone();
            }
            if g.node == 0 {
                return b.clone();
            }
            if a.pointer() == b.pointer() || a == b {
                return a.clone();
            }
            let key = (g.node, a.pointer(), b.pointer());
            if let Some(value) = cache.get(&key) {
                return value.clone();
            }
            let (gp, gy, gn) = arena.decision(g).unwrap().unwrap();
            let predicate = std::iter::once(gp)
                .chain(a.first())
                .chain(b.first())
                .min()
                .unwrap();
            let (gy, gn) = if predicate == gp { (gy, gn) } else { (g, g) };
            let yes = visit(
                arena,
                gy,
                a.under(predicate, true),
                b.under(predicate, true),
                cache,
            );
            let no = visit(
                arena,
                gn,
                a.under(predicate, false),
                b.under(predicate, false),
                cache,
            );
            let value = ConditionalFact::branch(predicate, yes, no);
            cache.insert(key, value.clone());
            value
        }
        let mut value = visit(arena, condition, yes, no, &mut HashMap::new());
        value.domain = Some(arena.domain);
        Ok(value)
    }
    pub fn map<U: Eq>(&self, f: impl Fn(&T) -> U) -> ConditionalFact<U> {
        fn visit<T, U: Eq>(
            node: &ConditionalFact<T>,
            f: &impl Fn(&T) -> U,
            cache: &mut HashMap<usize, ConditionalFact<U>>,
        ) -> ConditionalFact<U> {
            if let Some(value) = cache.get(&node.pointer()) {
                return value.clone();
            }
            let mut value = match node.root.as_ref() {
                ValueNode::Known(value) => ConditionalFact::known(f(value)),
                ValueNode::Test { predicate, yes, no } => {
                    ConditionalFact::branch(*predicate, visit(yes, f, cache), visit(no, f, cache))
                }
            };
            value.domain = node.domain;
            cache.insert(node.pointer(), value.clone());
            value
        }
        visit(self, &f, &mut HashMap::new())
    }
    /// Compose conditional resource queries by shared decision nodes, not by
    /// enumerating complete assignments or environments.
    pub fn bind<U: Eq, E: From<GuardError>>(
        &self,
        arena: &mut GuardArena,
        mut f: impl FnMut(&T, &mut GuardArena) -> Result<ConditionalFact<U>, E>,
    ) -> Result<ConditionalFact<U>, E> {
        self.check(arena)?;
        fn visit<T: Eq, U: Eq, E: From<GuardError>>(
            value: &ConditionalFact<T>,
            arena: &mut GuardArena,
            f: &mut impl FnMut(&T, &mut GuardArena) -> Result<ConditionalFact<U>, E>,
            cache: &mut HashMap<usize, ConditionalFact<U>>,
        ) -> Result<ConditionalFact<U>, E> {
            if let Some(saved) = cache.get(&value.pointer()) {
                return Ok(saved.clone());
            }
            let result = match value.root.as_ref() {
                ValueNode::Known(v) => {
                    let result = f(v, arena)?;
                    result.check(arena)?;
                    result
                }
                ValueNode::Test { predicate, yes, no } => {
                    let yes = visit(yes, arena, f, cache)?;
                    let no = visit(no, arena, f, cache)?;
                    let condition = arena.variable(*predicate)?;
                    ConditionalFact::select(arena, condition, &yes, &no)?
                }
            };
            cache.insert(value.pointer(), result.clone());
            Ok(result)
        }
        visit(self, arena, &mut f, &mut HashMap::new())
    }
    pub fn predicate(
        &self,
        arena: &mut GuardArena,
        f: impl Fn(&T) -> bool,
    ) -> Result<GuardId, GuardError> {
        self.check(arena)?;
        fn visit<T>(
            value: &ConditionalFact<T>,
            arena: &mut GuardArena,
            f: &impl Fn(&T) -> bool,
            cache: &mut HashMap<usize, GuardId>,
        ) -> GuardId {
            if let Some(&guard) = cache.get(&value.pointer()) {
                return guard;
            }
            let guard = match value.root.as_ref() {
                ValueNode::Known(v) => {
                    if f(v) {
                        arena.truth()
                    } else {
                        arena.falsehood()
                    }
                }
                ValueNode::Test { predicate, yes, no } => {
                    let yes = visit(yes, arena, f, cache);
                    let no = visit(no, arena, f, cache);
                    let condition = arena.variable(*predicate).unwrap();
                    arena.select(condition, yes, no).unwrap()
                }
            };
            cache.insert(value.pointer(), guard);
            guard
        }
        Ok(visit(self, arena, &f, &mut HashMap::new()))
    }

    /// Return a value only if it is the same on every reachable path.
    /// Absence is an ordinary distinct value when T is an Option. An empty
    /// guard has no witness, even for an unconditional fact.
    pub(crate) fn unique_under(
        &self,
        arena: &mut GuardArena,
        reachable: GuardId,
    ) -> Result<Option<&T>, GuardError> {
        if let Some(value) = self.as_known() {
            return Ok((!arena.is_false(reachable)?).then_some(value));
        }
        Ok(match self.guarded_values(arena, reachable)?.as_slice() {
            [(_, value)] => Some(*value),
            _ => None,
        })
    }

    /// Visit only this resource's distinct values under their exact guards.
    /// A shared node is processed once after all its incoming guards have been
    /// combined. This never expands predicate assignments or other resources.
    pub fn guarded_values<'a>(
        &'a self,
        arena: &mut GuardArena,
        reachable: GuardId,
    ) -> Result<Vec<(GuardId, &'a T)>, GuardError> {
        self.check(arena)?;
        let reachable_node = arena.check(reachable)?;
        // Validate both domains even for these terminal queries. Neither an
        // unreachable query nor an already-known value needs a DAG traversal
        // or the temporary visited/incoming tables used by conditional facts.
        if reachable_node == 0 {
            return Ok(vec![]);
        }
        if let Some(value) = self.as_known() {
            return Ok(vec![(reachable, value)]);
        }
        let mut seen = std::collections::HashSet::new();
        let mut order = vec![];
        let mut pending = vec![(self, false)];
        while let Some((value, exiting)) = pending.pop() {
            if exiting {
                order.push(value);
                continue;
            }
            if !seen.insert(value.pointer()) {
                continue;
            }
            pending.push((value, true));
            if let ValueNode::Test { yes, no, .. } = value.root.as_ref() {
                pending.push((no, false));
                pending.push((yes, false));
            }
        }
        let mut incoming = HashMap::from([(self.pointer(), reachable)]);
        let mut result: Vec<(GuardId, &T)> = vec![];
        for value in order.into_iter().rev() {
            let Some(when) = incoming.remove(&value.pointer()) else {
                continue;
            };
            if arena.is_false(when)? {
                continue;
            }
            match value.root.as_ref() {
                ValueNode::Known(v) => {
                    if let Some((previous, _)) = result.iter_mut().find(|(_, old)| *old == v) {
                        *previous = arena.or(*previous, when)?;
                    } else {
                        result.push((when, v));
                    }
                }
                ValueNode::Test { predicate, yes, no } => {
                    let predicate = arena.variable(*predicate)?;
                    let yes_guard = arena.and(when, predicate)?;
                    let inverse = arena.not(predicate)?;
                    let no_guard = arena.and(when, inverse)?;
                    for (child, guard) in [(yes, yes_guard), (no, no_guard)] {
                        let old = incoming
                            .get(&child.pointer())
                            .copied()
                            .unwrap_or(arena.falsehood());
                        incoming.insert(child.pointer(), arena.or(old, guard)?);
                    }
                }
            }
        }
        Ok(result)
    }
    pub fn node_count(&self) -> usize {
        let mut seen = std::collections::HashSet::new();
        let mut pending = vec![self];
        while let Some(value) = pending.pop() {
            if !seen.insert(value.pointer()) {
                continue;
            }
            if let ValueNode::Test { yes, no, .. } = value.root.as_ref() {
                pending.push(yes);
                pending.push(no);
            }
        }
        seen.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boolean_reduction_preserves_correlations_and_rejects_foreign_domains() {
        let mut arena = GuardArena::new();
        let g = arena.new_predicate();
        let h = arena.new_predicate();
        let gh = arena.and(g, h).unwrap();
        assert!(arena.implies(gh, g).unwrap());
        let not_g = arena.not(g).unwrap();
        let contradiction = arena.and(g, not_g).unwrap();
        assert_eq!(contradiction, arena.falsehood());
        let tautology = arena.or(g, not_g).unwrap();
        assert_eq!(tautology, arena.truth());
        for (i, pair) in [[false, false], [false, true], [true, false], [true, true]]
            .iter()
            .enumerate()
        {
            assert_eq!(arena.evaluate(gh, pair).unwrap(), i == 3);
            let selected = arena.select(g, h, not_g).unwrap();
            assert_eq!(
                arena.evaluate(selected, pair).unwrap(),
                if pair[0] { pair[1] } else { !pair[0] }
            );
        }
        let other = GuardArena::new();
        assert_eq!(arena.and(g, other.truth()), Err(GuardError::ForeignDomain));
    }
    #[test]
    fn conditional_fields_reduce_directly_without_a_case_vector() {
        let mut arena = GuardArena::new();
        let g = arena.new_predicate();
        let h = arena.new_predicate();
        let a = ConditionalFact::known('a');
        let b = ConditionalFact::known('b');
        let x = ConditionalFact::select(&arena, g, &a, &b).unwrap();
        let c = ConditionalFact::known('c');
        let d = ConditionalFact::known('d');
        let y = ConditionalFact::select(&arena, h, &c, &d).unwrap();
        assert_eq!(x.node_count(), 3);
        assert_eq!(y.node_count(), 3);
        assert_eq!(x.predicate(&mut arena, |x| *x == 'a').unwrap(), g);
        let restored = ConditionalFact::select(&arena, g, &a, &a).unwrap();
        assert_eq!(restored.as_known(), Some(&'a'));
        assert!(arena.node_count() < 10);
    }

    #[test]
    fn unique_value_requires_one_witness_across_the_active_guard() {
        let mut arena = GuardArena::new();
        let ok = arena.new_predicate();
        let some = arena.new_predicate();
        let present = arena.and(ok, some).unwrap();
        let absent = arena.not(present).unwrap();
        let target = ConditionalFact::known(Some(42));
        let missing = ConditionalFact::known(None);
        let binding = ConditionalFact::select(&arena, present, &target, &missing).unwrap();

        assert_eq!(
            binding.unique_under(&mut arena, present),
            Ok(Some(&Some(42)))
        );
        assert_eq!(binding.unique_under(&mut arena, absent), Ok(Some(&None)));
        assert_eq!(binding.unique_under(&mut arena, ok), Ok(None));
        let never = arena.falsehood();
        assert_eq!(target.unique_under(&mut arena, never), Ok(None));
        assert_eq!(binding.unique_under(&mut arena, never), Ok(None));

        let other = ConditionalFact::known(Some(43));
        let ambiguous = ConditionalFact::select(&arena, some, &target, &other).unwrap();
        assert_eq!(ambiguous.unique_under(&mut arena, ok), Ok(None));
        let foreign = GuardArena::new().truth();
        assert_eq!(
            binding.unique_under(&mut arena, foreign),
            Err(GuardError::ForeignDomain)
        );
        assert_eq!(
            target.unique_under(&mut arena, foreign),
            Err(GuardError::ForeignDomain)
        );
    }

    #[test]
    fn guarded_resource_visits_coalesce_equal_leaves_and_skip_unreachable_values() {
        let mut arena = GuardArena::new();
        let g = arena.new_predicate();
        let h = arena.new_predicate();
        let a = ConditionalFact::known('a');
        let b = ConditionalFact::known('b');
        let c = ConditionalFact::known('c');
        let left = ConditionalFact::select(&arena, h, &a, &b).unwrap();
        let right = ConditionalFact::select(&arena, h, &a, &c).unwrap();
        let resource = ConditionalFact::select(&arena, g, &left, &right).unwrap();
        let always = arena.truth();
        let values = resource.guarded_values(&mut arena, always).unwrap();
        assert_eq!(values.len(), 3);
        assert_eq!(values.iter().find(|(_, v)| **v == 'a').unwrap().0, h);
        let limited = resource.guarded_values(&mut arena, h).unwrap();
        assert_eq!(limited, vec![(h, &'a')]);
        let none = arena.falsehood();
        assert!(
            resource
                .guarded_values(&mut arena, none)
                .unwrap()
                .is_empty()
        );
        let foreign = GuardArena::new();
        assert_eq!(
            resource.guarded_values(&mut arena, foreign.truth()),
            Err(GuardError::ForeignDomain)
        );
    }
    #[test]
    fn terminal_resource_queries_keep_exact_guards_and_original_values() {
        let mut arena = GuardArena::new();
        let g = arena.new_predicate();
        let h = arena.new_predicate();
        let conditional = arena.and(g, h).unwrap();
        let value = ConditionalFact::known(String::from("original resource value"));
        let original = value.as_known().unwrap();
        for reachable in [arena.truth(), g, conditional, arena.falsehood()] {
            let before = arena.node_count();
            let result = value.guarded_values(&mut arena, reachable).unwrap();
            if arena.is_false(reachable).unwrap() {
                assert!(result.is_empty());
            } else {
                assert_eq!(result, vec![(reachable, original)]);
                assert!(std::ptr::eq(result[0].1, original));
            }
            assert_eq!(arena.node_count(), before);
        }
    }
    #[test]
    fn terminal_queries_still_reject_foreign_facts_guards_and_invalid_nodes() {
        let mut arena = GuardArena::new();
        let mut other = GuardArena::new();
        let foreign = other.new_predicate();
        let a = ConditionalFact::known(1);
        let b = ConditionalFact::known(2);
        let foreign_fact = ConditionalFact::select(&other, foreign, &a, &b).unwrap();
        let none = arena.falsehood();
        assert_eq!(
            foreign_fact.guarded_values(&mut arena, none),
            Err(GuardError::ForeignDomain)
        );
        for guard in [other.truth(), other.falsehood()] {
            assert_eq!(
                a.guarded_values(&mut arena, guard),
                Err(GuardError::ForeignDomain)
            );
        }
        let invalid = GuardId {
            domain: arena.domain,
            node: arena.nodes.len(),
        };
        assert_eq!(
            a.guarded_values(&mut arena, invalid),
            Err(GuardError::InvalidNode)
        );
        let local = arena.new_predicate();
        let resource = ConditionalFact::select(&arena, local, &a, &b).unwrap();
        let before = arena.node_count();
        assert!(
            resource
                .guarded_values(&mut arena, none)
                .unwrap()
                .is_empty()
        );
        assert_eq!(arena.node_count(), before);
    }
    #[test]
    fn guard_operations_match_truth_tables_without_assignment_enumeration_in_the_engine() {
        let mut arena = GuardArena::new();
        let vars: Vec<_> = (0..6).map(|_| arena.new_predicate()).collect();
        let mut expression = vars[0];
        for (i, &variable) in vars.iter().enumerate().skip(1) {
            expression = match i % 3 {
                0 => arena.and(expression, variable),
                1 => arena.or(expression, variable),
                _ => arena.xor(expression, variable),
            }
            .unwrap();
        }
        // Enumeration is an independent test oracle only.
        for assignment in 0..64 {
            let bits: Vec<_> = (0..6).map(|bit| assignment & (1 << bit) != 0).collect();
            let mut expected = bits[0];
            for i in 1..6 {
                expected = match i % 3 {
                    0 => expected && bits[i],
                    1 => expected || bits[i],
                    _ => expected ^ bits[i],
                };
            }
            assert_eq!(arena.evaluate(expression, &bits).unwrap(), expected);
        }
    }
}

/// Shared Boolean relation operations used by guarded resource equations.
/// Quantification removes only bound equation variables, never ownership facts.
impl GuardArena {
    pub(crate) fn support(
        &self,
        guard: GuardId,
    ) -> Result<std::collections::BTreeSet<PredicateId>, GuardError> {
        let mut pending = vec![self.check(guard)?];
        let mut seen = std::collections::HashSet::new();
        let mut result = std::collections::BTreeSet::new();
        while let Some(node) = pending.pop() {
            if !seen.insert(node) {
                continue;
            }
            if let Node::Test { predicate, yes, no } = self.nodes[node] {
                result.insert(predicate);
                pending.extend([yes, no]);
            }
        }
        Ok(result)
    }
    pub(crate) fn exists(
        &mut self,
        source: GuardId,
        variable: PredicateId,
    ) -> Result<GuardId, GuardError> {
        let root = self.check(source)?;
        if variable.domain != self.domain {
            return Err(GuardError::ForeignDomain);
        }
        if variable.index >= self.predicates {
            return Err(GuardError::InvalidNode);
        }
        let mut values = HashMap::from([(0, self.falsehood()), (1, self.truth())]);
        let mut pending = vec![(root, false)];
        while let Some((node, exiting)) = pending.pop() {
            if values.contains_key(&node) {
                continue;
            }
            let Node::Test { predicate, yes, no } = self.nodes[node] else {
                unreachable!()
            };
            if predicate > variable {
                values.insert(node, self.handle(node));
                continue;
            }
            if exiting {
                let a = values[&yes];
                let b = values[&no];
                let value = if predicate == variable {
                    self.or(a, b)?
                } else {
                    {
                        let yes = self.check(a)?;
                        let no = self.check(b)?;
                        let node = self.intern(predicate, yes, no);
                        self.handle(node)
                    }
                };
                values.insert(node, value);
            } else {
                pending.push((node, true));
                pending.push((yes, false));
                pending.push((no, false));
            }
        }
        Ok(values[&root])
    }
    /// Project a conjunction by eliminating each variable's own factor bucket.
    /// Independent resource factors are not expanded into complete assignments.
    pub(crate) fn project_factors(
        &mut self,
        factors: &[GuardId],
        variables: &std::collections::BTreeSet<PredicateId>,
    ) -> Result<GuardId, GuardError> {
        let mut factors = factors
            .iter()
            .map(|&factor| Ok((factor, self.support(factor)?)))
            .collect::<Result<Vec<_>, GuardError>>()?;
        for &variable in variables {
            if variable.domain != self.domain {
                return Err(GuardError::ForeignDomain);
            }
            if variable.index >= self.predicates {
                return Err(GuardError::InvalidNode);
            }
        }
        let mut variables = variables.clone();
        while !variables.is_empty() {
            let variable = *variables
                .iter()
                .min_by_key(|variable| {
                    factors
                        .iter()
                        .filter(|(_, support)| support.contains(variable))
                        .map(|(_, support)| support.len())
                        .sum::<usize>()
                })
                .unwrap();
            variables.remove(&variable);
            let mut retained = vec![];
            let mut bucket = self.truth();
            for (factor, support) in factors {
                if support.contains(&variable) {
                    bucket = self.and(bucket, factor)?;
                } else {
                    retained.push((factor, support));
                }
            }
            let projected = self.exists(bucket, variable)?;
            if self.is_false(projected)? {
                return Ok(projected);
            }
            if !self.is_true(projected)? {
                retained.push((projected, self.support(projected)?));
            }
            factors = retained;
        }
        let mut result = self.truth();
        for (factor, _) in factors {
            result = self.and(result, factor)?;
        }
        Ok(result)
    }
}

#[cfg(test)]
mod relation_projection_tests {
    use super::*;
    fn same(a: &mut GuardArena, x: GuardId, y: GuardId) -> GuardId {
        let both = a.and(x, y).unwrap();
        let nx = a.not(x).unwrap();
        let ny = a.not(y).unwrap();
        let neither = a.and(nx, ny).unwrap();
        a.or(both, neither).unwrap()
    }
    #[test]
    fn projecting_a_shared_equation_variable_preserves_its_cross_field_correlation() {
        let mut a = GuardArena::new();
        let x = a.new_predicate();
        let y = a.new_predicate();
        let formal = a.new_predicate();
        let predicates = a.support(formal).unwrap();
        let factors = [same(&mut a, x, formal), same(&mut a, y, formal)];
        let projected = a.project_factors(&factors, &predicates).unwrap();
        let expected = same(&mut a, x, y);
        assert_eq!(projected, expected);
        assert_eq!(a.project_factors(&[x], &predicates).unwrap(), x);
        assert_eq!(a.project_factors(&[], &predicates).unwrap(), a.truth());
    }
    #[test]
    fn independent_equation_factors_do_not_form_a_cross_product() {
        let mut a = GuardArena::new();
        let mut variables = std::collections::BTreeSet::new();
        let mut factors = vec![];
        let actual = (0..20).map(|_| a.new_predicate()).collect::<Vec<_>>();
        for value in actual {
            let formal = a.new_predicate();
            variables.extend(a.support(formal).unwrap());
            factors.push(same(&mut a, value, formal));
        }
        let before = a.node_count();
        assert_eq!(a.project_factors(&factors, &variables).unwrap(), a.truth());
        assert!(a.node_count() < before + 200);
        let foreign = GuardArena::new().new_predicate();
        assert_eq!(
            a.project_factors(&[a.falsehood(), foreign], &variables),
            Err(GuardError::ForeignDomain)
        );
    }
}

#[cfg(test)]
mod conditional_equation_tests {
    use super::*;
    #[test]
    fn direct_boolean_selection_matches_the_independent_and_or_equation() {
        let mut a = GuardArena::new();
        let p = a.new_predicate();
        let q = a.new_predicate();
        let r = a.new_predicate();
        let np = a.not(p).unwrap();
        let nq = a.not(q).unwrap();
        let pq = a.xor(p, q).unwrap();
        let qr = a.and(q, r).unwrap();
        let values = [a.falsehood(), a.truth(), p, q, r, np, nq, pq, qr];
        for g in values {
            for yes in values {
                for no in values {
                    let direct = a.select(g, yes, no).unwrap();
                    let positive = a.and(g, yes).unwrap();
                    let inverse = a.not(g).unwrap();
                    let negative = a.and(inverse, no).unwrap();
                    let oracle = a.or(positive, negative).unwrap();
                    assert_eq!(direct, oracle);
                }
            }
        }
        let foreign = GuardArena::new().truth();
        assert_eq!(a.select(foreign, p, p), Err(GuardError::ForeignDomain));
        assert_eq!(
            a.select(a.truth(), p, foreign),
            Err(GuardError::ForeignDomain)
        );
    }
    #[test]
    fn direct_selection_does_not_intern_unused_boolean_products() {
        let mut a = GuardArena::new();
        let p = a.new_predicate();
        let q = a.new_predicate();
        let before = a.node_count();
        let yes = a.truth();
        let selected = a.select(p, yes, q).unwrap();
        assert_eq!(a.node_count(), before + 1);
        assert!(a.implies(p, selected).unwrap());
        assert!(a.implies(q, selected).unwrap());
        assert_eq!(a.select(p, yes, q).unwrap(), selected);
    }
}
