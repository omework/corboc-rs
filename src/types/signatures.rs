use super::TypeId;
use crate::{ast::NodeId, symbol::SymbolId};
use std::collections::HashMap;

/// Saved allowed types for a generic declaration. IDs refer to the semantic
/// type table; later checking substitutes them without revisiting syntax.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeRestriction {
    pub declaration: NodeId,
    pub alternatives: Vec<TypeId>,
}

/// A selection whose base is typed; its field paths await partial-field resolution.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PartialTypeSignature {
    pub node_id: NodeId,
    pub base: TypeId,
    pub fields: NodeId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignatureType {
    Resolved(TypeId),
    Partial(PartialTypeSignature),
}
impl SignatureType {
    pub fn type_id(&self) -> Option<TypeId> {
        match self {
            Self::Resolved(ty) => Some(*ty),
            Self::Partial(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ParameterContract {
    pub retain: bool,
    pub read: bool,
    pub send: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParameterSignature {
    pub declaration: NodeId,
    pub symbol: SymbolId,
    pub ty: SignatureType,
    pub contract: ParameterContract,
}

/// Canonical, side-effect-free integer expression. Positions include the
/// receiver. No source spelling or callee body is needed to substitute a key.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AcquisitionKey {
    Input(usize),
    Constant(SymbolId),
    Integer(u64),
    Binary(crate::ast::BinaryOperatorKind, Box<Self>, Box<Self>),
}

/// Provisional position-based return relationship. Positions include an
/// explicit receiver first, then declaration parameters. An empty table is
/// the independent-result default; source locations belong to the signature.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ReturnSource {
    pub parameter: usize,
    /// Declaration identities, never lexical spellings or byte offsets.
    pub fields: Vec<SymbolId>,
    pub partial: bool,
    pub unique: Option<AcquisitionKey>,
}
impl ReturnSource {
    pub fn input(parameter: usize) -> Self {
        Self {
            parameter,
            fields: vec![],
            partial: false,
            unique: None,
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ReturnContract {
    pub alternatives: Vec<Vec<ReturnSource>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionSignature {
    pub declaration: NodeId,
    pub header: NodeId,
    pub symbol: SymbolId,
    pub generic_parameters: Vec<TypeId>,
    pub receiver: Option<ParameterSignature>,
    pub parameters: Vec<ParameterSignature>,
    /// None preserves source omission, which semantically denotes Unit.
    pub return_type: Option<TypeId>,
    pub is_async: bool,
    pub return_annotation: Option<NodeId>,
    pub return_contract: ReturnContract,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariantSignature {
    pub declaration: NodeId,
    pub symbol: SymbolId,
    pub enum_type: TypeId,
    pub payload: Vec<TypeId>,
}

/// The reserved construction destination. It is not a callable argument.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstructorSignature {
    pub declaration: NodeId,
    pub self_value: ParameterSignature,
    pub constructed_type: TypeId,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SignatureTable {
    /// A protocol declaration identifies one typed address field. Actual
    /// return storage is checked separately on every successful body exit.
    pub(crate) dereference_fields: HashMap<NodeId, SymbolId>,
    restrictions: HashMap<SymbolId, TypeRestriction>,
    functions: HashMap<SymbolId, FunctionSignature>,
    constructors: HashMap<NodeId, ConstructorSignature>,
    returns: HashMap<SymbolId, TypeId>,
    parameters: HashMap<SymbolId, ParameterSignature>,
    variants: HashMap<SymbolId, VariantSignature>,
    by_node: HashMap<NodeId, SymbolId>,
    partials: HashMap<NodeId, PartialTypeSignature>,
}
impl SignatureTable {
    pub fn dereference_field(&self, method: NodeId) -> Option<SymbolId> {
        self.dereference_fields.get(&method).copied()
    }
    pub fn restriction(&self, parameter: SymbolId) -> Option<&TypeRestriction> {
        self.restrictions.get(&parameter)
    }
    pub(crate) fn insert_restriction(&mut self, parameter: SymbolId, value: TypeRestriction) {
        self.restrictions.insert(parameter, value);
    }

    pub fn constructor_at(&self, node: NodeId) -> Option<&ConstructorSignature> {
        self.constructors.get(&node)
    }
    pub(crate) fn insert_constructor(&mut self, constructor: ConstructorSignature) {
        self.constructors
            .insert(constructor.declaration, constructor);
    }
    /// Effective semantic result, including Unit for source omission.
    pub fn return_type(&self, symbol: SymbolId) -> Option<TypeId> {
        self.returns.get(&symbol).copied()
    }

    pub fn function(&self, symbol: SymbolId) -> Option<&FunctionSignature> {
        self.functions.get(&symbol)
    }
    pub fn function_at(&self, node: NodeId) -> Option<&FunctionSignature> {
        self.function(*self.by_node.get(&node)?)
    }
    pub fn variant(&self, symbol: SymbolId) -> Option<&VariantSignature> {
        self.variants.get(&symbol)
    }
    pub fn parameter(&self, symbol: SymbolId) -> Option<&ParameterSignature> {
        self.parameters.get(&symbol)
    }
    pub fn partial_type(&self, node: NodeId) -> Option<&PartialTypeSignature> {
        self.partials.get(&node)
    }
    pub fn functions(&self) -> impl ExactSizeIterator<Item = &FunctionSignature> {
        self.functions.values()
    }
    pub fn variants(&self) -> impl ExactSizeIterator<Item = &VariantSignature> {
        self.variants.values()
    }
    pub fn parameters(&self) -> impl ExactSizeIterator<Item = &ParameterSignature> {
        self.parameters.values()
    }
    pub fn partial_types(&self) -> impl ExactSizeIterator<Item = &PartialTypeSignature> {
        self.partials.values()
    }
    pub fn is_empty(&self) -> bool {
        self.restrictions.is_empty()
            && self.functions.is_empty()
            && self.parameters.is_empty()
            && self.variants.is_empty()
            && self.partials.is_empty()
    }
    pub(crate) fn insert_function(&mut self, signature: FunctionSignature, return_type: TypeId) {
        self.returns.insert(signature.symbol, return_type);
        self.by_node.insert(signature.declaration, signature.symbol);
        self.by_node.insert(signature.header, signature.symbol);
        self.functions.insert(signature.symbol, signature);
    }
    pub(crate) fn insert_variant(&mut self, signature: VariantSignature) {
        self.variants.insert(signature.symbol, signature);
    }
    pub(crate) fn insert_parameter(&mut self, signature: ParameterSignature) {
        self.parameters.insert(signature.symbol, signature);
    }
    pub(crate) fn insert_partial(&mut self, signature: PartialTypeSignature) {
        self.partials.insert(signature.node_id, signature);
    }
    pub(crate) fn resolve_partial(&mut self, node: NodeId, base: TypeId, ty: TypeId) {
        for parameter in self.parameters.values_mut() {
            resolve_parameter_partial(parameter, node, base, ty);
        }
        for function in self.functions.values_mut() {
            for parameter in function
                .receiver
                .iter_mut()
                .chain(function.parameters.iter_mut())
            {
                resolve_parameter_partial(parameter, node, base, ty);
            }
        }
    }
}

pub(crate) fn resolve_parameter_partial(
    parameter: &mut ParameterSignature,
    node: NodeId,
    base: TypeId,
    ty: TypeId,
) {
    if matches!(&parameter.ty, SignatureType::Partial(partial) if partial.node_id == node && partial.base == base)
    {
        parameter.ty = SignatureType::Resolved(ty);
    }
}
