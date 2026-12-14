use super::TypeId;
use crate::ast::{BinaryOperatorKind, NodeId, UnaryOperatorKind};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperatorKind {
    Unary(UnaryOperatorKind),
    Binary(BinaryOperatorKind),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperatorInput {
    pub operator: NodeId,
    pub kind: OperatorKind,
    pub operands: Vec<NodeId>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperatorTyping {
    pub node_id: NodeId,
    pub input: OperatorInput,
    pub operands: Vec<TypeId>,
    pub ty: TypeId,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingOperator {
    Operands(Vec<NodeId>),
    Capability(Vec<TypeId>),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeferredOperator {
    pub node_id: NodeId,
    pub input: OperatorInput,
    pub expected: Option<TypeId>,
    pub reason: PendingOperator,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OperatorTypeTable {
    pub(crate) inference: Option<Box<super::inference::InferencePlan>>,
    pub(crate) resolved: HashMap<NodeId, OperatorTyping>,
    pub(crate) deferred: HashMap<NodeId, DeferredOperator>,
}
impl OperatorTypeTable {
    pub fn get(&self, node: NodeId) -> Option<&OperatorTyping> {
        self.resolved.get(&node)
    }
    pub fn pending(&self, node: NodeId) -> Option<&DeferredOperator> {
        self.deferred.get(&node)
    }
    pub fn resolved(&self) -> impl ExactSizeIterator<Item = &OperatorTyping> {
        self.resolved.values()
    }
    pub fn deferred(&self) -> impl ExactSizeIterator<Item = &DeferredOperator> {
        self.deferred.values()
    }
    pub fn is_empty(&self) -> bool {
        self.resolved.is_empty() && self.deferred.is_empty()
    }
}
