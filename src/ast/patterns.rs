//! Structural match tests and bindings. The builder records pattern syntax only;
//! resolution introduces bindings, type analysis checks payload shapes/exhaustiveness,
//! and ownership lowering performs the actual selected acquisitions and exits.
//! Enum wrappers delegate identity to their concrete pattern nodes.

use super::*;

/// Tests available in a match arm, including nested variant payload patterns.
/// A binding pattern introduces a name; a literal or wildcard does not. Pattern
/// construction itself performs neither a value read nor an ownership transfer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pattern {
    /// Matches without naming a payload; later exhaustiveness analysis accounts for its coverage.
    Wildcard(WildcardPattern),
    /// Introduces a name for the selected matched value in the arm scope.
    Binding(BindingPattern),
    /// Compares against an already decoded literal after type compatibility is established.
    Literal(LiteralPattern),
    /// A signed numeric test retained without prematurely converting a magnitude to a host signed
    /// type.
    Negative(NegativePattern),
    /// Selects one resolved enum alternative and recursively matches its positional payloads.
    Variant(VariantPattern),
}

/// The underscore pattern with no local binding. It must remain distinct from
/// an identifier so the resolver never registers an underscore variable and type
/// analysis can treat it as unconditional coverage of the remaining matched shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WildcardPattern {
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// A name introduced for a matched value or variant payload in an arm's scope.
/// Whether obtaining that value requires acquisition, copying at a later assignment,
/// or finalization is decided by the ordinary semantic stages, not this syntax node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingPattern {
    /// Declaration occurrence scoped to the corresponding successful match arm.
    pub name: Identifier,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// An unsigned/literal match test whose value comes from the CST-built literal.
/// Numeric range selection and compatibility with the scrutinee are deferred to
/// typing; character/string values are already decoded and must not be re-lexed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiteralPattern {
    /// Typed syntax category and original value/spelling of the comparison operand.
    pub literal: Literal,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// A leading-minus numeric pattern stored as a sign plus the original unsigned
/// magnitude syntax. Keeping the magnitude separate allows typing to admit minimum
/// signed values correctly without a premature host-integer overflow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NegativePattern {
    /// Integer digits or floating spelling following the minus token; sign is represented by this
    /// node.
    pub literal: NumericLiteral,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// Qualified enum-variant selection with positional nested patterns. Resolution
/// must bind the variant declaration before type analysis checks arity and payload
/// positions. A payload-free case is represented by an empty argument vector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariantPattern {
    /// Source variant name/path, retaining qualified segments and their locations.
    pub path: Path,
    /// Payload patterns in declaration-position order; bindings are introduced only in the selected
    /// arm.
    pub arguments: Vec<Pattern>,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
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
