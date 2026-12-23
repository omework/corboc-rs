//! The same read equations serve the working state and saved field deltas.
use super::*;
pub(crate) trait IntrinsicRead {
    fn is_read(&self, ty: TypeId) -> bool;
}
impl IntrinsicRead for crate::types::TypeTable {
    fn is_read(&self, ty: TypeId) -> bool {
        self.is_read(ty)
    }
}
impl IntrinsicRead for HashSet<TypeId> {
    fn is_read(&self, ty: TypeId) -> bool {
        self.contains(&ty)
    }
}
macro_rules! position_queries {
    ($state:ty) => {
        impl $state {
            pub fn structural_flag(
                &mut self,
                position: &OwnershipPosition,
                field: StructuralField,
            ) -> Result<GuardId, EvolvingError> {
                Ok(self
                    .structural(position, field)
                    .predicate(&mut self.guards, |value| {
                        *value == StructuralValue::Flag(true)
                    })?)
            }
            pub(super) fn relevant_child_when(
                &mut self,
                position: &OwnershipPosition,
                component: Component,
            ) -> Result<GuardId, EvolvingError> {
                let present = self.structural_flag(position, StructuralField::Child(component))?;
                if let Component::Alternative(tag, _) = component {
                    let possible =
                        self.structural_flag(position, StructuralField::Alternative(tag))?;
                    Ok(self.guards.and(present, possible)?)
                } else {
                    Ok(present)
                }
            }
            /// Schema/lifetime presence, independent of active access. A cached child
            /// field does not survive deletion or consumption of an ancestor binding.
            pub(super) fn position_present_when(
                &mut self,
                position: &OwnershipPosition,
            ) -> Result<GuardId, EvolvingError> {
                let mut present = self.owner_live_when(position.owner)?;
                if self.guards.is_false(present)? {
                    return Ok(present);
                }
                for depth in 0..=position.path.len() {
                    let mut ancestor = position.clone();
                    ancestor.path.truncate(depth);
                    let Some(facts) = self.position(&ancestor).cloned() else {
                        return Ok(self.guards.falsehood());
                    };
                    let exists = facts
                        .initialization
                        .predicate(&mut self.guards, |i| *i != Initialization::Ended)?;
                    present = self.guards.and(present, exists)?;
                    if self.guards.is_false(present)? {
                        return Ok(present);
                    }
                    if let Some(&component) = position.path.get(depth) {
                        let child = self.relevant_child_when(&ancestor, component)?;
                        present = self.guards.and(present, child)?;
                        if self.guards.is_false(present)? {
                            return Ok(present);
                        }
                    }
                }
                Ok(present)
            }
            pub fn position_active_when(
                &mut self,
                position: &OwnershipPosition,
            ) -> Result<GuardId, EvolvingError> {
                let regions = self.structural(position, StructuralField::Region);
                let all = self.guards.truth();
                let mut active = self.guards.falsehood();
                for (under, value) in regions.guarded_values(&mut self.guards, all)? {
                    if let StructuralValue::Region(Some(region)) = value {
                        if let Some(root) = self.stack(region) {
                            let selected =
                                self.stacks.active_when(&mut self.guards, root, position)?;
                            let selected = self.guards.and(under, selected)?;
                            active = self.guards.or(active, selected)?;
                        }
                    }
                }
                Ok(active)
            }

            /// Descendant ownership is checked per field. Independent G/H masks never
            /// create four complete object trees, even when both fields are queried.
            pub fn position_available_when(
                &mut self,
                position: &OwnershipPosition,
                ids: &impl crate::ownership::identities::PositionIdentities,
            ) -> Result<GuardId, EvolvingError> {
                self.position_condition_when(position, ids, true)
            }
            /// Masking follows selected tops/children independently of initialization.
            /// Uninitialized storage is not a second active owner or a masked region.
            pub fn position_unmasked_when(
                &mut self,
                position: &OwnershipPosition,
                ids: &impl crate::ownership::identities::PositionIdentities,
            ) -> Result<GuardId, EvolvingError> {
                self.position_condition_when(position, ids, false)
            }
            fn position_condition_when(
                &mut self,
                position: &OwnershipPosition,
                ids: &impl crate::ownership::identities::PositionIdentities,
                require_initialized: bool,
            ) -> Result<GuardId, EvolvingError> {
                fn visit(
                    state: &mut $state,
                    p: &OwnershipPosition,
                    memo: &mut HashMap<OwnershipPosition, GuardId>,
                    ids: &impl crate::ownership::identities::PositionIdentities,
                    require_initialized: bool,
                ) -> Result<GuardId, EvolvingError> {
                    if let Some(&known) = memo.get(p) {
                        return Ok(known);
                    }
                    let Some(facts) = state.position(p).cloned() else {
                        return Ok(state.guards.falsehood());
                    };
                    let mut available = state.position_active_when(p)?;
                    if require_initialized {
                        let initialized =
                            facts.initialization.predicate(&mut state.guards, |value| {
                                *value == Initialization::Initialized
                            })?;
                        let phase = state.guards.not(facts.initializing)?;
                        available = state.guards.and(available, initialized)?;
                        available = state.guards.and(available, phase)?;
                    }
                    for component in state.child_fields(p) {
                        if crate::ownership::regions::component_is_empty(ids, component) {
                            continue;
                        }
                        let mut present =
                            state.structural_flag(p, StructuralField::Child(component))?;
                        if let Component::Alternative(tag, _) = component {
                            let possible =
                                state.structural_flag(p, StructuralField::Alternative(tag))?;
                            present = state.guards.and(present, possible)?;
                        }
                        let mut child = p.clone();
                        child.path.push(component);
                        let child_available = visit(state, &child, memo, ids, require_initialized)?;
                        let absent = state.guards.not(present)?;
                        let permitted = state.guards.or(absent, child_available)?;
                        available = state.guards.and(available, permitted)?;
                    }
                    // A carrier cannot be moved/finalized while a contained
                    // resource has a live descendant acquisition. Membership
                    // guards use the same domain as the selected stack tops;
                    // absence on another branch imposes no requirement there.
                    for membership in state.resource_memberships(p) {
                        let all = state.guards.truth();
                        for (under, member) in membership.guarded_values(&mut state.guards, all)? {
                            let Some(member) = member else { continue; };
                            let member_available = visit(state, member, memo, ids, require_initialized)?;
                            let absent = state.guards.not(under)?;
                            let permitted = state.guards.or(absent, member_available)?;
                            available = state.guards.and(available, permitted)?;
                        }
                    }
                    memo.insert(p.clone(), available);
                    Ok(available)
                }
                visit(
                    self,
                    position,
                    &mut HashMap::new(),
                    ids,
                    require_initialized,
                )
            }
            pub fn position_read_when(
                &mut self,
                position: &OwnershipPosition,
                ids: &impl crate::ownership::identities::PositionIdentities,
                types: &impl IntrinsicRead,
            ) -> Result<GuardId, EvolvingError> {
                let mut read = self.guards.falsehood();
                for depth in 0..=position.path.len() {
                    let mut ancestor = position.clone();
                    ancestor.path.truncate(depth);
                    let Some(facts) = self.position(&ancestor).cloned() else {
                        continue;
                    };
                    read = self.guards.or(read, facts.read)?;
                    let storage = self.structural(&ancestor, StructuralField::Storage);
                    let intrinsic = storage.predicate(&mut self.guards, |value| match value {
                        StructuralValue::Storage(Some(address)) => {
                            ids.address(*address).is_some_and(|a| types.is_read(a.ty))
                        }
                        _ => false,
                    })?;
                    let complete = self.guards.not(facts.initializing)?;
                    let intrinsic = self.guards.and(intrinsic, complete)?;
                    read = self.guards.or(read, intrinsic)?;
                }
                Ok(read)
            }
        }
    };
}
pub(super) use position_queries;
