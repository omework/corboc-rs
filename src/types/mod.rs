//! Semantic type descriptions and canonical storage. Values here link to existing
//! declarations; constructing them never runs parsing or name/type resolution.

use crate::ast::BuiltinTypeKind;
use crate::symbol::SymbolId;
use std::collections::HashMap;
use std::fmt;

mod operators;
pub use operators::{
    DeferredOperator, OperatorInput, OperatorKind, OperatorTypeTable, OperatorTyping,
    PendingOperator,
};
mod expressions;
pub(crate) mod inference;
pub use expressions::{
    DeferredExpression, ExpressionForm, ExpressionTypeTable, NumericLiteralKind,
    NumericLiteralTyping, PendingExpression,
};
mod features;
mod fields;
pub use features::{
    FeatureCheck, FeatureEvidence, FeatureKey, FeatureMemberWitness, FeatureStatus, FeatureTable,
    PendingFeature,
};
mod generics;
pub(crate) mod selection;
mod signatures;
pub use fields::{
    DeferredFieldPath, DeferredPartialType, FieldResolutionTable, PartialTypeResolution,
    ResolvedField, ResolvedFieldPath,
};
pub(crate) use generics::substitute_signature_type;
pub use generics::{
    DeferredGenericApplication, GenericApplication, GenericTable, Substitution, SubstitutionError,
    TypeKind, TypeSpecialization,
};
pub use signatures::{
    FunctionSignature, ParameterContract, ParameterSignature, PartialTypeSignature, SignatureTable,
    SignatureType, VariantSignature,
};

/// An index in one owning type table. Stable until that table is cleared/replaced.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TypeId(usize);

impl TypeId {
    pub const fn new(index: usize) -> Self {
        Self(index)
    }
    pub const fn index(self) -> usize {
        self.0
    }
}

/// A selected field followed by nested fields, using existing declaration symbols.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PartialFieldPath {
    pub fields: Vec<SymbolId>,
}

/// A semantic type's identity, independent of source spelling and usage locations.
/// Nominal types preserve declaration identity; arguments/elements are ordered.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    Unit,
    Builtin(BuiltinTypeKind),
    Struct {
        symbol: SymbolId,
        arguments: Vec<TypeId>,
    },
    Enum {
        symbol: SymbolId,
        arguments: Vec<TypeId>,
    },
    /// Also represents an applied generic constructor declared by an annotation.
    /// T has no arguments; Container<T> has the argument T's semantic TypeId.
    Parameter {
        symbol: SymbolId,
        arguments: Vec<TypeId>,
    },
    Tuple(Vec<TypeId>),
    Partial {
        base: TypeId,
        fields: Vec<PartialFieldPath>,
    },
}

impl Type {
    /// The existing declaration symbol, for a nominal type or generic parameter.
    pub fn symbol(&self) -> Option<SymbolId> {
        match self {
            Self::Struct { symbol, .. }
            | Self::Enum { symbol, .. }
            | Self::Parameter { symbol, .. } => Some(*symbol),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TypeTableError {
    InvalidType(TypeId),
    InvalidTupleArity(usize),
    InvalidPartialBase(TypeId),
    EmptyPartialFields,
    EmptyFieldPath,
}

impl fmt::Display for TypeTableError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidType(id) => write!(out, "unknown semantic type {}", id.index()),
            Self::InvalidTupleArity(count) => {
                write!(out, "tuple type needs at least two elements, got {count}")
            }
            Self::InvalidPartialBase(id) => write!(
                out,
                "semantic type {} is not a named partial-type base",
                id.index()
            ),
            Self::EmptyPartialFields => {
                write!(out, "partial type needs at least one selected field")
            }
            Self::EmptyFieldPath => write!(out, "partial field path cannot be empty"),
        }
    }
}
impl std::error::Error for TypeTableError {}

/// Append-only interning of immutable descriptions. Equal normalized descriptions
/// share an ID. Symbol validity is checked by Program, which owns the declarations.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TypeTable {
    types: Vec<Type>,
    index: HashMap<Type, TypeId>,
}

impl TypeTable {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn len(&self) -> usize {
        self.types.len()
    }
    pub fn is_empty(&self) -> bool {
        self.types.is_empty()
    }
    pub fn get(&self, id: TypeId) -> Option<&Type> {
        self.types.get(id.index())
    }
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (TypeId, &Type)> {
        self.types
            .iter()
            .enumerate()
            .map(|(index, ty)| (TypeId::new(index), ty))
    }

    /// Interns an existing description. All referenced types must already belong
    /// to this table. Failure leaves the table unchanged.
    pub fn intern(&mut self, mut ty: Type) -> Result<TypeId, TypeTableError> {
        let children = match &ty {
            Type::Struct { arguments, .. }
            | Type::Enum { arguments, .. }
            | Type::Parameter { arguments, .. } => arguments.as_slice(),
            Type::Tuple(elements) => elements.as_slice(),
            Type::Partial { base, .. } => std::slice::from_ref(base),
            Type::Unit | Type::Builtin(_) => &[],
        };
        for &child in children {
            if self.get(child).is_none() {
                return Err(TypeTableError::InvalidType(child));
            }
        }
        match &mut ty {
            Type::Tuple(elements) if elements.len() < 2 => {
                return Err(TypeTableError::InvalidTupleArity(elements.len()));
            }
            Type::Partial { base, fields } => {
                if !matches!(
                    self.get(*base),
                    Some(Type::Struct { .. } | Type::Enum { .. } | Type::Parameter { .. })
                ) {
                    return Err(TypeTableError::InvalidPartialBase(*base));
                }
                if fields.is_empty() {
                    return Err(TypeTableError::EmptyPartialFields);
                }
                if fields.iter().any(|path| path.fields.is_empty()) {
                    return Err(TypeTableError::EmptyFieldPath);
                }
                // A field selection is a set. Preserve each nested path's order.
                fields.sort();
                fields.dedup();
            }
            _ => {}
        }
        if let Some(&id) = self.index.get(&ty) {
            return Ok(id);
        }
        let id = TypeId::new(self.types.len());
        self.index.insert(ty.clone(), id);
        self.types.push(ty);
        Ok(id)
    }
}

#[cfg(test)]
mod tests;
