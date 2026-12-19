use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Type {
    Unit(UnitType),
    Builtin(BuiltinType),
    Named(NamedType),
    SelfType(SelfType),
    Tuple(TupleType),
    Sequence(SequenceType),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuiltinType {
    pub kind: BuiltinTypeKind,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BuiltinTypeKind {
    U8,
    U16,
    U32,
    U64,
    Usize,
    I8,
    I16,
    I32,
    I64,
    Isize,
    F32,
    F64,
    Str,
    Bool,
    Char,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedType {
    pub path: Path,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelfType {
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TupleType {
    pub elements: Vec<Type>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

/// Unsized sequence; its capacity belongs to allocation policy, not its type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SequenceType {
    pub element: Box<Type>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

/// A separate component because partial types occur in ownership contracts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartialType {
    pub base: PartialTypeBase,
    pub fields: PartialFields,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartialTypeBase {
    Named(NamedType),
    SelfType(SelfType),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartialFields {
    pub paths: Vec<FieldPath>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldPath {
    pub segments: Vec<Identifier>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

/// `retain` forbids restitution; `read` forbids modification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnershipContract {
    pub retain: bool,
    pub read: bool,
    pub send: bool,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

/// Partial contracts require restitution and have no `retain` modifier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartialContract {
    pub read: bool,
    pub send: bool,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Parameter {
    Whole(WholeParameter),
    Partial(PartialParameter),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WholeParameter {
    pub name: Identifier,
    pub ty: Type,
    pub contract: OwnershipContract,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartialParameter {
    pub name: Identifier,
    pub ty: PartialType,
    pub contract: PartialContract,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelfParameter {
    Whole(WholeSelfParameter),
    Partial(PartialSelfParameter),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WholeSelfParameter {
    pub contract: OwnershipContract,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartialSelfParameter {
    pub contract: PartialContract,
    pub fields: PartialFields,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClosureParameter {
    Typed(Parameter),
    Inferred(InferredParameter),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InferredParameter {
    pub name: Identifier,
    pub contract: OwnershipContract,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

component_spans!(
    BuiltinType,
    NamedType,
    SelfType,
    TupleType,
    SequenceType,
    PartialType,
    PartialFields,
    FieldPath,
    OwnershipContract,
    PartialContract,
    WholeParameter,
    PartialParameter,
    WholeSelfParameter,
    PartialSelfParameter,
    InferredParameter
);
variant_spans!(Type {
    Unit,
    Builtin,
    Named,
    SelfType,
    Tuple,
    Sequence
});
variant_spans!(PartialTypeBase { Named, SelfType });
variant_spans!(Parameter { Whole, Partial });
variant_spans!(SelfParameter { Whole, Partial });
variant_spans!(ClosureParameter { Typed, Inferred });

/// Explicit `()` spelling of the existing semantic unit type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitType {
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}
component_spans!(UnitType);
