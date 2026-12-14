use super::{PartialTypeSignature, TypeId};
use crate::{ast::NodeId, symbol::SymbolId};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedField {
    pub node_id: NodeId,
    pub symbol: SymbolId,
    pub owner: TypeId,
    pub ty: TypeId,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedFieldPath {
    pub node_id: NodeId,
    pub fields: Vec<ResolvedField>,
    pub ty: TypeId,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartialTypeResolution {
    pub partial: PartialTypeSignature,
    pub ty: TypeId,
    pub paths: Vec<ResolvedFieldPath>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeferredFieldPath {
    pub node_id: NodeId,
    pub at: NodeId,
    pub ty: TypeId,
    pub prefix: Vec<ResolvedField>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeferredPartialType {
    pub partial: PartialTypeSignature,
    pub paths: Vec<ResolvedFieldPath>,
    pub unresolved: Vec<DeferredFieldPath>,
}

/// A source selection may resolve differently for each instantiated base type.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldResolutionTable {
    pub(crate) resolved: HashMap<(NodeId, TypeId), PartialTypeResolution>,
    pub(crate) deferred: HashMap<(NodeId, TypeId), DeferredPartialType>,
    pub(crate) fields: HashMap<(NodeId, TypeId), ResolvedField>,
    pub(crate) member_types: HashMap<(TypeId, SymbolId), TypeId>,
}
impl FieldResolutionTable {
    pub fn partial_type(&self, node: NodeId, base: TypeId) -> Option<&PartialTypeResolution> {
        self.resolved.get(&(node, base))
    }
    pub fn deferred_partial(&self, node: NodeId, base: TypeId) -> Option<&DeferredPartialType> {
        self.deferred.get(&(node, base))
    }
    pub fn field(&self, node: NodeId, base: TypeId) -> Option<&ResolvedField> {
        self.fields.get(&(node, base))
    }
    pub fn member_type(&self, owner: TypeId, symbol: SymbolId) -> Option<TypeId> {
        self.member_types.get(&(owner, symbol)).copied()
    }
    pub fn resolved_partials(&self) -> impl ExactSizeIterator<Item = &PartialTypeResolution> {
        self.resolved.values()
    }
    pub fn deferred_partials(&self) -> impl ExactSizeIterator<Item = &DeferredPartialType> {
        self.deferred.values()
    }
    pub fn is_empty(&self) -> bool {
        self.resolved.is_empty()
            && self.deferred.is_empty()
            && self.fields.is_empty()
            && self.member_types.is_empty()
    }
}
