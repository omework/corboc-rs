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
    /// Actual storage-field updates, not a count invented for a lazy view.
    pub fn change_count(&self) -> usize {
        self.ctx
            .raw
            .fields
            .rows
            .iter()
            .filter(|((_, field), _)| *field == StructuralField::Storage)
            .map(|(_, rows)| rows.len())
            .sum()
    }
}

impl LocalColumn<'_, OwnershipPosition, AddressId> {
    /// Invalidation keys for consumers of guarded storage. A structural write
    /// can change the presence of every descendant. A stack can participate
    /// in several owners, including a masked parent and its current holder.
    /// The caller also accounts for changes of reach and frame ancestry.
    pub(crate) fn storage_edits(&self) -> Vec<Vec<OwnerId>> {
        let raw = &self.ctx.raw;
        let mut edits = vec![vec![]; raw.frames.len()];
        for (position, rows) in &raw.positions.rows {
            for &(at, _) in rows {
                edits[at].push(position.owner);
            }
        }
        for ((position, _), rows) in &raw.fields.rows {
            for &(at, _) in rows {
                edits[at].push(position.owner);
            }
        }
        for (position, regions) in &raw.regions_by_position {
            for region in regions {
                if let Some(rows) = raw.stacks.rows.get(region) {
                    for &(at, _) in rows {
                        edits[at].push(position.owner);
                    }
                }
            }
        }
        for (&owner, activation) in &raw.origins {
            if let Some(rows) = raw.scopes.rows.get(activation) {
                for &(at, _) in rows {
                    edits[at].push(owner);
                }
            }
        }
        for row in &mut edits {
            row.sort_unstable();
            row.dedup();
        }
        edits
    }
    /// Reverse edges from committed mutations to the slots whose geometry
    /// can change. Edges include old and new targets of every guarded rebind.
    /// They authorize invalidation only, never selection of a live alternative.
    /// None denotes an ancestry or visibility boundary.
    pub(crate) fn binding_edits(&self) -> Vec<Option<BTreeSet<(ActivationId, SlotId)>>> {
        let raw = &self.ctx.raw;
        let mut edits = vec![Some(BTreeSet::new()); raw.frames.len()];
        let mut labels = BTreeMap::<LabelId, BTreeSet<_>>::new();
        for (&slot, rows) in &raw.slots.rows {
            for (at, row) in rows {
                edits[*at].as_mut().unwrap().insert(slot);
                if let Some(row) = row {
                    for value in row.raw.values() {
                        if let SlotValue::Owned(label) = value {
                            labels.entry(*label).or_default().insert(slot);
                        }
                    }
                }
            }
        }
        let mut observers = BTreeMap::<OwnerId, BTreeSet<_>>::new();
        for (label, rows) in &raw.bindings.rows {
            let Some(slots) = labels.get(label) else {
                continue;
            };
            for (at, row) in rows {
                edits[*at].as_mut().unwrap().extend(slots);
                if let Some(row) = row {
                    for value in row.value.values() {
                        if let Some(SavedSlotValue::Owned(position)) = value {
                            observers
                                .entry(position.owner)
                                .or_default()
                                .extend(slots.iter().copied());
                        }
                    }
                }
            }
        }

        // A carrier's availability depends transitively on its members.
        // Include nested carriers and shared stacks without unfolding cases.
        let mut carriers = BTreeMap::<OwnerId, BTreeSet<OwnerId>>::new();
        for ((position, field), rows) in &raw.fields.rows {
            if !matches!(field, StructuralField::Resource(_)) {
                continue;
            }
            for (_, row) in rows {
                for value in row.values() {
                    if let StructuralValue::Resource(Some(member)) = value {
                        carriers
                            .entry(member.owner)
                            .or_default()
                            .insert(position.owner);
                    }
                }
            }
        }
        for (at, mut pending) in self.storage_edits().into_iter().enumerate() {
            let mut seen = BTreeSet::new();
            while let Some(owner) = pending.pop() {
                if seen.insert(owner) {
                    if let Some(slots) = observers.get(&owner) {
                        edits[at].as_mut().unwrap().extend(slots);
                    }
                    if let Some(parents) = carriers.get(&owner) {
                        pending.extend(parents);
                    }
                }
            }
        }
        for (at, _) in raw.scopes.rows.values().flatten() {
            edits[*at] = None;
        }
        for (at, _) in raw.exports.rows.values().flatten() {
            edits[*at] = None;
        }
        for (at, pair) in raw.frames.windows(2).enumerate() {
            if pair[0] != pair[1] {
                edits[at + 1] = None;
            }
        }
        edits
    }

    pub(crate) fn origin(&self, owner: OwnerId) -> Option<ActivationId> {
        self.ctx.raw.origins.get(&owner).copied()
    }
}

impl LocalColumn<'_, ActivationId, SavedScope> {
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
