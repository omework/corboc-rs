//! Derive invocation-local construction entries from saved typed primitives.
//! This is structural contract construction, not ownership validation. No
//! engine, identity allocator, body evaluation or callee graph is used here.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

type Inputs = BTreeSet<usize>;

pub(super) fn derive(
    code: &CallableEffects,
    block: BlockId,
    body: &FlowBlock,
    unwind: usize,
    value: Option<SlotId>,
) -> Option<Arc<SimpleStateFunction>> {
    let mut dependencies: BTreeMap<SlotId, Inputs> = code
        .parameters
        .iter()
        .enumerate()
        .map(|(i, p)| (p.slot, [i].into_iter().collect()))
        .collect();
    let mut roots: BTreeMap<SlotId, Option<usize>> = code
        .parameters
        .iter()
        .enumerate()
        .map(|(i, p)| (p.slot, Some(i)))
        .collect();
    let mut local = BTreeSet::new();
    let mut entries = vec![];
    let mut steps = vec![];
    for (instruction, located) in body.instructions.iter().enumerate() {
        let operation = match &located.instruction {
            FlowInstruction::EnterScope(scope) => BoundaryOperation::Enter(*scope),
            FlowInstruction::LeaveScope { carry: None } => BoundaryOperation::Leave,
            FlowInstruction::Reserve {
                slot,
                origin,
                shape,
            } => {
                insert(&mut local, &dependencies, *slot)?;
                dependencies.insert(*slot, Inputs::new());
                roots.insert(*slot, None);
                let entry = StateEntry {
                    slot: *slot,
                    origin: *origin,
                    value: StateEntryValue::Vacant(shape.clone()),
                };
                entries.push(entry.clone());
                BoundaryOperation::Entry(entry)
            }
            FlowInstruction::Bind {
                slot,
                origin,
                value,
            } => {
                insert(&mut local, &dependencies, *slot)?;
                let mut borrowed = Inputs::new();
                let root = match value {
                    ValueInit::Constant(_)
                    | ValueInit::Fresh(_)
                    | ValueInit::Boolean(..)
                    | ValueInit::Materialize { .. } => None,
                    ValueInit::Copy(source) => {
                        dependencies.get(&source.slot)?;
                        None
                    }
                    ValueInit::Acquire { source, .. } | ValueInit::Move(source) => {
                        borrowed.extend(dependencies.get(&source.slot)?.iter().copied());
                        // Projected input roots require a structural exit map,
                        // not the whole-parameter disposition represented here.
                        if !source.path.is_empty() && !local.contains(&source.slot) {
                            return None;
                        }
                        *roots.get(&source.slot)?
                    }
                    ValueInit::Aggregate { components, .. } => {
                        for source in components.values() {
                            borrowed.extend(dependencies.get(&source.slot)?.iter().copied());
                        }
                        None
                    }
                    ValueInit::View { .. } => return None,
                };
                dependencies.insert(*slot, borrowed);
                roots.insert(*slot, root);
                let entry = StateEntry {
                    slot: *slot,
                    origin: *origin,
                    value: StateEntryValue::Initialized(value.clone()),
                };
                entries.push(entry.clone());
                BoundaryOperation::Entry(entry)
            }
            FlowInstruction::BeginInitialization(place) if local.contains(&place.slot) => {
                BoundaryOperation::Begin(place.clone())
            }
            FlowInstruction::CompleteInitialization(place) if local.contains(&place.slot) => {
                BoundaryOperation::Complete(place.clone())
            }
            FlowInstruction::Assign {
                target,
                source,
                effect,
                acquired,
            } if local.contains(&target.slot) => {
                let source_inputs = dependencies.get(&source.slot)?.clone();
                dependencies.get_mut(&target.slot)?.extend(source_inputs);
                BoundaryOperation::Assign {
                    target: target.clone(),
                    source: source.clone(),
                    effect: *effect,
                    acquired: *acquired,
                }
            }
            FlowInstruction::Expand { source, shape } if local.contains(&source.slot) => {
                BoundaryOperation::Expand {
                    source: source.clone(),
                    shape: shape.clone(),
                }
            }
            FlowInstruction::CheckTemporarySource(source) => {
                dependencies.get(&source.slot)?;
                BoundaryOperation::CheckTemporary(source.clone())
            }
            FlowInstruction::Finish { slots, survivors }
                if slots.iter().all(|slot| local.contains(slot)) =>
            {
                BoundaryOperation::Finish {
                    slots: slots.clone(),
                    survivors: survivors.clone(),
                }
            }
            FlowInstruction::Finalize(source) if local.contains(&source.slot) => {
                BoundaryOperation::Finalize(source.clone())
            }
            FlowInstruction::FinishProjection(source) if local.contains(&source.slot) => {
                BoundaryOperation::FinishProjection(source.clone())
            }
            FlowInstruction::RestrictAlternatives { source, allowed }
                if local.contains(&source.slot) =>
            {
                BoundaryOperation::Alternatives {
                    source: source.clone(),
                    allowed: allowed.clone(),
                }
            }
            _ => return None,
        };
        steps.push(BoundaryStep {
            node: located.node,
            instruction,
            operation,
        });
    }
    let result_parameter = match value {
        Some(slot) => *roots.get(&slot)?,
        None => None,
    };
    let created_result = value.filter(|_| result_parameter.is_none());
    let carried = match value {
        Some(slot) => dependencies.get(&slot)?.clone(),
        None => Inputs::new(),
    };
    let parameters = code
        .parameters
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if carried.contains(&i) {
                ParameterExit::CarriedByResult
            } else if p.contract.retain {
                ParameterExit::Retained
            } else {
                ParameterExit::Restituted
            }
        })
        .collect();
    Some(Arc::new(SimpleStateFunction {
        key: code.key.clone(),
        inputs: code.parameters.clone(),
        parameters,
        return_type: code.return_type,
        result_parameter,
        created_result,
        entries,
        steps,
        block,
        exit_node: code
            .origins
            .get(&block)
            .copied()
            .unwrap_or(code.key.declaration),
        exit_value: value,
        unwind,
    }))
}

fn insert(
    local: &mut BTreeSet<SlotId>,
    declared: &BTreeMap<SlotId, Inputs>,
    slot: SlotId,
) -> Option<()> {
    if declared.contains_key(&slot) || !local.insert(slot) {
        None
    } else {
        Some(())
    }
}
