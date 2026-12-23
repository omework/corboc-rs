//! Equality of independently saved resource fields at a control-cycle boundary.
//! Only proof coordinates are retained by the scheduler, never a current-state
//! map, canonical world, instruction checkpoint or bounded unrolling decision.
use super::*;
fn gap(error: impl std::fmt::Debug) -> ValidationError {
    ValidationError::ImplementationGap(format!("invalid guarded boundary equation: {error:?}"))
}
#[derive(Clone, Debug)]
pub struct BoundaryEquation {
    pub entry: StoragePointId,
    pub reentry: StoragePointId,
    pub when: GuardId,
    pub checked_fields: usize,
    /// Equation-variable projection certificate; empty for exact equality.
    pub relation: Option<BoundaryRelation>,
}
#[derive(Clone, Debug)]
pub struct BoundaryRelation {
    pub factors: Vec<GuardId>,
    pub variables: Vec<PredicateId>,
    pub predicate_bindings: Vec<(PredicateId, GuardId)>,
    pub address_births: Vec<(AddressId, StoragePointId)>,
    pub owner_births: Vec<(OwnerId, StoragePointId)>,
    pub projected: GuardId,
    /// Proof renamings of mutually exclusive generations, never physical aliases.
    pub addresses: Vec<(AddressId, AddressId)>,
    /// Conditional owner-generation roles at a carrier address family.
    pub owners: Vec<(OwnerId, AddressId, OwnerId)>,
}
fn equal_column<K: Ord, V: Eq>(
    column: &LocalColumn<'_, K, V>,
    proof: &GuardProof,
    left: StoragePointId,
    right: StoragePointId,
    when: GuardId,
) -> Result<bool, GuardedResourceError> {
    for key in column.changed_keys_between(left, right)? {
        let a = column.at(proof, key, left, when)?;
        let b = column.at(proof, key, right, when)?;
        for (from, to) in [(&a, &b), (&b, &a)] {
            for &(under, value) in from {
                let same = to
                    .iter()
                    .filter(|(_, other)| *other == value)
                    .map(|(g, _)| *g)
                    .collect::<Vec<_>>();
                if !proof.all_imply_any(&[when, under], &same)? {
                    return Ok(false);
                }
            }
        }
    }
    Ok(true)
}
impl EvolvingResourceView<'_> {
    /// The finite stored-cell representation cannot summarize an unbounded
    /// append site. Detect new persistent membership at an actual cyclic
    /// construction boundary, before expanding thousands of item identities.
    pub fn has_persistent_insertion_growth(
        &self,
        arena: &GuardArena,
        left: StoragePointId,
        right: StoragePointId,
    ) -> Result<bool, ValidationError> {
        let proof = arena.save_proof();
        let when = self.points[right.ordinal()].source.when;
        for key in self.insertions.keys() {
            for (under, component) in self.insertions.at(&proof, key, right, when).map_err(gap)? {
                let same = self
                    .insertions
                    .at(&proof, key, left, when)
                    .map_err(gap)?
                    .into_iter()
                    .filter(|(_, c)| *c == component)
                    .map(|(g, _)| g)
                    .collect::<Vec<_>>();
                for (a, old) in self.storage.at(&proof, &key.0, left, when).map_err(gap)? {
                    for (b, new) in self.storage.at(&proof, &key.0, right, when).map_err(gap)? {
                        if old == new
                            && !proof
                                .all_imply_any(&[when, under, a, b], &same)
                                .map_err(gap)?
                        {
                            return Ok(true);
                        }
                    }
                }
            }
        }
        Ok(false)
    }
    pub(super) fn live_value_terms(
        &self,
        proof: &GuardProof,
        address: AddressId,
        point: StoragePointId,
        when: GuardId,
    ) -> Result<Vec<GuardId>, GuardedResourceError> {
        let mut live = vec![];
        for position in self.storage_positions.get(&address).into_iter().flatten() {
            for (under, value) in self.storage.at(proof, position, point, when)? {
                if *value == address {
                    live.push(under);
                }
            }
        }
        Ok(live)
    }
    fn equal_live_value_column<K: Ord, V: Eq>(
        &self,
        column: &LocalColumn<'_, K, V>,
        key: &K,
        address: AddressId,
        proof: &GuardProof,
        left: StoragePointId,
        right: StoragePointId,
        when: GuardId,
    ) -> Result<bool, GuardedResourceError> {
        let a = column.at(proof, key, left, when)?;
        let b = column.at(proof, key, right, when)?;
        let alive = self.live_value_terms(proof, address, left, when)?;
        let blive = self.live_value_terms(proof, address, right, when)?;
        for (from, to, flive, tlive) in [(&a, &b, &alive, &blive), (&b, &a, &blive, &alive)] {
            for &(under, value) in from {
                for &live in flive {
                    let same = to
                        .iter()
                        .filter(|(_, other)| *other == value)
                        .flat_map(|(g, _)| tlive.iter().map(move |l| vec![*g, *l]))
                        .collect::<Vec<_>>();
                    if !proof.all_imply_any_terms(&[when, under, live], &same)? {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(true)
    }
    /// A complete field equation under the actual re-entry guard. This initial
    /// clause requires exact identities and predicates. A missing correspondence
    /// declines closure; seeing a cursor twice is never a proof by itself.
    pub fn boundary_equation(
        &self,
        arena: &GuardArena,
        left: StoragePointId,
        right: StoragePointId,
        descriptors: &[DescriptorLifetime],
    ) -> Result<Option<BoundaryEquation>, ValidationError> {
        let a = self
            .points
            .get(left.ordinal())
            .filter(|p| p.id == left)
            .ok_or_else(|| gap("foreign entry"))?;
        let b = self
            .points
            .get(right.ordinal())
            .filter(|p| p.id == right)
            .ok_or_else(|| gap("foreign reentry"))?;
        let when = b.source.when;
        let proof = arena.save_proof();
        if a.namespace != b.namespace || !proof.implies(when, a.source.when).map_err(gap)? {
            return Ok(None);
        }
        let mut checked_fields = 0;
        macro_rules! field { ($($field:ident),* $(,)?) => { $(
            checked_fields += self.$field.resource_count();
            if !equal_column(&self.$field,&proof,left,right,when).map_err(gap)? { return Ok(None); }
        )* }; }
        field!(
            scopes,
            slots,
            declarations,
            storage,
            bounds,
            initialized,
            initializing,
            active,
            available,
            read,
            predecessor,
            ownership_regions,
            opaque,
            children,
            memberships,
            alternatives,
            constants,
            lengths,
            incoming,
            contents,
            insertions,
            projections,
            receiver_regions,
            receiver_positions,
            receiver_storage
        );
        // Value predicates belong to live storage, rather than to the lifetime
        // of a proof-log entry. Dead temporary conditions remain witnesses but
        // cannot be observed by a future iteration.
        for address in self.booleans.keys() {
            checked_fields += 1;
            if !self
                .equal_live_value_column(
                    &self.booleans,
                    address,
                    *address,
                    &proof,
                    left,
                    right,
                    when,
                )
                .map_err(gap)?
            {
                return Ok(None);
            }
        }
        for key in self.tags.keys() {
            checked_fields += 1;
            if !self
                .equal_live_value_column(&self.tags, key, key.0, &proof, left, right, when)
                .map_err(gap)?
            {
                return Ok(None);
            }
        }
        // Execution leases are independent physical resources. A descriptor
        // opened on only one side cannot disappear from the cycle invariant.
        for descriptor in descriptors {
            let live = |point: StoragePointId| -> Result<Vec<Vec<GuardId>>, GuardedResourceError> {
                if descriptor.opened.ordinal() > point.ordinal() {
                    return Ok(vec![]);
                }
                let end = descriptor
                    .live
                    .partition_point(|(at, _)| at.ordinal() <= point.ordinal());
                let Some((_, live)) = end.checked_sub(1).map(|i| descriptor.live[i]) else {
                    return Ok(vec![]);
                };
                Ok(self
                    .scopes
                    .at(&proof, &descriptor.creator, point, when)?
                    .into_iter()
                    .map(|(scope, _)| vec![descriptor.source.when, live, scope])
                    .collect())
            };
            let a = live(left).map_err(gap)?;
            let b = live(right).map_err(gap)?;
            for (from, to) in [(&a, &b), (&b, &a)] {
                for terms in from {
                    let mut premises = terms.clone();
                    premises.push(when);
                    if !proof.all_imply_any_terms(&premises, to).map_err(gap)? {
                        return Ok(None);
                    }
                }
            }
            checked_fields += 1;
        }
        Ok(Some(BoundaryEquation {
            entry: left,
            reentry: right,
            when,
            checked_fields,
            relation: None,
        }))
    }
}
