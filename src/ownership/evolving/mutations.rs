//! Checked application of the AST's direct record updates to the existing
//! evolving ledger. Saved node operands are installed by typed lowering once;
//! application neither asks Program to resolve anything nor enters a callee.
//! No proof recorder, instruction history or memory consumer is involved.

use super::access::{guard_error, invalid};
use super::*;
use crate::ast::NodeId;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub(super) struct MutationSite {
    location: MutationLocation,
    shape: ValueShape,
    origin: LabelOrigin,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum MutationLocation {
    Place(Place),
    // An evaluated primitive operand, not an extra executable slot or owner.
    Region(Region),
}
impl MutationSite {
    fn place(&self) -> Result<&Place, ValidationError> {
        match &self.location {
            MutationLocation::Place(place) => Ok(place),
            _ => Err(gap("this field update requires a saved slot")),
        }
    }
    fn present(&self, state: &EvolvingScopeState) -> bool {
        match &self.location {
            MutationLocation::Place(place) => state.slot(place.slot).is_some(),
            MutationLocation::Region(region) => state.binding(region.label).is_some(),
        }
    }
    fn destination(&self, engine: &mut Engine<'_>) -> Result<LabelId, ValidationError> {
        match &self.location {
            MutationLocation::Place(place) if place.path.is_empty() => {
                Ok(engine.ids.fresh_label(self.origin))
            }
            MutationLocation::Region(region) if region.path.is_empty() => Ok(region.label),
            _ => Err(gap("receiving owner requires a whole binding")),
        }
    }
    fn bind(&self, state: &mut EvolvingScopeState, label: LabelId) -> Result<(), ValidationError> {
        match &self.location {
            MutationLocation::Place(place) => {
                state.bind_slot(place.slot, Some(label)).map_err(invalid)
            }
            MutationLocation::Region(region) if region.label == label => Ok(()),
            _ => Err(gap("receiving owner differs from its evaluated binding")),
        }
    }
}

fn site<'a>(
    state: &'a EvolvingScopeState,
    overrides: &'a HashMap<NodeId, MutationSite>,
    node: NodeId,
) -> Result<&'a MutationSite, ValidationError> {
    overrides
        .get(&node)
        .map(Ok)
        .unwrap_or_else(|| state.mutation_site(node))
}

// Only operands touched by this one atomic batch. Resolve positions before a
// lifecycle edit consumes its input binding. This is discarded at commit, not
// saved as an instruction state or published to another pass.
struct MutationInput {
    operand: ConditionalFact<Option<Operand>>,
    position: ConditionalFact<Option<OwnershipPosition>>,
}

fn gap(message: impl Into<String>) -> ValidationError {
    ValidationError::ImplementationGap(message.into())
}

impl EvolvingScopeState {
    /// Install the saved, concrete operand for this evaluation role. Two occurrences may
    /// select the same slot/path. Repeated evaluation still creates fresh value
    /// identities through the ordinary birth operation, not through this key.
    pub fn register_ownership_node(
        &mut self,
        node: NodeId,
        place: Place,
        shape: ValueShape,
        origin: LabelOrigin,
    ) -> Result<(), ValidationError> {
        if self.transaction_depth != 0 {
            return Err(gap(
                "ownership operand binding cannot change inside a mutation batch",
            ));
        }
        self.frames.last_mut().unwrap().mutation_sites.insert(
            node,
            MutationSite {
                location: MutationLocation::Place(place),
                shape,
                origin,
            },
        );
        Ok(())
    }

    /// Save a block's existing introduced scope. This is a lexical identity,
    /// not a newly invented scope hierarchy or a copy of an ownership frame.
    pub fn register_ownership_scope(
        &mut self,
        node: NodeId,
        scope: crate::ast::ScopeId,
    ) -> Result<(), ValidationError> {
        if self.transaction_depth != 0 {
            return Err(gap("scope metadata cannot change inside a mutation batch"));
        }
        if self
            .mutation_scopes
            .get(&node)
            .is_some_and(|old| *old != scope)
        {
            return Err(gap("conflicting saved scope for ownership block"));
        }
        self.mutation_scopes.insert(node, scope);
        Ok(())
    }

    fn mutation_site(&self, node: NodeId) -> Result<&MutationSite, ValidationError> {
        for frame in self.frames.iter().rev() {
            if let Some(site) = frame.mutation_sites.get(&node) {
                return Ok(site);
            }
            if frame.call_boundary {
                break;
            }
        }
        Err(gap(format!(
            "missing saved ownership operand for node {}",
            node.index()
        )))
    }
}

impl Engine<'_> {
    /// Bind one statically selected RHS batch to evaluated operands. These two
    /// aliases live only for this primitive transaction. They create no hidden
    /// executable slots, copy no scope state, and cannot escape to a later call.
    pub(in crate::ownership) fn apply_rhs_scope_mutation(
        &mut self,
        state: &mut EvolvingScopeState,
        prepared: &PreparedRhsMutation,
        source: &Region,
        destination: LabelId,
    ) -> Result<EvolvingTransition, ValidationError> {
        let aliases = HashMap::from([
            (
                prepared.source,
                MutationSite {
                    location: MutationLocation::Region(source.clone()),
                    shape: ValueShape::leaf(prepared.ty),
                    origin: self
                        .ids
                        .label_origin(source.label)
                        .ok_or(ValidationError::UnknownLabel(source.label))?,
                },
            ),
            (
                prepared.receiver,
                MutationSite {
                    location: MutationLocation::Region(Region::whole(destination)),
                    shape: ValueShape::leaf(prepared.ty),
                    origin: self
                        .ids
                        .label_origin(destination)
                        .ok_or(ValidationError::UnknownLabel(destination))?,
                },
            ),
        ]);
        self.apply_bound_scope_mutation(state, &prepared.mutation, &aliases)
    }
    /// Apply one prepared batch atomically. Values needed by owner-stack edits
    /// are captured before SetBinding changes aliases. Only touched ledger
    /// entries are journaled for rollback, and that journal dies at commit.
    /// Permission checking is deliberately outside this ownership interface.
    pub fn apply_scope_mutation(
        &mut self,
        state: &mut EvolvingScopeState,
        mutation: &OwnershipScopeMutation,
    ) -> Result<EvolvingTransition, ValidationError> {
        self.apply_bound_scope_mutation(state, mutation, &HashMap::new())
    }

    fn apply_bound_scope_mutation(
        &mut self,
        state: &mut EvolvingScopeState,
        mutation: &OwnershipScopeMutation,
        overrides: &HashMap<NodeId, MutationSite>,
    ) -> Result<EvolvingTransition, ValidationError> {
        mutation.ensure_resolved().map_err(|pending| {
            gap(format!(
                "unprepared ownership mutation at {:?}: {}",
                pending.node_id, pending.reason
            ))
        })?;
        if state
            .guards
            .is_false(state.reachable())
            .map_err(guard_error)?
        {
            return Ok(EvolvingTransition::default());
        }
        let mut updates = vec![];
        flatten(mutation, &mut updates);
        let receivers = updates
            .iter()
            .filter_map(|update| match update {
                OwnershipScopeMutation::CreateValue {
                    owner_binding_node_id,
                    ..
                }
                | OwnershipScopeMutation::CreateValueFrom {
                    owner_binding_node_id,
                    ..
                } => Some(*owner_binding_node_id),
                OwnershipScopeMutation::PushOwner {
                    owner_binding_node_id,
                    ..
                } => Some(*owner_binding_node_id),
                OwnershipScopeMutation::ReplaceTopOwner {
                    replacement_binding_node_id,
                    ..
                }
                | OwnershipScopeMutation::ReplaceDefinitiveTopOwner {
                    replacement_binding_node_id,
                    ..
                } => Some(*replacement_binding_node_id),
                _ => None,
            })
            .collect::<std::collections::HashSet<_>>();
        if updates.iter().any(|update| matches!(update, OwnershipScopeMutation::SetBinding { binding_node_id, .. } if !receivers.contains(binding_node_id))) {
            return Err(gap("receiving binding lacks its corresponding birth or owner-stack edit"));
        }
        // AST with headers contain scope entry followed by field edits. Keep
        // that entry outside the primitive journal, retaining its untouched
        // parent frame until the header has committed. No full state is cloned.
        let prefix = updates
            .iter()
            .take_while(|update| matches!(update, OwnershipScopeMutation::SetCurrentScope { .. }))
            .count();
        if updates[prefix..]
            .iter()
            .any(|update| matches!(update, OwnershipScopeMutation::SetCurrentScope { .. }))
        {
            return Err(gap(
                "a scope entry must begin its own scheduled ownership batch",
            ));
        }
        let depth = state.frames.len();
        let next_activation = state.next_activation;
        let cursor = state.cursor().clone();
        let changed_scope = state.changed.contains(&ResourceChange::CurrentScope);
        for update in &updates[..prefix] {
            let OwnershipScopeMutation::SetCurrentScope { scope_node_id } = update else {
                unreachable!()
            };
            let entered = state
                .mutation_scopes
                .get(scope_node_id)
                .copied()
                .ok_or_else(|| {
                    gap(format!(
                        "missing saved introduced scope for node {}",
                        scope_node_id.index()
                    ))
                })
                .and_then(|scope| {
                    state
                        .enter_scope(self.symbols, scope, cursor.clone())
                        .map_err(invalid)
                });
            if let Err(error) = entered {
                rollback_entries(state, depth, next_activation, &cursor, changed_scope);
                return Err(error);
            }
        }
        let updates = &updates[prefix..];
        let result = self.evolving_transaction(state, |engine, state| {
            let mut incoming = HashMap::new();
            let created: std::collections::HashSet<_> = updates
                .iter()
                .filter_map(|m| {
                    if let OwnershipScopeMutation::CreateValue { value_node_id, .. }
                    | OwnershipScopeMutation::CreateValueFrom { value_node_id, .. } = m
                    {
                        Some(*value_node_id)
                    } else {
                        None
                    }
                })
                .collect();
            for update in updates {
                for node in input_nodes(update) {
                    if incoming.contains_key(&node) || created.contains(&node) {
                        continue;
                    }
                    let saved = site(state, overrides, node)?.clone();
                    // A fresh node created earlier in this batch has no incoming
                    // slot yet. It will be resolved from its newly installed slot.
                    if saved.present(state) {
                        let operand =
                            engine.mutation_operands(state, node, &HashMap::new(), overrides)?;
                        let mut position = ConditionalFact::known(None);
                        let when = state.reachable();
                        for (under, value) in operand
                            .guarded_values(&mut state.guards, when)
                            .map_err(guard_error)?
                        {
                            if let Some(Operand::Owned(region)) = value {
                                state.set_reachable(under).map_err(invalid)?;
                                let resolved = engine.resolve_evolving_schema(state, region)?;
                                position = ConditionalFact::select(
                                    &state.guards,
                                    under,
                                    &resolved,
                                    &position,
                                )
                                .map_err(guard_error)?;
                            }
                        }
                        state.set_reachable(when).map_err(invalid)?;
                        incoming.insert(node, MutationInput { operand, position });
                    }
                }
            }
            let mut result = EvolvingTransition::default();
            for update in updates {
                let update = engine.apply_scope_field(state, update, &incoming, overrides)?;
                if update.value.as_known() != Some(&None) {
                    result.value = update.value;
                }
                result.actions.extend(update.actions);
            }
            // SetBinding is the alias half of a birth/handoff/acquisition. It
            // cannot by itself create a second independently usable identifier.
            for update in updates {
                if let OwnershipScopeMutation::SetBinding {
                    binding_node_id, ..
                } = update
                {
                    let saved = site(state, overrides, *binding_node_id)?.clone();
                    let values = engine.mutation_operands(
                        state,
                        *binding_node_id,
                        &HashMap::new(),
                        overrides,
                    )?;
                    let when = state.reachable();
                    for (_, value) in values
                        .guarded_values(&mut state.guards, when)
                        .map_err(guard_error)?
                    {
                        if let Some(Operand::Owned(region)) = value {
                            if engine.ids.label_origin(region.label) != Some(saved.origin) {
                                return Err(gap(
                                    "receiving binding lacks its corresponding owner-stack update",
                                ));
                            }
                        }
                    }
                }
            }
            Ok(result)
        });
        if result.is_err() {
            rollback_entries(state, depth, next_activation, &cursor, changed_scope);
        }
        result
    }

    fn mutation_operands(
        &self,
        state: &mut EvolvingScopeState,
        node: NodeId,
        incoming: &HashMap<NodeId, MutationInput>,
        overrides: &HashMap<NodeId, MutationSite>,
    ) -> Result<ConditionalFact<Option<Operand>>, ValidationError> {
        if let Some(value) = incoming.get(&node) {
            return Ok(value.operand.clone());
        }
        match &site(state, overrides, node)?.location.clone() {
            MutationLocation::Place(place) => self.operand_evolving(state, place),
            MutationLocation::Region(region) => {
                Ok(ConditionalFact::known(Some(Operand::Owned(region.clone()))))
            }
        }
    }

    fn mutation_positions(
        &self,
        state: &mut EvolvingScopeState,
        node: NodeId,
        incoming: &HashMap<NodeId, MutationInput>,
        overrides: &HashMap<NodeId, MutationSite>,
    ) -> Result<ConditionalFact<Option<OwnershipPosition>>, ValidationError> {
        if let Some(value) = incoming.get(&node) {
            return Ok(value.position.clone());
        }
        let values = self.mutation_operands(state, node, incoming, overrides)?;
        let when = state.reachable();
        let mut positions = ConditionalFact::known(None);
        for (under, value) in values
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            let Some(Operand::Owned(region)) = value else {
                return Err(gap("an ownership stack edit requires an owned operand"));
            };
            state.set_reachable(under).map_err(invalid)?;
            let value = self.resolve_evolving_schema(state, region)?;
            positions = ConditionalFact::select(&state.guards, under, &value, &positions)
                .map_err(guard_error)?;
        }
        state.set_reachable(when).map_err(invalid)?;
        Ok(positions)
    }

    fn apply_scope_field(
        &mut self,
        state: &mut EvolvingScopeState,
        update: &OwnershipScopeMutation,
        incoming: &HashMap<NodeId, MutationInput>,
        overrides: &HashMap<NodeId, MutationSite>,
    ) -> Result<EvolvingTransition, ValidationError> {
        use OwnershipScopeMutation as M;
        let when = state.reachable();
        let mut result = EvolvingTransition::default();
        match update {
            M::CreateValueFrom {
                value_node_id,
                owner_binding_node_id,
                source_value_node_id,
            } => {
                let target = site(state, overrides, *owner_binding_node_id)?.clone();
                let output = site(state, overrides, *value_node_id)?.clone();
                if value_node_id == source_value_node_id
                    || owner_binding_node_id == source_value_node_id
                {
                    return Err(ValidationError::SelfAssignment);
                }
                if let MutationLocation::Place(place) = &target.location {
                    self.vacant_evolving_slot(state, place.slot)?;
                }
                if output.location != target.location {
                    if let MutationLocation::Place(place) = &output.location {
                        self.vacant_evolving_slot(state, place.slot)?;
                    }
                }
                if output.shape.ty != target.shape.ty {
                    return Err(ValidationError::TypeMismatch {
                        expected: target.shape.ty,
                        actual: output.shape.ty,
                    });
                }
                let source =
                    self.mutation_operands(state, *source_value_node_id, incoming, overrides)?;
                let label = target.destination(self)?;
                for (under, value) in source
                    .guarded_values(&mut state.guards, when)
                    .map_err(guard_error)?
                {
                    state.set_reachable(under).map_err(invalid)?;
                    let Some(Operand::Owned(source)) = value else {
                        return Err(gap("scalar birth requires an evaluated owned source"));
                    };
                    let copied = self.copy_evolving(state, source, label)?;
                    if copied
                        .actions
                        .last()
                        .is_none_or(|action| action.ty != target.shape.ty)
                    {
                        return Err(ValidationError::TypeMismatch {
                            expected: target.shape.ty,
                            actual: copied
                                .actions
                                .last()
                                .map_or(target.shape.ty, |action| action.ty),
                        });
                    }
                    target.bind(state, label)?;
                    output.bind(state, label)?;
                    result.value =
                        ConditionalFact::select(&state.guards, under, &copied.value, &result.value)
                            .map_err(guard_error)?;
                    result.actions.extend(copied.actions);
                }
            }
            M::CreateValue {
                value_node_id,
                owner_binding_node_id,
            } => {
                let value = site(state, overrides, *value_node_id)?.clone();
                let owner = site(state, overrides, *owner_binding_node_id)?.clone();
                if !value.place()?.path.is_empty() || !owner.place()?.path.is_empty() {
                    return Err(gap(
                        "fresh ownership values require prepared whole result slots",
                    ));
                }
                result = self.bind_value_evolving(
                    state,
                    owner.place()?.slot,
                    owner.origin,
                    &ValueInit::Fresh(value.shape.clone()),
                )?;
                let label = state
                    .slot(owner.place()?.slot)
                    .cloned()
                    .ok_or_else(|| gap("missing created owner"))?;
                for (under, binding) in label
                    .guarded_values(&mut state.guards, when)
                    .map_err(guard_error)?
                {
                    state.set_reachable(under).map_err(invalid)?;
                    state
                        .bind_slot_value(value.place()?.slot, binding.clone())
                        .map_err(invalid)?;
                }
            }
            M::SetBinding {
                binding_node_id,
                value_node_id,
                state: phase,
            } => {
                if *phase != OwnershipBindingState::Live {
                    return Err(gap("non-live binding updates must use SetBindingState"));
                }
                let target = site(state, overrides, *binding_node_id)?.place()?.clone();
                if !target.path.is_empty() {
                    return Err(gap(
                        "selected destination needs prepared component initialization updates",
                    ));
                }
                let values = self.mutation_operands(state, *value_node_id, incoming, overrides)?;
                for (under, value) in values
                    .guarded_values(&mut state.guards, when)
                    .map_err(guard_error)?
                {
                    state.set_reachable(under).map_err(invalid)?;
                    if let Some(old) = state.slot(target.slot).cloned() {
                        for (_, old) in old
                            .guarded_values(&mut state.guards, under)
                            .map_err(guard_error)?
                        {
                            if *old != SlotValue::Vacant
                                && !matches!((old, value), (SlotValue::Owned(a), Some(Operand::Owned(b))) if *a == b.label && self.ids.label_origin(*a) == Some(site(state, overrides, *binding_node_id)?.origin))
                            {
                                return Err(gap(
                                    "receiving binding must end before a new possession is installed",
                                ));
                            }
                        }
                    }
                    match value {
                        Some(Operand::Owned(region)) if region.path.is_empty() => {
                            state
                                .bind_slot(target.slot, Some(region.label))
                                .map_err(invalid)?;
                        }
                        Some(Operand::Constant(value)) => {
                            self.bind_constant_evolving(state, target.slot, *value)?
                        }
                        Some(Operand::Owned(_)) => {} // The following stack edit installs the exact partial holder.
                        _ => return Err(gap("missing source for receiving binding")),
                    }
                }
            }
            M::ReplaceTopOwner {
                value_node_id,
                expected_binding_node_id,
                replacement_binding_node_id,
            }
            | M::ReplaceDefinitiveTopOwner {
                value_node_id,
                expected_binding_node_id,
                replacement_binding_node_id,
            }
            | M::PushOwner {
                value_node_id,
                restitution_binding_node_id: expected_binding_node_id,
                owner_binding_node_id: replacement_binding_node_id,
                ..
            } => {
                let sources = self.mutation_operands(state, *value_node_id, incoming, overrides)?;
                let expected =
                    self.mutation_operands(state, *expected_binding_node_id, incoming, overrides)?;
                if sources != expected {
                    return Err(gap(
                        "owner update does not identify its actual predecessor operand",
                    ));
                }
                let target = site(state, overrides, *replacement_binding_node_id)?.clone();
                if site(state, overrides, *value_node_id)?.location == target.location {
                    return Err(ValidationError::SelfAssignment);
                }
                let label = target.destination(self)?;
                for (under, value) in sources
                    .guarded_values(&mut state.guards, when)
                    .map_err(guard_error)?
                {
                    state.set_reachable(under).map_err(invalid)?;
                    let Some(Operand::Owned(source)) = value else {
                        return Err(gap("owner update cannot acquire an immutable constant"));
                    };
                    let moved = match update {
                        M::PushOwner { read, .. } => self.transfer_evolving(
                            state,
                            source,
                            label,
                            crate::types::ParameterContract {
                                retain: false,
                                read: *read,
                                send: false,
                            },
                        )?,
                        M::ReplaceDefinitiveTopOwner { .. } => self.transfer_evolving(
                            state,
                            source,
                            label,
                            crate::types::ParameterContract {
                                retain: true,
                                read: false,
                                send: false,
                            },
                        )?,
                        _ => self.move_evolving(state, source, label)?,
                    };
                    result.value =
                        ConditionalFact::select(&state.guards, under, &moved.value, &result.value)
                            .map_err(guard_error)?;
                    result.actions.extend(moved.actions);
                    target.bind(state, label)?;
                }
            }
            M::SetBindingState {
                binding_node_id,
                state: phase,
            } => {
                let values =
                    self.mutation_operands(state, *binding_node_id, incoming, overrides)?;
                for (under, value) in values
                    .guarded_values(&mut state.guards, when)
                    .map_err(guard_error)?
                {
                    state.set_reachable(under).map_err(invalid)?;
                    let Some(Operand::Owned(region)) = value else {
                        return Err(gap("binding lifecycle requires an owned binding"));
                    };
                    if !region.path.is_empty() {
                        return Err(gap("binding lifecycle cannot erase a selected component"));
                    }
                    if *phase == OwnershipBindingState::Live {
                        return Err(gap(
                            "ended bindings cannot be revived by a lifecycle update",
                        ));
                    }
                    let active = state.active_when(region.label).map_err(invalid)?;
                    let overlap = state.guards.and(under, active).map_err(guard_error)?;
                    if !state.guards.is_false(overlap).map_err(guard_error)? {
                        return Err(gap(
                            "a live top must be handed off or finalized before its binding ends",
                        ));
                    }
                    let positions = incoming
                        .get(binding_node_id)
                        .ok_or_else(|| gap("missing ending binding's incoming position"))?
                        .position
                        .clone();
                    for (at, position) in positions
                        .guarded_values(&mut state.guards, under)
                        .map_err(guard_error)?
                    {
                        if let Some(position) = position {
                            self.require_removed_mutation_owner(state, position, at)?;
                        }
                    }
                    let next = if *phase == OwnershipBindingState::Consumed {
                        EncounteredBinding::Consumed
                    } else {
                        EncounteredBinding::Ended
                    };
                    state
                        .update_binding(region.label, ConditionalFact::known(next))
                        .map_err(invalid)?;
                    if *phase == OwnershipBindingState::Ended
                        && matches!(
                            self.ids.label_origin(region.label),
                            Some(LabelOrigin::Temporary(_))
                        )
                    {
                        if let MutationLocation::Place(place) =
                            &site(state, overrides, *binding_node_id)?.location
                        {
                            state.bind_slot(place.slot, None).map_err(invalid)?;
                        }
                    }
                }
            }
            M::SetBooleanValue {
                value_node_id,
                value,
            } => {
                let values = self.mutation_operands(state, *value_node_id, incoming, overrides)?;
                for (under, value_operand) in values
                    .guarded_values(&mut state.guards, when)
                    .map_err(guard_error)?
                {
                    state.set_reachable(under).map_err(invalid)?;
                    let Some(Operand::Owned(region)) = value_operand else {
                        return Err(gap("Boolean value update requires an owned result"));
                    };
                    self.set_boolean_evolving(state, region, *value)?;
                }
            }
            M::SetBooleanValueFrom {
                value_node_id,
                source_value_node_id,
            } => {
                let current = HashMap::new();
                for node in [source_value_node_id, value_node_id] {
                    let values = self.mutation_operands(
                        state,
                        *node,
                        if node == source_value_node_id {
                            incoming
                        } else {
                            &current
                        },
                        overrides,
                    )?;
                    for (under, value) in values
                        .guarded_values(&mut state.guards, when)
                        .map_err(guard_error)?
                    {
                        state.set_reachable(under).map_err(invalid)?;
                        if let Some(Operand::Owned(region)) = value {
                            self.resolve_evolving(state, region, false)?;
                        }
                    }
                    state.set_reachable(when).map_err(invalid)?;
                }
                let source =
                    self.mutation_positions(state, *source_value_node_id, incoming, overrides)?;
                let target =
                    self.mutation_positions(state, *value_node_id, &HashMap::new(), overrides)?;
                let a = self.evolving_storage(state, &source, when)?;
                let b = self.evolving_storage(state, &target, when)?;
                self.copy_evolving_boolean(state, &a, &b)?;
            }
            M::SetReadRestriction { binding_node_id } => {
                let positions =
                    self.mutation_positions(state, *binding_node_id, &HashMap::new(), overrides)?;
                for (under, position) in positions
                    .guarded_values(&mut state.guards, when)
                    .map_err(guard_error)?
                {
                    state.set_reachable(under).map_err(invalid)?;
                    let position = position
                        .as_ref()
                        .ok_or_else(|| gap("missing read holder"))?;
                    let mut facts = state
                        .position(position)
                        .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?
                        .clone();
                    facts.read = state.guards.truth();
                    state
                        .update_position(position.clone(), facts)
                        .map_err(invalid)?;
                }
            }
            M::PopOwner {
                value_node_id,
                expected_binding_node_id,
            } => {
                let positions =
                    self.mutation_positions(state, *value_node_id, incoming, overrides)?;
                let expected =
                    self.mutation_positions(state, *expected_binding_node_id, incoming, overrides)?;
                if positions != expected {
                    return Err(gap("pop does not identify its actual selected owner"));
                }
                for (under, position) in positions
                    .guarded_values(&mut state.guards, when)
                    .map_err(guard_error)?
                {
                    state.set_reachable(under).map_err(invalid)?;
                    let position = position
                        .as_ref()
                        .ok_or_else(|| gap("missing selected top"))?;
                    let available = state
                        .position_available_when(position, self.ids)
                        .map_err(invalid)?;
                    if !state
                        .guards
                        .implies(under, available)
                        .map_err(guard_error)?
                    {
                        return Err(gap("cannot pop an unavailable value"));
                    }
                    let regions = state.structural(position, StructuralField::Region);
                    for (at, region) in regions
                        .guarded_values(&mut state.guards, under)
                        .map_err(guard_error)?
                    {
                        let StructuralValue::Region(Some(region)) = region else {
                            return Err(gap("missing selected region"));
                        };
                        let root = state
                            .stack(region)
                            .ok_or_else(|| gap("missing selected stack"))?;
                        let predecessor = state
                            .stacks
                            .predecessor(&mut state.guards, root, position, at)
                            .map_err(|e| invalid(e.into()))?;
                        for (under, target) in predecessor
                            .guarded_values(&mut state.guards, at)
                            .map_err(guard_error)?
                        {
                            state.set_reachable(under).map_err(invalid)?;
                            if *target == ConditionalTop::Empty {
                                let ty = self
                                    .ids
                                    .address(position.address)
                                    .ok_or(StateError::InvalidAddress(position.address))?
                                    .ty;
                                if !self.is_scalar(ty) || !state.child_fields(position).is_empty() {
                                    return Err(gap(
                                        "non-scalar destruction requires its prepared finalization",
                                    ));
                                }
                                let top = state
                                    .stacks
                                    .pop_when(&mut state.guards, root, position, under)
                                    .map_err(|e| invalid(e.into()))?;
                                state.update_stack(region.clone(), top).map_err(invalid)?;
                            } else {
                                let label = self
                                    .ids
                                    .owner_label(position.owner)
                                    .ok_or_else(|| gap("missing ending holder"))?;
                                self.restore_evolving(
                                    state,
                                    &Region {
                                        label,
                                        path: position.path.clone(),
                                    },
                                )?;
                            }
                        }
                    }
                }
            }
            M::SetValueInitialization {
                value_node_id,
                initialization,
            } => {
                let positions =
                    self.mutation_positions(state, *value_node_id, incoming, overrides)?;
                for (under, position) in positions
                    .guarded_values(&mut state.guards, when)
                    .map_err(guard_error)?
                {
                    state.set_reachable(under).map_err(invalid)?;
                    let position = position
                        .as_ref()
                        .ok_or_else(|| gap("missing ending value"))?;
                    if *initialization != Initialization::Ended
                        || !state.child_fields(position).is_empty()
                    {
                        return Err(gap(
                            "initialization completion requires its prepared structural updates",
                        ));
                    }
                    let active = state.position_active_when(position).map_err(invalid)?;
                    let overlap = state.guards.and(under, active).map_err(guard_error)?;
                    if !state.guards.is_false(overlap).map_err(guard_error)? {
                        return Err(gap("value cannot end while its owner is active"));
                    }
                    self.require_removed_mutation_owner(state, position, under)?;
                    let mut facts = state
                        .position(position)
                        .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?
                        .clone();
                    facts.initialization = ConditionalFact::known(*initialization);
                    state
                        .update_position(position.clone(), facts)
                        .map_err(invalid)?;
                }
            }
            M::Batch(_) | M::SetCurrentScope { .. } | M::Unresolved(_) => {
                unreachable!("prepared field edit")
            }
        }
        state.set_reachable(when).map_err(invalid)?;
        Ok(result)
    }

    /// An inactive predecessor is not a dead binding. Its selected position
    /// must have left the stack before lifecycle metadata can be discarded.
    fn require_removed_mutation_owner(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
        when: GuardId,
    ) -> Result<(), ValidationError> {
        for (under, region) in state
            .structural(position, StructuralField::Region)
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            let StructuralValue::Region(Some(region)) = region else {
                return Err(gap("missing ending region"));
            };
            let root = state
                .stack(region)
                .ok_or_else(|| gap("missing ending stack"))?;
            let member = state
                .stacks
                .contains_when(&mut state.guards, root, position)
                .map_err(|e| invalid(e.into()))?;
            let overlap = state.guards.and(under, member).map_err(guard_error)?;
            if !state.guards.is_false(overlap).map_err(guard_error)? {
                return Err(gap("cannot end a masked restitution destination"));
            }
        }
        Ok(())
    }
}

fn flatten<'a>(
    mutation: &'a OwnershipScopeMutation,
    updates: &mut Vec<&'a OwnershipScopeMutation>,
) {
    if let OwnershipScopeMutation::Batch(children) = mutation {
        for child in children {
            flatten(child, updates);
        }
    } else {
        updates.push(mutation);
    }
}

fn rollback_entries(
    state: &mut EvolvingScopeState,
    depth: usize,
    next_activation: usize,
    cursor: &InstructionCursor,
    changed_scope: bool,
) {
    for frame in &state.frames[depth..] {
        state
            .changed
            .remove(&ResourceChange::Activation(frame.activation));
    }
    state.frames.truncate(depth);
    state.next_activation = next_activation;
    state.cursor = cursor.clone();
    if !changed_scope {
        state.changed.remove(&ResourceChange::CurrentScope);
    }
}

fn input_nodes(m: &OwnershipScopeMutation) -> Vec<NodeId> {
    use OwnershipScopeMutation as M;
    match m {
        M::CreateValueFrom {
            source_value_node_id,
            ..
        } => vec![*source_value_node_id],
        M::CreateValue { .. } | M::SetCurrentScope { .. } | M::Batch(_) | M::Unresolved(_) => {
            vec![]
        }
        M::SetBinding { value_node_id, .. }
        | M::SetBooleanValue { value_node_id, .. }
        | M::SetValueInitialization { value_node_id, .. } => vec![*value_node_id],
        M::SetBindingState {
            binding_node_id, ..
        }
        | M::SetReadRestriction { binding_node_id } => vec![*binding_node_id],
        M::SetBooleanValueFrom {
            value_node_id,
            source_value_node_id,
        } => vec![*value_node_id, *source_value_node_id],
        M::ReplaceTopOwner {
            value_node_id,
            expected_binding_node_id,
            ..
        }
        | M::ReplaceDefinitiveTopOwner {
            value_node_id,
            expected_binding_node_id,
            ..
        }
        | M::PopOwner {
            value_node_id,
            expected_binding_node_id,
        } => vec![*value_node_id, *expected_binding_node_id],
        M::PushOwner {
            value_node_id,
            restitution_binding_node_id,
            ..
        } => vec![*value_node_id, *restitution_binding_node_id],
    }
}

#[cfg(test)]
mod tests;
