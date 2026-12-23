//! Definition-level return conformance read from the current ledger. There are
//! no recorded instruction points, historical queries or saved proof output.
//! Each reachable source position has one growing guard in the work queue.
use super::access::{guard_error, invalid};
use super::*;
use std::collections::BTreeMap;

impl Engine<'_> {
    pub(in crate::ownership) fn check_live_return(
        &self,
        state: &mut EvolvingScopeState,
        code: &CallableEffects,
        entry: &EntryResources,
        returned: &GuardedReturn,
    ) -> Result<(), ValidationError> {
        let when = returned.point.when;
        if returned
            .output
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
            .iter()
            .any(|(_, value)| matches!(value, Some(Operand::Constant(_))))
        {
            return Err(ValidationError::ImplementationGap("signature-only result needs its constant origin mapping; no owned result may replace that value".into()));
        }
        let mut present = BTreeMap::new();
        let mut reached = BTreeMap::new();
        let mut pending = vec![];
        let mut children = vec![];
        for (under, root) in returned
            .positions
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            if let Some(root) = root {
                children.push((under, root.clone()));
            }
        }
        while let Some((under, position)) = children.pop() {
            let Some(facts) = state.position(&position).cloned() else {
                return Err(ValidationError::DanglingTarget(position));
            };
            let ready = facts
                .initialization
                .predicate(&mut state.guards, |i| *i == Initialization::Initialized)
                .map_err(guard_error)?;
            let active = state.position_active_when(&position).map_err(invalid)?;
            let live = state.guards.and(under, ready).map_err(guard_error)?;
            let live = state.guards.and(live, active).map_err(guard_error)?;
            if state.guards.is_false(live).map_err(guard_error)? {
                continue;
            }
            for (at, storage) in state
                .structural(&position, StructuralField::Storage)
                .guarded_values(&mut state.guards, live)
                .map_err(guard_error)?
            {
                let StructuralValue::Storage(Some(storage)) = storage else {
                    return Err(ValidationError::DanglingTarget(position.clone()));
                };
                if let Some(input) = entry.input_origin(self.ids, *storage) {
                    add_origin(&mut state.guards, &mut present, input, at)?;
                } else if code.return_contract.is_some()
                    && !self.types.is_read(code.return_type)
                    && !self.types.is_read(
                        self.ids
                            .address(*storage)
                            .ok_or(StateError::InvalidAddress(*storage))?
                            .ty,
                    )
                {
                    // A plain declared result cannot export a local `with(read
                    // ...)` restriction that its caller cannot see. Intrinsic
                    // type restrictions and acquired input restrictions retain
                    // their existing contracts; no new result qualifier is
                    // inferred from the body.
                    let restricted = state.guards.and(at, facts.read).map_err(guard_error)?;
                    if !state.guards.is_false(restricted).map_err(guard_error)? {
                        return Err(ValidationError::ReadOnly(
                            self.evolving_position_region(&position)?,
                        ));
                    }
                }
            }
            enqueue(
                &mut state.guards,
                &mut reached,
                &mut pending,
                position.clone(),
                live,
            )?;
            state.enqueue_contents(&position, live, &mut children)?;
        }
        while let Some(holder) = pending.pop() {
            let under = reached[&holder];
            for (at, region) in state
                .structural(&holder, StructuralField::Region)
                .guarded_values(&mut state.guards, under)
                .map_err(guard_error)?
            {
                let StructuralValue::Region(Some(region)) = region else {
                    return Err(ValidationError::DanglingTarget(holder.clone()));
                };
                let stack = state
                    .stack(region)
                    .ok_or_else(|| ValidationError::DanglingTarget(holder.clone()))?;
                let predecessors = state
                    .stacks
                    .member_predecessor(&mut state.guards, stack, &holder, at)
                    .map_err(|e| invalid(e.into()))?;
                for (at, predecessor) in predecessors
                    .guarded_values(&mut state.guards, at)
                    .map_err(guard_error)?
                {
                    match predecessor {
                        ConditionalTop::Empty => {}
                        ConditionalTop::Input(input) => {
                            add_origin(&mut state.guards, &mut present, input.clone(), at)?
                        }
                        ConditionalTop::Owner(target) => {
                            if let Some(input) = entry.input_position_origin(self.ids, target) {
                                add_origin(&mut state.guards, &mut present, input, at)?;
                            }
                            enqueue(
                                &mut state.guards,
                                &mut reached,
                                &mut pending,
                                target.clone(),
                                at,
                            )?;
                        }
                    }
                }
            }
        }
        if let Some(contract) = &code.return_contract {
            super::super::return_contract::check_sources(
                code,
                contract,
                self.ids,
                &mut state.guards,
                when,
                &present,
            )?;
        }
        self.check_live_input_exits(state, code, entry, when, &present)
    }

    /// Applying a signature promises restitution except for declared result
    /// sources and retained roots. Check that promise locally; loans hidden in
    /// another restored parameter are not silently inferred as a richer header.
    fn check_live_input_exits(
        &self,
        state: &mut EvolvingScopeState,
        code: &CallableEffects,
        entry: &EntryResources,
        when: GuardId,
        carried: &BTreeMap<InputRegion, GuardId>,
    ) -> Result<(), ValidationError> {
        for (parameter, shadow) in entry.shadows.iter().enumerate() {
            if code.parameters[parameter].contract.retain {
                continue;
            }
            let mut pending = vec![(when, shadow.clone())];
            while let Some((under, position)) = pending.pop() {
                let source = entry
                    .input_position_origin(self.ids, &position)
                    .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?;
                let permits = carried_guard(&mut state.guards, &source, carried)?;
                let outside = state.guards.not(permits).map_err(guard_error)?;
                let due = state.guards.and(under, outside).map_err(guard_error)?;
                if !state.guards.is_false(due).map_err(guard_error)? {
                    // This queue checks each actual component separately. A
                    // returned field may keep that field masked while the
                    // container and its other fields have been restituted.
                    // Recursively demanding the complete subtree here would
                    // reject the very carried descendant exempted below.
                    let ready = state.position_active_when(&position).map_err(invalid)?;
                    if !state.guards.implies(due, ready).map_err(guard_error)? {
                        return Err(ValidationError::ImplementationGap(format!(
                            "signature-only exit leaves input {source:?} masked outside its returned sources"
                        )));
                    }
                }
                for component in state.child_fields(&position) {
                    let present = state
                        .relevant_child_when(&position, component)
                        .map_err(invalid)?;
                    let under = state.guards.and(under, present).map_err(guard_error)?;
                    if !state.guards.is_false(under).map_err(guard_error)? {
                        let mut child = position.clone();
                        child.path.push(component);
                        pending.push((under, child));
                    }
                }
            }
        }
        // A retained aggregate may still contain prior temporary acquisitions.
        // Retain never erases them. Unless carried by the result, all such
        // symbolic incoming debts must actually have reached their Input tail.
        for (source, &definitive) in &entry.input_modes {
            if !code.parameters[source.parameter].contract.retain {
                continue;
            }
            let temporary = state.guards.not(definitive).map_err(guard_error)?;
            let permits = carried_guard(&mut state.guards, source, carried)?;
            let outside = state.guards.not(permits).map_err(guard_error)?;
            let due = state.guards.and(when, temporary).map_err(guard_error)?;
            let present = entry.input_presence.get(source).copied().unwrap_or(state.guards.truth());
            let due = state.guards.and(due, present).map_err(guard_error)?;
            let due = state.guards.and(due, outside).map_err(guard_error)?;
            if state.guards.is_false(due).map_err(guard_error)? {
                continue;
            }
            let address = entry
                .origins
                .iter()
                .find_map(|(&address, input)| (input == source).then_some(address))
                .ok_or_else(|| {
                    ValidationError::ImplementationGap("missing retained input field schema".into())
                })?;
            let stack = state.stack(&StackRegion::whole(address)).ok_or_else(|| {
                ValidationError::ImplementationGap(
                    "retained field requires its saved external restitution tail".into(),
                )
            })?;
            let top = state
                .stacks
                .top(&mut state.guards, stack)
                .map_err(|e| invalid(e.into()))?;
            let restored = top
                .predicate(&mut state.guards, |value| {
                    *value == ConditionalTop::Input(source.clone())
                })
                .map_err(guard_error)?;
            if !state.guards.implies(due, restored).map_err(guard_error)? {
                return Err(ValidationError::UnsettledInput(source.clone()));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;

fn add_origin(
    arena: &mut GuardArena,
    present: &mut BTreeMap<InputRegion, GuardId>,
    input: InputRegion,
    when: GuardId,
) -> Result<(), ValidationError> {
    let old = present.get(&input).copied().unwrap_or(arena.falsehood());
    present.insert(input, arena.or(old, when).map_err(guard_error)?);
    Ok(())
}

fn enqueue(
    arena: &mut GuardArena,
    reached: &mut BTreeMap<OwnershipPosition, GuardId>,
    pending: &mut Vec<OwnershipPosition>,
    position: OwnershipPosition,
    when: GuardId,
) -> Result<(), ValidationError> {
    let old = reached.get(&position).copied().unwrap_or(arena.falsehood());
    let new = arena.or(old, when).map_err(guard_error)?;
    if new != old {
        reached.insert(position.clone(), new);
        pending.push(position);
    }
    Ok(())
}

fn carried_guard(
    arena: &mut GuardArena,
    input: &InputRegion,
    carried: &BTreeMap<InputRegion, GuardId>,
) -> Result<GuardId, ValidationError> {
    let mut result = arena.falsehood();
    for (source, &when) in carried {
        if source.parameter == input.parameter && input.path.starts_with(&source.path) {
            result = arena.or(result, when).map_err(guard_error)?;
        }
    }
    Ok(result)
}
