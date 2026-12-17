use super::TypeId;
use crate::{ast::NodeId, symbol::SymbolId};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumericLiteralKind {
    Integer,
    Float,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExpressionForm {
    Unary,
    Binary,
    Call,
    FieldAccess,
    Index,
    Closure,
    Question,
    Await,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingExpression {
    Unsupported(ExpressionForm),
    NumericContext(TypeId),
    DependentName(crate::symbol::SymbolId),
    LayoutTarget(NodeId),
    Dependencies(Vec<NodeId>),
    OperatorOperands(Vec<NodeId>),
    OperatorCapability(Vec<TypeId>),
    SymbolType(SymbolId),
    CallableType(SymbolId),
    Constructor(SymbolId),
    PartialParameter(SymbolId),
    TupleElements(Vec<NodeId>),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeferredExpression {
    pub node_id: NodeId,
    /// A contextual constraint, not a successfully inferred expression type.
    pub expected: Option<TypeId>,
    pub reason: PendingExpression,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumericLiteralTyping {
    pub node_id: NodeId,
    pub kind: NumericLiteralKind,
    pub ty: TypeId,
    pub defaulted: bool,
}

/// Saved symbolic compile-time layout query. The physical layout pass fills its
/// integer value; no runtime owner, declaration, or source reparse is required.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TypeLayoutQuery {
    pub target: TypeId,
    pub property: crate::ast::LayoutProperty,
}
/// Results for existing expression nodes. Canonical types live in Program's
/// shared table; source values and CST origins remain on the existing AST.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExpressionTypeTable {
    pub(crate) layouts: HashMap<NodeId, TypeLayoutQuery>,
    pub(crate) inference: Option<Box<super::inference::InferencePlan>>,
    pub(crate) numeric: HashMap<NodeId, NumericLiteralTyping>,
    pub(crate) resolved: HashMap<NodeId, TypeId>,
    pub(crate) deferred: HashMap<NodeId, DeferredExpression>,
    pub(crate) added_nodes: HashMap<NodeId, TypeId>,
    pub(crate) inferred_symbols: HashMap<SymbolId, TypeId>,
}
impl ExpressionTypeTable {
    pub fn layout_query(&self, node: NodeId) -> Option<TypeLayoutQuery> {
        self.layouts.get(&node).copied()
    }
    pub fn layout_queries(&self) -> impl Iterator<Item = (NodeId, TypeLayoutQuery)> + '_ {
        self.layouts.iter().map(|(&n, &q)| (n, q))
    }

    pub fn numeric(&self, node: NodeId) -> Option<&NumericLiteralTyping> {
        self.numeric.get(&node)
    }
    pub fn type_of(&self, node: NodeId) -> Option<TypeId> {
        self.resolved.get(&node).copied()
    }
    pub fn pending(&self, node: NodeId) -> Option<&DeferredExpression> {
        self.deferred.get(&node)
    }
    pub fn resolved(&self) -> impl ExactSizeIterator<Item = (NodeId, TypeId)> + '_ {
        self.resolved.iter().map(|(&node, &ty)| (node, ty))
    }
    pub fn deferred(&self) -> impl ExactSizeIterator<Item = &DeferredExpression> {
        self.deferred.values()
    }
    pub fn inferred_symbols(&self) -> &HashMap<SymbolId, TypeId> {
        &self.inferred_symbols
    }
    pub fn is_empty(&self) -> bool {
        self.resolved.is_empty() && self.deferred.is_empty()
    }

    pub(crate) fn remove_bindings(
        &self,
        nodes: &mut HashMap<NodeId, TypeId>,
        symbols: &mut HashMap<SymbolId, TypeId>,
    ) {
        for (node, ty) in &self.added_nodes {
            if nodes.get(node) == Some(ty) {
                nodes.remove(node);
            }
        }
        for (symbol, ty) in &self.inferred_symbols {
            if symbols.get(symbol) == Some(ty) {
                symbols.remove(symbol);
            }
        }
    }
}
