//! Scope limits belong to stored values and follow the same guarded structural
//! transfers as their contents. An address binding owns a receipt separately
//! from its inline bytes. Resolving it always uses the existing owner stack.
use super::access::{guard_error, invalid};
use super::*;

impl EvolvingScopeState {
    pub(super) fn check_scope_limit(
        &mut self,
        root: &OwnershipPosition,
        destination: ActivationId,
        when: GuardId,
    ) -> Result<(), ValidationError> {
        if !self.has_limits {
            return Ok(());
        }
        let mut pending = vec![(when, root.clone())];
        while let Some((under, position)) = pending.pop() {
            for field in self.structural_fields(&position) {
                let StructuralField::ScopeLimit(limit) = field else {
                    continue;
                };
                let active = self
                    .structural(&position, field)
                    .predicate(&mut self.guards, |value| {
                        matches!(value, StructuralValue::Flag(true))
                    })
                    .map_err(guard_error)?;
                let live = self.guards.and(under, active).map_err(guard_error)?;
                if self.guards.is_false(live).map_err(guard_error)? {
                    continue;
                }
                if !self
                    .frames
                    .iter()
                    .rev()
                    .skip_while(|frame| frame.activation != destination)
                    .any(|frame| frame.activation == limit)
                {
                    return Err(ValidationError::ScopedEscape);
                }
            }
            self.enqueue_contents(&position, under, &mut pending)?;
        }
        Ok(())
    }
}

impl Engine<'_> {
    fn binding_positions(
        &self,
        state: &mut EvolvingScopeState,
        place: &Place,
    ) -> Result<Vec<(GuardId, OwnershipPosition)>, ValidationError> {
        let mut positions = vec![];
        let when = state.reachable();
        let regions = self.owned_regions_evolving(state, place)?;
        for (under, region) in regions
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            state.set_reachable(under).map_err(invalid)?;
            let selected = self.resolve_evolving(
                state,
                region
                    .as_ref()
                    .ok_or(ValidationError::InvalidAddressOrigin)?,
                false,
            )?;
            for (at, value) in selected
                .guarded_values(&mut state.guards, under)
                .map_err(guard_error)?
            {
                positions.push((
                    at,
                    value.clone().ok_or(ValidationError::InvalidAddressOrigin)?,
                ));
            }
        }
        state.set_reachable(when).map_err(invalid)?;
        Ok(positions)
    }

    pub(in crate::ownership) fn mark_binding(
        &self,
        state: &mut EvolvingScopeState,
        place: &Place,
        field: StructuralField,
    ) -> Result<(), ValidationError> {
        let when = state.reachable();
        if matches!(field, StructuralField::ScopeLimit(_)) {
            state.has_limits = true;
        }
        for (at, position) in self.binding_positions(state, place)? {
            state.set_reachable(at).map_err(invalid)?;
            state
                .update_structural(
                    position,
                    field.clone(),
                    ConditionalFact::known(StructuralValue::Flag(true)),
                )
                .map_err(invalid)?;
        }
        state.set_reachable(when).map_err(invalid)?;
        Ok(())
    }

    pub(in crate::ownership) fn resolve_target(
        &mut self,
        state: &mut EvolvingScopeState,
        binding: &Place,
        output: SlotId,
        origin: LabelOrigin,
        shape: &ValueShape,
    ) -> Result<EvolvingTransition, ValidationError> {
        let when = state.reachable();
        let label = self.ids.fresh_label(origin);
        let mut result = EvolvingTransition::default();
        for (under, binding) in self.binding_positions(state, binding)? {
            let mut covered = state.guards.falsehood();
            for member in state.resource_memberships(&binding) {
                for (active, member) in member
                    .guarded_values(&mut state.guards, under)
                    .map_err(guard_error)?
                {
                    let Some(member) = member else { continue };
                    let overlap = state.guards.and(active, covered).map_err(guard_error)?;
                    if !state.guards.is_false(overlap).map_err(guard_error)? {
                        return Err(ValidationError::InvalidAddressOrigin);
                    }
                    covered = state.guards.or(covered, active).map_err(guard_error)?;
                    state.set_reachable(active).map_err(invalid)?;
                    let storage = self.evolving_storage(
                        state,
                        &ConditionalFact::known(Some(member.clone())),
                        active,
                    )?;
                    if self.evolving_storage_type(state, &storage, active)? != shape.ty {
                        return Err(ValidationError::InvalidAddressOrigin);
                    }
                    let acquired = self.transfer_position_evolving(
                        state,
                        member,
                        label,
                        crate::types::ParameterContract {
                            retain: false,
                            read: false,
                            send: false,
                        },
                    )?;
                    state.bind_slot(output, Some(label)).map_err(invalid)?;
                    result.value = ConditionalFact::select(
                        &state.guards,
                        active,
                        &acquired.value,
                        &result.value,
                    )
                    .map_err(guard_error)?;
                    result.actions.extend(acquired.actions);
                }
            }
            if !state.guards.implies(under, covered).map_err(guard_error)? {
                return Err(ValidationError::InvalidAddressOrigin);
            }
        }
        state.set_reachable(when).map_err(invalid)?;
        Ok(result)
    }
}
