//! Semantic type descriptions and canonical storage. Values here link to existing
//! declarations; constructing them never runs parsing or name/type resolution.

use crate::ast::BuiltinTypeKind;
use crate::symbol::SymbolId;
use std::collections::HashMap;
use std::fmt;

pub(crate) mod asynchronous;
mod callables;
pub use callables::{
    CallableTable, CallableType, CallableValue, PendingCallable, StaticResolution,
};
pub(crate) mod compatibility;
mod members;
pub use members::{DeferredMember, MemberKind, MemberTable, PendingMember, ResolvedMember};
mod info;
pub use info::TypeInfo;
mod error_representation;
mod error_sets;
pub use error_representation::{ErrorCase, ErrorCaseId, GeneratedErrorEnum};
pub use error_sets::{
    ErrorEquation, ErrorEquationError, ErrorEquations, ErrorSetId, ErrorSets, ErrorTerm,
    ErrorVariable, ErrorVariableId,
};

pub(crate) mod operations;
mod operators;
pub use operators::{
    DeferredOperator, OperatorInput, OperatorKind, OperatorTypeTable, OperatorTyping,
    PendingOperator,
};
mod expressions;
pub(crate) mod inference;
pub use expressions::{
    DeferredExpression, ExpressionForm, ExpressionTypeTable, NumericLiteralKind,
    NumericLiteralTyping, PendingExpression, TypeLayoutQuery,
};
mod features;
mod fields;
pub use features::{
    FeatureCheck, FeatureEvidence, FeatureKey, FeatureMemberWitness, FeatureStatus, FeatureTable,
    PendingFeature,
};
mod generics;
pub(crate) mod selection;
mod send;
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
pub use send::{SendCheck, SendStatus, SendTable};
pub use signatures::{
    ConstructorSignature, FunctionSignature, ParameterContract, ParameterSignature,
    AcquisitionKey, PartialTypeSignature, ReturnContract, ReturnSource, SignatureTable, SignatureType,
    TypeRestriction, VariantSignature,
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
    Callable(CallableType),
    /// Per-definition generated state: parameters are base input domains;
    /// saved signatures provide partial storage layouts. return_type is awaited output.
    Future(CallableType),
    Unit,
    /// Scoped, immutable binding to the given target type. Only unchecked code may form or inspect one.
    Address(TypeId),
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
    /// A growing sequence with allocation capacity independent of type identity.
    Sequence(TypeId),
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
    InvalidCallableArity { parameters: usize, contracts: usize },
    InvalidCallableProjection(usize),
    ConflictingCallableArgument(SymbolId),
    InvalidPartialBase(TypeId),
    EmptyPartialFields,
    EmptyFieldPath,
}

impl fmt::Display for TypeTableError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConflictingCallableArgument(symbol) => write!(
                out,
                "conflicting callable argument for symbol {}",
                symbol.index()
            ),
            Self::InvalidCallableProjection(index) => {
                write!(out, "invalid callable partial parameter {index}")
            }
            Self::InvalidType(id) => write!(out, "unknown semantic type {}", id.index()),
            Self::InvalidCallableArity {
                parameters,
                contracts,
            } => write!(
                out,
                "callable has {parameters} parameters but {contracts} contracts"
            ),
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
    scoped_declarations: std::collections::BTreeMap<SymbolId, crate::ast::NodeId>,
    read_declarations: std::collections::BTreeMap<SymbolId, crate::ast::NodeId>,
}

impl TypeTable {
    pub(crate) fn declare_read(&mut self, symbol: SymbolId, origin: crate::ast::NodeId) {
        self.read_declarations.insert(symbol, origin);
    }
    /// The declaration qualifier, independent of generic arguments and value/input contracts.
    pub fn read_origin(&self, ty: TypeId) -> Option<crate::ast::NodeId> {
        match self.get(ty)? {
            Type::Struct { symbol, .. } | Type::Enum { symbol, .. } => {
                self.read_declarations.get(symbol).copied()
            }
            Type::Partial { base, .. } => self.read_origin(*base),
            _ => None,
        }
    }
    pub fn is_read(&self, ty: TypeId) -> bool {
        self.read_origin(ty).is_some()
    }

    pub(crate) fn declare_scoped(&mut self, symbol: SymbolId, origin: crate::ast::NodeId) {
        self.scoped_declarations.insert(symbol, origin);
    }
    /// The declaration qualifier, independent of generic arguments and value/input contracts.
    pub fn scoped_origin(&self, ty: TypeId) -> Option<crate::ast::NodeId> {
        match self.get(ty)? {
            Type::Struct { symbol, .. } | Type::Enum { symbol, .. } => {
                self.scoped_declarations.get(symbol).copied()
            }
            Type::Partial { base, .. } => self.scoped_origin(*base),
            _ => None,
        }
    }
    pub fn is_scoped(&self, ty: TypeId) -> bool {
        matches!(self.get(ty), Some(Type::Address(_))) || self.scoped_origin(ty).is_some()
    }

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
        if let Type::Future(future) = &mut ty {
            for parameter in &mut future.parameters {
                if let Some(Type::Partial { base, .. }) = self.get(*parameter) {
                    *parameter = *base;
                }
            }
            future.partial_parameters.clear();
        }
        if let Type::Callable(callable) | Type::Future(callable) = &mut ty {
            callable.arguments.sort_by_key(|&(s, _)| s);
            for pair in callable.arguments.windows(2) {
                if pair[0].0 == pair[1].0 && pair[0].1 != pair[1].1 {
                    return Err(TypeTableError::ConflictingCallableArgument(pair[0].0));
                }
            }
            callable.arguments.dedup();
            callable.partial_parameters.sort_by_key(|(index, _)| *index);
            if callable.parameters.len() != callable.contracts.len() {
                return Err(TypeTableError::InvalidCallableArity {
                    parameters: callable.parameters.len(),
                    contracts: callable.contracts.len(),
                });
            }
            let mut selected = std::collections::HashSet::new();
            for (index, partial) in &callable.partial_parameters {
                if callable.parameters.get(*index) != Some(&partial.base)
                    || !selected.insert(*index)
                {
                    return Err(TypeTableError::InvalidCallableProjection(*index));
                }
            }
            for &child in callable
                .parameters
                .iter()
                .chain(std::iter::once(&callable.return_type))
                .chain(callable.arguments.iter().map(|(_, ty)| ty))
            {
                if self.get(child).is_none() {
                    return Err(TypeTableError::InvalidType(child));
                }
            }
        }
        let children = match &ty {
            Type::Struct { arguments, .. }
            | Type::Enum { arguments, .. }
            | Type::Parameter { arguments, .. } => arguments.as_slice(),
            Type::Tuple(elements) => elements.as_slice(),
            Type::Address(element) | Type::Sequence(element) => std::slice::from_ref(element),
            Type::Partial { base, .. } => std::slice::from_ref(base),
            Type::Unit | Type::Builtin(_) | Type::Callable(_) | Type::Future(_) => &[],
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

pub(crate) mod member_ops;

mod calls;
pub use calls::{CallTable, CallTyping, PendingCall};

pub(crate) mod execution;
pub(crate) mod values;
pub use values::{
    AssignmentTyping, AwaitTyping, IndexTyping, InitializationTyping, IterationTyping,
    QuestionTyping, ValueTable,
};

pub(crate) mod feature_ops;

pub(crate) mod demands;

pub(crate) mod static_ops;

pub(crate) mod callables_capture;

pub(crate) mod byte_ops;
pub use byte_ops::ByteRangeMember;
pub(crate) mod sequence_ops;
pub use sequence_ops::{SequencePushMember, SequenceQueryKind, SequenceQueryMember};
