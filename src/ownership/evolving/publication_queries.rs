//! Saved-resource queries for later passes. Conditions retain conjunctions of
//! the relevant fields only; no ownership state or complete worlds are rebuilt.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceCondition {
    terms: Vec<GuardId>,
}
impl ResourceCondition {
    pub fn terms(&self) -> &[GuardId] {
        &self.terms
    }
    pub fn covered_by(
        &self,
        proof: &GuardProof,
        alternatives: &[GuardId],
    ) -> Result<bool, GuardedResourceError> {
        Ok(proof.all_imply_any(&self.terms, alternatives)?)
    }
    pub fn and(
        &self,
        proof: &GuardProof,
        guard: GuardId,
    ) -> Result<Option<Self>, GuardedResourceError> {
        let mut next = self.clone();
        if !next.terms.contains(&guard) {
            next.terms.push(guard);
        }
        Ok(proof.all_compatible(&next.terms)?.then_some(next))
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedResourceValue<T> {
    pub condition: ResourceCondition,
    pub value: T,
}
impl EvolvingResourceView<'_> {
    /// Original saved construction observation and component coordinate. This
    /// reads responsible-stage provenance, never scans actions or a body CFG.
    pub(crate) fn birth_coordinate(
        &self,
        address: AddressId,
    ) -> Option<(&EvolvingFlowPoint, &[Component])> {
        let birth = self.births.get(&address)?;
        let source = &self.points.get(birth.point.ordinal())?.source;
        Some((source, &birth.site.path))
    }
}

impl BindingState<'_> {
    pub fn point_condition(
        &self,
        point: StoragePointId,
        when: GuardId,
    ) -> Result<ResourceCondition, GuardedResourceError> {
        let source = self
            .points
            .get(point.ordinal())
            .filter(|saved| saved.id == point)
            .ok_or(GuardedResourceError::ForeignPoint)?;
        self.guards.is_false(when)?;
        Ok(ResourceCondition {
            terms: vec![source.source.when, when],
        })
    }
    /// Resolve a previously checked flow operand from saved slots and selection
    /// tokens. Availability and storage remain separate saved fields. Missing
    /// operands stay absent; this reader does not invent a position or validate
    /// another ownership operation.
    pub fn place_at(
        &self,
        namespace: ActivationId,
        source: &Place,
        point: StoragePointId,
        when: GuardId,
    ) -> Result<Vec<SavedResourceValue<SavedSlotValue>>, GuardedResourceError> {
        let context = self.point_condition(point, when)?;
        let mut values = vec![];
        for (under, value) in self
            .slots
            .at(&self.guards, &(namespace, source.slot), point, when)?
        {
            if let Some(condition) = context.and(&self.guards, under)? {
                values.push(SavedResourceValue {
                    condition,
                    value: value.clone(),
                });
            }
        }
        for projection in &source.path {
            let components = match projection {
                Projection::Static(component) => vec![(self.guards.truth(), component)],
                Projection::Saved(node) => {
                    self.projections
                        .at(&self.guards, &(namespace, *node), point, when)?
                }
            };
            let mut projected = vec![];
            for value in values {
                let SavedSlotValue::Owned(position) = &value.value else {
                    continue;
                };
                for &(under, component) in &components {
                    let Some(condition) = value.condition.and(&self.guards, under)? else {
                        continue;
                    };
                    if *component == Component::Target {
                        // Resolve only direct memberships at this binding. A
                        // nested target has its own separate projection.
                        for key in self.memberships.keys().filter(|(p, _)| p == position) {
                            for (guard, member) in
                                self.memberships.at(&self.guards, key, point, when)?
                            {
                                if let Some(condition) = condition.and(&self.guards, guard)? {
                                    projected.push(SavedResourceValue {
                                        condition,
                                        value: SavedSlotValue::Owned(member.clone()),
                                    });
                                }
                            }
                        }
                        continue;
                    }
                    for (present, ()) in self.children.at(
                        &self.guards,
                        &(position.clone(), *component),
                        point,
                        when,
                    )? {
                        if let Some(condition) = condition.and(&self.guards, present)? {
                            let mut child = position.clone();
                            child.path.push(*component);
                            projected.push(SavedResourceValue {
                                condition,
                                value: SavedSlotValue::Owned(child),
                            });
                        }
                    }
                }
            }
            values = projected;
        }
        Ok(values)
    }
    /// Return the conditional physical identities of this one evaluated place.
    /// Bounds/read/lifetime consumers query their own columns with the returned
    /// condition, rather than producing storage x bounds x permission products.
    pub fn storage_at(
        &self,
        namespace: ActivationId,
        source: &Place,
        point: StoragePointId,
        when: GuardId,
    ) -> Result<Vec<SavedResourceValue<AddressId>>, GuardedResourceError> {
        self.storage_at_with(namespace, source, point, when, |position| {
            self.storage
                .at(&self.guards, position, point, when)
                .map(|values| values.into_iter().map(|(guard, address)| (guard, *address)))
        })
    }
    pub(crate) fn storage_at_with<I: IntoIterator<Item = (GuardId, AddressId)>>(
        &self,
        namespace: ActivationId,
        source: &Place,
        point: StoragePointId,
        when: GuardId,
        mut resolve: impl FnMut(&OwnershipPosition) -> Result<I, GuardedResourceError>,
    ) -> Result<Vec<SavedResourceValue<AddressId>>, GuardedResourceError> {
        let mut result = vec![];
        for value in self.place_at(namespace, source, point, when)? {
            let SavedSlotValue::Owned(position) = value.value else {
                continue;
            };
            for (under, address) in resolve(&position)? {
                if let Some(condition) = value.condition.and(&self.guards, under)? {
                    result.push(SavedResourceValue {
                        condition,
                        value: address,
                    });
                }
            }
        }
        Ok(result)
    }
}
impl EvolvingResourceView<'_> {
    /// Locate an executable operand for this saved position at the original
    /// operation boundary. The reverse index is immutable name metadata; each
    /// candidate is checked against that point's actual saved slot membership.
    /// A later rebind/end cannot overwrite an earlier callable source.
    pub fn sources_at(
        &self,
        position: &OwnershipPosition,
        point: StoragePointId,
        when: GuardId,
    ) -> Result<Vec<SavedResourceValue<(ActivationId, Place)>>, GuardedResourceError> {
        let context = self.point_condition(point, when)?;
        let mut result = vec![];
        for depth in 0..=position.path.len() {
            let mut root = position.clone();
            root.path.truncate(depth);
            let Some(sources) = self.sources.get(&root) else {
                continue;
            };
            for &(namespace, slot) in sources {
                for (under, value) in
                    self.slots
                        .at(&self.guards, &(namespace, slot), point, when)?
                {
                    if *value != SavedSlotValue::Owned(root.clone()) {
                        continue;
                    }
                    if let Some(condition) = context.and(&self.guards, under)? {
                        let source = Place {
                            slot,
                            path: position.path[depth..]
                                .iter()
                                .copied()
                                .map(Projection::Static)
                                .collect(),
                        };
                        result.push(SavedResourceValue {
                            condition,
                            value: (namespace, source),
                        });
                    }
                }
            }
        }
        Ok(result)
    }
    pub fn read_at(
        &self,
        position: &OwnershipPosition,
        point: StoragePointId,
        condition: &ResourceCondition,
    ) -> Result<bool, GuardedResourceError> {
        let context = self.point_condition(point, self.guards.truth())?;
        let mut terms = condition.terms.clone();
        terms.extend(context.terms);
        let alternatives = self
            .read
            .at(&self.guards, position, point, self.guards.truth())?
            .into_iter()
            .map(|(guard, ())| guard)
            .collect::<Vec<_>>();
        Ok(self.guards.all_imply_any(&terms, &alternatives)?)
    }
}

impl BindingState<'_> {
    /// Typed descendants of one operand at its saved operation boundary. Each
    /// row is a component fact with its own conjunction, never an object case.
    pub fn descendants_at(
        &self,
        namespace: ActivationId,
        source: &Place,
        point: StoragePointId,
        when: GuardId,
    ) -> Result<
        Vec<SavedResourceValue<(Vec<Component>, OwnershipPosition, AddressId)>>,
        GuardedResourceError,
    > {
        let roots = self.place_at(namespace, source, point, when)?;
        let mut result = vec![];
        for root in &roots {
            let SavedSlotValue::Owned(root_position) = &root.value else {
                continue;
            };
            for position in self.descendants.get(root_position).into_iter().flatten() {
                let storage = self.storage.at(&self.guards, position, point, when)?;
                for (stored, &address) in storage {
                    if let Some(condition) = root.condition.and(&self.guards, stored)? {
                        result.push(SavedResourceValue {
                            condition,
                            value: (
                                position.path[root_position.path.len()..].to_vec(),
                                position.clone(),
                                address,
                            ),
                        });
                    }
                }
            }
        }
        Ok(result)
    }
}
