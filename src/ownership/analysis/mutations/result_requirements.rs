//! Discharge existing operation preconditions assumed at an individual call.
//! The caller applies direct state updates; publication requires every actual
//! local return witness to satisfy the saved position requirement.
use super::*;

pub(super) fn check(
    caller: &BodyOwnership,
    callee: &BodyOwnership,
    call: &CallProofBinding,
    ids: &OwnershipIdentities,
) -> Result<(), ValidationError> {
    if !caller.proof.calls[call.invocation].result_requires_position {
        return Ok(());
    }
    let callee = &callee.proof;
    for &event in &callee.root_returns {
        let returned = &callee.events[event];
        let GuardedWitness::Return {
            when, positions, ..
        } = &returned.witness
        else {
            continue;
        };
        let mut covered = vec![];
        for (under, position) in positions {
            for (tail, predecessor) in callee
                .resources
                .predecessor
                .at(&callee.resources.guards, position, returned.point, *when)
                .map_err(|error| {
                    lowering::gap(&format!("invalid result position evidence: {error:?}"))
                })?
            {
                if !matches!(predecessor, SavedPredecessor::Definitive) {
                    covered.push(vec![*under, tail]);
                }
            }
        }
        if !callee
            .resources
            .guards
            .all_imply_any_terms(&[*when], &covered)
            .map_err(|error| {
                lowering::gap(&format!("invalid result position coverage: {error:?}"))
            })?
        {
            let position = call
                .results
                .iter()
                .find_map(|event| match &caller.proof.events[event.event].witness {
                    GuardedWitness::Return { positions, .. } => positions.first().map(|(_, p)| p),
                    _ => None,
                })
                .ok_or_else(|| {
                    lowering::gap("result-position requirement has no checked receiving value")
                })?;
            let label = ids.owner_label(position.owner).ok_or_else(|| {
                lowering::gap("result-position requirement has no owner identity")
            })?;
            return Err(ValidationError::NotAssignmentPlace(Region {
                label,
                path: position.path.clone(),
            }));
        }
    }
    Ok(())
}
