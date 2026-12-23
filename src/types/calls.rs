use super::{Substitution, TypeId};
use crate::ast::NodeId;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallTyping {
    pub node_id: NodeId,
    pub callee: NodeId,
    pub declaration: NodeId,
    pub parameters: Vec<TypeId>,
    pub contracts: Vec<super::ParameterContract>,
    pub return_contract: Option<super::ReturnContract>,
    pub return_type: TypeId,
    pub substitution: Substitution,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingCall {
    Callee(NodeId),
    Inference,
    Dependencies(Vec<NodeId>),
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CallTable {
    pub(crate) features: super::FeatureTable,
    pub(crate) baseline: Option<Box<super::inference::InferencePlan>>,
    pub(crate) inference: Option<Box<super::inference::InferencePlan>>,
    pub(crate) resolved: std::collections::HashMap<NodeId, CallTyping>,
    pub(crate) byte_ranges: std::collections::HashMap<NodeId, super::ByteRangeMember>,
    pub(crate) sequence_queries: std::collections::HashMap<NodeId, super::SequenceQueryMember>,
    pub(crate) sequence_pushes: std::collections::HashMap<NodeId, super::SequencePushMember>,
    pub(crate) deferred: std::collections::HashMap<NodeId, PendingCall>,
}
impl CallTable {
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

    pub fn features(&self) -> &super::FeatureTable {
        &self.features
    }
    pub fn get(&self, node: NodeId) -> Option<&CallTyping> {
        self.resolved.get(&node)
    }
    pub fn pending(&self, node: NodeId) -> Option<&PendingCall> {
        self.deferred.get(&node)
    }
    pub fn resolved(&self) -> impl ExactSizeIterator<Item = &CallTyping> {
        self.resolved.values()
    }
    pub fn deferred(&self) -> impl ExactSizeIterator<Item = (&NodeId, &PendingCall)> {
        self.deferred.iter()
    }
    pub fn is_empty(&self) -> bool {
        self.resolved.is_empty() && self.deferred.is_empty()
    }
}
