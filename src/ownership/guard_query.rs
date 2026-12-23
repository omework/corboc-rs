//! On-demand Boolean derivation over immutable saved predicates. All Boolean
//! operations use GuardArena; this adds no ownership interpreter or state copy.
use super::*;
use std::sync::Mutex;

const DERIVED: usize = 1usize << (usize::BITS - 1);

#[derive(Default)]
pub(super) struct DerivedGuards {
    nodes: Vec<(Node, usize)>,
    unique: HashMap<(PredicateId, usize, usize), usize>,
}
impl std::fmt::Debug for DerivedGuards {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("DerivedGuards")
            .field("nodes", &self.nodes)
            .finish()
    }
}
impl DerivedGuards {
    fn intern(&mut self, predicate: PredicateId, yes: usize, no: usize) -> usize {
        if yes == no {
            return yes;
        }
        if let Some(&known) = self.unique.get(&(predicate, yes, no)) {
            return known;
        }
        let mut required = predicate.index + 1;
        for child in [yes, no] {
            if child >= DERIVED {
                required = required.max(self.nodes[child - DERIVED].1);
            } else {
                assert!(child < 2);
            }
        }
        let node = DERIVED
            .checked_add(self.nodes.len())
            .expect("derived guard overflow");
        self.nodes
            .push((Node::Test { predicate, yes, no }, required));
        self.unique.insert((predicate, yes, no), node);
        node
    }
}

#[derive(Debug)]
pub(super) struct QueryArena {
    arena: GuardArena,
    base_len: usize,
    imported: HashMap<usize, usize>,
    exported: HashMap<usize, usize>,
}
impl QueryArena {
    fn new(proof: &proof::GuardProof) -> Self {
        let unique = proof
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, node)| match node {
                Node::Test { predicate, yes, no } => Some(((*predicate, *yes, *no), i)),
                _ => None,
            })
            .collect();
        Self {
            arena: GuardArena {
                domain: proof.domain,
                predicates: proof.predicates,
                nodes: proof.nodes.to_vec(),
                unique,
                binary: HashMap::new(),
                negated: HashMap::new(),
                selected: HashMap::new(),
                derived: proof.derived.clone(),
            },
            base_len: proof.nodes.len(),
            imported: HashMap::from([(0, 0), (1, 1)]),
            exported: HashMap::from([(0, 0), (1, 1)]),
        }
    }
    fn import(&mut self, proof: &proof::GuardProof, value: GuardId) -> Result<GuardId, GuardError> {
        proof.check(value)?;
        if value.node < DERIVED {
            return Ok(value);
        }
        let mut pending = vec![(value.node, false)];
        while let Some((node, exit)) = pending.pop() {
            if self.imported.contains_key(&node) {
                continue;
            }
            let Node::Test { predicate, yes, no } = proof.node(node) else {
                unreachable!()
            };
            if exit {
                let p = self.arena.variable(predicate)?;
                let yes = self.arena.handle(self.imported[&yes]);
                let no = self.arena.handle(self.imported[&no]);
                let result = self.arena.select(p, yes, no)?;
                self.imported.insert(node, result.node);
            } else {
                pending.push((node, true));
                pending.push((no, false));
                pending.push((yes, false));
            }
        }
        Ok(self.arena.handle(self.imported[&value.node]))
    }
    fn export(&mut self, value: GuardId) -> Result<GuardId, GuardError> {
        self.arena.check(value)?;
        if value.node < self.base_len {
            return Ok(value);
        }
        let shared = self.arena.derived.clone();
        let mut derived = shared.lock().map_err(|_| GuardError::InvalidNode)?;
        let mut pending = vec![(value.node, false)];
        while let Some((node, exit)) = pending.pop() {
            if self.exported.contains_key(&node) {
                continue;
            }
            let Node::Test { predicate, yes, no } = self.arena.nodes[node] else {
                unreachable!()
            };
            if exit {
                let result = derived.intern(predicate, self.exported[&yes], self.exported[&no]);
                self.exported.insert(node, result);
                self.imported.insert(result, node);
            } else {
                pending.push((node, true));
                pending.push((no, false));
                pending.push((yes, false));
            }
        }
        Ok(self.arena.handle(self.exported[&value.node]))
    }
}

impl proof::GuardProof {
    /// Reuse a lazily derived saved equation in the live domain without
    /// renaming predicates or confusing scratch IDs with live node IDs.
    pub(crate) fn import_same_domain(
        &self,
        arena: &mut GuardArena,
        value: GuardId,
    ) -> Result<GuardId, GuardError> {
        self.check(value)?;
        if arena.domain != self.domain {
            return Err(GuardError::ForeignDomain);
        }
        let mut pending = vec![(value.node, false)];
        let mut saved = HashMap::from([(0, arena.falsehood()), (1, arena.truth())]);
        while let Some((node, exit)) = pending.pop() {
            if saved.contains_key(&node) {
                continue;
            }
            if node < self.nodes.len() && node < arena.nodes.len() {
                saved.insert(node, arena.handle(node));
                continue;
            }
            let Node::Test { predicate, yes, no } = self.node(node) else {
                unreachable!()
            };
            if exit {
                let p = arena.variable(predicate)?;
                let result = arena.select(p, saved[&yes], saved[&no])?;
                saved.insert(node, result);
            } else {
                pending.push((node, true));
                pending.push((no, false));
                pending.push((yes, false));
            }
        }
        Ok(saved[&value.node])
    }
    /// Canonical field values, as in the former column publisher: combine
    /// guards only for exactly equal values of this one resource field. Distinct
    /// owners/addresses/input predecessors are never combined into a value.
    pub(crate) fn coalesce_values<'a, T: Eq>(
        &self,
        values: Vec<(GuardId, &'a T)>,
    ) -> Result<Vec<(GuardId, &'a T)>, GuardError> {
        if values.len() < 2 {
            if let Some(&(guard, _)) = values.first()
                && self.is_false(guard)?
            {
                return Ok(vec![]);
            }
            return Ok(values);
        }
        let mut groups: Vec<(Vec<GuardId>, &'a T)> = vec![];
        let mut duplicate = false;
        for (under, value) in values {
            self.check(under)?;
            if self.is_false(under)? {
                continue;
            }
            if let Some((guards, _)) = groups.iter_mut().find(|(_, old)| *old == value) {
                guards.push(under);
                duplicate = true;
            } else {
                groups.push((vec![under], value));
            }
        }
        if !duplicate {
            return Ok(groups.into_iter().map(|(g, v)| (g[0], v)).collect());
        }
        let mut query = self
            .query
            .get_or_init(|| Mutex::new(QueryArena::new(self)))
            .lock()
            .map_err(|_| GuardError::InvalidNode)?;
        let mut result = vec![];
        for (guards, value) in groups {
            let mut selected = query.arena.falsehood();
            for guard in guards {
                let guard = query.import(self, guard)?;
                selected = query.arena.or(selected, guard)?;
            }
            result.push((query.export(selected)?, value));
        }
        Ok(result)
    }
    pub(super) fn derived_valid(&self, node: usize) -> bool {
        node >= DERIVED
            && self
                .derived
                .lock()
                .ok()
                .and_then(|d| {
                    d.nodes
                        .get(node - DERIVED)
                        .map(|(_, required)| *required <= self.predicates)
                })
                .unwrap_or(false)
    }
    pub(super) fn node(&self, node: usize) -> Node {
        if node < DERIVED {
            self.nodes[node]
        } else {
            self.derived.lock().expect("derived predicate table").nodes[node - DERIVED].0
        }
    }
    /// Query one saved resource. Scratch Boolean nodes never enter the live
    /// state's arena. Exported derivations have disjoint IDs and retain the same
    /// predicate domain; later consumers can share them without ID collisions.
    pub(crate) fn query_values<T, E: From<GuardError>>(
        &self,
        when: GuardId,
        action: impl FnOnce(&mut GuardArena, GuardId) -> Result<Vec<(GuardId, T)>, E>,
    ) -> Result<Vec<(GuardId, T)>, E> {
        self.check(when)?;
        let mut query = self
            .query
            .get_or_init(|| Mutex::new(QueryArena::new(self)))
            .lock()
            .map_err(|_| GuardError::InvalidNode)?;
        let local = query.import(self, when)?;
        let values = action(&mut query.arena, local)?;
        values
            .into_iter()
            .map(|(guard, value)| Ok((query.export(guard)?, value)))
            .collect()
    }
    pub(crate) fn query_fact<'a, T: Eq>(
        &self,
        fact: &'a ConditionalFact<T>,
        when: GuardId,
    ) -> Result<Vec<(GuardId, &'a T)>, GuardError> {
        self.check(when)?;
        if fact.domain.is_some_and(|domain| domain != self.domain) {
            return Err(GuardError::ForeignDomain);
        }
        if self.is_false(when)? {
            return Ok(vec![]);
        }
        if let Some(value) = fact.as_known() {
            return Ok(vec![(when, value)]);
        }
        self.query_values(when, |arena, when| fact.guarded_values(arena, when))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_pair_lookups_preserve_direction_negation_and_domain() {
        let mut live = GuardArena::new();
        let a = live.new_predicate();
        let b = live.new_predicate();
        let both = live.and(a, b).unwrap();
        let either = live.or(a, b).unwrap();
        let other = live.not(a).unwrap();
        let proof = live.save_proof();
        let values = [a, b, both, either, other, live.truth(), live.falsehood()];
        for _ in 0..2 {
            for x in values {
                for y in values {
                    let overlap = live.and(x, y).unwrap();
                    assert_eq!(
                        proof.compatible(x, y).unwrap(),
                        !live.is_false(overlap).unwrap()
                    );
                    assert_eq!(proof.implies(x, y), live.implies(x, y));
                }
            }
        }
        let foreign = GuardArena::new();
        assert!(proof.compatible(foreign.truth(), a).is_err());
        assert!(proof.implies(a, foreign.falsehood()).is_err());
    }

    #[test]
    fn lazy_queries_preserve_domain_predicates_and_do_not_mutate_live_graph() {
        let mut live = GuardArena::new();
        let a = live.new_predicate();
        let b = live.new_predicate();
        let saved = live.save_proof();
        let count = live.node_count();
        let ab = saved
            .query_values::<(), GuardError>(a, |g, a| Ok(vec![(g.and(a, b)?, ())]))
            .unwrap()[0]
            .0;
        assert_eq!(live.node_count(), count);
        assert!(saved.implies(ab, a).unwrap());
        assert!(saved.implies(ab, b).unwrap());
        assert!(!saved.implies(a, ab).unwrap());
        // Boundary certification imports a derived equation explicitly; it
        // cannot use the scratch node number as a live Boolean node.
        assert_eq!(live.is_false(ab), Err(GuardError::InvalidNode));
        let imported = saved.import_same_domain(&mut live, ab).unwrap();
        assert!(live.implies(imported, a).unwrap());
        assert!(live.implies(imported, b).unwrap());
        assert!(!live.implies(a, imported).unwrap());
        let na = live.not(a).unwrap();
        let later = live.new_predicate();
        let newer = live.save_proof();
        assert!(!newer.compatible(ab, na).unwrap());
        let late = newer
            .query_values::<(), GuardError>(ab, |g, ab| Ok(vec![(g.and(ab, later)?, ())]))
            .unwrap()[0]
            .0;
        assert_eq!(saved.is_false(late), Err(GuardError::InvalidNode));
        assert!(newer.implies(late, ab).unwrap());
        assert!(saved.clone().implies(ab, b).unwrap());
        let foreign = GuardArena::new();
        assert_eq!(
            saved.query_fact(&ConditionalFact::known(7), foreign.truth()),
            Err(GuardError::ForeignDomain)
        );
    }
    #[test]
    fn lazy_conditionals_keep_shared_choices_without_cross_products() {
        let mut live = GuardArena::new();
        let a = live.new_predicate();
        let b = live.new_predicate();
        let fact = ConditionalFact::select(
            &live,
            a,
            &ConditionalFact::known(1),
            &ConditionalFact::known(2),
        )
        .unwrap();
        let saved = live.save_proof();
        let values = saved.query_fact(&fact, b).unwrap();
        assert_eq!(values.len(), 2);
        assert!(!saved.compatible(values[0].0, values[1].0).unwrap());
        assert!(
            saved
                .all_imply_any(&[b], &values.iter().map(|(g, _)| *g).collect::<Vec<_>>())
                .unwrap()
        );
    }
}

#[cfg(test)]
mod coalescing_tests {
    use super::*;
    #[test]
    fn equal_field_values_coalesce_without_unioning_distinct_values_or_predicates() {
        let mut arena = GuardArena::new();
        let g = arena.new_predicate();
        let h = arena.new_predicate();
        let ng = arena.not(g).unwrap();
        let nh = arena.not(h).unwrap();
        let proof = arena.save_proof();
        let a = proof
            .query_values::<(), GuardError>(g, |a, g| Ok(vec![(a.and(g, h)?, ())]))
            .unwrap()[0]
            .0;
        let b = proof
            .query_values::<(), GuardError>(g, |a, g| Ok(vec![(a.and(g, nh)?, ())]))
            .unwrap()[0]
            .0;
        assert_eq!(
            proof
                .coalesce_values(vec![(a, &11), (b, &11), (ng, &22)])
                .unwrap(),
            vec![(g, &11), (ng, &22)]
        );
        assert!(!proof.compatible(g, ng).unwrap());
        let foreign = GuardArena::new();
        assert_eq!(
            proof.coalesce_values(vec![(foreign.falsehood(), &11)]),
            Err(GuardError::ForeignDomain)
        );
    }
}
