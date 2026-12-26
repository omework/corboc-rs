//! Acquisition and logical movement over individual guarded resources. A whole
//! acquisition adds one predecessor at its root; contained positions are renamed
//! so their own outstanding contracts are preserved without inventing child debts.
use super::access::{guard_error, invalid};
use super::*;
use crate::types::{ParameterContract, Type};

#[derive(Clone, Copy)]
enum Movement {
    Acquire(ParameterContract),
    Move,
    Relocate(ActivationId),
    Carry(ActivationId),
}

impl Engine<'_> {
    /// Common structural part of an already authorized move into a receiving
    /// position. Callers establish destination/type/lifetime eligibility first.
    /// Relabeling preserves contained debts; consuming the old label never pops
    /// the predecessor chain and cannot revive an earlier owner.
    pub(super) fn move_into_evolving_position(
        &self,
        state: &mut EvolvingScopeState,
        from: &OwnershipPosition,
        to: &OwnershipPosition,
    ) -> Result<(), ValidationError> {
        if let Some(target) = state.owner_activation(to.owner) {
            state.check_scope_limit(from, target, state.reachable())?;
        }
        self.copy_evolving_structure(state, from, to, true)?;
        let mut ended = state
            .position(from)
            .ok_or_else(|| ValidationError::DanglingTarget(from.clone()))?
            .clone();
        ended.initialization = ConditionalFact::known(Initialization::Ended);
        state
            .update_position(from.clone(), ended)
            .map_err(invalid)?;
        if from.path.is_empty() {
            let label = self
                .ids
                .owner_label(from.owner)
                .ok_or_else(|| ValidationError::DanglingTarget(from.clone()))?;
            state
                .update_binding(label, ConditionalFact::known(EncounteredBinding::Consumed))
                .map_err(invalid)?;
        }
        Ok(())
    }

    pub fn transfer_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
        destination: LabelId,
        contract: ParameterContract,
    ) -> Result<EvolvingTransition, ValidationError> {
        self.move_evolving_inner(state, source, destination, Movement::Acquire(contract), None)
    }

    /// Internal finalization may address a held resource directly. A resource
    /// membership is not a guessed source field or an additional source label.
    pub(in crate::ownership) fn transfer_position_evolving(
        &mut self, state: &mut EvolvingScopeState, source: &OwnershipPosition,
        destination: LabelId, contract: ParameterContract,
    ) -> Result<EvolvingTransition, ValidationError> {
        let region = self.evolving_position_region(source)?;
        let available = state.position_available_when(source, self.ids).map_err(invalid)?;
        if !state.guards.implies(state.reachable(), available).map_err(guard_error)? {
            return Err(ValidationError::Unavailable(region));
        }
        self.move_evolving_inner(state, &region, destination, Movement::Acquire(contract),
            Some(ConditionalFact::known(Some(source.clone()))))
    }

    pub fn move_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
        destination: LabelId,
    ) -> Result<EvolvingTransition, ValidationError> {
        self.move_evolving_inner(state, source, destination, Movement::Move, None)
    }

    /// Rehome an existing binding in an already active scope. Only its logical
    /// owner changes; storage, bounds and predecessor obligations remain fixed.
    pub fn relocate_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
        activation: ActivationId,
    ) -> Result<EvolvingTransition, ValidationError> {
        self.move_evolving_inner(state, source, source.label, Movement::Relocate(activation), None)
    }

    /// A scope result receives a distinct parent-owned position before the
    /// child settles. This transfers the binding, never the stored payload.
    pub(super) fn carry_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
        destination: LabelId,
        activation: ActivationId,
    ) -> Result<EvolvingTransition, ValidationError> {
        self.move_evolving_inner(state, source, destination, Movement::Carry(activation), None)
    }

    /// Transfer the selection parent with its existing holes. The child
    /// acquisition must still pass the ordinary active-owner and overlap checks.
    pub(super) fn move_selection_parent(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
        destination: LabelId,
        contract: Option<ParameterContract>,
    ) -> Result<EvolvingTransition, ValidationError> {
        let positions = self.resolve_evolving_parent(state, source)?;
        let movement = contract.map_or(Movement::Move, Movement::Acquire);
        self.move_evolving_inner(state, source, destination, movement, Some(positions))
    }

    fn move_evolving_inner(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
        destination: LabelId,
        movement: Movement,
        positions: Option<ConditionalFact<Option<OwnershipPosition>>>,
    ) -> Result<EvolvingTransition, ValidationError> {
        let when = state.reachable();
        if state.guards.is_false(when).map_err(guard_error)? {
            return Ok(EvolvingTransition::default());
        }
        if matches!(
            movement,
            Movement::Move | Movement::Relocate(_) | Movement::Carry(_)
        ) && !source.path.is_empty()
        {
            return Err(ValidationError::RootRequired);
        }
        let checkpoint = self.ids.checkpoint();
        let outcome = state.transaction(|state| {
            let (scope, activation) =
                if let Movement::Relocate(activation) | Movement::Carry(activation) = movement {
                    if matches!(movement, Movement::Carry(_)) {
                        self.evolving_destination(state, destination)?;
                    }
                    let scope = state
                        .scope_for_activation(activation)
                        .ok_or(ValidationError::UnresolvedExit)?;
                    let alive = state.activation_live_when(activation).map_err(invalid)?;
                    if !state.guards.implies(when, alive).map_err(guard_error)? {
                        return Err(ValidationError::UnresolvedExit);
                    }
                    (scope, activation)
                } else {
                    self.evolving_destination(state, destination)?;
                    (state.scope(), state.activation())
                };
            let sources = match positions {
                Some(positions) => positions,
                None => self.resolve_evolving(state, source, false)?,
            };
            // One receiving identifier has one logical owner in this activation.
            // Source alternatives keep independent addresses, fields and stack
            // predecessors; they are not independent receiving acquisitions.
            let source_owners = sources
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
                .into_iter()
                .filter_map(|(_, source)| source.as_ref().map(|position| position.owner))
                .collect::<std::collections::HashSet<_>>();
            let mut receiving_owner = None;
            if let Some(existing) = state.binding(destination).cloned() {
                let all = state.guards.truth();
                for (under, binding) in existing
                    .guarded_values(&mut state.guards, all)
                    .map_err(guard_error)?
                {
                    let EncounteredBinding::Position { position, .. } = binding else {
                        continue;
                    };
                    if position.scope != scope
                        || !position.path.is_empty()
                        || state.owner_activation(position.owner) != Some(activation)
                        || source_owners.contains(&position.owner)
                    {
                        continue;
                    }
                    let overlap = state.guards.and(under, when).map_err(guard_error)?;
                    if state.guards.is_false(overlap).map_err(guard_error)? {
                        if self.ids.owner_label(position.owner) != Some(destination) {
                            return Err(ValidationError::InvalidLink(position.clone()));
                        }
                        receiving_owner = Some(position.owner);
                        break;
                    }
                }
            }
            let mut value = ConditionalFact::known(None);
            let mut binding = ConditionalFact::known(EncounteredBinding::Absent);
            let mut physical = ConditionalFact::known(None);
            let mut expected = None;
            for (source_when, source_position) in sources
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let old = source_position
                    .as_ref()
                    .ok_or_else(|| ValidationError::UnknownLabel(source.label))?;
                if matches!(movement, Movement::Relocate(_) | Movement::Carry(_)) {
                    state.check_scope_limit(old, activation, source_when)?;
                }
                let storage = state.structural(old, StructuralField::Storage);
                for (storage_when, storage) in storage
                    .guarded_values(&mut state.guards, source_when)
                    .map_err(guard_error)?
                {
                    let StructuralValue::Storage(Some(address)) = storage else {
                        return Err(ValidationError::DanglingTarget(old.clone()));
                    };
                    let ty = self
                        .ids
                        .address(*address)
                        .ok_or(StateError::InvalidAddress(*address))?
                        .ty;
                    if let Some(expected) = expected {
                        if expected != ty {
                            return Err(ValidationError::TypeMismatch {
                                expected,
                                actual: ty,
                            });
                        }
                    } else {
                        expected = Some(ty);
                    }
                    let retain = matches!(movement, Movement::Acquire(c) if c.retain);
                    if retain
                        && (!source.path.is_empty()
                            || matches!(self.types.get(ty), Some(Type::Partial { .. })))
                    {
                        return Err(ValidationError::PartialRetain(source.clone()));
                    }
                    let new = match receiving_owner {
                        Some(owner) => OwnershipPosition {
                            scope,
                            owner,
                            address: *address,
                            path: vec![],
                        },
                        None => {
                            let position = self.ids.owner_position(scope, destination, *address)?;
                            receiving_owner = Some(position.owner);
                            position
                        }
                    };
                    state
                        .register_owner_origin(new.owner, activation)
                        .map_err(invalid)?;
                    let regions = state.structural(old, StructuralField::Region);
                    for (region_when, region) in regions
                        .guarded_values(&mut state.guards, storage_when)
                        .map_err(guard_error)?
                    {
                        let StructuralValue::Region(Some(region)) = region else {
                            return Err(ValidationError::DanglingTarget(old.clone()));
                        };
                        let root = state
                            .stack(region)
                            .ok_or_else(|| ValidationError::DanglingTarget(old.clone()))?;
                        if retain {
                            let predecessor = state
                                .stacks
                                .predecessor(&mut state.guards, root, old, region_when)
                                .map_err(|e| invalid(e.into()))?;
                            let definitive = predecessor
                                .predicate(&mut state.guards, |p| *p == ConditionalTop::Empty)
                                .map_err(guard_error)?;
                            if !state
                                .guards
                                .implies(region_when, definitive)
                                .map_err(guard_error)?
                            {
                                return Err(ValidationError::ExistingObligation(old.clone()));
                            }
                        }
                        state.set_reachable(region_when).map_err(invalid)?;
                        let changed = match movement {
                            Movement::Acquire(c) if !c.retain => state.stacks.push_when(
                                &mut state.guards,
                                root,
                                new.clone(),
                                region_when,
                            ),
                            _ => state.stacks.relabel_when(
                                &mut state.guards,
                                root,
                                old,
                                &new,
                                region_when,
                            ),
                        }
                        .map_err(|e| invalid(e.into()))?;
                        state
                            .update_stack(region.clone(), changed)
                            .map_err(invalid)?;
                        binding = ConditionalFact::select(
                            &state.guards,
                            region_when,
                            &ConditionalFact::known(EncounteredBinding::Position {
                                position: new.clone(),
                                region: region.clone(),
                            }),
                            &binding,
                        )
                        .map_err(guard_error)?;
                    }
                    state.set_reachable(storage_when).map_err(invalid)?;
                    self.copy_evolving_structure(state, old, &new, false)?;
                    if let Movement::Acquire(contract) = movement {
                        let read = self.evolving_inherited_read(state, old, contract.read)?;
                        let mut facts = state.position(&new).unwrap().clone();
                        facts.read = read;
                        state.update_position(new.clone(), facts).map_err(invalid)?;
                    }
                    value = ConditionalFact::select(
                        &state.guards,
                        storage_when,
                        &ConditionalFact::known(Some(new)),
                        &value,
                    )
                    .map_err(guard_error)?;
                    physical = ConditionalFact::select(
                        &state.guards,
                        storage_when,
                        &ConditionalFact::known(Some(*address)),
                        &physical,
                    )
                    .map_err(guard_error)?;
                    if !matches!(movement, Movement::Acquire(c) if !c.retain) {
                        let mut ended = state.position(old).unwrap().clone();
                        ended.initialization = ConditionalFact::known(Initialization::Ended);
                        state.update_position(old.clone(), ended).map_err(invalid)?;
                    }
                }
            }
            state.set_reachable(when).map_err(invalid)?;
            if let Movement::Relocate(activation) = movement {
                state
                    .rehome_binding(destination, binding, activation)
                    .map_err(invalid)?;
            } else {
                state.declare(destination, binding).map_err(invalid)?;
            }
            let kind = match movement {
                Movement::Move | Movement::Relocate(_) | Movement::Carry(_) => ActionKind::Move,
                Movement::Acquire(c) if c.retain => ActionKind::Retain,
                _ => ActionKind::Acquire,
            };
            if !matches!(movement,Movement::Acquire(c) if !c.retain)
                && !matches!(movement, Movement::Relocate(_))
            {
                state
                    .update_binding(
                        source.label,
                        ConditionalFact::known(EncounteredBinding::Consumed),
                    )
                    .map_err(invalid)?;
            }
            let ty = expected.ok_or_else(|| ValidationError::UnknownLabel(source.label))?;
            Ok(EvolvingTransition {
                value: value.clone(),
                actions: vec![EvolvingAction {
                    when,
                    kind,
                    position: value,
                    related: sources,
                    external: ConditionalFact::known(None),
                    ty,
                    region: physical,
                    guards: ConditionalFact::known(vec![]),
                    constant: None,
                    copied_from: ConditionalFact::known(None),
                }],
            })
        });
        match outcome {
            Ok(value) => {
                self.ids.commit(checkpoint);
                Ok(value)
            }
            Err(error) => {
                self.ids.rollback(checkpoint);
                Err(error)
            }
        }
    }

    fn evolving_inherited_read(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
        contracted: bool,
    ) -> Result<GuardId, ValidationError> {
        if contracted {
            Ok(state.guards.truth())
        } else {
            state
                .position_read_when(position, self.ids, self.types)
                .map_err(invalid)
        }
    }

    /// Copy independent fields and rename contained ownership positions. This
    /// never reads a concrete world or adds a new child restitution obligation.
    pub(super) fn copy_evolving_structure(
        &self,
        state: &mut EvolvingScopeState,
        from: &OwnershipPosition,
        to: &OwnershipPosition,
        rename_root: bool,
    ) -> Result<(), ValidationError> {
        self.copy_evolving_structure_inner(state, from, to, rename_root, true)
    }

    /// Boundary rebasing may visit a partial owner. Below a wholly borrowed
    /// node, the active holder already owns the current descendants; its ending
    /// predecessor retains only a shadow schema, not those live child entries.
    pub(super) fn copy_evolving_boundary_structure(
        &self,
        state: &mut EvolvingScopeState,
        from: &OwnershipPosition,
        to: &OwnershipPosition,
    ) -> Result<(), ValidationError> {
        self.copy_evolving_structure_inner(state, from, to, false, false)
    }

    fn copy_evolving_structure_inner(
        &self,
        state: &mut EvolvingScopeState,
        from: &OwnershipPosition,
        to: &OwnershipPosition,
        rename_root: bool,
        follow_suspended: bool,
    ) -> Result<(), ValidationError> {
        if from == to {
            return Ok(());
        }
        let when = state.reachable();
        let descendants = if follow_suspended {
            when
        } else {
            let active = state.position_active_when(from).map_err(invalid)?;
            state.guards.and(when, active).map_err(guard_error)?
        };
        let facts = state
            .position(from)
            .ok_or_else(|| ValidationError::DanglingTarget(from.clone()))?
            .clone();
        let fields: std::collections::BTreeSet<_> = state
            .structural_fields(from)
            .into_iter()
            .chain(state.structural_fields(to))
            .collect();
        let children = state.child_fields(from);
        if rename_root {
            let live = facts
                .initialization
                .predicate(&mut state.guards, |v| *v != Initialization::Ended)
                .map_err(guard_error)?;
            let live = state.guards.and(when, live).map_err(guard_error)?;
            let regions = state.structural(from, StructuralField::Region);
            for (region_when, region) in regions
                .guarded_values(&mut state.guards, live)
                .map_err(guard_error)?
            {
                let StructuralValue::Region(Some(region)) = region else {
                    return Err(ValidationError::DanglingTarget(from.clone()));
                };
                let root = state
                    .stack(region)
                    .ok_or_else(|| ValidationError::DanglingTarget(from.clone()))?;
                let renamed = state
                    .stacks
                    .relabel_member_when(&mut state.guards, root, from, to, region_when)
                    .map_err(|e| invalid(e.into()))?;
                state.set_reachable(region_when).map_err(invalid)?;
                state
                    .update_stack(region.clone(), renamed)
                    .map_err(invalid)?;
            }
            state.set_reachable(when).map_err(invalid)?;
        }
        state.update_position(to.clone(), facts).map_err(invalid)?;
        for field in fields {
            if matches!(field, StructuralField::Resource(_)) {
                // Memberships are retargeted below. Clear the destination on
                // precisely the copied reach first: a previous value at this
                // logical position must not lend its resources to the new one.
                // update_structural preserves the complementary branch.
                state.update_structural(to.clone(), field,
                    ConditionalFact::known(StructuralValue::Resource(None)))
                    .map_err(invalid)?;
                continue;
            }
            let value = state.structural(from, field.clone());
            state
                .update_structural(to.clone(), field, value)
                .map_err(invalid)?;
        }
        for component in children {
            let mut present = state
                .structural_flag(from, StructuralField::Child(component))
                .map_err(invalid)?;
            if let Component::Alternative(tag, _) = component {
                let possible = state
                    .structural_flag(from, StructuralField::Alternative(tag))
                    .map_err(invalid)?;
                present = state.guards.and(present, possible).map_err(guard_error)?;
            }
            let child_when = state
                .guards
                .and(descendants, present)
                .map_err(guard_error)?;
            if state.guards.is_false(child_when).map_err(guard_error)? {
                continue;
            }
            let mut old = from.clone();
            old.path.push(component);
            let mut new = to.clone();
            new.path.push(component);
            state.set_reachable(child_when).map_err(invalid)?;
            self.copy_evolving_structure_inner(state, &old, &new, true, follow_suspended)?;
        }
        for field in state.structural_fields(from) {
            let StructuralField::Resource(region) = &field else { continue; };
            let memberships = state.structural(from, field.clone());
            for (under, value) in memberships.guarded_values(&mut state.guards, descendants).map_err(guard_error)? {
                let StructuralValue::Resource(Some(old)) = value else { continue; };
                let new = OwnershipPosition { scope: to.scope, owner: to.owner, address: old.address, path: old.path.clone() };
                state.set_reachable(under).map_err(invalid)?;
                self.copy_evolving_structure_inner(state, old, &new, true, follow_suspended)?;
                state.update_structural(to.clone(), StructuralField::Resource(region.clone()),
                    ConditionalFact::known(StructuralValue::Resource(Some(new)))).map_err(invalid)?;
            }
        }
        state.set_reachable(when).map_err(invalid)?;
        Ok(())
    }
}
