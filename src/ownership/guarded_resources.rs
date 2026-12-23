//! Changed-resource proof columns. Each change names one saved resource field;
//! no point stores a map of ownership facts, bindings, stacks or environments.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuardedResourceError {
    Guard(GuardError),
    ForeignPoint,
    OutOfOrder,
    ConflictingValues,
}
impl From<GuardError> for GuardedResourceError {
    fn from(error: GuardError) -> Self {
        Self::Guard(error)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Change<V> {
    point: usize,
    values: Vec<(GuardId, V)>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuardedResourceColumns<K: Ord, V: Eq> {
    domain: Option<usize>,
    guard_domain: Option<GuardId>,
    columns: BTreeMap<K, Vec<Change<V>>>,
    /// Resource-key index only; contains neither field values nor map roots.
    changed: BTreeMap<usize, Vec<K>>,
}
impl<K: Ord, V: Eq> Default for GuardedResourceColumns<K, V> {
    fn default() -> Self {
        Self {
            domain: None,
            guard_domain: None,
            columns: BTreeMap::new(),
            changed: BTreeMap::new(),
        }
    }
}
impl<K: Ord, V: Eq> GuardedResourceColumns<K, V> {
    /// Publish this field's complete current conditional value, only when it
    /// changes. An empty value list explicitly ends its prior membership.
    /// Duplicate equal values coalesce; distinct values must not overlap.
    pub fn record(
        &mut self,
        guards: &mut GuardArena,
        key: K,
        point: StoragePointId,
        values: impl IntoIterator<Item = (GuardId, V)>,
    ) -> Result<(), GuardedResourceError>
    where
        K: Clone,
    {
        if let Some(anchor) = self.guard_domain {
            guards.is_true(anchor)?;
        }
        if self.domain.is_some_and(|domain| domain != point.domain()) {
            return Err(GuardedResourceError::ForeignPoint);
        }
        let column = self.columns.get(&key);
        if column
            .and_then(|rows| rows.last())
            .is_some_and(|row| row.point > point.ordinal())
        {
            return Err(GuardedResourceError::OutOfOrder);
        }
        let mut normalized: Vec<(GuardId, V)> = vec![];
        for (when, value) in values {
            if guards.is_false(when)? {
                continue;
            }
            if let Some((existing, _)) = normalized.iter_mut().find(|(_, old)| *old == value) {
                *existing = guards.or(*existing, when)?;
                continue;
            }
            normalized.push((when, value));
        }
        for (index, (condition, _)) in normalized.iter().enumerate() {
            for (other, _) in &normalized[..index] {
                let overlap = guards.and(*condition, *other)?;
                if !guards.is_false(overlap)? {
                    return Err(GuardedResourceError::ConflictingValues);
                }
            }
        }
        if let Some(last) = column.and_then(|rows| rows.last()) {
            let same = last.values.len() == normalized.len()
                && normalized.iter().all(|(when, value)| {
                    last.values
                        .iter()
                        .any(|(old_when, old)| old == value && old_when == when)
                });
            if same {
                return Ok(());
            }
            if last.point == point.ordinal() {
                return Err(GuardedResourceError::ConflictingValues);
            }
        }
        self.domain = Some(point.domain());
        self.guard_domain = Some(guards.truth());
        self.changed
            .entry(point.ordinal())
            .or_default()
            .push(key.clone());
        self.columns.entry(key).or_default().push(Change {
            point: point.ordinal(),
            values: normalized,
        });
        Ok(())
    }
    /// Saved-only lookup. Returned field guards stay intact; the query guard is
    /// a separate conjunction operand, not silently broadened to field reach.
    pub fn at<'a>(
        &'a self,
        proof: &GuardProof,
        key: &K,
        point: StoragePointId,
        when: GuardId,
    ) -> Result<Vec<(GuardId, &'a V)>, GuardedResourceError> {
        proof.is_false(when)?;
        if let Some(anchor) = self.guard_domain {
            proof.is_true(anchor)?;
        }
        if self.domain.is_some_and(|domain| domain != point.domain()) {
            return Err(GuardedResourceError::ForeignPoint);
        }
        let Some(rows) = self.columns.get(key) else {
            return Ok(vec![]);
        };
        let index = rows.partition_point(|row| row.point <= point.ordinal());
        let Some(row) = index.checked_sub(1).map(|index| &rows[index]) else {
            return Ok(vec![]);
        };
        let mut found = vec![];
        for (condition, value) in &row.values {
            if proof.compatible(*condition, when)? {
                found.push((*condition, value));
            }
        }
        Ok(found)
    }
    pub fn change_count(&self) -> usize {
        self.columns.values().map(Vec::len).sum()
    }
    pub(crate) fn any_value(&self, predicate: impl Fn(&V) -> bool) -> bool {
        self.columns
            .values()
            .flatten()
            .flat_map(|change| &change.values)
            .any(|(_, value)| predicate(value))
    }
    pub(crate) fn keys(&self) -> impl Iterator<Item = &K> {
        self.columns.keys()
    }
    pub(crate) fn changed_keys_between(
        &self,
        left: StoragePointId,
        right: StoragePointId,
    ) -> Result<std::collections::BTreeSet<&K>, GuardedResourceError> {
        if left.domain() != right.domain()
            || self.domain.is_some_and(|domain| domain != left.domain())
        {
            return Err(GuardedResourceError::ForeignPoint);
        }
        if left.ordinal() > right.ordinal() {
            return Err(GuardedResourceError::OutOfOrder);
        }
        Ok(self
            .changed
            .range((
                std::ops::Bound::Excluded(left.ordinal()),
                std::ops::Bound::Included(right.ordinal()),
            ))
            .flat_map(|(_, keys)| keys)
            .collect())
    }
    pub fn resource_count(&self) -> usize {
        self.columns.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn points(count: usize) -> Vec<StoragePointId> {
        let symbols = crate::symbol::SymbolTable::new();
        let mut storage = StorageEvidence::default();
        (0..count)
            .map(|_| storage.begin_point([(symbols.root_scope(), ActivationId::from_index(0))]))
            .collect()
    }
    #[test]
    fn unchanged_resources_share_one_span_and_an_explicit_end_never_resurrects() {
        let points = points(100);
        let mut guards = GuardArena::new();
        let all = guards.truth();
        let mut columns = GuardedResourceColumns::default();
        columns
            .record(&mut guards, 0, points[0], [(all, 11)])
            .unwrap();
        for &point in &points[1..50] {
            columns.record(&mut guards, 0, point, [(all, 11)]).unwrap();
        }
        columns.record(&mut guards, 0, points[50], []).unwrap();
        columns
            .record(&mut guards, 0, points[75], [(all, 11)])
            .unwrap();
        let proof = guards.save_proof();
        assert_eq!(columns.change_count(), 3);
        assert_eq!(
            columns.at(&proof, &0, points[49], all).unwrap(),
            vec![(all, &11)]
        );
        assert!(columns.at(&proof, &0, points[74], all).unwrap().is_empty());
        assert_eq!(
            columns.at(&proof, &0, points[99], all).unwrap(),
            vec![(all, &11)]
        );
    }
    #[test]
    fn twenty_independent_fields_keep_forty_values_instead_of_a_million_worlds() {
        let points = points(2);
        let mut guards = GuardArena::new();
        let all = guards.truth();
        let mut columns = GuardedResourceColumns::default();
        let mut tests = vec![];
        for field in 0..20 {
            let g = guards.new_predicate();
            let other = guards.not(g).unwrap();
            columns
                .record(&mut guards, field, points[0], [(g, 0), (other, 1)])
                .unwrap();
            tests.push((field, g, other));
        }
        let proof = guards.save_proof();
        assert_eq!(columns.resource_count(), 20);
        assert_eq!(columns.change_count(), 20);
        for (field, g, other) in tests {
            assert_eq!(columns.at(&proof, &field, points[1], all).unwrap().len(), 2);
            assert_eq!(
                columns.at(&proof, &field, points[1], g).unwrap(),
                vec![(g, &0)]
            );
            assert_eq!(
                columns.at(&proof, &field, points[1], other).unwrap(),
                vec![(other, &1)]
            );
        }
    }
    #[test]
    fn conflicting_or_out_of_order_updates_leave_the_saved_column_unchanged() {
        let points = points(3);
        let mut guards = GuardArena::new();
        let all = guards.truth();
        let mut columns = GuardedResourceColumns::default();
        columns
            .record(&mut guards, 0, points[1], [(all, 7)])
            .unwrap();
        assert_eq!(
            columns.record(&mut guards, 0, points[0], [(all, 8)]),
            Err(GuardedResourceError::OutOfOrder)
        );
        assert_eq!(
            columns.record(&mut guards, 0, points[2], [(all, 8), (all, 9)]),
            Err(GuardedResourceError::ConflictingValues)
        );
        let proof = guards.save_proof();
        assert_eq!(columns.change_count(), 1);
        assert_eq!(
            columns.at(&proof, &0, points[2], all).unwrap(),
            vec![(all, &7)]
        );
        assert_eq!(
            columns.at(&proof, &0, self::points(1)[0], all),
            Err(GuardedResourceError::ForeignPoint)
        );
    }
    #[test]
    fn equal_value_coalescing_still_rejects_conflicts_with_other_values_and_domains() {
        let points = points(3);
        let mut guards = GuardArena::new();
        let g = guards.new_predicate();
        let other = guards.not(g).unwrap();
        let all = guards.truth();
        let mut columns = GuardedResourceColumns::default();
        columns
            .record(&mut guards, 0, points[0], [(g, 7), (other, 7)])
            .unwrap();
        assert_eq!(
            columns.record(&mut guards, 0, points[1], [(g, 7), (other, 8), (all, 7)]),
            Err(GuardedResourceError::ConflictingValues)
        );
        let mut foreign = GuardArena::new();
        let foreign_all = foreign.truth();
        assert_eq!(
            columns.record(&mut foreign, 1, points[2], [(foreign_all, 9)]),
            Err(GuardedResourceError::Guard(GuardError::ForeignDomain))
        );
        assert_eq!(columns.resource_count(), 1);
        let proof = guards.save_proof();
        assert_eq!(
            columns.at(&proof, &0, points[2], all).unwrap(),
            vec![(all, &7)]
        );
    }
}
