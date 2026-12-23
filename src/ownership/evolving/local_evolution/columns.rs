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
    /// Stream changes to the set of possible storage positions. This is only
    /// a work list. The guarded reader still checks the entire ancestor path,
    /// scope lifetime, alternatives, and the observation's reach condition.
    pub(crate) fn storage_candidates(
        &self,
    ) -> impl Iterator<Item = (usize, &OwnershipPosition, bool)> {
        self.ctx
            .raw
            .positions
            .rows
            .iter()
            .flat_map(|(position, rows)| {
                rows.iter().map(move |(point, facts)| {
                    let possible = facts.as_ref().is_some_and(|facts| {
                        facts.initialization.as_known() != Some(&Initialization::Ended)
                    });
                    (*point, position, possible)
                })
            })
    }

    pub(crate) fn in_activation(
        &self,
        position: &OwnershipPosition,
        point: StoragePointId,
    ) -> bool {
        let raw = &self.ctx.raw;
        raw.owner_origin(position.owner, point)
            .is_some_and(|owner| raw.chain(point).contains(&owner))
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
