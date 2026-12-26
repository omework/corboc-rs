//! CORE-07 constrains the contents installed in a struct, independently
//! of the expression or call that produced them.
use super::access::{guard_error, invalid};
use super::*;
use crate::symbol::{SymbolId, SymbolKind};

impl Engine<'_> {
    /// Capture slots also use Field projections. Only a declared struct
    /// field makes its stored subtree subject to definitive ownership.
    pub(super) fn containing_field(&self, target: &OwnershipPosition) -> Option<SymbolId> {
        target.path.iter().rev().find_map(|component| {
            let Component::Field(id) = *component else {
                return None;
            };
            (self.symbols.symbol(id)?.kind == SymbolKind::Field).then_some(id)
        })
    }
}

impl EvolvingScopeState {
    /// Check only overlapping guards. An acquisition *from* a field puts
    /// the debt on its new holder, never on the masked field itself.
    pub(super) fn require_owned_field(
        &mut self,
        field: SymbolId,
        values: &ConditionalFact<Option<OwnershipPosition>>,
        when: GuardId,
    ) -> Result<(), ValidationError> {
        let mut pending = Vec::new();
        for (under, value) in values
            .guarded_values(&mut self.guards, when)
            .map_err(guard_error)?
        {
            let position = value.as_ref().ok_or_else(|| {
                ValidationError::ImplementationGap("missing staged field value".into())
            })?;
            pending.push((under, position.clone()));
        }
        self.require_definitive_contents(field, pending)
    }

    /// The acquired root owes restitution to the target itself. Only
    /// obligations introduced *inside* the value could escape on restore.
    pub(super) fn check_field_restitution(
        &mut self,
        field: SymbolId,
        holder: &OwnershipPosition,
        when: GuardId,
    ) -> Result<(), ValidationError> {
        let mut pending = Vec::new();
        self.enqueue_contents(holder, when, &mut pending)?;
        self.require_definitive_contents(field, pending)
    }

    fn require_definitive_contents(
        &mut self,
        field: SymbolId,
        mut pending: Vec<(GuardId, OwnershipPosition)>,
    ) -> Result<(), ValidationError> {
        while let Some((under, position)) = pending.pop() {
            let debt = self.temporary_when(&position, under)?;
            if !self.guards.is_false(debt).map_err(guard_error)? {
                return Err(ValidationError::FieldRestitution(field));
            }
            // A typed address owns its binding. Its acquired target is external
            // storage, not a stored field. The stack still settles that receipt.
            let external = self
                .structural_flag(&position, StructuralField::AddressBinding)
                .map_err(invalid)?;
            let inline = self.guards.not(external).map_err(guard_error)?;
            let inline = self.guards.and(inline, under).map_err(guard_error)?;
            if !self.guards.is_false(inline).map_err(guard_error)? {
                self.enqueue_contents(&position, inline, &mut pending)?;
            }
        }
        Ok(())
    }

    /// Call results can carry an input without naming a physical field.
    /// Include these memberships as well as the selected structural children.
    pub(super) fn enqueue_contents(
        &mut self,
        position: &OwnershipPosition,
        live: GuardId,
        children: &mut Vec<(GuardId, OwnershipPosition)>,
    ) -> Result<(), ValidationError> {
        for membership in self.resource_memberships(position) {
            for (under, member) in membership
                .guarded_values(&mut self.guards, live)
                .map_err(guard_error)?
            {
                if let Some(member) = member {
                    children.push((under, member.clone()));
                }
            }
        }
        for component in self.child_fields(position) {
            let present = self
                .relevant_child_when(position, component)
                .map_err(invalid)?;
            let under = self.guards.and(live, present).map_err(guard_error)?;
            if !self.guards.is_false(under).map_err(guard_error)? {
                let mut child = position.clone();
                child.path.push(component);
                children.push((under, child));
            }
        }
        Ok(())
    }
}
