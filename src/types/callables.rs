use super::{ParameterContract, TypeId};
use crate::{ast::NodeId, symbol::SymbolId};
/// A callable item/closure's semantic interface. Declaration identity preserves
/// its existing AST origin; contracts reuse the declaration's parsed values.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CallableType {
    pub declaration: NodeId,
    pub parameters: Vec<TypeId>,
    /// A dependent partial uses its base in parameters until invocation selects
    /// concrete field paths; source descriptors are already built and immutable.
    pub partial_parameters: Vec<(usize, super::PartialTypeSignature)>,
    pub contracts: Vec<ParameterContract>,
    pub return_contract: Option<super::ReturnContract>,
    pub return_type: TypeId,
    pub generic_parameters: Vec<SymbolId>,
    pub arguments: Vec<(SymbolId, TypeId)>,
    pub is_async: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallableValue {
    pub node_id: NodeId,
    pub declaration: NodeId,
    pub symbol: Option<SymbolId>,
    pub receiver: Option<NodeId>,
    pub ty: TypeId,
    pub substitution: super::Substitution,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingCallable {
    PartialContract(NodeId),
    Closure(NodeId),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaticResolution {
    pub node_id: NodeId,
    pub symbol: SymbolId,
    pub owner: TypeId,
    pub ty: TypeId,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CallableTable {
    pub(crate) statics: std::collections::HashMap<NodeId, StaticResolution>,
    pub(crate) features: super::FeatureTable,
    pub(crate) baseline: Option<Box<super::inference::InferencePlan>>,
    pub(crate) inference: Option<Box<super::inference::InferencePlan>>,
    pub(crate) resolved: std::collections::HashMap<NodeId, CallableValue>,
    pub(crate) deferred: std::collections::HashMap<NodeId, PendingCallable>,
}
impl CallableTable {
    pub fn static_path(&self, node: NodeId) -> Option<&StaticResolution> {
        self.statics.get(&node)
    }
    pub fn static_paths(&self) -> impl ExactSizeIterator<Item = &StaticResolution> {
        self.statics.values()
    }

    pub fn features(&self) -> &super::FeatureTable {
        &self.features
    }
    pub fn get(&self, node: NodeId) -> Option<&CallableValue> {
        self.resolved.get(&node)
    }
    pub fn pending(&self, node: NodeId) -> Option<&PendingCallable> {
        self.deferred.get(&node)
    }
    pub fn resolved(&self) -> impl ExactSizeIterator<Item = &CallableValue> {
        self.resolved.values()
    }
    pub fn deferred(&self) -> impl ExactSizeIterator<Item = (&NodeId, &PendingCallable)> {
        self.deferred.iter()
    }
    pub fn is_empty(&self) -> bool {
        self.resolved.is_empty() && self.deferred.is_empty()
    }
}
