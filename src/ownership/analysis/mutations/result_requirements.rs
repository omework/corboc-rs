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

/// Ordinary return annotations allow independent paths. Dereference promises
/// the actual bound storage, so every reachable result must prove that identity.
pub(super) fn verify_target(
    proof: &GuardedBodyProof,
    field: Component,
) -> Result<(), ValidationError> {
    let expected = InputRegion {
        parameter: 0,
        path: vec![field, Component::Target],
    };
    let guards = &proof.resources.guards;
    for &event in &proof.root_returns {
        let exit = &proof.events[event];
        let GuardedWitness::Return {
            when, positions, ..
        } = &exit.witness
        else {
            return Err(ValidationError::InvalidAddressOrigin);
        };
        let mut covered = vec![];
        for (under, position) in positions {
            for (at, address) in proof
                .resources
                .storage
                .at(guards, position, exit.point, *when)
                .map_err(|_| ValidationError::InvalidAddressOrigin)?
            {
                if proof.entry.origins.get(address) == Some(&expected) {
                    covered.push(vec![*under, at]);
                }
            }
        }
        if !guards
            .all_imply_any_terms(&[*when], &covered)
            .map_err(|_| ValidationError::InvalidAddressOrigin)?
        {
            return Err(ValidationError::InvalidAddressOrigin);
        }
    }
    Ok(())
}
