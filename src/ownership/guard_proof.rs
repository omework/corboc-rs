//! Read-only predicate evidence for saved proof consumers. Queries traverse the
//! saved decision graph; they never rerun ownership or build execution cases.
use super::*;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuardDecision {
    pub predicate: PredicateId,
    pub yes: GuardId,
    pub no: GuardId,
}
#[derive(Clone)]
pub struct GuardProof {
    pub(super) domain: usize,
    pub(super) predicates: usize,
    intersections: Arc<std::sync::Mutex<HashMap<(usize, usize, bool), bool>>>,
    pub(super) nodes: Arc<[Node]>,
    pub(super) derived: Arc<std::sync::Mutex<query::DerivedGuards>>,
    pub(super) query: Arc<std::sync::OnceLock<std::sync::Mutex<query::QueryArena>>>,
}
impl std::fmt::Debug for GuardProof {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("GuardProof")
            .field("domain", &self.domain)
            .field("predicates", &self.predicates)
            .field("nodes", &self.nodes)
            .field(
                "derived",
                &*self.derived.lock().map_err(|_| std::fmt::Error)?,
            )
            .finish()
    }
}
impl PartialEq for GuardProof {
    fn eq(&self, other: &Self) -> bool {
        self.domain == other.domain
            && self.predicates == other.predicates
            && self.nodes == other.nodes
    }
}
impl Eq for GuardProof {}
impl GuardArena {
    /// Responsible-stage publication, once the owning proof is complete. This
    /// saves only immutable predicate equations, not current ownership fields,
    /// map roots, stacks, instruction contexts or solver memoization caches.
    pub fn save_proof(&self) -> GuardProof {
        GuardProof {
            domain: self.domain,
            predicates: self.predicates,
            intersections: Default::default(),
            nodes: self.nodes.clone().into(),
            derived: self.derived.clone(),
            query: Arc::new(std::sync::OnceLock::new()),
        }
    }
}
impl GuardProof {
    fn handle(&self, node: usize) -> GuardId {
        GuardId {
            domain: self.domain,
            node,
        }
    }
    pub(super) fn check(&self, guard: GuardId) -> Result<usize, GuardError> {
        if guard.domain != self.domain {
            return Err(GuardError::ForeignDomain);
        }
        if guard.node >= self.nodes.len() && !self.derived_valid(guard.node) {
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
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }
    pub fn predicate_count(&self) -> usize {
        self.predicates
    }
    pub fn is_false(&self, guard: GuardId) -> Result<bool, GuardError> {
        Ok(self.check(guard)? == 0)
    }
    pub fn is_true(&self, guard: GuardId) -> Result<bool, GuardError> {
        Ok(self.check(guard)? == 1)
    }
    pub fn decision(&self, guard: GuardId) -> Result<Option<GuardDecision>, GuardError> {
        Ok(match self.node(self.check(guard)?) {
            Node::Test { predicate, yes, no } => Some(GuardDecision {
                predicate,
                yes: self.handle(yes),
                no: self.handle(no),
            }),
            _ => None,
        })
    }
    /// Instantiate a saved predicate equation in another invocation's arena.
    /// All source variables must be explicitly bound to actual value equations;
    /// this never invents independent choices for missing inputs. Substitution
    /// is simultaneous and can map a formal value to an arbitrary expression.
    pub fn instantiate(
        &self,
        arena: &mut GuardArena,
        source: GuardId,
        bindings: &HashMap<PredicateId, GuardId>,
    ) -> Result<GuardId, GuardError> {
        let root = self.check(source)?;
        for (&formal, &actual) in bindings {
            if formal.domain != self.domain {
                return Err(GuardError::ForeignDomain);
            }
            if formal.index >= self.predicates {
                return Err(GuardError::InvalidNode);
            }
            arena.check(actual)?;
        }
        let mut saved = HashMap::from([(0, arena.falsehood()), (1, arena.truth())]);
        let mut pending = vec![(root, false)];
        while let Some((node, exiting)) = pending.pop() {
            if saved.contains_key(&node) {
                continue;
            }
            let Node::Test { predicate, yes, no } = self.node(node) else {
                unreachable!()
            };
            let actual = *bindings
                .get(&predicate)
                .ok_or(GuardError::UnboundPredicate(predicate))?;
            if exiting {
                let value = arena.select(actual, saved[&yes], saved[&no])?;
                saved.insert(node, value);
            } else {
                pending.push((node, true));
                pending.push((no, false));
                pending.push((yes, false));
            }
        }
        Ok(saved[&root])
    }
    /// Instantiate one resource field, including conditional actual operands.
    /// Callers supply identity/value substitution; no complete postcondition or
    /// environment is assembled and every field shares the same predicate map.
    pub fn instantiate_fact<T: Eq, U: Eq, E: From<GuardError>>(
        &self,
        arena: &mut GuardArena,
        source: &ConditionalFact<T>,
        bindings: &HashMap<PredicateId, GuardId>,
        mut value: impl FnMut(&T, &mut GuardArena) -> Result<ConditionalFact<U>, E>,
    ) -> Result<ConditionalFact<U>, E> {
        if source.domain.is_some_and(|domain| domain != self.domain) {
            return Err(GuardError::ForeignDomain.into());
        }
        // Validate even unused supplied bindings. A constant field can still
        // participate in a malformed invocation map.
        self.instantiate(arena, self.truth(), bindings)?;
        let mut saved = HashMap::new();
        let mut pending = vec![(source, false)];
        while let Some((node, exiting)) = pending.pop() {
            let id = node.pointer();
            if saved.contains_key(&id) {
                continue;
            }
            match node.root.as_ref() {
                ValueNode::Known(leaf) => {
                    let mapped = value(leaf, arena)?;
                    mapped.check(arena)?;
                    saved.insert(id, mapped);
                }
                ValueNode::Test { predicate, yes, no } => {
                    let actual = *bindings
                        .get(predicate)
                        .ok_or(GuardError::UnboundPredicate(*predicate))?;
                    if exiting {
                        let mapped = ConditionalFact::select(
                            arena,
                            actual,
                            &saved[&yes.pointer()],
                            &saved[&no.pointer()],
                        )?;
                        saved.insert(id, mapped);
                    } else {
                        pending.push((node, true));
                        pending.push((no, false));
                        pending.push((yes, false));
                    }
                }
            }
        }
        Ok(saved.remove(&source.pointer()).unwrap())
    }
    pub fn compatible(&self, a: GuardId, b: GuardId) -> Result<bool, GuardError> {
        Ok(self.intersects(self.check(a)?, self.check(b)?, false))
    }
    pub fn implies(&self, premise: GuardId, conclusion: GuardId) -> Result<bool, GuardError> {
        Ok(!self.intersects(self.check(premise)?, self.check(conclusion)?, true))
    }
    /// Exact conjunction of saved field/context conditions. Pairwise
    /// compatibility alone cannot establish one witness for three fields.
    pub fn all_compatible(&self, conditions: &[GuardId]) -> Result<bool, GuardError> {
        self.conjunction_exists(conditions, &[])
    }
    /// Whether every shared witness of the premises satisfies at least one
    /// conclusion. This checks coverage without building a new predicate or
    /// materializing combinations of independent resource fields.
    pub fn all_imply_any(
        &self,
        conditions: &[GuardId],
        conclusions: &[GuardId],
    ) -> Result<bool, GuardError> {
        Ok(!self.conjunction_exists(conditions, conclusions)?)
    }
    /// Coverage by relations whose conditions are conjunctions of saved
    /// fields. This is a decision-graph query, never ownership-case expansion.
    pub fn all_imply_any_terms(
        &self,
        premises: &[GuardId],
        alternatives: &[Vec<GuardId>],
    ) -> Result<bool, GuardError> {
        let positive = premises
            .iter()
            .map(|&g| self.check(g))
            .collect::<Result<Vec<_>, _>>()?;
        let negative = alternatives
            .iter()
            .map(|terms| {
                terms
                    .iter()
                    .map(|&g| self.check(g))
                    .collect::<Result<Vec<_>, _>>()
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut pending = vec![(positive, negative)];
        let mut seen = HashSet::new();
        while let Some((mut required, mut clauses)) = pending.pop() {
            if required.contains(&0) {
                continue;
            }
            required.retain(|&g| g != 1);
            required.sort_unstable();
            required.dedup();
            // A clause is the negation of one conclusion conjunction.
            clauses.retain(|clause| !clause.contains(&0));
            for clause in &mut clauses {
                // A premise already establishes this conjunct. Leaving it
                // here would branch repeatedly on independent resource facts
                // even though they cannot affect coverage of the conclusion.
                clause.retain(|g| *g != 1 && required.binary_search(g).is_err());
                clause.sort_unstable();
                clause.dedup();
            }
            if clauses.iter().any(Vec::is_empty) {
                continue;
            }
            clauses.sort_unstable();
            clauses.dedup();
            if required.is_empty() && clauses.is_empty() {
                return Ok(false);
            }
            if !seen.insert((required.clone(), clauses.clone())) {
                continue;
            }
            let first = required
                .iter()
                .chain(clauses.iter().flatten())
                .filter_map(|&node| match self.node(node) {
                    Node::Test { predicate, .. } => Some(predicate),
                    _ => None,
                })
                .min()
                .expect("nonterminal coverage query");
            for arm in [false, true] {
                let branch = |node| match self.node(node) {
                    Node::Test { predicate, yes, no } if predicate == first => {
                        if arm {
                            yes
                        } else {
                            no
                        }
                    }
                    _ => node,
                };
                pending.push((
                    required.iter().copied().map(branch).collect(),
                    clauses
                        .iter()
                        .map(|clause| clause.iter().copied().map(branch).collect())
                        .collect(),
                ));
            }
        }
        Ok(true)
    }
    fn conjunction_exists(
        &self,
        positive: &[GuardId],
        negative: &[GuardId],
    ) -> Result<bool, GuardError> {
        let initial = positive
            .iter()
            .map(|&guard| (guard, false))
            .chain(negative.iter().map(|&guard| (guard, true)))
            .map(|(guard, inverted)| self.check(guard).map(|node| (node, inverted)))
            .collect::<Result<Vec<_>, _>>()?;
        let mut pending = vec![initial];
        let mut seen = HashSet::new();
        while let Some(mut nodes) = pending.pop() {
            if nodes
                .iter()
                .any(|&(node, inverted)| node == usize::from(inverted))
            {
                continue;
            }
            nodes.retain(|&(node, inverted)| node != usize::from(!inverted));
            nodes.sort_unstable();
            nodes.dedup();
            if nodes.is_empty() {
                return Ok(true);
            }
            if !seen.insert(nodes.clone()) {
                continue;
            }
            let first = nodes
                .iter()
                .filter_map(|&(node, _)| match self.node(node) {
                    Node::Test { predicate, .. } => Some(predicate),
                    _ => None,
                })
                .min()
                .unwrap();
            for positive in [false, true] {
                let branch = nodes
                    .iter()
                    .map(|&(node, inverted)| {
                        let selected = match self.node(node) {
                            Node::Test { predicate, yes, no } if predicate == first => {
                                if positive {
                                    yes
                                } else {
                                    no
                                }
                            }
                            _ => node,
                        };
                        (selected, inverted)
                    })
                    .collect();
                pending.push(branch);
            }
        }
        Ok(false)
    }
    fn intersects(&self, a: usize, b: usize, invert_b: bool) -> bool {
        // Both IDs have been checked in this immutable proof, including
        // derived predicates. Keep implication and intersection distinct.
        if a == 0 || b == usize::from(invert_b) {
            return false;
        }
        if a == 1 || b == usize::from(!invert_b) {
            return true;
        }
        if a == b {
            return !invert_b;
        }
        let key = (a, b, invert_b);
        if let Some(&result) = self.intersections.lock().unwrap().get(&key) {
            return result;
        }
        let result = self.evaluate_intersection(a, b, invert_b);
        let mut answers = self.intersections.lock().unwrap();
        if answers.len() >= 65_536 {
            answers.clear();
        }
        answers.insert(key, result);
        result
    }

    fn evaluate_intersection(&self, a: usize, b: usize, invert_b: bool) -> bool {
        let mut pending = vec![(a, b)];
        let mut seen = HashSet::new();
        let false_b = usize::from(invert_b);
        let true_b = usize::from(!invert_b);
        while let Some((a, b)) = pending.pop() {
            if a == 0 || b == false_b {
                continue;
            }
            if a == 1 || b == true_b {
                return true;
            }
            if a == b {
                if !invert_b {
                    return true;
                }
                continue;
            }
            if !seen.insert((a, b)) {
                continue;
            }
            let Node::Test { predicate: ap, .. } = self.node(a) else {
                unreachable!("terminals handled above")
            };
            let Node::Test { predicate: bp, .. } = self.node(b) else {
                unreachable!("terminals handled above")
            };
            let first = ap.min(bp);
            let under = |node, positive| match self.node(node) {
                Node::Test { predicate, yes, no } if predicate == first => {
                    if positive {
                        yes
                    } else {
                        no
                    }
                }
                _ => node,
            };
            pending.push((under(a, true), under(b, true)));
            pending.push((under(a, false), under(b, false)));
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn evaluate(proof: &GuardProof, mut guard: GuardId, bits: usize) -> bool {
        while let Some(decision) = proof.decision(guard).unwrap() {
            guard = if bits & (1 << decision.predicate.index) != 0 {
                decision.yes
            } else {
                decision.no
            };
        }
        proof.is_true(guard).unwrap()
    }
    #[test]
    fn saved_guards_preserve_conditional_relationships_for_read_only_consumers() {
        let mut arena = GuardArena::new();
        let g = arena.new_predicate();
        let h = arena.new_predicate();
        let ng = arena.not(g).unwrap();
        let nh = arena.not(h).unwrap();
        let gh = arena.and(g, h).unwrap();
        let gnh = arena.and(g, nh).unwrap();
        let ngh = arena.and(ng, h).unwrap();
        let ngnh = arena.and(ng, nh).unwrap();
        let same = arena.or(gh, ngnh).unwrap();
        let different = arena.or(gnh, ngh).unwrap();
        let proof = arena.save_proof();
        let count = proof.node_count();
        assert!(!proof.compatible(same, different).unwrap());
        assert!(proof.compatible(same, g).unwrap());
        assert!(proof.compatible(same, ng).unwrap());
        assert!(proof.implies(gh, g).unwrap());
        assert!(!proof.implies(g, h).unwrap());
        assert_eq!(proof.node_count(), count);
    }
    #[test]
    fn immutable_queries_match_an_independent_finite_truth_table() {
        let mut arena = GuardArena::new();
        let mut formulas = vec![arena.falsehood(), arena.truth()];
        let variables: Vec<_> = (0..4).map(|_| arena.new_predicate()).collect();
        formulas.extend(&variables);
        for (index, &a) in variables.iter().enumerate() {
            for &b in &variables {
                let neg = arena.not(b).unwrap();
                let both = arena.and(a, neg).unwrap();
                formulas.push(both);
                let either = arena.or(a, b).unwrap();
                formulas.push(either);
            }
            formulas.push(arena.not(formulas[index]).unwrap());
        }
        let proof = arena.save_proof();
        for &a in &formulas {
            for &b in &formulas {
                let overlap =
                    (0..16).any(|bits| evaluate(&proof, a, bits) && evaluate(&proof, b, bits));
                let implies =
                    (0..16).all(|bits| !evaluate(&proof, a, bits) || evaluate(&proof, b, bits));
                assert_eq!(proof.compatible(a, b).unwrap(), overlap);
                assert_eq!(proof.implies(a, b).unwrap(), implies);
                assert_eq!(proof.all_imply_any(&[a], &[b]).unwrap(), implies);
                for &c in &variables {
                    let covered = (0..16).all(|bits| {
                        !(evaluate(&proof, a, bits) && evaluate(&proof, b, bits))
                            || evaluate(&proof, c, bits)
                    });
                    assert_eq!(proof.all_imply_any(&[a, b], &[c]).unwrap(), covered);
                }
            }
        }
    }
    #[test]
    fn invocation_substitution_keeps_caller_correlations_and_requires_complete_bindings() {
        let mut source = GuardArena::new();
        let g = source.new_predicate();
        let h = source.new_predicate();
        let relation = source.xor(g, h).unwrap();
        let proof = source.save_proof();
        let gp = proof.decision(g).unwrap().unwrap().predicate;
        let hp = proof.decision(h).unwrap().unwrap().predicate;
        let mut target = GuardArena::new();
        let caller = target.new_predicate();
        let opposite = target.not(caller).unwrap();
        let bindings = HashMap::from([(gp, caller), (hp, opposite)]);
        let result = proof.instantiate(&mut target, relation, &bindings).unwrap();
        assert!(target.is_true(result).unwrap());
        let bindings = HashMap::from([(gp, caller), (hp, caller)]);
        let result = proof.instantiate(&mut target, relation, &bindings).unwrap();
        assert!(target.is_false(result).unwrap());
        let bindings = HashMap::from([(gp, target.truth()), (hp, caller)]);
        assert_eq!(
            proof.instantiate(&mut target, relation, &bindings).unwrap(),
            opposite
        );
        assert!(matches!(
            proof.instantiate(&mut target, relation, &HashMap::from([(gp, caller)])),
            Err(GuardError::UnboundPredicate(_))
        ));
        let bindings = HashMap::from([(gp, caller), (hp, GuardArena::new().truth())]);
        assert_eq!(
            proof.instantiate(&mut target, relation, &bindings),
            Err(GuardError::ForeignDomain)
        );
        assert_eq!(target.predicate_count(), 1);
    }
    #[test]
    fn conditional_actual_operands_keep_the_same_call_predicate_without_cross_products() {
        let mut source = GuardArena::new();
        let flag = source.new_predicate();
        let left = ConditionalFact::select(
            &source,
            flag,
            &ConditionalFact::known(1u8),
            &ConditionalFact::known(2u8),
        )
        .unwrap();
        let right = ConditionalFact::select(
            &source,
            flag,
            &ConditionalFact::known(3u8),
            &ConditionalFact::known(4u8),
        )
        .unwrap();
        let proof = source.save_proof();
        let formal = proof.decision(flag).unwrap().unwrap().predicate;
        let mut target = GuardArena::new();
        let actual = target.new_predicate();
        let bindings = HashMap::from([(formal, actual)]);
        let imported: ConditionalFact<u8> = proof
            .instantiate_fact(&mut target, &left, &bindings, |value, arena| {
                ConditionalFact::select(
                    arena,
                    actual,
                    &ConditionalFact::known(value * 10 + 1),
                    &ConditionalFact::known(value * 10 + 2),
                )
            })
            .unwrap();
        let values = imported.guarded_values(&mut target, actual).unwrap();
        assert_eq!(values, vec![(actual, &11)]);
        let other = target.not(actual).unwrap();
        let values = imported.guarded_values(&mut target, other).unwrap();
        assert_eq!(values, vec![(other, &22)]);
        let imported_right: ConditionalFact<u8> = proof
            .instantiate_fact(&mut target, &right, &bindings, |value, _| {
                Ok::<_, GuardError>(ConditionalFact::known(*value))
            })
            .unwrap();
        let left_branch = imported
            .predicate(&mut target, |value| *value == 11)
            .unwrap();
        let right_branch = imported_right
            .predicate(&mut target, |value| *value == 3)
            .unwrap();
        assert_eq!(left_branch, right_branch);
        assert_eq!(target.predicate_count(), 1);
    }
    #[test]
    fn publication_rejects_foreign_and_unpublished_guards() {
        let mut arena = GuardArena::new();
        let g = arena.new_predicate();
        let proof = arena.save_proof();
        let later = arena.new_predicate();
        assert_eq!(proof.is_true(later), Err(GuardError::InvalidNode));
        assert_eq!(
            proof.compatible(g, GuardArena::new().truth()),
            Err(GuardError::ForeignDomain)
        );
        assert!(proof.compatible(g, proof.truth()).unwrap());
    }
    #[test]
    fn three_field_queries_require_one_shared_witness_not_pairwise_compatibility() {
        let mut arena = GuardArena::new();
        let g = arena.new_predicate();
        let h = arena.new_predicate();
        let different = arena.xor(g, h).unwrap();
        let proof = arena.save_proof();
        assert!(proof.compatible(g, h).unwrap());
        assert!(proof.compatible(g, different).unwrap());
        assert!(proof.compatible(h, different).unwrap());
        assert!(!proof.all_compatible(&[g, h, different]).unwrap());
        assert!(proof.all_compatible(&[]).unwrap());
        assert!(proof.all_compatible(&[g, g]).unwrap());
        assert_eq!(
            proof.all_compatible(&[g, GuardArena::new().truth()]),
            Err(GuardError::ForeignDomain)
        );
    }
}

#[cfg(test)]
mod conjunction_cover_tests {
    use super::*;
    #[test]
    fn guarded_conjunction_covers_match_the_shared_boolean_algebra() {
        let mut arena = GuardArena::new();
        let a = arena.new_predicate();
        let b = arena.new_predicate();
        let na = arena.not(a).unwrap();
        let nb = arena.not(b).unwrap();
        let ab = arena.and(a, b).unwrap();
        let formulas = [arena.truth(), arena.falsehood(), a, b, na, nb, ab];
        for p in formulas {
            for q in formulas {
                for r in formulas {
                    for t in formulas {
                        let and = arena.and(p, q).unwrap();
                        let first = arena.and(q, r).unwrap();
                        let second = arena.and(na, t).unwrap();
                        let or = arena.or(first, second).unwrap();
                        let expected = arena.implies(and, or).unwrap();
                        assert_eq!(
                            arena
                                .save_proof()
                                .all_imply_any_terms(&[p, q], &[vec![q, r], vec![na, t]])
                                .unwrap(),
                            expected
                        );
                    }
                }
            }
        }
        let proof = arena.save_proof();
        assert!(!proof.all_imply_any_terms(&[], &[]).unwrap());
        assert!(proof.all_imply_any_terms(&[], &[vec![]]).unwrap());
        assert!(proof.all_imply_any_terms(&[a, na], &[]).unwrap());
        let foreign = GuardArena::new().truth();
        assert_eq!(
            proof.all_imply_any_terms(&[proof.falsehood()], &[vec![foreign]]),
            Err(GuardError::ForeignDomain)
        );
    }
}

impl GuardProof {
    /// A separately bound copy for a relational equation. Unlike invocation
    /// substitution, this explicitly introduces quantified equation variables.
    pub(crate) fn bind_equation_variables(
        &self,
        arena: &mut GuardArena,
        source: GuardId,
        bindings: &mut HashMap<PredicateId, GuardId>,
    ) -> Result<GuardId, GuardError> {
        let mut pending = vec![source];
        let mut seen = HashSet::new();
        while let Some(guard) = pending.pop() {
            if !seen.insert(guard) {
                continue;
            }
            if let Some(decision) = self.decision(guard)? {
                bindings
                    .entry(decision.predicate)
                    .or_insert_with(|| arena.new_predicate());
                pending.extend([decision.yes, decision.no]);
            }
        }
        self.instantiate(arena, source, bindings)
    }
}
