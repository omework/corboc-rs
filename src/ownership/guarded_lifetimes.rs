//! Physical lifetime queries over saved conditional ownership resources. This
//! adapter reads identities/guards only; it performs no ownership transitions
//! and builds no per-instruction inventory or product of complete cases.
use super::*;
use crate::ownership::{
    DescriptorLifetime, EvolvingResourceProof, GuardId, GuardedBodyProof, GuardedResourceError,
    StoragePointId,
};

pub struct GuardedLifetimes<'a> {
    proof: &'a EvolvingResourceProof,
    descriptors: &'a [DescriptorLifetime],
}
impl<'a> GuardedLifetimes<'a> {
    pub fn new(body: &'a GuardedBodyProof) -> Self {
        Self {
            proof: &body.resources,
            descriptors: &body.descriptors,
        }
    }
    /// A physical payload remains live beneath temporary owners. The saved
    /// storage column includes present masked positions; availability is not
    /// physical liveness and must never be used as permission to reuse bytes.
    fn live_guards(
        &self,
        address: AddressId,
        point: StoragePointId,
        when: GuardId,
    ) -> Result<Vec<Vec<GuardId>>, GuardedResourceError> {
        self.proof.point_condition(point, when)?;
        let mut guards = vec![];
        if let Some(positions) = self.proof.storage_positions.get(&address) {
            for position in positions {
                for (under, &stored) in
                    self.proof
                        .storage
                        .at(&self.proof.guards, position, point, when)?
                {
                    if stored == address && !guards.contains(&vec![under]) {
                        guards.push(vec![under]);
                    }
                }
            }
        }
        for descriptor in self.descriptors {
            if descriptor.opened.ordinal() > point.ordinal() {
                continue;
            }
            let index = descriptor
                .live
                .partition_point(|(at, _)| at.ordinal() <= point.ordinal());
            let Some((_, live)) = index.checked_sub(1).map(|index| descriptor.live[index]) else {
                continue;
            };
            let scopes =
                self.proof
                    .scopes
                    .at(&self.proof.guards, &descriptor.creator, point, when)?;
            for &(stored, candidate) in &descriptor.storage {
                if candidate != address {
                    continue;
                }
                for &(scope, _) in &scopes {
                    guards.push(vec![stored, live, scope]);
                }
            }
        }
        Ok(guards)
    }
    pub fn may_live(
        &self,
        address: AddressId,
        point: StoragePointId,
        when: GuardId,
    ) -> Result<bool, GuardedResourceError> {
        let context = self.proof.point_condition(point, when)?;
        for live in self.live_guards(address, point, when)? {
            let mut conditions = context.terms().to_vec();
            conditions.extend(live);
            if self.proof.guards.all_compatible(&conditions)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub fn may_coexist(
        &self,
        left: AddressId,
        right: AddressId,
        point: StoragePointId,
        when: GuardId,
    ) -> Result<bool, GuardedResourceError> {
        let context = self.proof.point_condition(point, when)?;
        let left = self.live_guards(left, point, when)?;
        let right = self.live_guards(right, point, when)?;
        // A binary storage interference query, not an execution-state product.
        // Keep the point/query conjunction as well as both membership guards.
        for a in &left {
            for b in &right {
                let mut conditions = context.terms().to_vec();
                conditions.extend(a.iter().chain(b).copied());
                if self.proof.guards.all_compatible(&conditions)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}
