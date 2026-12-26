use super::{FieldResolutionTable, FunctionSignature, TypeId};
use crate::{ast::NodeId, symbol::SymbolId};
use std::collections::HashMap;
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemberKind {
    Field,
    Method,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedMember {
    pub node_id: NodeId,
    pub name: NodeId,
    pub receiver: NodeId,
    pub owner: TypeId,
    pub symbol: SymbolId,
    /// Requirement alternatives kept independent; nominal selections have one.
    pub alternatives: Vec<SymbolId>,
    pub kind: MemberKind,
    pub ty: Option<TypeId>,
    pub signature: Option<FunctionSignature>,
    pub type_arguments: Vec<TypeId>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingMember {
    Receiver(NodeId),
    GenericReceiver(TypeId),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeferredMember {
    pub node_id: NodeId,
    pub name: NodeId,
    pub reason: PendingMember,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemberTable {
    /// Ordered implicit receiver calls, keyed by the original member access.
    pub(crate) dereferences: HashMap<NodeId, Vec<super::CallTyping>>,
    pub(crate) baseline: Option<Box<super::inference::InferencePlan>>,
    pub(crate) inference: Option<Box<super::inference::InferencePlan>>,
    pub(crate) resolved: HashMap<NodeId, ResolvedMember>,
    pub(crate) byte_ranges: HashMap<NodeId, super::ByteRangeMember>,
    pub(crate) sequence_queries: std::collections::HashMap<NodeId, super::SequenceQueryMember>,
    pub(crate) sequence_pushes: HashMap<NodeId, super::SequencePushMember>,
    pub(crate) deferred: HashMap<NodeId, DeferredMember>,
    pub(crate) selections: FieldResolutionTable,
}
impl MemberTable {
    pub fn dereferences(&self, node: NodeId) -> &[super::CallTyping] {
        self.dereferences
            .get(&node)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
    pub fn is_primitive(&self, node: NodeId) -> bool {
        self.byte_ranges.contains_key(&node)
            || self.sequence_pushes.contains_key(&node)
            || self.sequence_queries.contains_key(&node)
    }

    pub fn sequence_query(&self, node: NodeId) -> Option<&super::SequenceQueryMember> {
        self.sequence_queries.get(&node)
    }
    pub fn sequence_push(&self, node: NodeId) -> Option<&super::SequencePushMember> {
        self.sequence_pushes.get(&node)
    }
    pub fn byte_range(&self, node: NodeId) -> Option<&super::ByteRangeMember> {
        self.byte_ranges.get(&node)
    }

    pub fn get(&self, node: NodeId) -> Option<&ResolvedMember> {
        self.resolved.get(&node)
    }
    pub fn pending(&self, node: NodeId) -> Option<&DeferredMember> {
        self.deferred.get(&node)
    }
    pub fn resolved(&self) -> impl ExactSizeIterator<Item = &ResolvedMember> {
        self.resolved.values()
    }
    pub fn deferred(&self) -> impl ExactSizeIterator<Item = &DeferredMember> {
        self.deferred.values()
    }
    pub fn selections(&self) -> &FieldResolutionTable {
        &self.selections
    }
    pub fn is_empty(&self) -> bool {
        self.resolved.is_empty()
            && self.deferred.is_empty()
            && self.byte_ranges.is_empty()
            && self.sequence_pushes.is_empty()
            && self.sequence_queries.is_empty()
    }
}
