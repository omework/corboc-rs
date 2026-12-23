//! One binding can carry several resources without assigning them invented
//! struct fields. A membership indexes the same conditional owner stack used
//! for ordinary acquisitions; it never duplicates a restitution obligation.
use super::access::{guard_error, invalid};
use super::*;

impl Engine<'_> {
    /// Attach an already evaluated whole receipt to its result binding. The
    /// receipt's storage, bounds and predecessor stay unchanged. Only its
    /// logical holder is renamed, exactly as with ordinary composition.
    pub(in crate::ownership) fn hold_resource_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        result: &Place,
        receipt: &Place,
    ) -> Result<EvolvingTransition, ValidationError> {
        self.evolving_transaction(state, |engine, state| {
            let when = state.reachable();
            let results = engine.operand_evolving(state, result)?;
            let receipts = engine.operand_evolving(state, receipt)?;
            let mut actions = vec![];
            for (at, result) in results
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let Some(Operand::Owned(result)) = result else {
                    return Err(ValidationError::ImplementationGap(
                        "resource carrier has no owned result binding".into(),
                    ));
                };
                state.set_reachable(at).map_err(invalid)?;
                let roots = engine.resolve_evolving(state, result, false)?;
                for (under, root) in roots
                    .guarded_values(&mut state.guards, at)
                    .map_err(guard_error)?
                {
                    let root = root
                        .as_ref()
                        .ok_or_else(|| ValidationError::UnknownLabel(result.label))?;
                    for (live, operand) in receipts
                        .guarded_values(&mut state.guards, under)
                        .map_err(guard_error)?
                    {
                        let Some(Operand::Owned(source)) = operand else {
                            return Err(ValidationError::ImplementationGap(
                                "held resource requires a materialized value receipt".into(),
                            ));
                        };
                        state.set_reachable(live).map_err(invalid)?;
                        let selected = engine.resolve_evolving(state, source, false)?;
                        for (active, old) in selected
                            .guarded_values(&mut state.guards, live)
                            .map_err(guard_error)?
                        {
                            let old = old
                                .as_ref()
                                .ok_or_else(|| ValidationError::UnknownLabel(source.label))?;
                            engine.hold_position_evolving(
                                state,
                                root,
                                old,
                                active,
                                &mut actions,
                            )?;
                        }
                    }
                }
            }
            state.set_reachable(when).map_err(invalid)?;
            Ok(EvolvingTransition {
                value: ConditionalFact::known(None),
                actions,
            })
        })
    }

    pub(super) fn hold_position_evolving(
        &self,
        state: &mut EvolvingScopeState,
        root: &OwnershipPosition,
        old: &OwnershipPosition,
        active: GuardId,
        actions: &mut Vec<EvolvingAction>,
    ) -> Result<(), ValidationError> {
        state.set_reachable(active).map_err(invalid)?;
        let storage =
            self.evolving_storage(state, &ConditionalFact::known(Some(old.clone())), active)?;
        for (stored, address) in storage
            .guarded_values(&mut state.guards, active)
            .map_err(guard_error)?
        {
            let address = address.ok_or_else(|| ValidationError::DanglingTarget(old.clone()))?;
            let member = OwnershipPosition {
                scope: root.scope,
                owner: root.owner,
                address,
                path: vec![],
            };
            if member == *root {
                return Err(ValidationError::OverlappingRegions);
            }
            state.set_reachable(stored).map_err(invalid)?;
            let regions = state.structural(old, StructuralField::Region);
            for (reach, region) in regions
                .guarded_values(&mut state.guards, stored)
                .map_err(guard_error)?
            {
                let StructuralValue::Region(Some(region)) = region else {
                    return Err(ValidationError::DanglingTarget(old.clone()));
                };
                state.set_reachable(reach).map_err(invalid)?;
                self.move_into_evolving_position(state, old, &member)?;
                state
                    .update_structural(
                        root.clone(),
                        StructuralField::Resource(region.clone()),
                        ConditionalFact::known(StructuralValue::Resource(Some(member.clone()))),
                    )
                    .map_err(invalid)?;
                self.propagate_membership_read(state, root, &member)?;
                let mut action = self.evolving_action(
                    state,
                    ActionKind::Move,
                    ConditionalFact::known(Some(member.clone())),
                )?;
                action.related = ConditionalFact::known(Some(old.clone()));
                actions.push(action);
            }
        }
        Ok(())
    }

    /// A declaration permits containment without promising a particular field.
    /// Preserve possible read restrictions on every compatible component. This
    /// is a conservative permission fact, not a storage alias or field choice.
    pub(super) fn propagate_membership_read(
        &self,
        state: &mut EvolvingScopeState,
        carrier: &OwnershipPosition,
        member: &OwnershipPosition,
    ) -> Result<(), ValidationError> {
        let when = state.reachable();
        let mut sources = vec![(when, member.clone())];
        let mut restrictions = vec![];
        while let Some((under, source)) = sources.pop() {
            state.set_reachable(under).map_err(invalid)?;
            let read = state
                .position_read_when(&source, self.ids, self.types)
                .map_err(invalid)?;
            let read = state.guards.and(under, read).map_err(guard_error)?;
            if !state.guards.is_false(read).map_err(guard_error)? {
                let storage = self.evolving_storage(
                    state,
                    &ConditionalFact::known(Some(source.clone())),
                    under,
                )?;
                let ty = self.evolving_storage_type(state, &storage, under)?;
                restrictions.push((ty, read));
            }
            for component in state.child_fields(&source) {
                let present = state
                    .relevant_child_when(&source, component)
                    .map_err(invalid)?;
                let active = state.guards.and(under, present).map_err(guard_error)?;
                if state.guards.is_false(active).map_err(guard_error)? {
                    continue;
                }
                let mut child = source.clone();
                child.path.push(component);
                sources.push((active, child));
            }
        }
        for (ty, read) in restrictions {
            let mut candidates = vec![(read, carrier.clone())];
            let mut matched = state.guards.falsehood();
            while let Some((under, candidate)) = candidates.pop() {
                state.set_reachable(under).map_err(invalid)?;
                let storage = self.evolving_storage(
                    state,
                    &ConditionalFact::known(Some(candidate.clone())),
                    under,
                )?;
                if self.evolving_storage_type(state, &storage, under)? == ty {
                    let mut facts = state
                        .position(&candidate)
                        .ok_or_else(|| ValidationError::DanglingTarget(candidate.clone()))?
                        .clone();
                    facts.read = state.guards.or(facts.read, under).map_err(guard_error)?;
                    state.update_position(candidate, facts).map_err(invalid)?;
                    matched = state.guards.or(matched, under).map_err(guard_error)?;
                    continue;
                }
                for component in state.child_fields(&candidate) {
                    let present = state
                        .relevant_child_when(&candidate, component)
                        .map_err(invalid)?;
                    let active = state.guards.and(under, present).map_err(guard_error)?;
                    if state.guards.is_false(active).map_err(guard_error)? {
                        continue;
                    }
                    let mut child = candidate.clone();
                    child.path.push(component);
                    candidates.push((active, child));
                }
            }
            let unmatched = state.guards.not(matched).map_err(guard_error)?;
            let unmatched = state.guards.and(read, unmatched).map_err(guard_error)?;
            if !state.guards.is_false(unmatched).map_err(guard_error)? {
                // Opaque/runtime-sized contents have no invented child slot.
                // Keep the unresolved restriction on their containing binding.
                state.set_reachable(unmatched).map_err(invalid)?;
                let mut facts = state
                    .position(carrier)
                    .ok_or_else(|| ValidationError::DanglingTarget(carrier.clone()))?
                    .clone();
                facts.read = state
                    .guards
                    .or(facts.read, unmatched)
                    .map_err(guard_error)?;
                state
                    .update_position(carrier.clone(), facts)
                    .map_err(invalid)?;
            }
        }
        state.set_reachable(when).map_err(invalid)
    }

    /// Test containment through physical children and abstract resource
    /// memberships under one guard domain. This is a relationship query, not
    /// a combination of full environments or a physical address alias.
    pub(super) fn resource_covered_evolving(
        &self,
        state: &mut EvolvingScopeState,
        root: &OwnershipPosition,
        target: &OwnershipPosition,
    ) -> Result<GuardId, ValidationError> {
        if root.owner == target.owner
            && root.address == target.address
            && target.path.starts_with(&root.path)
        {
            return Ok(state.guards.truth());
        }
        let when = state.reachable();
        let mut covered = state.guards.falsehood();
        for membership in state.resource_memberships(root) {
            for (under, member) in membership
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                if let Some(member) = member {
                    let nested = self.resource_covered_evolving(state, member, target)?;
                    let overlap = state.guards.and(under, nested).map_err(guard_error)?;
                    covered = state.guards.or(covered, overlap).map_err(guard_error)?;
                }
            }
        }
        for component in state.child_fields(root) {
            let present = state
                .relevant_child_when(root, component)
                .map_err(invalid)?;
            let mut child = root.clone();
            child.path.push(component);
            let nested = self.resource_covered_evolving(state, &child, target)?;
            let overlap = state.guards.and(present, nested).map_err(guard_error)?;
            covered = state.guards.or(covered, overlap).map_err(guard_error)?;
        }
        Ok(covered)
    }
}
