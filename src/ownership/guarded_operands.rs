//! Operation-local operands for proof consumers. Pairing the two fields of one
//! operation preserves their guards; unrelated fields are never multiplied.
use super::*;
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RestitutionWitness {
    pub holder: OwnershipPosition,
    pub storage: AddressId,
    pub target: RestitutionTarget,
}

#[derive(Clone, Debug)]
pub struct RegionalAction<'a> {
    pub point: StoragePointId,
    pub when: ResourceCondition,
    pub kind: ActionKind,
    pub ty: crate::types::TypeId,
    pub position: &'a OwnershipPosition,
    pub region: AddressId,
    pub guards: &'a [(GuardId, Vec<(OwnershipPosition, crate::symbol::SymbolId)>)],
}
impl GuardedBodyProof {
    pub fn actions<'a>(
        &'a self,
        step: &'a GuardedProofStep,
    ) -> impl Iterator<Item = &'a SavedOwnershipAction> {
        step.actions.iter().map(|&i| match &self.events[i].witness {
            GuardedWitness::Action(action) => action,
            _ => unreachable!("action index must name an action witness"),
        })
    }
    pub fn regional_actions<'a>(
        &'a self,
        step: &'a GuardedProofStep,
    ) -> Vec<(crate::ast::NodeId, RegionalAction<'a>)> {
        let mut result = vec![];
        for &index in &step.actions {
            let event = &self.events[index];
            let GuardedWitness::Action(action) = &event.witness else {
                unreachable!("action witness index");
            };
            let context = self
                .resources
                .point_condition(event.point, action.when)
                .expect("sealed proof point");
            for (p, position) in &action.position {
                let Some(context) = context
                    .and(&self.resources.guards, *p)
                    .expect("sealed proof guard")
                else {
                    continue;
                };
                for &(r, region) in &action.region {
                    if let Some(when) = context
                        .and(&self.resources.guards, r)
                        .expect("sealed proof guard")
                    {
                        result.push((
                            step.node,
                            RegionalAction {
                                point: event.point,
                                when,
                                kind: action.kind,
                                ty: action.ty,
                                position,
                                region,
                                guards: &action.guards,
                            },
                        ));
                    }
                }
            }
        }
        result
    }
}

#[derive(Clone, Debug)]
pub struct GuardedInvocationResource {
    pub activation: ActivationId,
    pub inputs: Vec<Vec<SavedResourceValue<AddressId>>>,
    pub outputs: Vec<SavedResourceValue<AddressId>>,
    pub output_nodes: Vec<SavedResourceValue<AddressId>>,
    pub opened_descriptors: Vec<(GuardId, AddressId)>,
}
#[derive(Clone, Debug)]
pub struct GuardedViewResource {
    pub target: SlotId,
    pub descriptors: Result<
        std::collections::BTreeMap<Vec<Component>, Vec<SavedResourceValue<AddressId>>>,
        String,
    >,
}
impl GuardedProofStep {
    #[cfg(test)]
    pub(crate) fn save_operands(
        &mut self,
        resources: &EvolvingResourceProof,
        calls: &[GuardedCallResource],
        descriptors: &[DescriptorLifetime],
        events: &[GuardedProofEvent],
        ids: &OwnershipIdentities,
        types: &crate::types::TypeTable,
    ) {
        let namespace = resources.points[self.before.ordinal()].namespace;
        self.bind_view(resources, types);
        let read = |source: &Place, at, when| {
            resources
                .storage_at(namespace, source, at, when)
                .map_err(|e| format!("invalid saved operand: {e:?}"))
        };
        if let Some(slot) = self
            .operation
            .as_ref()
            .and_then(ProofOperation::construction_slot)
        {
            self.created_paths = (|| {
                let born = self
                    .actions
                    .iter()
                    .filter_map(|&i| match &events[i].witness {
                        GuardedWitness::Action(action)
                            if matches!(
                                action.kind,
                                ActionKind::Reserve
                                    | ActionKind::Create
                                    | ActionKind::InitializeSequence
                                    | ActionKind::CreateInterval
                                    | ActionKind::Copy
                                    | ActionKind::Materialize
                            ) =>
                        {
                            Some(action.region.iter().map(|(_, address)| *address))
                        }
                        _ => None,
                    })
                    .flatten()
                    .collect::<std::collections::BTreeSet<_>>();
                let mut paths = std::collections::BTreeMap::new();
                for &(when, point) in &self.endings {
                    for value in resources
                        .descendants_at(namespace, &Place::whole(slot), point, when)
                        .map_err(|e| format!("invalid construction path: {e:?}"))?
                    {
                        let (path, _, address) = value.value;
                        if born.contains(&address) {
                            if let Some(previous) = paths.insert(address, path.clone()) {
                                if previous != path {
                                    return Err(
                                        "construction identity has conditional component paths"
                                            .into(),
                                    );
                                }
                            }
                        }
                    }
                }
                Ok(paths)
            })();
        }
        if let Some(ProofOperation::Call {
            instruction:
                FlowInstruction::Invoke {
                    arguments,
                    descriptor,
                    output,
                    callee,
                    ..
                },
            ..
        }) = &self.operation
        {
            self.invocation = Some((|| {
                let matching: Vec<_> = calls
                    .iter()
                    .filter(|c| {
                        c.source.body == self.source.body
                            && c.source.block == self.block
                            && c.source.instruction == self.instruction
                            && c.source.calls == self.calls
                            && c.key == *callee
                            && c.source.activation == self.activation
                    })
                    .collect();
                let [call] = matching.as_slice() else {
                    return Err("missing unique invocation entry".into());
                };
                let inputs = arguments
                    .iter()
                    .chain(descriptor.iter())
                    .map(|p| read(p, self.before, self.when))
                    .collect::<Result<Vec<_>, _>>()?;
                let mut outputs = vec![];
                let mut output_nodes = vec![];
                for &(when, point) in &self.endings {
                    outputs.extend(read(&Place::whole(*output), point, when)?);
                    output_nodes.extend(
                        resources
                            .descendants_at(namespace, &Place::whole(*output), point, when)
                            .map_err(|e| format!("invalid saved output components: {e:?}"))?
                            .into_iter()
                            .map(|value| SavedResourceValue {
                                condition: value.condition,
                                value: value.value.2,
                            }),
                    );
                }
                let opened_descriptors = descriptors
                    .iter()
                    .filter(|d| {
                        d.namespace == namespace
                            && d.source.node == self.node
                            && d.source.body == self.source.body
                            && d.source.calls == self.calls
                            && d.opened.ordinal() <= self.before.ordinal()
                    })
                    .flat_map(|d| d.storage.iter().copied())
                    .collect();
                Ok(GuardedInvocationResource {
                    activation: call.activation,
                    inputs,
                    outputs,
                    output_nodes,
                    opened_descriptors,
                })
            })());
        }
        if let Some(ProofOperation::Instruction(LocatedInstruction {
            instruction:
                FlowInstruction::AppendSequence {
                    sequence,
                    item,
                    selection,
                    ..
                },
            ..
        })) = &self.operation
        {
            self.insertions = Some((|| {
                let sources = read(item, self.before, self.when)?;
                let mut inserted = vec![];
                for &(when, point) in &self.endings {
                    for parent in read(sequence, point, when)? {
                        for child in resources
                            .descendants_at(namespace, sequence, point, when)
                            .map_err(|e| format!("invalid saved insertion: {e:?}"))?
                        {
                            if child.value.0.len() != 1 {
                                continue;
                            }
                            let component = child.value.0[0];
                            // A known initialized length produces Index(n), not
                            // a dynamic selection component. Its insertion identity
                            // is saved independently by the primitive transition.
                            let mut receiver = child.value.1.clone();
                            receiver.path.pop();
                            let membership = resources
                                .insertions
                                .keys()
                                .filter(|(p, id)| {
                                    *p == receiver && ids.selection_origin(*id) == Some(*selection)
                                })
                                .flat_map(|key| {
                                    resources
                                        .insertions
                                        .at(&resources.guards, key, point, when)
                                        .expect("sealed insertion domain")
                                })
                                .filter(|(_, c)| **c == component)
                                .map(|(guard, _)| guard)
                                .collect::<Vec<_>>();
                            if membership.is_empty() {
                                continue;
                            }
                            if !self.actions.iter().any(|&i| matches!(&events[i].witness, GuardedWitness::Action(a) if a.position.iter().any(|(_, p)| p.path.last() == Some(&component)))) { continue; }
                            for source in &sources {
                                let mut joint = parent.condition.clone();
                                let mut possible = true;
                                for &term in child
                                    .condition
                                    .terms()
                                    .iter()
                                    .chain(source.condition.terms())
                                {
                                    match joint.and(&resources.guards, term).map_err(|e| {
                                        format!("invalid insertion condition: {e:?}")
                                    })? {
                                        Some(next) => joint = next,
                                        None => {
                                            possible = false;
                                            break;
                                        }
                                    }
                                }
                                if !possible
                                    || !resources
                                        .guards
                                        .all_imply_any(joint.terms(), &membership)
                                        .map_err(|e| {
                                        format!("invalid insertion membership: {e:?}")
                                    })?
                                {
                                    continue;
                                }
                                let copied = self.actions.iter().any(|&i| matches!(&events[i].witness, GuardedWitness::Action(a) if a.kind == ActionKind::Copy && a.region.iter().any(|(_, a)| *a == child.value.2) && a.copied_from.iter().any(|(_, a)| *a == source.value)));
                                let value = super::resources::InsertionResource {
                                    sequence: parent.value,
                                    source: source.value,
                                    item: child.value.2,
                                    component,
                                    copy: copied,
                                };
                                let saved = SavedResourceValue {
                                    condition: joint,
                                    value,
                                };
                                if !inserted.contains(&saved) {
                                    inserted.push(saved);
                                }
                            }
                        }
                    }
                }
                if inserted.is_empty() {
                    return Err("append has no saved inserted item".into());
                }
                Ok(inserted)
            })());
        }
    }
    pub(crate) fn bind_view(&mut self, resources:&BindingState<'_>,types:&crate::types::TypeTable) {
        let namespace=resources.points[self.before.ordinal()].namespace;
        if let Some(ProofOperation::Instruction(LocatedInstruction {
            instruction:
                FlowInstruction::Bind {
                    slot,
                    value: ValueInit::View { .. },
                    ..
                }
                | FlowInstruction::Rebind {
                    slot,
                    value: ValueInit::View { .. },
                    ..
                },
            ..
        })) = &self.operation
        {
            let descriptors = (|| {
                let mut descriptors = std::collections::BTreeMap::<_, Vec<_>>::new();
                for &(when, point) in &self.endings {
                    for value in resources
                        .descendants_at(namespace, &Place::whole(*slot), point, when)
                        .map_err(|e| format!("invalid saved view operand: {e:?}"))?
                    {
                        if matches!(
                            types.get(resources.types[&value.value.1]),
                            Some(crate::types::Type::Partial { .. })
                        ) {
                            descriptors.entry(value.value.0).or_default().push(
                                SavedResourceValue {
                                    condition: value.condition,
                                    value: value.value.2,
                                },
                            );
                        }
                    }
                }
                if descriptors.is_empty() {
                    return Err("partial construction has no saved descriptor".into());
                }
                Ok(descriptors)
            })();
            self.view = Some(GuardedViewResource {
                target: *slot,
                descriptors,
            });
        }

    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedRestitution {
    pub holder: OwnershipPosition,
    pub storage: AddressId,
    pub predecessor: SavedPredecessor,
}
impl GuardedBodyProof {
    pub fn all_regional_actions(
        &self,
    ) -> impl Iterator<Item = (crate::ast::NodeId, RegionalAction<'_>)> {
        self.steps
            .iter()
            .flat_map(|step| self.regional_actions(step))
    }
    pub fn restitution_facts_at(
        &self,
        point: StoragePointId,
    ) -> Result<Vec<SavedResourceValue<SavedRestitution>>, GuardedResourceError> {
        let r = &self.resources;
        let when = r.guards.truth();
        let context = r.point_condition(point, when)?;
        let mut result = vec![];
        for position in r.predecessor.keys() {
            for (under, predecessor) in r.predecessor.at(&r.guards, position, point, when)? {
                if *predecessor == SavedPredecessor::Definitive {
                    continue;
                }
                let Some(condition) = context.and(&r.guards, under)? else {
                    continue;
                };
                for (stored, &address) in r.storage.at(&r.guards, position, point, when)? {
                    if let Some(condition) = condition.and(&r.guards, stored)? {
                        result.push(SavedResourceValue {
                            condition,
                            value: SavedRestitution {
                                holder: position.clone(),
                                storage: address,
                                predecessor: predecessor.clone(),
                            },
                        });
                    }
                }
            }
        }
        Ok(result)
    }
    /// May-relations with concrete owner endpoints. Input-parametric endpoints
    /// remain in restitution_facts_at; callers needing guards use that method.
    pub fn owner_restitutions_at(&self, point: StoragePointId) -> Vec<RestitutionWitness> {
        self.restitution_facts_at(point)
            .expect("foreign storage proof point")
            .into_iter()
            .filter_map(|fact| match fact.value.predecessor {
                SavedPredecessor::Owner(position) => Some(RestitutionWitness {
                    holder: fact.value.holder,
                    storage: fact.value.storage,
                    target: RestitutionTarget { position },
                }),
                _ => None,
            })
            .collect()
    }
}
