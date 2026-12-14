use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pattern {
    Wildcard(WildcardPattern),
    Binding(BindingPattern),
    Literal(LiteralPattern),
    Negative(NegativePattern),
    Variant(VariantPattern),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WildcardPattern {
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingPattern {
    pub name: Identifier,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiteralPattern {
    pub literal: Literal,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NegativePattern {
    pub literal: NumericLiteral,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariantPattern {
    pub path: Path,
    pub arguments: Vec<Pattern>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

component_spans!(
    WildcardPattern,
    BindingPattern,
    LiteralPattern,
    NegativePattern,
    VariantPattern
);
variant_spans!(Pattern {
    Wildcard,
    Binding,
    Literal,
    Negative,
    Variant
});
