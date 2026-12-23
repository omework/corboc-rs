//! Immutable operands have an origin and a type, never an ownership address.
//! Materialization explicitly creates an independent value in owned storage.
use super::*;
use crate::symbol::{SymbolId, SymbolKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ConstantOrigin {
    Symbol(SymbolId),
    SpecializedSymbol { symbol: SymbolId, owner: TypeId },
    TypeLayout(crate::types::TypeLayoutQuery),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConstantValue {
    pub origin: ConstantOrigin,
    pub ty: TypeId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operand {
    Constant(ConstantValue),
    Owned(Region),
}

impl Engine<'_> {
    pub(super) fn check_constant_acquisition(
        &self,
        value: ConstantValue,
        contract: crate::types::ParameterContract,
    ) -> Result<(), ValidationError> {
        self.check_constant(value)?;
        if contract.retain {
            return Err(ValidationError::ConstantReadOnly(value));
        }
        Ok(())
    }
    pub(super) fn check_constant_assignment(
        &self,
        value: ConstantValue,
        effect: AssignmentEffect,
    ) -> Result<(), ValidationError> {
        self.check_constant(value)?;
        if effect != AssignmentEffect::Definitive || !self.is_scalar(value.ty) {
            return Err(ValidationError::ConstantAssignment(value));
        }
        Ok(())
    }
    pub(super) fn check_constant(&self, value: ConstantValue) -> Result<(), ValidationError> {
        let valid = match value.origin {
            ConstantOrigin::Symbol(symbol) => self
                .symbols
                .symbol(symbol)
                .is_some_and(|s| s.kind == SymbolKind::Constant),
            ConstantOrigin::SpecializedSymbol { symbol, owner } => {
                self.symbols.symbol(symbol).is_some_and(|constant| {
                    constant.kind == SymbolKind::Constant
                        && self
                            .types
                            .get(owner)
                            .and_then(crate::types::Type::symbol)
                            .and_then(|owner| self.symbols.symbol(owner))
                            .is_some_and(|owner| owner.member_scope == Some(constant.scope_id))
                }) && !crate::types::inference::dependent(self.types, owner)
            }
            ConstantOrigin::TypeLayout(query) => {
                self.types.get(query.target).is_some()
                    && !crate::types::inference::dependent(self.types, query.target)
                    && matches!(
                        self.types.get(value.ty),
                        Some(crate::types::Type::Builtin(
                            crate::ast::BuiltinTypeKind::Usize
                        ))
                    )
            }
        };
        if !valid || self.types.get(value.ty).is_none() {
            return Err(ValidationError::InvalidConstant(value));
        }
        Ok(())
    }
}

#[cfg(test)]
impl CurrentOwnership {
    pub fn operand(&self, place: &Place) -> Result<Operand, ValidationError> {
        if let Some((constant, _)) = self.constants.get(&place.slot) {
            if !place.path.is_empty() {
                return Err(ValidationError::ConstantAssignment(*constant));
            }
            Ok(Operand::Constant(*constant))
        } else {
            self.region(place).map(Operand::Owned)
        }
    }
}

#[cfg(test)]
impl FlowState {
    pub(super) fn bind_constant(&mut self, slot: SlotId, value: ConstantValue) {
        self.facts
            .constants
            .insert(slot, (value, self.facts.path.scopes().len()));
    }
}
