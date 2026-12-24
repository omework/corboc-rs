//! Resolve physical operands in the state of the current flow visit. The
//! static instruction names slots. Actual identities come from the binding
//! edits at its entry and each outgoing edge.
use super::*;
use crate::ownership::{
    BindingState, CallableEffects, DescriptorLifetime, GuardedInvocationResource,
    InsertionResource, LocatedInstruction, OwnershipIdentities, Place, SavedResourceValue,
    execution::LoopEdge,
};

/// Only immutable flow and already traversed callees are visible here.
/// Executable cleanup operands are prepared later in backend lowering.
pub(super) struct Planning {
    pub source: Arc<ExecutionFlow>,
    pub bodies: HashMap<BodyKey, PlannedFlow>,
}
impl Planning {
    pub fn new(source: Arc<ExecutionFlow>) -> Self {
        Self {
            source,
            bodies: HashMap::new(),
        }
    }
    pub fn effects(&self) -> &FlowCode {
        &self.source.code
    }
    pub fn identities(&self) -> &OwnershipIdentities {
        &self.source.identities
    }
    pub fn shapes(&self) -> &crate::ownership::ShapeTable {
        &self.source.shapes
    }
    pub fn body(&self, key: &BodyKey) -> Option<&PlannedFlow> {
        self.bodies.get(key)
    }
    pub fn publish(&mut self, body: PlannedFlow) {
        self.bodies.insert(body.effects.key.clone(), body);
    }
    #[cfg(test)]
    pub fn bodies(&self) -> impl Iterator<Item = &PlannedFlow> {
        self.bodies.values()
    }
}
#[derive(Clone)]
pub(super) struct PlannedFlow {
    pub effects: Arc<CallableEffects>,
    pub state: Arc<BodyState>,
}
#[derive(Clone)]
pub(super) struct BodyState {
    pub bindings: Arc<BindingState<'static>>,
    pub storage: GuardedStorage,
    pub steps: Vec<BoundStep>,
    pub inputs: Vec<AddressId>,
    pub loops: Vec<LoopEdge>,
}
/// One visit can resolve to several guarded bindings. Preserve the guard
/// conjunction for each selection, including dynamically appended items.
#[derive(Clone)]
pub(super) struct BoundStep {
    pub visit: Visit,
    pub operation: Option<LocatedInstruction>,
    pub created_paths: Result<BTreeMap<AddressId, Vec<Component>>, String>,
    pub invocation: Option<Result<GuardedInvocationResource, String>>,
    pub insertions: Option<Result<Vec<SavedResourceValue<InsertionResource>>, String>>,
}
impl std::ops::Deref for BoundStep {
    type Target = Visit;
    fn deref(&self) -> &Visit {
        &self.visit
    }
}
impl BodyState {
    pub fn open(flow: &BodyFlow, info: &Planning) -> Self {
        let bindings = flow.bindings.clone();
        let storage = GuardedStorage::open(bindings.clone(), flow.descriptors.clone());
        let steps = flow
            .updates
            .visits
            .iter()
            .map(|visit| {
                let operation = visit.instruction.and_then(|index| {
                    let code = info.effects().get(&visit.source.body)?;
                    let located = code
                        .graph
                        .blocks
                        .get(visit.block.0)?
                        .instructions
                        .get(index)?;
                    Some(LocatedInstruction {
                        node: visit.node,
                        instruction: located.instruction.clone(),
                    })
                });
                BoundStep {
                    visit: visit.clone(),
                    operation,
                    created_paths: Ok(BTreeMap::new()),
                    invocation: None,
                    insertions: None,
                }
            })
            .collect();
        Self {
            bindings,
            storage,
            steps,
            inputs: flow.inputs.clone(),
            loops: flow.updates.loops.clone(),
        }
    }
}
impl BoundStep {
    pub fn resolve(
        &mut self,
        resources: &BindingState<'_>,
        descriptors: &[DescriptorLifetime],
        ids: &OwnershipIdentities,
        masks: &mut masks::MaskOrigins<'_>,
    ) {
        let namespace = resources.points[self.before.ordinal()].namespace;

        let mut read = |source: &Place, at, when| {
            masks
                .storage_at(namespace, source, at, when)
                .map_err(|e| format!("invalid saved operand: {e:?}"))
        };
        if !self.creations.is_empty()
            && let Some(slot) = self
                .operation
                .as_ref()
                .and_then(|op| op.instruction.construction_slot())
        {
            self.created_paths = (|| {
                let born = self
                    .creations
                    .iter()
                    .map(|edit| edit.region)
                    .collect::<BTreeSet<_>>();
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
        if let Some(LocatedInstruction {
            instruction:
                FlowInstruction::Invoke {
                    arguments,
                    descriptor,
                    output,
                    ..
                },
            ..
        }) = &self.operation
        {
            self.invocation = Some((|| {
                let activation = self.call.ok_or("missing call activation")?;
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
                    activation,
                    inputs,
                    outputs,
                    output_nodes,
                    opened_descriptors,
                })
            })());
        }
        if let Some(LocatedInstruction {
            instruction:
                FlowInstruction::AppendSequence {
                    sequence,
                    item,
                    selection,
                    ..
                },
            ..
        }) = &self.operation
        {
            self.insertions = Some((|| {
                let append = self.append.as_ref().ok_or("missing append mutation")?;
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
                            if !append.components.contains(&component) {
                                continue;
                            }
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
                                let copied = append.copies.contains(&(source.value, child.value.2));
                                let value = InsertionResource {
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
}
