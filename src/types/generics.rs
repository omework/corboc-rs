use super::{
    FunctionSignature, SignatureType, Type, TypeId, TypeTable, TypeTableError, VariantSignature,
};
use crate::{ast::NodeId, symbol::SymbolId};
use std::collections::HashMap;
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TypeKind {
    Type,
    Constructor(Vec<TypeKind>),
}

/// Simultaneous, capture-free replacement of declaration symbols. Replacement
/// values are already in the caller's context and are not substituted again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Substitution {
    bindings: HashMap<SymbolId, TypeId>,
}
impl Substitution {
    pub fn get(&self, symbol: SymbolId) -> Option<TypeId> {
        self.bindings.get(&symbol).copied()
    }
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (SymbolId, TypeId)> + '_ {
        self.bindings.iter().map(|(&s, &t)| (s, t))
    }
    pub(crate) fn insert(&mut self, symbol: SymbolId, ty: TypeId) {
        self.bindings.insert(symbol, ty);
    }

    pub(crate) fn remove(&mut self, symbol: SymbolId) {
        self.bindings.remove(&symbol);
    }
    /// Pure type-data operation for later analyses producing new types. It runs
    /// no compiler pass. A failure leaves the supplied table unchanged.
    pub fn apply(&self, table: &mut TypeTable, ty: TypeId) -> Result<TypeId, SubstitutionError> {
        let mut draft = table.clone();
        let result = self.apply_inner(&mut draft, ty, &mut HashMap::new())?;
        *table = draft;
        Ok(result)
    }
    pub(crate) fn apply_inner(
        &self,
        table: &mut TypeTable,
        ty: TypeId,
        memo: &mut HashMap<TypeId, TypeId>,
    ) -> Result<TypeId, SubstitutionError> {
        if let Some(&result) = memo.get(&ty) {
            return Ok(result);
        }
        let value = table
            .get(ty)
            .cloned()
            .ok_or(TypeTableError::InvalidType(ty))?;
        let result = match value {
            Type::Callable(mut callable) | Type::Future(mut callable) => {
                let future = matches!(table.get(ty), Some(Type::Future(_)));
                for parameter in &mut callable.parameters {
                    *parameter = self.apply_inner(table, *parameter, memo)?;
                }
                callable.return_type = self.apply_inner(table, callable.return_type, memo)?;
                for (_, argument) in &mut callable.arguments {
                    *argument = self.apply_inner(table, *argument, memo)?;
                }
                for (_, partial) in &mut callable.partial_parameters {
                    partial.base = self.apply_inner(table, partial.base, memo)?;
                }
                callable
                    .generic_parameters
                    .retain(|symbol| self.get(*symbol).is_none());
                table.intern(if future {
                    Type::Future(callable)
                } else {
                    Type::Callable(callable)
                })?
            }
            Type::Unit | Type::Builtin(_) => ty,
            Type::Address(target) => {
                let target = self.apply_inner(table, target, memo)?;
                table.intern(Type::Address(target))?
            }
            Type::Sequence(element) => {
                let element = self.apply_inner(table, element, memo)?;
                table.intern(Type::Sequence(element))?
            }
            Type::Tuple(elements) => {
                let elements = elements
                    .into_iter()
                    .map(|t| self.apply_inner(table, t, memo))
                    .collect::<Result<Vec<_>, _>>()?;
                table.intern(Type::Tuple(elements))?
            }
            Type::Partial { base, fields } => {
                let base = self.apply_inner(table, base, memo)?;
                table.intern(Type::Partial { base, fields })?
            }
            Type::Struct { symbol, arguments }
            | Type::Enum { symbol, arguments }
            | Type::Parameter { symbol, arguments } => {
                let is_parameter = matches!(table.get(ty), Some(Type::Parameter { .. }));
                if is_parameter && arguments.is_empty() && self.get(symbol).is_some() {
                    let replacement = self.get(symbol).unwrap();
                    if table.get(replacement).is_none() {
                        return Err(TypeTableError::InvalidType(replacement).into());
                    }
                    replacement
                } else {
                    let arguments = arguments
                        .into_iter()
                        .map(|t| self.apply_inner(table, t, memo))
                        .collect::<Result<Vec<_>, _>>()?;
                    let head = if is_parameter {
                        self.get(symbol).unwrap_or(ty)
                    } else {
                        ty
                    };
                    let value = match table
                        .get(head)
                        .cloned()
                        .ok_or(TypeTableError::InvalidType(head))?
                    {
                        Type::Struct {
                            symbol,
                            arguments: existing,
                        } if !is_parameter || head == ty || existing.is_empty() => {
                            Type::Struct { symbol, arguments }
                        }
                        Type::Enum {
                            symbol,
                            arguments: existing,
                        } if !is_parameter || head == ty || existing.is_empty() => {
                            Type::Enum { symbol, arguments }
                        }
                        Type::Parameter {
                            symbol,
                            arguments: existing,
                        } if head == ty || existing.is_empty() => {
                            Type::Parameter { symbol, arguments }
                        }
                        _ => return Err(SubstitutionError::NotConstructor(head)),
                    };
                    table.intern(value)?
                }
            }
        };
        memo.insert(ty, result);
        Ok(result)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SubstitutionError {
    Types(TypeTableError),
    NotConstructor(TypeId),
}
impl From<TypeTableError> for SubstitutionError {
    fn from(error: TypeTableError) -> Self {
        Self::Types(error)
    }
}
impl fmt::Display for SubstitutionError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Types(error) => error.fmt(out),
            Self::NotConstructor(ty) => {
                write!(out, "type {} is not an unapplied constructor", ty.index())
            }
        }
    }
}
impl std::error::Error for SubstitutionError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenericApplication {
    pub node_id: NodeId,
    pub ty: TypeId,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeferredGenericApplication {
    pub node_id: NodeId,
    pub arguments: Vec<TypeId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeSpecialization {
    pub ty: TypeId,
    pub substitution: Substitution,
    pub(crate) members: HashMap<SymbolId, TypeId>,
    pub(crate) methods: HashMap<SymbolId, FunctionSignature>,
    pub(crate) variants: HashMap<SymbolId, VariantSignature>,
}
impl TypeSpecialization {
    pub fn member_type(&self, symbol: SymbolId) -> Option<TypeId> {
        self.members.get(&symbol).copied()
    }
    pub fn method(&self, symbol: SymbolId) -> Option<&FunctionSignature> {
        self.methods.get(&symbol)
    }
    pub fn variant(&self, symbol: SymbolId) -> Option<&VariantSignature> {
        self.variants.get(&symbol)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GenericTable {
    pub(crate) kinds: HashMap<SymbolId, TypeKind>,
    pub(crate) specializations: HashMap<TypeId, TypeSpecialization>,
    pub(crate) applications: HashMap<NodeId, GenericApplication>,
    pub(crate) deferred: HashMap<NodeId, DeferredGenericApplication>,
}
impl GenericTable {
    pub fn kind(&self, symbol: SymbolId) -> Option<&TypeKind> {
        self.kinds.get(&symbol)
    }
    pub fn specialization(&self, ty: TypeId) -> Option<&TypeSpecialization> {
        self.specializations.get(&ty)
    }
    pub fn specializations(&self) -> impl ExactSizeIterator<Item = &TypeSpecialization> {
        self.specializations.values()
    }
    pub fn application(&self, node: NodeId) -> Option<&GenericApplication> {
        self.applications.get(&node)
    }
    pub fn deferred_application(&self, node: NodeId) -> Option<&DeferredGenericApplication> {
        self.deferred.get(&node)
    }
    pub fn deferred_applications(
        &self,
    ) -> impl ExactSizeIterator<Item = &DeferredGenericApplication> {
        self.deferred.values()
    }
    pub fn is_empty(&self) -> bool {
        self.kinds.is_empty()
            && self.specializations.is_empty()
            && self.applications.is_empty()
            && self.deferred.is_empty()
    }
    pub(crate) fn resolve_partial(&mut self, node: NodeId, base: TypeId, ty: TypeId) {
        for specialization in self.specializations.values_mut() {
            for method in specialization.methods.values_mut() {
                for parameter in method
                    .receiver
                    .iter_mut()
                    .chain(method.parameters.iter_mut())
                {
                    super::signatures::resolve_parameter_partial(parameter, node, base, ty);
                }
            }
        }
    }
}

pub(crate) fn substitute_signature_type(
    substitution: &Substitution,
    table: &mut TypeTable,
    ty: &mut SignatureType,
    memo: &mut HashMap<TypeId, TypeId>,
) -> Result<(), SubstitutionError> {
    match ty {
        SignatureType::Resolved(ty) => *ty = substitution.apply_inner(table, *ty, memo)?,
        SignatureType::Partial(partial) => {
            partial.base = substitution.apply_inner(table, partial.base, memo)?
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
