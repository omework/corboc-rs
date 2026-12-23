//! Parent entry conditions saved only immediately before a real child-scope
//! spawn. No ordinary instruction or basic-block entry saves ownership state.
//! The initial clause is exact identity equality. Mixed per-field ownership is
//! refused explicitly until its factored reentry equation is connected; it is
//! never reduced to one case or expanded into complete ownership worlds.
use super::access::{guard_error, invalid};
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership) struct LoopOwnershipState {
    scopes: Vec<(ScopeId, ActivationId, bool)>,
    slots: Vec<(SlotId, SlotValue, Option<EncounteredBinding>)>,
    positions: Vec<LoopPosition>,
    booleans: Vec<(AddressId, Option<GuardId>)>,
    tags: Vec<(AddressId, crate::symbol::SymbolId, GuardId)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LoopPosition {
    position: OwnershipPosition,
    initialization: Initialization,
    initializing: bool,
    read: bool,
    bounds: PositionBounds,
    structure: Vec<(StructuralField, StructuralValue)>,
    predecessor: ConditionalTop<OwnershipPosition>,
    top: ConditionalTop<OwnershipPosition>,
}

pub(in crate::ownership) enum LoopStateError {
    NeedRelation,
    Invalid(ValidationError),
}
impl From<ValidationError> for LoopStateError {
    fn from(error: ValidationError) -> Self {
        Self::Invalid(error)
    }
}
fn gap(message: &str) -> LoopStateError {
    LoopStateError::Invalid(ValidationError::ImplementationGap(format!(
        "live loop state: {message}"
    )))
}

fn one<T: Clone + Eq>(
    arena: &mut GuardArena,
    fact: &ConditionalFact<T>,
    when: GuardId,
) -> Result<T, LoopStateError> {
    let values = fact.guarded_values(arena, when).map_err(guard_error)?;
    let first = values
        .first()
        .ok_or_else(|| gap("missing reachable field"))?
        .1
        .clone();
    if values.iter().any(|(_, value)| *value != &first) {
        return Err(LoopStateError::NeedRelation);
    }
    Ok(first)
}

fn flag(arena: &mut GuardArena, value: GuardId, when: GuardId) -> Result<bool, LoopStateError> {
    if arena.implies(when, value).map_err(guard_error)? {
        return Ok(true);
    }
    let overlap = arena.and(when, value).map_err(guard_error)?;
    if arena.is_false(overlap).map_err(guard_error)? {
        return Ok(false);
    }
    Err(LoopStateError::NeedRelation)
}

impl EvolvingScopeState {
    /// Keep the allowed parent entry context at a cyclic child-scope spawn. Dead temporary
    /// values and vanished child scopes are not current state. Exact surviving
    /// identities, predecessor links, bounds and insertion memberships are kept.
    pub(in crate::ownership) fn loop_ownership_state(
        &mut self,
        ids: &OwnershipIdentities,
    ) -> Result<LoopOwnershipState, LoopStateError> {
        let when = self.reachable();
        let mut visible = BTreeMap::new();
        let mut scopes = vec![];
        for frame in self.frames.iter().rev() {
            scopes.push((frame.scope, frame.activation, frame.call_boundary));
            for (&slot, fact) in &frame.slots {
                visible.entry(slot).or_insert_with(|| fact.clone());
            }
            if frame.call_boundary {
                break;
            }
        }
        let mut slots = vec![];
        let mut pending = BTreeSet::new();
        for (slot, fact) in visible {
            let value = one(&mut self.guards, &fact, when)?;
            if value == SlotValue::Vacant {
                continue;
            }
            let binding = if let SlotValue::Owned(label) = value {
                let fact = self
                    .binding(label)
                    .cloned()
                    .ok_or(ValidationError::UnknownLabel(label))?;
                let binding = one(&mut self.guards, &fact, when)?;
                if let EncounteredBinding::Position { position, .. } = &binding {
                    let available = self
                        .position_available_when(position, ids)
                        .map_err(invalid)?;
                    if !self.guards.implies(when, available).map_err(guard_error)? {
                        return Err(LoopStateError::NeedRelation);
                    }
                    pending.insert(position.clone());
                }
                Some(binding)
            } else {
                None
            };
            slots.push((slot, value, binding));
        }
        let mut seen = BTreeSet::new();
        let mut positions = vec![];
        let mut storage = BTreeSet::new();
        while let Some(position) = pending.pop_first() {
            if !seen.insert(position.clone()) {
                continue;
            }
            let facts = self
                .position(&position)
                .cloned()
                .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?;
            let initialization = one(&mut self.guards, &facts.initialization, when)?;
            let initializing = flag(&mut self.guards, facts.initializing, when)?;
            let read = flag(&mut self.guards, facts.read, when)?;
            let bounds = one(&mut self.guards, &facts.bounds, when)?;
            let mut fields = vec![];
            let mut region = None;
            for field in self.structural_fields(&position) {
                let fact = self.structural(&position, field.clone());
                let value = one(&mut self.guards, &fact, when)?;
                match (&field, &value) {
                    (StructuralField::Child(component), StructuralValue::Flag(true)) => {
                        let relevant = self
                            .relevant_child_when(&position, *component)
                            .map_err(invalid)?;
                        if flag(&mut self.guards, relevant, when)? {
                            let mut child = position.clone();
                            child.path.push(*component);
                            pending.insert(child);
                        }
                    }
                    (StructuralField::Storage, StructuralValue::Storage(Some(address))) => {
                        storage.insert(*address);
                    }
                    (StructuralField::Region, StructuralValue::Region(Some(value))) => {
                        region = Some(value.clone());
                    }
                    _ => {}
                }
                // Absent projection metadata cannot affect the next iteration.
                if !matches!(
                    (&field, &value),
                    (StructuralField::Child(_), StructuralValue::Flag(false))
                        | (
                            StructuralField::StoredConstant(_),
                            StructuralValue::Constant(None)
                        )
                        | (
                            StructuralField::Insertion(_),
                            StructuralValue::Insertion(None)
                        )
                ) {
                    fields.push((field, value));
                }
            }
            let region = region.ok_or_else(|| gap("live position lacks its selected stack"))?;
            let stack = self
                .stack(&region)
                .ok_or_else(|| gap("missing selected stack"))?;
            let predecessor = self
                .stacks
                .member_predecessor(&mut self.guards, stack, &position, when)
                .map_err(|e| invalid(e.into()))?;
            let predecessor = one(&mut self.guards, &predecessor, when)?;
            let top = self
                .stacks
                .top(&mut self.guards, stack)
                .map_err(|e| invalid(e.into()))?;
            let top = one(&mut self.guards, &top, when)?;
            positions.push(LoopPosition {
                position,
                initialization,
                initializing,
                read,
                bounds,
                structure: fields,
                predecessor,
                top,
            });
        }
        positions.sort_by(|a, b| a.position.cmp(&b.position));
        let mut booleans = vec![];
        let mut tags = vec![];
        for address in storage {
            if let Some(value) = self.boolean_values.get(&address).cloned() {
                booleans.push((address, one(&mut self.guards, &value, when)?));
            }
            for (&(a, tag), &value) in &self.enum_tags {
                if a == address {
                    tags.push((a, tag, value));
                }
            }
        }
        tags.sort_by_key(|row| (row.0, row.1));
        Ok(LoopOwnershipState {
            scopes,
            slots,
            positions,
            booleans,
            tags,
        })
    }
}
