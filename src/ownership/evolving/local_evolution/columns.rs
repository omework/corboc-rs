//! Typed saved-resource query protocol. Columns store no derived history.
use super::*;
/// A read view, not a second versioned resource representation. Values are
/// borrowed from sealed local field changes; conditions use the shared queries.
pub struct LocalColumn<'a, K: Ord, V: Eq> {
    pub(super) ctx: Arc<LocalContext<'a>>,
    keys: BTreeSet<K>,
    read: for<'c> fn(
        &'c LocalContext<'a>,
        &K,
        StoragePointId,
    ) -> Result<Vec<(GuardId, &'c V)>, GuardedResourceError>,
}
impl<K: Ord, V: Eq> std::fmt::Debug for LocalColumn<'_, K, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalColumn")
            .field("resources", &self.keys.len())
            .finish()
    }
}
impl<'a, K: Ord, V: Eq> LocalColumn<'a, K, V> {
    pub(super) fn new(
        ctx: &Arc<LocalContext<'a>>,
        keys: impl IntoIterator<Item = K>,
        read: for<'c> fn(
            &'c LocalContext<'a>,
            &K,
            StoragePointId,
        ) -> Result<Vec<(GuardId, &'c V)>, GuardedResourceError>,
    ) -> Self {
        Self {
            ctx: ctx.clone(),
            keys: keys.into_iter().collect(),
            read,
        }
    }
    pub(in crate::ownership::evolving) fn evidence(&self) -> impl std::fmt::Debug + '_ {
        LocalEvidence(&self.ctx)
    }
    #[cfg(test)]
    pub(in crate::ownership::evolving) fn clear_query_answers(&self) {
        self.ctx.conditions.lock().unwrap().clear();
        self.ctx.resolved.lock().unwrap().clear();
    }
    pub fn at<'c>(
        &'c self,
        proof: &GuardProof,
        key: &K,
        point: StoragePointId,
        when: GuardId,
    ) -> Result<Vec<(GuardId, &'c V)>, GuardedResourceError> {
        self.ctx.validate(proof, point, when)?;
        if proof.is_false(when)? {
            return Ok(vec![]);
        }
        let values = (self.read)(&self.ctx, key, point)?;
        let values = self.ctx.guards.coalesce_values(values)?;
        // Preserve the former field-column invariant: distinct values of one
        // field cannot apply simultaneously. Equal values were combined above.
        for (index, (under, _)) in values.iter().enumerate() {
            for (other, _) in &values[..index] {
                if self.ctx.guards.compatible(*under, *other)? {
                    return Err(GuardedResourceError::ConflictingValues);
                }
            }
        }
        values
            .into_iter()
            .filter_map(|(under, value)| match proof.compatible(under, when) {
                Ok(true) => Some(Ok((under, value))),
                Ok(false) => None,
                Err(e) => Some(Err(e.into())),
            })
            .collect()
    }
    pub(crate) fn keys(&self) -> impl Iterator<Item = &K> {
        self.keys.iter()
    }
    pub fn resource_count(&self) -> usize {
        self.keys.len()
    }
    pub(crate) fn changed_keys_between(
        &self,
        left: StoragePointId,
        right: StoragePointId,
    ) -> Result<BTreeSet<&K>, GuardedResourceError> {
        if self.ctx.raw.domain != Some(left.domain()) || left.domain() != right.domain() {
            return Err(GuardedResourceError::ForeignPoint);
        }
        if left.ordinal() > right.ordinal() {
            return Err(GuardedResourceError::OutOfOrder);
        }
        // Boundary certification compares every field, including changes in
        // liveness inherited from scopes. No omitted dependency can close a loop.
        Ok(self.keys.iter().collect())
    }
}
/// Both the ordinary finite scratch column and local saved-field views satisfy
/// the same boundary comparison protocol. Scratch exists only for equations.
pub(in crate::ownership::evolving) trait ColumnRead<K: Ord, V: Eq> {
    fn keys<'c>(&'c self) -> impl Iterator<Item = &'c K>
    where
        K: 'c;
    fn at<'c>(
        &'c self,
        proof: &GuardProof,
        key: &K,
        point: StoragePointId,
        when: GuardId,
    ) -> Result<Vec<(GuardId, &'c V)>, GuardedResourceError>;
}
impl<K: Ord, V: Eq> ColumnRead<K, V> for GuardedResourceColumns<K, V> {
    fn keys<'c>(&'c self) -> impl Iterator<Item = &'c K>
    where
        K: 'c,
    {
        self.keys()
    }
    fn at<'c>(
        &'c self,
        p: &GuardProof,
        k: &K,
        at: StoragePointId,
        g: GuardId,
    ) -> Result<Vec<(GuardId, &'c V)>, GuardedResourceError> {
        self.at(p, k, at, g)
    }
}
impl<K: Ord, V: Eq> ColumnRead<K, V> for LocalColumn<'_, K, V> {
    fn keys<'c>(&'c self) -> impl Iterator<Item = &'c K>
    where
        K: 'c,
    {
        self.keys()
    }
    fn at<'c>(
        &'c self,
        p: &GuardProof,
        k: &K,
        at: StoragePointId,
        g: GuardId,
    ) -> Result<Vec<(GuardId, &'c V)>, GuardedResourceError> {
        self.at(p, k, at, g)
    }
}

struct LocalEvidence<'a, 'b>(&'a LocalContext<'b>);
impl std::fmt::Debug for LocalEvidence<'_, '_> {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let graph = self.0.stacks.lock().map_err(|_| std::fmt::Error)?;
        out.debug_struct("LocalOwnershipEvidence")
            .field("fields", &*self.0.raw)
            .field("conditional_stack_graph", &graph.saved_structure())
            .finish()
    }
}

impl LocalColumn<'_, OwnershipPosition, AddressId> {
    /// A planner can revisit earlier points. The key changes on writes to
    /// this owner, its stacks and its enclosing context, in either direction.
    pub(crate) fn binding_revision(&self, p: &OwnershipPosition, point: StoragePointId) -> usize {
        self.ctx.changes().revision(p.owner, point)
    }

    /// The bottom local position in a stack supplies the original name.
    /// Input markers end the search at the formal parameter. A component
    /// may inherit the mask of a containing value, so preserve its suffix.
    pub(crate) fn mask_origins(
        &self,
        position: &OwnershipPosition,
        point: StoragePointId,
    ) -> Result<Vec<(GuardId, OwnershipPosition)>, GuardedResourceError> {
        self.ctx.query(point, self.ctx.guards.truth(), |q| {
            let mut roots = vec![];
            let mut work = vec![(q.present(position)?, position.clone(), position.path.len())];
            while let Some((mut pending, current, max_depth)) = work.pop() {
                let mut parent = current.clone();
                for depth in (0..=max_depth).rev() {
                    if q.guards.is_false(pending)? {
                        break;
                    }
                    parent.path.truncate(depth);
                    for (selected, mut source) in q.mask_sources(&parent, pending)? {
                        let other = q.guards.not(selected)?;
                        pending = q.guards.and(pending, other)?;
                        // A field can itself belong to a masked aggregate.
                        // Continue only through its containing positions.
                        let container = source.path.len().checked_sub(1);
                        source.path.extend_from_slice(&current.path[depth..]);
                        if let Some(depth) = container {
                            work.push((selected, source, depth));
                        } else {
                            roots.push((selected, source));
                        }
                    }
                }
                if current != *position && !q.guards.is_false(pending)? {
                    roots.push((pending, current));
                }
            }
            Ok(roots)
        })
    }

    /// Actual storage-field updates, not a count invented for a lazy view.
    pub fn change_count(&self) -> usize {
        self.ctx.raw.storage.count()
    }
}

impl LocalColumn<'_, OwnershipPosition, AddressId> {
    /// Index the committed writes that can change this position's physical
    /// binding. Use the same dependencies as LocalQuery::present. Neither a
    /// bounds/read change nor an unrelated sibling writes this binding.
    /// Scope entry/exit and the flow guard are handled by the flow walker.
    pub(crate) fn storage_write_points(&self, p: &OwnershipPosition) -> Vec<usize> {
        let raw = &self.ctx.raw;
        let Some(storage) = raw.storage.rows.get(p) else {
            return vec![];
        };
        let mut writes: Vec<_> = storage.iter().map(|&(at, _)| at).collect();
        let first = writes[0];
        let mut position = p.clone();
        loop {
            if let Some(rows) = raw.positions.rows.get(&position) {
                for (i, (at, facts)) in rows.iter().enumerate() {
                    if i > 0
                        && let (Some(old), Some(new)) = (&rows[i - 1].1, facts)
                        && old.initialization.same_node(&new.initialization)
                    {
                        continue;
                    }
                    writes.push(*at);
                }
            }
            let mut field = |key| {
                if let Some(rows) = raw.fields.rows.get(&(position.clone(), key)) {
                    writes.extend(rows.iter().map(|&(at, _)| at));
                }
            };
            field(StructuralField::Region);
            if let Some(&component) = p.path.get(position.path.len()) {
                field(StructuralField::Child(component));
                if let Component::Alternative(tag, _) = component {
                    field(StructuralField::Alternative(tag));
                }
            }
            // A pop or push can change membership here or the active
            // ancestor through which this position is reached.
            for region in raw.regions_by_position.get(&position).into_iter().flatten() {
                if let Some(rows) = raw.stacks.rows.get(region) {
                    writes.extend(rows.iter().map(|&(at, _)| at));
                }
            }
            if position.path.pop().is_none() {
                break;
            }
        }
        writes.retain(|&at| at >= first);
        writes.sort_unstable();
        writes.dedup();
        writes
    }

    /// A definite end clears this binding without a guarded lookup. A
    /// conditional end must still pass through the shared field equations.
    pub(crate) fn binding_ended(&self, p: &OwnershipPosition, point: StoragePointId) -> bool {
        assert_eq!(self.ctx.raw.domain, Some(point.domain()));
        assert!(point.ordinal() < self.ctx.raw.frames.len());
        self.ctx
            .raw
            .positions
            .at(p, point)
            .and_then(Option::as_ref)
            .is_none_or(|facts| facts.initialization.as_known() == Some(&Initialization::Ended))
    }

    pub(crate) fn origin(&self, owner: OwnerId) -> Option<ActivationId> {
        self.ctx.raw.origins.get(&owner).copied()
    }
}

impl LocalColumn<'_, ActivationId, SavedScope> {
    /// Entry and settlement guards can change without switching frames.
    pub(crate) fn scope_write_points(&self, id: ActivationId) -> impl Iterator<Item = usize> + '_ {
        self.ctx
            .raw
            .scopes
            .rows
            .get(&id)
            .into_iter()
            .flatten()
            .map(|&(at, _)| at)
    }

    /// An activation outside this immutable ancestry has a false live guard.
    /// Membership in the chain still needs the ordinary scope guard query.
    pub(crate) fn scope_candidates(&self, point: StoragePointId) -> &[ActivationId] {
        assert_eq!(self.ctx.raw.domain, Some(point.domain()));
        self.ctx.raw.chain(point)
    }
}

impl LocalColumn<'_, (ActivationId, SlotId), SavedSlotValue> {
    /// A slot which cannot name any position has no physical descendants.
    /// This inexpensive filter only narrows the work list. The guarded slot
    /// and component queries still select the actual operands.
    pub(crate) fn position_slots(
        &self,
        namespace: ActivationId,
        point: StoragePointId,
    ) -> impl Iterator<Item = SlotId> + '_ {
        let raw = &self.ctx.raw;
        self.keys
            .range((namespace, SlotId(0))..=(namespace, SlotId(usize::MAX)))
            .filter_map(move |key| {
                let slot = raw.slots.at(key, point)?.as_ref()?;
                if !raw.chain(point).contains(&slot.declaration)
                    && !raw
                        .namespace_chain(namespace, point)
                        .iter()
                        .any(|&a| raw.exports.at(&(a, key.1), point).is_some())
                {
                    return None;
                }
                match slot.raw.as_known() {
                    Some(SlotValue::Owned(label)) => {
                        let binding = raw.bindings.at(label, point)?.as_ref()?;
                        if matches!(
                            binding.value.as_known(),
                            Some(None | Some(SavedSlotValue::Constant(_)))
                        ) {
                            return None;
                        }
                    }
                    Some(SlotValue::Constant(_) | SlotValue::Vacant) => return None,
                    None => {} // A guarded slot still needs the ordinary query.
                }
                Some(key.1)
            })
    }
}
