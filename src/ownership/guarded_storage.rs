//! Saved physical queries over independent conditional fields. These readers
//! never reconstruct an ownership environment or enumerate execution cases.
use super::*;
use crate::ast::ScopeId;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[derive(Clone, Debug)]
pub struct GuardedStorage {
    resources: Arc<BindingState<'static>>,
    descriptors: Arc<Vec<DescriptorLifetime>>,
    pub exits: Vec<StorageExit>,
    pub suspensions: Vec<StorageSuspension>,
    pub indexed_children: BTreeMap<AddressId, BTreeMap<usize, BTreeSet<AddressId>>>,
}
impl GuardedStorage {
    /// A saved semantic view; physical lifetime/index preparation belongs to memory.
    pub(crate) fn open(
        resources: Arc<BindingState<'static>>,
        descriptors: Arc<Vec<DescriptorLifetime>>,
    ) -> Self {
        Self {
            resources,
            descriptors,
            exits: vec![],
            suspensions: vec![],
            indexed_children: BTreeMap::new(),
        }
    }
    #[cfg(test)]
    pub(crate) fn new(
        resources: Arc<EvolvingResourceProof>,
        descriptors: Arc<Vec<DescriptorLifetime>>,
        events: &[GuardedProofEvent],
        returns: &[usize],
        suspensions: &[GuardedSuspension],
        ids: &OwnershipIdentities,
    ) -> Self {
        let exits = returns.iter().map(|&index| {
            let event = &events[index];
            let GuardedWitness::Return {
                when, positions, ..
            } = &event.witness
            else {
                unreachable!("return must identify a return event")
            };
            (event.point, *when, positions.as_slice())
        });
        let mut storage = Self::open(resources.bindings.clone(), descriptors);
        for (point, when, positions) in exits {
            storage
                .bind_return(point, positions, |position| {
                    resources
                        .storage
                        .at(&resources.guards, position, point, when)
                        .map(|rows| rows.into_iter().map(|(g, a)| (g, *a)).collect())
                })
                .unwrap();
        }
        for suspension in suspensions {
            storage.bind_suspension(suspension.point, &suspension.endings, ids);
        }
        storage
    }

    /// The caller needs only the components still present at this exit.
    pub(crate) fn bind_return(
        &mut self,
        point: StoragePointId,
        positions: &[(GuardId, OwnershipPosition)],
        mut resolve: impl FnMut(
            &OwnershipPosition,
        ) -> Result<Vec<(GuardId, AddressId)>, GuardedResourceError>,
    ) -> Result<(), GuardedResourceError> {
        if positions.is_empty() {
            self.exits.push(StorageExit {
                point,
                value: None,
                nodes: vec![],
            });
        }
        for (under, position) in positions {
            for (stored, address) in resolve(position)? {
                if self.possible(point, &[*under, stored]) {
                    let nodes = self.descendants(position, point, &[*under, stored]);
                    self.exits.push(StorageExit {
                        point,
                        value: Some(address),
                        nodes,
                    });
                }
            }
        }
        Ok(())
    }

    /// A suspension pins the live roots. Cancellation has its own endings.
    pub(crate) fn bind_suspension(
        &mut self,
        point: StoragePointId,
        endings: &[StoragePointId],
        ids: &OwnershipIdentities,
    ) {
        let mut roots = BTreeSet::new();
        for position in self.resources.storage.keys().filter(|p| p.path.is_empty()) {
            for (under, &address) in self
                .resources
                .storage
                .at(
                    &self.resources.guards,
                    position,
                    point,
                    self.resources.guards.truth(),
                )
                .expect("sealed storage domain")
            {
                if self.possible(point, &[under]) {
                    if let Some(label) = ids.owner_label(position.owner) {
                        roots.insert((address, label));
                    }
                }
            }
        }
        self.suspensions.push(StorageSuspension {
            point,
            destruction: endings.to_vec(),
            roots: roots.into_iter().collect(),
        });
    }

    fn possible(&self, point: StoragePointId, terms: &[GuardId]) -> bool {
        let mut reach = self
            .resources
            .point_condition(point, self.resources.guards.truth())
            .expect("sealed storage domain")
            .terms()
            .to_vec();
        reach.extend_from_slice(terms);
        self.resources
            .guards
            .all_compatible(&reach)
            .expect("sealed guard domain")
    }
    fn storage_conditions(
        &self,
        address: AddressId,
        point: StoragePointId,
        initialized: bool,
    ) -> Vec<Vec<GuardId>> {
        let mut result = vec![];
        if let Some(positions) = self.resources.storage_positions.get(&address) {
            for position in positions {
                for (stored, candidate) in self
                    .resources
                    .storage
                    .at(
                        &self.resources.guards,
                        position,
                        point,
                        self.resources.guards.truth(),
                    )
                    .expect("sealed storage domain")
                {
                    if *candidate != address {
                        continue;
                    }
                    if initialized {
                        for (ready, ()) in self
                            .resources
                            .initialized
                            .at(
                                &self.resources.guards,
                                position,
                                point,
                                self.resources.guards.truth(),
                            )
                            .expect("sealed initialization domain")
                        {
                            if self.possible(point, &[stored, ready]) {
                                result.push(vec![stored, ready]);
                            }
                        }
                    } else if self.possible(point, &[stored]) {
                        result.push(vec![stored]);
                    }
                }
            }
        }
        result
    }
    fn pin_conditions(&self, address: AddressId, point: StoragePointId) -> Vec<Vec<GuardId>> {
        let mut result = vec![];
        for descriptor in self.descriptors.iter() {
            if descriptor.opened.ordinal() > point.ordinal() {
                continue;
            }
            let end = descriptor
                .live
                .partition_point(|(at, _)| at.ordinal() <= point.ordinal());
            let Some((_, live)) = end.checked_sub(1).map(|i| descriptor.live[i]) else {
                continue;
            };
            for &(stored, candidate) in &descriptor.storage {
                if candidate != address {
                    continue;
                }
                for (scope, _) in self
                    .resources
                    .scopes
                    .at(
                        &self.resources.guards,
                        &descriptor.creator,
                        point,
                        self.resources.guards.truth(),
                    )
                    .expect("sealed scope domain")
                {
                    if self.possible(point, &[stored, live, scope]) {
                        result.push(vec![stored, live, scope]);
                    }
                }
            }
        }
        result
    }
    pub fn is_live(&self, address: AddressId, point: StoragePointId) -> bool {
        !self.storage_conditions(address, point, false).is_empty()
            || !self.pin_conditions(address, point).is_empty()
    }
    pub fn is_initialized(&self, address: AddressId, point: StoragePointId) -> bool {
        !self.storage_conditions(address, point, true).is_empty()
    }
    /// A binary interference query. The conjunction retains correlation;
    /// independent may-live tests would incorrectly overlap exclusive arms.
    pub fn coexist(
        &self,
        a: AddressId,
        b: AddressId,
        point: StoragePointId,
        initialized: bool,
    ) -> bool {
        let mut left = self.storage_conditions(a, point, initialized);
        let mut right = self.storage_conditions(b, point, initialized);
        if !initialized {
            left.extend(self.pin_conditions(a, point));
            right.extend(self.pin_conditions(b, point));
        }
        left.iter().any(|a| {
            right.iter().any(|b| {
                let terms: Vec<_> = a.iter().chain(b).copied().collect();
                self.possible(point, &terms)
            })
        })
    }
    pub fn coexist_with_scopes(
        &self,
        a: AddressId,
        b: AddressId,
        point: StoragePointId,
        a_scopes: &[ActivationId],
        b_scopes: &[ActivationId],
    ) -> bool {
        let with_scopes = |address, scopes: &[ActivationId]| {
            let mut guards = self.storage_conditions(address, point, false);
            guards.extend(self.pin_conditions(address, point));
            for scope in scopes {
                for (when, _) in self
                    .resources
                    .scopes
                    .at(
                        &self.resources.guards,
                        scope,
                        point,
                        self.resources.guards.truth(),
                    )
                    .expect("sealed scope domain")
                {
                    if self.possible(point, &[when]) {
                        guards.push(vec![when]);
                    }
                }
            }
            guards
        };
        let left = with_scopes(a, a_scopes);
        let right = with_scopes(b, b_scopes);
        left.iter().any(|a| {
            right
                .iter()
                .any(|b| self.possible(point, &a.iter().chain(b).copied().collect::<Vec<_>>()))
        })
    }
    pub fn is_runtime_observation(&self, point: StoragePointId) -> bool {
        let saved = self
            .resources
            .points
            .get(point.ordinal())
            .expect("sealed storage point");
        assert_eq!(saved.id, point, "foreign storage observation");
        saved.runtime
    }
    pub fn resource_ids(&self) -> impl Iterator<Item = AddressId> + '_ {
        self.resources.storage_positions.keys().copied()
    }
    pub fn live(&self, point: StoragePointId) -> impl Iterator<Item = AddressId> + '_ {
        self.resource_ids().filter(move |&a| self.is_live(a, point))
    }
    pub fn initialized(&self, point: StoragePointId) -> impl Iterator<Item = AddressId> + '_ {
        self.resource_ids()
            .filter(move |&a| self.is_initialized(a, point))
    }
    pub fn pins(&self, point: StoragePointId) -> impl Iterator<Item = AddressId> + '_ {
        self.descriptors
            .iter()
            .flat_map(|d| d.storage.iter().map(|(_, a)| *a))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter(move |&a| {
                self.resources.storage_positions.contains_key(&a)
                    && !self.pin_conditions(a, point).is_empty()
            })
    }
    pub fn has_scope(
        &self,
        scope: ScopeId,
        activation: ActivationId,
        point: StoragePointId,
    ) -> bool {
        self.resources
            .scopes
            .at(
                &self.resources.guards,
                &activation,
                point,
                self.resources.guards.truth(),
            )
            .expect("sealed scope domain")
            .iter()
            .any(|(g, s)| s.scope == scope && self.possible(point, &[*g]))
    }
    /// Every live contribution (including execution/call pins) must be covered
    /// by this exact activation. Optional siblings are never unioned into a
    /// physical frame chain; the implication is conditional on this resource.
    pub fn lifetime_within_scope(
        &self,
        address: AddressId,
        point: StoragePointId,
        scope: ScopeId,
        activation: ActivationId,
        held_by: &[ActivationId],
    ) -> bool {
        let proof = &self.resources.guards;
        let scope_terms = self
            .resources
            .scopes
            .at(proof, &activation, point, proof.truth())
            .expect("sealed scope domain")
            .into_iter()
            .filter(|(_, saved)| saved.scope == scope)
            .map(|(g, _)| vec![g])
            .collect::<Vec<_>>();
        let reach = self
            .resources
            .point_condition(point, proof.truth())
            .expect("sealed scope point");
        if proof
            .all_imply_any_terms(reach.terms(), &scope_terms)
            .expect("sealed scope guards")
        {
            return true;
        }
        let mut live = self.storage_conditions(address, point, false);
        live.extend(self.pin_conditions(address, point));
        for held in held_by {
            for (g, _) in self
                .resources
                .scopes
                .at(proof, held, point, proof.truth())
                .expect("sealed hold domain")
            {
                live.push(vec![g]);
            }
        }
        let reach = self
            .resources
            .point_condition(point, proof.truth())
            .expect("sealed scope point");
        live.iter().all(|terms| {
            let terms = reach
                .terms()
                .iter()
                .chain(terms)
                .copied()
                .collect::<Vec<_>>();
            proof
                .all_imply_any_terms(&terms, &scope_terms)
                .expect("sealed lifetime guards")
        })
    }
    pub fn frames(&self, point: StoragePointId) -> Vec<(ScopeId, ActivationId)> {
        let mut scopes = BTreeMap::new();
        for &activation in self.resources.scopes.scope_candidates(point) {
            for (when, saved) in self
                .resources
                .scopes
                .at(
                    &self.resources.guards,
                    &activation,
                    point,
                    self.resources.guards.truth(),
                )
                .expect("sealed scope domain")
            {
                let reach = self
                    .resources
                    .point_condition(point, self.resources.guards.truth())
                    .expect("sealed scope point");
                // A physical frame chain must hold throughout this point's
                // reach. A union of optional sibling scopes is not a chain.
                // Conditional may-membership remains in the saved columns for
                // joint lifetime/interference queries above.
                if self
                    .resources
                    .guards
                    .all_imply_any(reach.terms(), &[when])
                    .expect("sealed scope reach")
                {
                    if let Some(previous) = scopes.insert(activation, saved) {
                        assert_eq!(previous, saved, "conflicting guaranteed scope ancestry");
                    }
                }
            }
        }
        let mut result = vec![];
        while result.len() < scopes.len() {
            let next = scopes.iter().find(|&(&a, s)| {
                !result.iter().any(|&(_, old)| a == old)
                    && s.parent.is_none_or(|parent| {
                        !scopes.contains_key(&parent) || result.iter().any(|&(_, a)| a == parent)
                    })
            });
            let Some((&activation, scope)) = next else {
                panic!("cyclic saved scope ancestry");
            };
            if let Some((_, previous)) = result.last() {
                assert_eq!(
                    scope.parent,
                    Some(*previous),
                    "saved guaranteed scopes are not one ancestry chain"
                );
            }
            result.push((scope.scope, activation));
        }
        result
    }
    pub fn parents(
        &self,
        point: StoragePointId,
    ) -> impl Iterator<Item = (AddressId, (AddressId, Component))> {
        let mut result = BTreeSet::new();
        for position in self.resources.storage.keys() {
            let Some(&component) = position.path.last() else {
                continue;
            };
            let mut parent = position.clone();
            parent.path.pop();
            for (child_when, &child) in self
                .resources
                .storage
                .at(
                    &self.resources.guards,
                    position,
                    point,
                    self.resources.guards.truth(),
                )
                .expect("sealed storage domain")
            {
                for (parent_when, &address) in self
                    .resources
                    .storage
                    .at(
                        &self.resources.guards,
                        &parent,
                        point,
                        self.resources.guards.truth(),
                    )
                    .expect("sealed storage domain")
                {
                    if child != address && self.possible(point, &[child_when, parent_when]) {
                        result.insert((child, (address, component)));
                    }
                }
            }
        }
        result.into_iter()
    }
    pub fn has_parent(&self, child: AddressId, parent: AddressId, point: StoragePointId) -> bool {
        self.parents(point)
            .any(|(c, (p, _))| c == child && p == parent)
    }
    pub fn dependencies(&self, point: StoragePointId) -> impl Iterator<Item = AddressId> {
        let mut result: BTreeSet<_> = self.live(point).collect();
        for position in self.resources.storage.keys() {
            for (stored, _) in self
                .resources
                .storage
                .at(
                    &self.resources.guards,
                    position,
                    point,
                    self.resources.guards.truth(),
                )
                .expect("sealed storage domain")
            {
                for (bound, bounds) in self
                    .resources
                    .bounds
                    .at(
                        &self.resources.guards,
                        position,
                        point,
                        self.resources.guards.truth(),
                    )
                    .expect("sealed bounds domain")
                {
                    if self.possible(point, &[stored, bound]) {
                        result.insert(bounds.storage);
                    }
                }
                for (debt, predecessor) in self
                    .resources
                    .predecessor
                    .at(
                        &self.resources.guards,
                        position,
                        point,
                        self.resources.guards.truth(),
                    )
                    .expect("sealed predecessor domain")
                {
                    if let SavedPredecessor::Owner(source) = predecessor {
                        for (origin, &address) in self
                            .resources
                            .storage
                            .at(
                                &self.resources.guards,
                                source,
                                point,
                                self.resources.guards.truth(),
                            )
                            .expect("sealed storage domain")
                        {
                            if self.possible(point, &[stored, debt, origin]) {
                                result.insert(address);
                            }
                        }
                    }
                }
            }
        }
        result.into_iter()
    }
    fn descendants(
        &self,
        root: &OwnershipPosition,
        point: StoragePointId,
        terms: &[GuardId],
    ) -> Vec<AddressId> {
        let mut found = BTreeSet::new();
        for position in self.resources.descendants.get(root).into_iter().flatten() {
            for (under, &address) in self
                .resources
                .storage
                .at(
                    &self.resources.guards,
                    position,
                    point,
                    self.resources.guards.truth(),
                )
                .expect("sealed storage domain")
            {
                let mut joint = terms.to_vec();
                joint.push(under);
                if self.possible(point, &joint) {
                    found.insert(address);
                }
            }
        }
        found.into_iter().collect()
    }
}
