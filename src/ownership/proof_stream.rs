//! Append-only resource observations used while common transitions execute.
//! No observation retains a current ownership environment or a tree root.
use super::*;
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

#[derive(Clone, Debug, Default)]
pub(super) struct ProofStream(pub Rc<RefCell<ProofResources>>);
impl PartialEq for ProofStream {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0) || *self.0.borrow() == *other.0.borrow()
    }
}
impl Eq for ProofStream {}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Span {
    start: usize,
    end: usize,
    value: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Column<V: Eq + std::hash::Hash> {
    values: Vec<V>,
    index: std::collections::HashMap<V, usize>,
    spans: Vec<Span>,
}
impl<V: Eq + std::hash::Hash> Default for Column<V> {
    fn default() -> Self {
        Self {
            values: vec![],
            index: Default::default(),
            spans: vec![],
        }
    }
}
impl<V: Eq + std::hash::Hash + Clone> Column<V> {
    fn record(&mut self, value: V, point: usize) {
        let index = *self.index.entry(value.clone()).or_insert_with(|| {
            let index = self.values.len();
            self.values.push(value);
            index
        });
        if let Some(last) = self.spans.last_mut() {
            if last.end == point && last.value == index {
                last.end += 1;
                return;
            }
            assert!(
                last.end <= point,
                "resource column points are recorded in order"
            );
        }
        self.spans.push(Span {
            start: point,
            end: point + 1,
            value: index,
        });
    }
    fn at(&self, point: usize) -> Option<&V> {
        let index = self.spans.partition_point(|span| span.end <= point);
        let span = self.spans.get(index)?;
        (span.start <= point).then(|| &self.values[span.value])
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ResourceColumns<K: Ord, V: Eq + std::hash::Hash> {
    columns: BTreeMap<K, Column<V>>,
}
impl<K: Ord, V: Eq + std::hash::Hash> Default for ResourceColumns<K, V> {
    fn default() -> Self {
        Self {
            columns: BTreeMap::new(),
        }
    }
}
impl<K: Ord, V: Eq + std::hash::Hash + Clone> ResourceColumns<K, V> {
    pub fn record(&mut self, key: K, value: V, point: StoragePointId) {
        self.columns
            .entry(key)
            .or_default()
            .record(value, point.ordinal());
    }
    pub fn get(&self, key: &K, point: StoragePointId) -> Option<&V> {
        self.columns.get(key)?.at(point.ordinal())
    }
    pub fn at(&self, point: StoragePointId) -> impl Iterator<Item = (&K, &V)> {
        self.columns
            .iter()
            .filter_map(move |(key, column)| column.at(point.ordinal()).map(|value| (key, value)))
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct CallbackEligibility {
    pub storage: AddressId,
    pub temporary: bool,
    pub ancestor_temporary: bool,
    pub excluded: bool,
    pub alternatives: Option<std::collections::BTreeSet<crate::symbol::SymbolId>>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ProofResources {
    pub entry: Option<EntryResources>,
    pub storage: StorageEvidence,
    pub coverage: CoverageEvidence,
    pub metadata: ResourceColumns<Place, MetadataValue>,
    pub roots: ResourceColumns<SlotId, MetadataValue>,
    pub eligibility: ResourceColumns<Place, CallbackEligibility>,
    pub callable_roots: ResourceColumns<OwnershipPosition, Place>,
    pub nonscalar: PointMembership,
    pub restitutions: ResourceColumns<OwnershipPosition, RestitutionWitness>,
}
impl ProofResources {
    /// Reuse a saved root operand and its typed path. This creates one callable
    /// operand, never an ownership environment or a subtree of positions.
    pub fn source_at(&self, position: &OwnershipPosition, point: StoragePointId) -> Option<Place> {
        let mut root = position.clone();
        root.path.clear();
        let mut source = self.callable_roots.get(&root, point)?.clone();
        source
            .path
            .extend(position.path.iter().copied().map(Projection::Static));
        Some(source)
    }
    #[cfg(test)]
    pub fn observe(
        &mut self,
        state: &CurrentOwnership,
        ids: &OwnershipIdentities,
        types: &crate::types::TypeTable,
    ) -> StoragePointId {
        let point = self.storage.observe(state);
        self.coverage.observe(state, point, ids, types);
        for value in super::metadata::metadata_values(state) {
            self.metadata.record(value.place.clone(), value, point);
        }
        fn walk(
            tree: &OwnershipTree,
            place: Place,
            temporary: bool,
            excluded: bool,
            out: &mut ResourceColumns<Place, CallbackEligibility>,
            point: StoragePointId,
        ) {
            let temporary = temporary || matches!(tree.possession(), Possession::Temporary(_));
            out.record(
                place.clone(),
                CallbackEligibility {
                    storage: tree.address(),
                    temporary: matches!(tree.possession(), Possession::Temporary(_)),
                    ancestor_temporary: temporary,
                    excluded,
                    alternatives: tree.alternatives().cloned(),
                },
                point,
            );
            for (&component, child) in tree.children() {
                let excluded = excluded
                    || matches!(component, Component::Alternative(tag, _) if tree.alternatives().is_some_and(|tags| !tags.contains(&tag)));
                walk(
                    child,
                    place.component(component),
                    temporary,
                    excluded,
                    out,
                    point,
                );
            }
        }
        for (&slot, &label) in &state.bindings {
            let owner = state
                .path
                .lookup(label)
                .and_then(|v| v.owners)
                .and_then(|v| v.stack.entries().iter().find(|o| o.label() == label));
            if let Some(owner) = owner {
                let tree = owner.tree();
                if tree.initialization() == Initialization::Initialized {
                    self.roots.record(
                        slot,
                        MetadataValue {
                            place: Place::whole(slot),
                            storage: tree.address(),
                            temporary: matches!(tree.possession(), Possession::Temporary(_)),
                        },
                        point,
                    );
                }
                let root = owner.position();
                if self.callable_roots.get(&root, point).is_none() {
                    self.callable_roots.record(root, Place::whole(slot), point);
                }
                walk(
                    tree,
                    Place::whole(slot),
                    false,
                    false,
                    &mut self.eligibility,
                    point,
                );
            }
        }
        for obligation in state.path.obligations() {
            if let Some(tree) = state.path.position(&obligation.holder) {
                self.restitutions.record(
                    obligation.holder.clone(),
                    RestitutionWitness {
                        holder: obligation.holder,
                        storage: tree.address(),
                        target: obligation.target.clone(),
                    },
                    point,
                );
            }
        }
        if !super::scalar_coverage::current_is_scalar(state, ids, types) {
            self.nonscalar.add(point.ordinal());
        }
        point
    }
}

#[cfg(test)]
impl FlowResult {
    pub fn is_live_at(&self, point: StoragePointId, address: AddressId) -> bool {
        self.stream.0.borrow().storage.is_live(address, point)
    }
    /// Saved restitution/lifetime evidence only; no ownership transition runs.
    pub fn restitutions_at(&self, point: StoragePointId) -> Vec<RestitutionWitness> {
        let resources = self.stream.0.borrow();
        resources.storage.assert_point(point);
        resources
            .restitutions
            .at(point)
            .map(|(_, value)| value.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn points(count: usize) -> Vec<StoragePointId> {
        let symbols = crate::symbol::SymbolTable::new();
        let state = FlowState::new(PathState::new(&symbols));
        let mut storage = StorageEvidence::default();
        (0..count).map(|_| storage.observe(&state.facts)).collect()
    }
    #[test]
    fn column_value_reuse_preserves_gaps_and_never_resurrects_a_missing_binding() {
        let points = points(6);
        let mut resources = ResourceColumns::default();
        resources.record(SlotId(0), 11, points[0]);
        resources.record(SlotId(0), 11, points[1]);
        resources.record(SlotId(0), 22, points[3]);
        resources.record(SlotId(0), 11, points[4]);
        assert_eq!(resources.get(&SlotId(0), points[0]), Some(&11));
        assert_eq!(resources.get(&SlotId(0), points[1]), Some(&11));
        assert_eq!(resources.get(&SlotId(0), points[2]), None);
        assert_eq!(resources.get(&SlotId(0), points[3]), Some(&22));
        assert_eq!(resources.get(&SlotId(0), points[4]), Some(&11));
        assert_eq!(resources.get(&SlotId(0), points[5]), None);
        assert_eq!(resources.columns[&SlotId(0)].values.len(), 2);
        assert_eq!(resources.columns[&SlotId(0)].spans.len(), 3);
    }
    #[test]
    fn indexed_resource_columns_match_an_independent_finite_observation_oracle() {
        let points = points(256);
        let mut resources = ResourceColumns::default();
        let mut oracle = BTreeMap::new();
        for (index, &point) in points.iter().enumerate() {
            for key in 0..16 {
                if (index + key) % 5 == 0 {
                    continue;
                }
                let value = (index / 8 + key) % 7;
                resources.record(key, value, point);
                oracle.insert((index, key), value);
            }
        }
        for (index, &point) in points.iter().enumerate() {
            for key in 0..16 {
                assert_eq!(resources.get(&key, point), oracle.get(&(index, key)));
            }
            let expected: Vec<_> = (0..16)
                .filter_map(|key| oracle.get(&(index, key)).map(|&v| (key, v)))
                .collect();
            assert_eq!(
                resources
                    .at(point)
                    .map(|(&k, &v)| (k, v))
                    .collect::<Vec<_>>(),
                expected
            );
        }
    }
}
