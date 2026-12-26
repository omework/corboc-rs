//! Resolved resources for proof consumers. These are operation operands and
//! witnesses, not checkpoints from which ownership can be reconstructed.
#[cfg(test)]
use super::metadata::metadata_values;
use super::*;
#[cfg(test)]
use crate::types::{Type, TypeTable};

/// Saved once at a body/call entry. Original input identities do not change
/// when a holder is moved or a component is reparented.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntryResources {
    pub roots: Vec<AddressId>,
    pub shadows: Vec<OwnershipPosition>,
    pub origins: std::collections::BTreeMap<AddressId, InputRegion>,
    pub structural_inputs: std::collections::BTreeSet<AddressId>,
    /// Immutable input value predicates at body entry, in the saved proof's
    /// guard domain. Later writes cannot change this contract interpretation.
    pub initial_booleans: std::collections::BTreeMap<InputRegion, GuardId>,
    /// Entry value/tag snapshots are independent of later mutations. Presence
    /// is retained per input component, including mutually exclusive payloads.
    pub initial_alternatives: std::collections::BTreeMap<(InputRegion, crate::symbol::SymbolId), GuardId>,
    pub input_presence: std::collections::BTreeMap<InputRegion, GuardId>,
    pub metadata: Vec<MetadataValue>,
    /// Formal definitive/temporary disposition fields of stored inputs.
    pub input_modes: std::collections::BTreeMap<InputRegion, GuardId>,
}
impl EntryResources {
    /// Resolve a stored projection to its saved formal origin. This reads the
    /// entry's identities and projection ancestry, never current name lookup.
    pub fn input_origin(
        &self,
        ids: &OwnershipIdentities,
        address: AddressId,
    ) -> Option<InputRegion> {
        let mut origin = self.physical_input_origin(ids, address)?;
        // A target projection is an implementation path. The source contract
        // protects the entire carrier, including its other methods.
        if let Some(index) = origin.path.iter().position(|c| *c == Component::Target) {
            origin.path.truncate(index.saturating_sub(1));
        }
        Some(origin)
    }
    pub(super) fn physical_input_origin(
        &self,
        ids: &OwnershipIdentities,
        mut address: AddressId,
    ) -> Option<InputRegion> {
        let mut suffix = vec![];
        loop {
            if let Some(origin) = self.origins.get(&address) {
                let mut origin = origin.clone();
                suffix.reverse();
                origin.path.extend(suffix);
                return Some(origin);
            }
            let (parent, component) = ids.address(address)?.parent?;
            suffix.push(component);
            address = parent;
        }
    }

    pub fn input_position_origin(
        &self,
        ids: &OwnershipIdentities,
        position: &OwnershipPosition,
    ) -> Option<InputRegion> {
        if let Some(mut input) = self.input_origin(ids, position.address) {
            input.path.extend(position.path.iter().copied());
            return Some(input);
        }
        self.shadows
            .iter()
            .enumerate()
            .find_map(|(parameter, shadow)| {
                (shadow.owner == position.owner
                    && shadow.scope == position.scope
                    && position.path.starts_with(&shadow.path))
                .then(|| InputRegion {
                    parameter,
                    path: position.path[shadow.path.len()..].to_vec(),
                })
            })
    }

    #[cfg(test)]
    pub(super) fn resolve(state: &FlowState) -> Self {
        fn walk(tree: &OwnershipTree, source: InputRegion, out: &mut EntryResources) {
            out.origins.insert(tree.address(), source.clone());
            if !tree.children().is_empty() {
                out.structural_inputs.insert(tree.address());
            }
            for (&component, child) in tree.children() {
                let mut nested = source.clone();
                nested.path.push(component);
                walk(child, nested, out);
            }
        }
        let mut result = Self {
            roots: state.inputs.to_vec(),
            ..Self::default()
        };
        for (parameter, &address) in state.inputs.iter().enumerate() {
            let tree = state
                .path
                .scopes()
                .iter()
                .find_map(|frame| frame.ownership().owners().get(&address))
                .and_then(|stack| stack.entries().first())
                .map(Owner::tree);
            if let Some(tree) = tree {
                walk(
                    tree,
                    InputRegion {
                        parameter,
                        path: vec![],
                    },
                    &mut result,
                );
            }
        }
        result.metadata = metadata_values(&state.facts);
        result
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(test)]
pub struct AssignmentResource {
    pub receipt: Place,
    /// None preserves an unsupported executable-place boundary. Checked
    /// ownership may succeed without a callable slot for that predecessor.
    pub predecessor: Option<Place>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg(test)]
pub struct StepResources {
    pub storage: Option<StorageTransition>,
    pub callbacks: Option<CallbackPlan>,
    pub assignment: Option<AssignmentResource>,
    pub native_access: Vec<(Place, Result<bool, String>)>,
    pub view: Option<ViewResource>,
    pub invocation: Option<InvocationResource>,
    pub insertion: Option<Result<InsertionResource, String>>,
    pub created_paths: std::collections::BTreeMap<AddressId, Vec<Component>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(test)]
pub struct InvocationResource {
    pub activation: ActivationId,
    pub opened_descriptor: Option<AddressId>,
    pub inputs: Vec<Option<AddressId>>,
    pub output: Option<AddressId>,
    pub output_nodes: Vec<AddressId>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InsertionResource {
    pub sequence: AddressId,
    pub source: AddressId,
    pub item: AddressId,
    pub component: Component,
    pub copy: bool,
}

#[cfg(test)]
fn tree_at<'a>(state: &'a CurrentOwnership, place: &Place) -> Option<&'a OwnershipTree> {
    let region = state.region(place).ok()?;
    state
        .path
        .lookup(region.label)?
        .owners?
        .stack
        .entries()
        .iter()
        .find(|o| o.label() == region.label)?
        .tree()
        .at(&region.path)
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(test)]
pub struct ViewResource {
    pub target: SlotId,
    pub descriptors: Result<std::collections::BTreeMap<Vec<Component>, AddressId>, String>,
}

/// Inputs frozen before a transition. Only operation operands and a saved
/// evidence point survive; there is no predecessor ownership environment.
#[derive(Clone, Debug)]
#[cfg(test)]
pub(super) struct PreparedStep {
    resources: StepResources,
    before: StoragePointId,
    activated: Option<AddressId>,
    insertion: Option<Result<(AddressId, AddressId), String>>,
}
#[cfg(test)]
impl PreparedStep {
    pub fn new(
        state: &CurrentOwnership,
        operation: Option<&ProofOperation>,
        ids: &OwnershipIdentities,
        types: &TypeTable,
        stream: &super::proof_stream::ProofStream,
    ) -> Self {
        let before = stream.0.borrow_mut().observe(state, ids, types);
        let mut result = StepResources::default();
        if let Some(ProofOperation::Call {
            node,
            instruction:
                FlowInstruction::Invoke {
                    arguments,
                    descriptor,
                    ..
                },
        }) = operation
        {
            let mut inputs = arguments
                .iter()
                .map(|p| tree_at(state, p).map(OwnershipTree::address))
                .collect::<Vec<_>>();
            if let Some(descriptor) = descriptor {
                inputs.push(tree_at(state, descriptor).map(OwnershipTree::address));
            }
            let opened_descriptor = state
                .open_captures
                .get(node)
                .and_then(|p| state.bindings.get(&p.slot))
                .and_then(|label| state.path.lookup(*label))
                .map(|view| view.address);
            result.invocation = Some(InvocationResource {
                activation: state.path.next_activation_id(),
                opened_descriptor,
                inputs,
                output: None,
                output_nodes: vec![],
            });
        }
        let insertion = if let Some(ProofOperation::Instruction(LocatedInstruction {
            instruction: FlowInstruction::AppendSequence { sequence, item, .. },
            ..
        })) = operation
        {
            Some((|| {
                let sequence =
                    tree_at(state, sequence).ok_or("append has no saved sequence position")?;
                let source = tree_at(state, item).ok_or("append has no saved item position")?;
                Ok((sequence.address(), source.address()))
            })())
        } else {
            None
        };
        if let Some(ProofOperation::Instruction(LocatedInstruction {
            instruction: FlowInstruction::OpaqueEffect { operands },
            ..
        })) = operation
        {
            for source in operands {
                let access = (|| match state.operand(source).map_err(|e| e.to_string())? {
                    Operand::Constant(_) => Ok(true),
                    Operand::Owned(region) => {
                        let owner = state
                            .path
                            .lookup(region.label)
                            .and_then(|v| v.owners)
                            .and_then(|v| v.stack.active())
                            .ok_or("missing native operand owner")?;
                        let mut read = false;
                        for depth in 0..=region.path.len() {
                            let tree = owner
                                .tree()
                                .at(&region.path[..depth])
                                .ok_or("missing native operand path")?;
                            let ty = ids
                                .address(tree.address())
                                .ok_or("missing native operand identity")?
                                .ty;
                            read |= tree.is_read() || types.is_read(ty);
                        }
                        Ok(read)
                    }
                })();
                result.native_access.push((source.clone(), access));
            }
        }
        if let Some(ProofOperation::Instruction(LocatedInstruction {
            instruction:
                FlowInstruction::Assign {
                    target,
                    acquired: true,
                    ..
                },
            ..
        })) = operation
        {
            let predecessor = (|| {
                let region = state.region(target).ok()?;
                let owner = state
                    .path
                    .lookup(region.label)?
                    .owners?
                    .stack
                    .entries()
                    .iter()
                    .find(|o| o.label() == region.label)?;
                let Possession::Temporary(origin) = owner.tree().at(&region.path)?.possession()
                else {
                    return None;
                };
                source_place(state, &origin.position)
            })();
            result.assignment = Some(AssignmentResource {
                receipt: target.clone(),
                predecessor,
            });
        }

        let activated = if let Some(ProofOperation::Instruction(LocatedInstruction {
            instruction: FlowInstruction::OpenCapture { source, .. },
            ..
        })) = operation
        {
            tree_at(state, source).map(OwnershipTree::address)
        } else {
            None
        };
        Self {
            resources: result,
            before,
            activated,
            insertion,
        }
    }
    #[cfg(test)]
    fn complete(
        &self,
        after: &CurrentOwnership,
        operation: Option<&ProofOperation>,
        types: &TypeTable,
        actions: &[(crate::ast::NodeId, Action)],
    ) -> StepResources {
        let mut result = self.resources.clone();
        if let Some(ProofOperation::Call {
            instruction: FlowInstruction::Invoke { output, .. },
            ..
        }) = operation
        {
            let tree = after
                .bindings
                .get(output)
                .and_then(|label| after.path.lookup(*label))
                .and_then(|v| v.owners)
                .and_then(|v| v.stack.active())
                .map(Owner::tree);
            if let Some(invocation) = &mut result.invocation {
                invocation.output = tree.map(OwnershipTree::address);
                invocation.output_nodes = tree
                    .map(|t| t.nodes().map(OwnershipTree::address).collect())
                    .unwrap_or_default();
            }
        }
        if let Some(ProofOperation::Instruction(LocatedInstruction {
            instruction:
                FlowInstruction::AppendSequence {
                    sequence: sequence_place,
                    ..
                },
            ..
        })) = operation
        {
            result.insertion = Some((|| {
                let (sequence, source) = self
                    .insertion
                    .as_ref()
                    .ok_or("missing append input evidence")?
                    .clone()?;
                let after = tree_at(after, sequence_place)
                    .filter(|t| t.address() == sequence)
                    .ok_or("append lost its sequence identity")?;
                let inserted = after
                    .sequence_contents()
                    .and_then(|c| c.inserted().last())
                    .ok_or("append has no saved stored-item witness")?;
                let item = after
                    .children()
                    .get(&inserted.component)
                    .ok_or("append has no stored child")?;
                let copy = actions.iter().any(|(_, a)| {
                    a.kind == ActionKind::Copy
                        && a.region == item.address()
                        && a.related.as_ref().is_some_and(|p| p.address == source)
                });
                Ok(InsertionResource {
                    sequence,
                    source,
                    item: item.address(),
                    component: inserted.component,
                    copy,
                })
            })());
        }
        if let Some(slot) = operation.and_then(ProofOperation::construction_slot) {
            if let Some(tree) = tree_at(after, &Place::whole(slot)) {
                let wanted = actions
                    .iter()
                    .filter(|(_, a)| {
                        matches!(
                            a.kind,
                            ActionKind::Reserve
                                | ActionKind::Create
                                | ActionKind::InitializeSequence
                                | ActionKind::CreateInterval
                                | ActionKind::Copy
                                | ActionKind::Materialize
                        )
                    })
                    .map(|(_, a)| a.region)
                    .collect::<std::collections::BTreeSet<_>>();
                fn walk(
                    tree: &OwnershipTree,
                    path: &mut Vec<Component>,
                    wanted: &std::collections::BTreeSet<AddressId>,
                    out: &mut std::collections::BTreeMap<AddressId, Vec<Component>>,
                ) {
                    if wanted.contains(&tree.address()) {
                        out.entry(tree.address()).or_insert_with(|| path.clone());
                    }
                    for (&c, child) in tree.children() {
                        path.push(c);
                        walk(child, path, wanted, out);
                        path.pop();
                    }
                }
                walk(tree, &mut vec![], &wanted, &mut result.created_paths);
            }
        }
        if let Some(ProofOperation::Instruction(LocatedInstruction {
            instruction:
                FlowInstruction::Bind {
                    slot,
                    value: ValueInit::View { shape, .. },
                    ..
                }
                | FlowInstruction::Rebind {
                    slot,
                    value: ValueInit::View { shape, .. },
                    ..
                },
            ..
        })) = operation
        {
            fn walk(
                tree: &OwnershipTree,
                shape: &ValueShape,
                path: &mut Vec<Component>,
                types: &TypeTable,
                out: &mut std::collections::BTreeMap<Vec<Component>, AddressId>,
            ) -> Result<(), String> {
                out.insert(path.clone(), tree.address());
                for (component, child) in &shape.children {
                    if matches!(types.get(child.ty), Some(Type::Partial { .. })) {
                        path.push(*component);
                        walk(
                            tree.children()
                                .get(component)
                                .ok_or("missing partial child proof")?,
                            child,
                            path,
                            types,
                            out,
                        )?;
                        path.pop();
                    }
                }
                Ok(())
            }
            let descriptors = (|| {
                let region = after
                    .region(&Place::whole(*slot))
                    .map_err(|e| e.to_string())?;
                let tree = after
                    .path
                    .lookup(region.label)
                    .and_then(|v| v.owners)
                    .and_then(|v| v.stack.active())
                    .ok_or("missing partial owner")?
                    .tree();
                let mut out = Default::default();
                walk(tree, shape, &mut vec![], types, &mut out)?;
                Ok(out)
            })();
            result.view = Some(ViewResource {
                target: *slot,
                descriptors,
            });
        }
        result
    }
}

#[cfg(test)]
pub(super) fn source_place(
    state: &CurrentOwnership,
    position: &OwnershipPosition,
) -> Option<Place> {
    state.bindings.iter().find_map(|(&slot, &label)| {
        state
            .path
            .lookup(label)?
            .owners?
            .stack
            .entries()
            .iter()
            .find(|owner| {
                owner.id() == position.owner
                    && owner.label() == label
                    && owner.scope() == position.scope
                    && owner.tree().address() == position.address
            })?;
        Some(Place {
            slot,
            path: position
                .path
                .iter()
                .copied()
                .map(Projection::Static)
                .collect(),
        })
    })
}

#[cfg(test)]
impl FlowStep {
    #[cfg(test)]
    pub(super) fn complete_resources(
        mut self,
        prepared: &PreparedStep,
        after_state: &CurrentOwnership,
        ids: &OwnershipIdentities,
        types: &TypeTable,
        stream: &super::proof_stream::ProofStream,
        effects: Option<&EffectTable>,
    ) -> Self {
        self.resources =
            prepared.complete(after_state, self.operation.as_ref(), types, &self.actions);
        let mut stream = stream.0.borrow_mut();
        let after = stream.observe(after_state, ids, types);
        stream.storage.record_inventory(after_state);
        self.resources.storage = Some(StorageTransition {
            before: prepared.before,
            after,
        });
        let entry = stream.entry.clone().unwrap_or_default();
        let empty = EffectTable::default();
        let actions: Vec<_> = self.actions.iter().map(|(_, a)| a).collect();
        self.resources.callbacks = Some(super::callback_resources::collect(
            &stream,
            prepared.before,
            prepared.activated,
            &actions,
            &entry,
            ids,
            effects.unwrap_or(&empty),
            types,
        ));
        self
    }
}

impl ProofOperation {
    pub fn construction_slot(&self) -> Option<SlotId> {
        if let Self::Instruction(op) = self { op.instruction.construction_slot() } else { None }
    }
}
impl FlowInstruction {
    pub(crate) fn construction_slot(&self) -> Option<SlotId> {
        match self {
                FlowInstruction::Bind { slot, .. }
                | FlowInstruction::Rebind { slot, .. }
                | FlowInstruction::Reserve { slot, .. } => Some(*slot),
                FlowInstruction::Compute { output, .. }
                | FlowInstruction::Capture { output, .. }
                | FlowInstruction::ByteRange { output, .. } => Some(*output),
            _ => None,
        }
    }
}
