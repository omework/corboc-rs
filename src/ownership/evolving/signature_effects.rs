//! Forget contents that a signature does not promise to preserve. Ownership
//! identities, stack predecessors, existing contained debts and bounds stay put.
//! This is neither callee-body inference nor an extra alias/effect analysis.
use super::access::{guard_error, invalid};
use super::*;
use crate::types::Type;

impl Engine<'_> {
    /// Freeze value predicates before a call can forget mutable contents.
    /// This partitions each existing stored enum value, not ownership worlds.
    pub(in crate::ownership) fn snapshot_signature_inputs(
        &mut self,
        state: &mut EvolvingScopeState,
        code: &CallableEffects,
    ) -> Result<(), ValidationError> {
        let when = state.reachable();
        let mut pending = vec![];
        for (i, parameter) in code.parameters.iter().enumerate() {
            if code.selects_from(i) {
                continue;
            }
            let operands = self.operand_evolving(state, &Place::whole(parameter.slot))?;
            for (under, operand) in operands
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let Some(Operand::Owned(region)) = operand else {
                    continue;
                };
                state.set_reachable(under).map_err(invalid)?;
                let positions = self.resolve_evolving(state, region, false)?;
                for (active, position) in positions
                    .guarded_values(&mut state.guards, under)
                    .map_err(guard_error)?
                {
                    if let Some(position) = position {
                        pending.push((active, position.clone()));
                    }
                }
            }
        }
        while let Some((under, position)) = pending.pop() {
            state.set_reachable(under).map_err(invalid)?;
            let storage = self.evolving_storage(
                state,
                &ConditionalFact::known(Some(position.clone())),
                under,
            )?;
            let ty = self.evolving_storage_type(state, &storage, under)?;
            if matches!(self.types.get(ty), Some(Type::Enum { .. })) {
                self.partition_evolving_alternatives(state, &position)?;
            }
            for component in state.child_fields(&position) {
                let present = state
                    .relevant_child_when(&position, component)
                    .map_err(invalid)?;
                let active = state.guards.and(under, present).map_err(guard_error)?;
                if state.guards.is_false(active).map_err(guard_error)? {
                    continue;
                }
                let mut child = position.clone();
                child.path.push(component);
                pending.push((active, child));
            }
        }
        state.set_reachable(when).map_err(invalid)
    }

    pub(in crate::ownership) fn forget_signature_contents(
        &mut self,
        state: &mut EvolvingScopeState,
        code: &CallableEffects,
        shapes: &ShapeTable,
    ) -> Result<Vec<EvolvingAction>, ValidationError> {
        self.evolving_transaction(state, |engine, state| {
            let mut actions = vec![];
            let when = state.reachable();
            for (index, parameter) in code.parameters.iter().enumerate() {
                if parameter.contract.read || code.selects_from(index) {
                    continue;
                }
                if parameter.contract.retain
                    && code.return_contract.as_ref().is_some_and(|contract| {
                        contract
                            .alternatives
                            .iter()
                            .flatten()
                            .all(|source| source.parameter != index)
                    })
                {
                    // This root is not restituted and cannot occur in the
                    // declared result. It has no caller-visible post-contents
                    // to forget. Its children still follow ordinary retained
                    // input finalization; no inner debt is erased here.
                    continue;
                }
                let values = engine.operand_evolving(state, &Place::whole(parameter.slot))?;
                for (under, value) in values
                    .guarded_values(&mut state.guards, when)
                    .map_err(guard_error)?
                {
                    state.set_reachable(under).map_err(invalid)?;
                    let Some(Operand::Owned(region)) = value else {
                        continue;
                    };
                    let positions = engine.resolve_evolving(state, region, false)?;
                    for (at, position) in positions
                        .guarded_values(&mut state.guards, under)
                        .map_err(guard_error)?
                    {
                        state.set_reachable(at).map_err(invalid)?;
                        let position = position
                            .as_ref()
                            .ok_or_else(|| ValidationError::UnknownLabel(region.label))?;
                        engine.forget_signature_position(state, position, shapes, &mut actions)?;
                    }
                }
                state.set_reachable(when).map_err(invalid)?;
            }
            // A signature does not claim whole-function purity, including at
            // unchecked/native boundaries. Old Boolean snapshots remain valid
            // equations; future reads receive independent current predicates.
            engine.opaque_boolean_effect_evolving(state)?;
            Ok(actions)
        })
    }

    fn forget_signature_position(
        &mut self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
        shapes: &ShapeTable,
        actions: &mut Vec<EvolvingAction>,
    ) -> Result<(), ValidationError> {
        let when = state.reachable();
        let storage =
            self.evolving_storage(state, &ConditionalFact::known(Some(position.clone())), when)?;
        let ty = self.evolving_storage_type(state, &storage, when)?;
        match self.types.get(ty) {
            Some(Type::Enum { .. }) => {
                let opaque = state
                    .structural_flag(position, StructuralField::Opaque)
                    .map_err(invalid)?;
                let concrete = state.guards.not(opaque).map_err(guard_error)?;
                let active = state.guards.and(when, concrete).map_err(guard_error)?;
                if !state.guards.is_false(active).map_err(guard_error)? {
                    state.set_reachable(active).map_err(invalid)?;
                    let shape = shapes.get(ty).ok_or(ValidationError::InvalidType(ty))?;
                    self.refresh_alternatives(state, position, shape, actions)?;
                    state.set_reachable(when).map_err(invalid)?;
                }
            }
            Some(Type::Sequence(_)) => {
                self.forget_sequence_extent(state, position)?;
                // Stored children and insertion IDs are ownership facts. The
                // counts are value facts and a mutable call can change them.
                for field in [
                    StructuralField::InitializedElements,
                    StructuralField::IncomingElements,
                ] {
                    state
                        .update_structural(
                            position.clone(),
                            field,
                            ConditionalFact::known(StructuralValue::Count(None)),
                        )
                        .map_err(invalid)?;
                }
            }
            _ => {}
        }
        // Callable and future types fix the descriptor schema. Captured
        // values use exactly the same traversal as other stored components.
        for component in state.child_fields(position) {
            let present = state
                .relevant_child_when(position, component)
                .map_err(invalid)?;
            let under = state.guards.and(when, present).map_err(guard_error)?;
            if state.guards.is_false(under).map_err(guard_error)? {
                continue;
            }
            state.set_reachable(under).map_err(invalid)?;
            let mut child = position.clone();
            child.path.push(component);
            // A mutable aggregate contract permits replacement of this
            // component. Its old storage cannot justify a receiver frozen
            // before the call. Stop at this missing identity guarantee rather
            // than silently treating that receiver as the post-call value.
            self.check_signature_receiver_storage(state, &child)?;
            self.forget_signature_position(state, &child, shapes, actions)?;
        }
        state.set_reachable(when).map_err(invalid)
    }

    /// Re-open the declared sum, preserving the old predicate for the
    /// invocation's input evidence. Only a newly possible payload needs a
    /// schema projection. Existing component stacks remain on their guards.
    pub(super) fn refresh_alternatives(
        &mut self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
        shape: &ValueShape,
        actions: &mut Vec<EvolvingAction>,
    ) -> Result<(), ValidationError> {
        let when = state.reachable();
        let storage =
            self.evolving_storage(state, &ConditionalFact::known(Some(position.clone())), when)?;
        let mut previous = Vec::new();
        for (&component, child) in &shape.children {
            let present = state
                .relevant_child_when(position, component)
                .map_err(invalid)?;
            previous.push((component, child, present));
        }
        for (under, address) in storage
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            state.set_reachable(under).map_err(invalid)?;
            state
                .forget_enum_value(
                    address.ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?,
                )
                .map_err(invalid)?;
        }
        state.set_reachable(when).map_err(invalid)?;
        for tag in self.declared_variant_tags(shape.ty)? {
            state
                .update_structural(
                    position.clone(),
                    StructuralField::Alternative(tag),
                    ConditionalFact::known(StructuralValue::Flag(true)),
                )
                .map_err(invalid)?;
        }
        // A new tag belongs to a new value version. Its old payloads are
        // actual possessions, not provisional schema placeholders. Bind the
        // tag first, then reconcile those possessions on the same guard.
        for &(component, _, _) in &previous {
            state
                .update_structural(
                    position.clone(),
                    StructuralField::Child(component),
                    ConditionalFact::known(StructuralValue::Flag(false)),
                )
                .map_err(invalid)?;
        }
        let tags = self.partition_evolving_alternatives(state, position)?;
        for (component, child, present) in previous {
            let Component::Alternative(tag, _) = component else {
                return Err(ValidationError::InvalidType(shape.ty));
            };
            let inactive = state.guards.not(tags[&tag]).map_err(guard_error)?;
            let previous_reach = state.guards.and(when, present).map_err(guard_error)?;
            let lost = state
                .guards
                .and(previous_reach, inactive)
                .map_err(guard_error)?;
            if !state.guards.is_false(lost).map_err(guard_error)? {
                let mut old = position.clone();
                old.path.push(component);
                self.retire_schema_position(state, Some(position), &old, lost, actions)?;
            }
            state.set_reachable(tags[&tag]).map_err(invalid)?;
            state
                .update_structural(
                    position.clone(),
                    StructuralField::Child(component),
                    ConditionalFact::known(StructuralValue::Flag(true)),
                )
                .map_err(invalid)?;
            let absent = state.guards.not(present).map_err(guard_error)?;
            let missing = state.guards.and(tags[&tag], absent).map_err(guard_error)?;
            if !state.guards.is_false(missing).map_err(guard_error)? {
                state.set_reachable(missing).map_err(invalid)?;
                let mut target = position.clone();
                target.path.push(component);
                for (active, parent) in storage
                    .guarded_values(&mut state.guards, missing)
                    .map_err(guard_error)?
                {
                    state.set_reachable(active).map_err(invalid)?;
                    let tree = self.ids.replacement_tree(
                        parent.ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?,
                        component,
                        child,
                    )?;
                    self.install_evolving_birth(state, &target, &tree)?;
                }
            }
        }
        state.set_reachable(when).map_err(invalid)
    }

    /// Losing a field path cannot discharge a receipt. Keep the top and
    /// predecessor under the carrier until it settles. Only the obsolete
    /// definitive schema ends here; physical cleanup belongs to the callee.
    /// On first partition a speculative schema has no carrier and cannot
    /// contain an actual obligation. Reject any conflicting evidence.
    pub(super) fn retire_schema_position(
        &self,
        state: &mut EvolvingScopeState,
        root: Option<&OwnershipPosition>,
        old: &OwnershipPosition,
        when: GuardId,
        actions: &mut Vec<EvolvingAction>,
    ) -> Result<(), ValidationError> {
        state.set_reachable(when).map_err(invalid)?;
        if root.is_some() {
            self.check_signature_receiver_storage(state, old)?;
        }
        let debt = state.temporary_when(old, when)?;
        if !state.guards.is_false(debt).map_err(guard_error)? {
            let root = root.ok_or_else(|| ValidationError::ExistingObligation(old.clone()))?;
            self.hold_position_evolving(state, root, old, debt, actions)?;
        }
        let owned = state.guards.not(debt).map_err(guard_error)?;
        let owned = state.guards.and(when, owned).map_err(guard_error)?;
        if state.guards.is_false(owned).map_err(guard_error)? {
            return Ok(());
        }
        for component in state.child_fields(old) {
            let present = state.relevant_child_when(old, component).map_err(invalid)?;
            let under = state.guards.and(owned, present).map_err(guard_error)?;
            if !state.guards.is_false(under).map_err(guard_error)? {
                let mut child = old.clone();
                child.path.push(component);
                self.retire_schema_position(state, root, &child, under, actions)?;
            }
        }
        for field in state.structural_fields(old) {
            if !matches!(field, StructuralField::Resource(_)) {
                continue;
            }
            for (under, value) in state
                .structural(old, field.clone())
                .guarded_values(&mut state.guards, owned)
                .map_err(guard_error)?
            {
                if let StructuralValue::Resource(Some(member)) = value {
                    let root = root.ok_or_else(|| ValidationError::InvalidLink(old.clone()))?;
                    state.set_reachable(under).map_err(invalid)?;
                    state
                        .update_structural(
                            root.clone(),
                            field.clone(),
                            ConditionalFact::known(value.clone()),
                        )
                        .map_err(invalid)?;
                    state
                        .update_structural(
                            old.clone(),
                            field.clone(),
                            ConditionalFact::known(StructuralValue::Resource(None)),
                        )
                        .map_err(invalid)?;
                    self.propagate_membership_read(state, root, member)?;
                }
            }
        }
        state.set_reachable(owned).map_err(invalid)?;
        self.end_evolving_position(state, old)
    }

    fn check_signature_receiver_storage(
        &self,
        state: &mut EvolvingScopeState,
        child: &OwnershipPosition,
    ) -> Result<(), ValidationError> {
        let when = state.reachable();
        let storage =
            self.evolving_storage(state, &ConditionalFact::known(Some(child.clone())), when)?;
        let receivers = state
            .frames
            .iter()
            .flat_map(|frame| frame.receivers.values())
            .cloned()
            .collect::<Vec<_>>();
        for receiver in receivers {
            let equal = storage
                .bind::<bool, GuardError>(&mut state.guards, |left, _| {
                    Ok(receiver
                        .storage
                        .map(|right| left.is_some() && left == right))
                })
                .map_err(guard_error)?;
            let equal = equal
                .predicate(&mut state.guards, |same| *same)
                .map_err(guard_error)?;
            let pending = state.guards.and(when, receiver.when).map_err(guard_error)?;
            let affected = state.guards.and(pending, equal).map_err(guard_error)?;
            if !state.guards.is_false(affected).map_err(guard_error)? {
                return Err(ValidationError::ImplementationGap("mutable signature does not preserve the pending receiver's component storage identity".into()));
            }
        }
        Ok(())
    }
}
