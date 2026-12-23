//! Close saved operand-form and access dependencies without reexecuting a body.
//! These are the existing combined boundary checks, pending their independent
//! Permission pass. They do not form an ownership poststate or replace the
//! ordered local state proof with access sets.
use super::*;
use std::collections::{BTreeSet, VecDeque};
mod guarded;

fn region_binding<'a>(
    binding: &'a ResolvedCallProofBinding,
    input: &InputRegion,
) -> Option<&'a InputRegionBinding> {
    binding
        .input_regions
        .iter()
        .filter(|region| {
            region.input.parameter == input.parameter && input.path.starts_with(&region.input.path)
        })
        .max_by_key(|region| region.input.path.len())
}

pub(super) fn close(
    effects: &mut EffectTable,
    types: &crate::types::TypeTable,
    bodies: &HashMap<BodyKey, BodyOwnership>,
    bindings: &[ResolvedCallProofBinding],
    identities: &OwnershipIdentities,
) -> Result<(), (BodyKey, NodeId, ValidationError)> {
    let guarded = guarded::close(effects, types, bodies, bindings, identities)?;
    for (key, body) in bodies {
        let mut required = BTreeSet::new();
        for step in &body.proof.steps {
            let Some(ProofOperation::Instruction(located)) = &step.operation else {
                continue;
            };
            let source = match &located.instruction {
                FlowInstruction::CheckTemporarySource(source)
                | FlowInstruction::Assign {
                    source,
                    effect: AssignmentEffect::Temporary,
                    ..
                } => source,
                _ => continue,
            };
            let namespace = body.proof.resources.points[step.before.ordinal()].namespace;
            let values = body
                .proof
                .resources
                .storage_at(namespace, source, step.before, step.when)
                .map_err(|error| {
                    (
                        key.clone(),
                        step.node,
                        lowering::gap(&format!("invalid temporary-source requirement: {error:?}")),
                    )
                })?;
            for value in values {
                if let Some(input) = body.proof.entry.input_origin(identities, value.value) {
                    required.insert(input);
                }
            }
        }
        effects.contracts.get_mut(key).unwrap().requires_storage = required;
    }
    // This finite field dependency closure changes no ownership ledger. Each
    // local body was checked exactly once; only changed requirement sets queue
    // their dependants. Preserve every invocation, not only one per BodyKey.
    let mut pending = effects.contracts.keys().cloned().collect::<VecDeque<_>>();
    let mut queued = pending.iter().cloned().collect::<HashSet<_>>();
    let mut changes = 0usize;
    while let Some(callee) = pending.pop_front() {
        queued.remove(&callee);
        let source = effects.contracts[&callee].clone();
        for binding in bindings
            .iter()
            .filter(|binding| binding.call.callee == callee)
        {
            let caller = &bodies[&binding.call.caller];
            let mut reads = BTreeSet::new();
            let mut writes = BTreeSet::new();
            let mut storage = BTreeSet::new();
            for (requirements, target) in [
                (&source.reads, &mut reads),
                (&source.writes, &mut writes),
                (&source.requires_storage, &mut storage),
            ] {
                for input in requirements {
                    let Some(region) = region_binding(binding, input) else {
                        return Err((
                            binding.call.caller.clone(),
                            binding.call.source.node,
                            lowering::gap("missing saved input requirement region"),
                        ));
                    };
                    for actual in &region.actuals {
                        if let BoundValue::Owned { storage, .. } = actual.value {
                            if let Some(mut origin) =
                                caller.proof.entry.input_origin(identities, storage)
                            {
                                origin
                                    .path
                                    .extend_from_slice(&input.path[region.input.path.len()..]);
                                target.insert(origin);
                            }
                        }
                    }
                }
            }
            let contract = effects.contracts.get_mut(&binding.call.caller).unwrap();
            let before = (
                contract.reads.len(),
                contract.writes.len(),
                contract.requires_storage.len(),
            );
            contract.reads.extend(reads);
            contract.writes.extend(writes);
            contract.requires_storage.extend(storage);
            if before
                != (
                    contract.reads.len(),
                    contract.writes.len(),
                    contract.requires_storage.len(),
                )
            {
                changes += 1;
                if changes > 4096 {
                    return Err((
                        binding.call.caller.clone(),
                        binding.call.source.node,
                        lowering::gap(
                            "operand requirement convergence limit exceeded; no proof published",
                        ),
                    ));
                }
                if queued.insert(binding.call.caller.clone()) {
                    pending.push_back(binding.call.caller.clone());
                }
            }
        }
    }
    for binding in bindings {
        let caller = &bodies[&binding.call.caller].proof;
        let contract = &effects.contracts[&binding.call.callee];
        for (input, write, storage) in contract
            .writes
            .iter()
            .map(|input| (input, true, false))
            .chain(
                contract
                    .requires_storage
                    .iter()
                    .map(|input| (input, false, true)),
            )
        {
            // Sets remain type-level summaries. Admissibility uses the exact
            // conditional requirements checked by guarded::close above.
            if write {
                continue;
            }
            let region = region_binding(binding, input).ok_or_else(|| {
                (
                    binding.call.caller.clone(),
                    binding.call.source.node,
                    lowering::gap("missing operand requirement binding"),
                )
            })?;
            for actual in &region.actuals {
                let error = match &actual.value {
                    BoundValue::Constant(value) if write => {
                        Some(ValidationError::ConstantReadOnly(*value))
                    }
                    BoundValue::Constant(value) if storage => {
                        Some(ValidationError::ConstantAssignment(*value))
                    }
                    BoundValue::Owned { position, .. } if write => {
                        let readonly = caller
                            .resources
                            .read
                            .at(
                                &caller.resources.guards,
                                position,
                                binding.call.entry.point,
                                binding.call.source.when,
                            )
                            .map_err(|error| {
                                (
                                    binding.call.caller.clone(),
                                    binding.call.source.node,
                                    lowering::gap(&format!(
                                        "invalid saved boundary restriction: {error:?}"
                                    )),
                                )
                            })?;
                        let mut forbidden = false;
                        for (under, ()) in readonly {
                            forbidden |= actual
                                .condition
                                .and(&caller.resources.guards, under)
                                .map_err(|error| {
                                    (
                                        binding.call.caller.clone(),
                                        binding.call.source.node,
                                        lowering::gap(&format!(
                                            "invalid boundary condition: {error:?}"
                                        )),
                                    )
                                })?
                                .is_some();
                        }
                        if forbidden {
                            let label =
                                identities.owner_label(position.owner).ok_or_else(|| {
                                    (
                                        binding.call.caller.clone(),
                                        binding.call.source.node,
                                        lowering::gap("missing boundary owner identity"),
                                    )
                                })?;
                            Some(ValidationError::ReadOnly(Region {
                                label,
                                path: position.path.clone(),
                            }))
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                if let Some(error) = error {
                    return Err((binding.call.caller.clone(), binding.call.source.node, error));
                }
            }
        }
    }
    for (key, requirements) in guarded {
        effects
            .contracts
            .get_mut(&key)
            .unwrap()
            .boundary_requirements = Some(Arc::new(requirements));
    }
    Ok(())
}
