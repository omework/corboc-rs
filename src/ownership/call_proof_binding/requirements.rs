//! Discharge saved callee access requirements at the exact saved invocation.
//! This queries responsible-stage evidence; it never replays a body or creates
//! a new caller ownership state.
use super::*;

impl ResolvedCallProofBinding {
    pub(in crate::ownership) fn check_requirements(
        &self,
        caller: &GuardedBodyProof,
        contract: &EffectContract,
        identities: &OwnershipIdentities,
    ) -> Result<(), ValidationError> {
        let resources = &caller.resources;
        // The current draft applies only exact finite recipes. A future general
        // contract must substitute guarded ordered requirements, not reuse the
        // unguarded access sets as a proof of conditional effects.
        if contract.state_function.is_none() {
            return Err(gap("general guarded call requirements are not yet bound"));
        }
        for (input, write) in contract
            .reads
            .iter()
            .map(|input| (input, false))
            .chain(contract.writes.iter().map(|input| (input, true)))
        {
            let binding = self
                .input_regions
                .iter()
                .find(|region| region.input == *input)
                .ok_or_else(|| gap("access requirement has no saved input region binding"))?;
            for value in &binding.actuals {
                match &value.value {
                    BoundValue::Constant(value) => {
                        if write {
                            return Err(ValidationError::ConstantReadOnly(*value));
                        }
                    }
                    BoundValue::Owned { position, .. } => {
                        let label = identities
                            .owner_label(position.owner)
                            .ok_or_else(|| gap("access requirement has no saved owner"))?;
                        let region = Region {
                            label,
                            path: position.path.clone(),
                        };
                        for column in [
                            &resources.active,
                            &resources.initialized,
                            &resources.available,
                        ] {
                            let present = column
                                .at(
                                    &resources.guards,
                                    position,
                                    self.call.entry.point,
                                    self.call.source.when,
                                )
                                .map_err(|_| gap("invalid saved argument access field"))?
                                .into_iter()
                                .map(|(guard, ())| guard)
                                .collect::<Vec<_>>();
                            if !value
                                .condition
                                .covered_by(&resources.guards, &present)
                                .map_err(|_| gap("invalid saved argument access guard"))?
                            {
                                return Err(ValidationError::Unavailable(region.clone()));
                            }
                        }
                        if write {
                            for (under, ()) in resources
                                .read
                                .at(
                                    &resources.guards,
                                    position,
                                    self.call.entry.point,
                                    self.call.source.when,
                                )
                                .map_err(|_| gap("invalid saved argument read restriction"))?
                            {
                                if value
                                    .condition
                                    .and(&resources.guards, under)
                                    .map_err(|_| gap("invalid saved argument write guard"))?
                                    .is_some()
                                {
                                    return Err(ValidationError::ReadOnly(region.clone()));
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
