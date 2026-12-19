use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expression {
    Unit(UnitExpression),
    Literal(Literal),
    Name(NameExpression),
    TypeLayout(TypeLayoutExpression),
    AddressOf(AddressOfExpression),
    ValueOf(ValueOfExpression),
    SelfValue(SelfExpression),
    Unary(UnaryExpression),
    Binary(BinaryExpression),
    Call(CallExpression),
    FieldAccess(FieldAccessExpression),
    Index(IndexExpression),
    RangeAccess(RangeAccessExpression),
    Tuple(TupleExpression),
    Closure(ClosureExpression),
    Question(QuestionExpression),
    Await(AwaitExpression),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Literal {
    Integer(IntegerLiteral),
    Float(FloatLiteral),
    Boolean(BooleanLiteral),
    Character(CharacterLiteral),
    String(StringLiteral),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NumericLiteral {
    Integer(IntegerLiteral),
    Float(FloatLiteral),
}

/// Digits are retained until numeric type checking determines the target range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntegerLiteral {
    pub digits: String,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

/// The spelling preserves precision until a numeric type is selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FloatLiteral {
    pub spelling: String,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BooleanLiteral {
    pub value: bool,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterLiteral {
    pub value: char,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StringLiteral {
    pub value: String,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SizeLiteral {
    pub digits: String,
    pub suffix: SizeSuffix,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeSuffix {
    K,
    M,
    G,
}

/// Names and qualified paths remain available for subsequent name resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameExpression {
    pub path: Path,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

/// Compiler properties of a concrete type; values use the target ABI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LayoutProperty {
    Size,
    Align,
}
impl LayoutProperty {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "SIZE" => Some(Self::Size),
            "ALIGN" => Some(Self::Align),
            _ => None,
        }
    }
}

/// Compound type spelling such as `[u8]::SIZE` or `(u8,u64)::ALIGN`.
/// Named owners keep their ordinary path syntax and receive a saved resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutType {
    Whole(Type),
    Partial(PartialType),
}
variant_spans!(LayoutType { Whole, Partial });

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeLayoutExpression {
    pub ty: LayoutType,
    pub property: LayoutProperty,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelfExpression {
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnaryExpression {
    pub operator: UnaryOperator,
    pub operand: Box<Expression>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnaryOperator {
    pub kind: UnaryOperatorKind,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOperatorKind {
    Negate,
    BitwiseNot,
    LogicalNot,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinaryExpression {
    pub left: Box<Expression>,
    pub operator: BinaryOperator,
    pub right: Box<Expression>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinaryOperator {
    pub kind: BinaryOperatorKind,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOperatorKind {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    ShiftLeft,
    ShiftRight,
    BitwiseAnd,
    BitwiseXor,
    BitwiseOr,
    Equal,
    NotEqual,
    LessThan,
    LessOrEqual,
    GreaterThan,
    GreaterOrEqual,
    LogicalAnd,
    LogicalOr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallExpression {
    pub callee: Box<Expression>,
    pub arguments: Vec<CallArgument>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallArgument {
    pub value: Expression,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldAccessExpression {
    pub receiver: Box<Expression>,
    pub field: Identifier,
    pub type_arguments: Vec<Type>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

/// Bracket ranges carry their already-built ordinary method call. Receiver and
/// endpoints occur once, under that call, with original CST/source locations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeAccessExpression {
    pub call: CallExpression,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexExpression {
    pub receiver: Box<Expression>,
    pub index: Box<Expression>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TupleExpression {
    pub elements: Vec<Expression>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosureExpression {
    pub parameters: Vec<ClosureParameter>,
    pub body: Block,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionExpression {
    pub operand: Box<Expression>,
    pub suffix: QuestionSuffix,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionSuffix {
    pub action: QuestionAction,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuestionAction {
    Propagate,
    Continue,
    Break,
    /// The value belongs to the conditional return arm and is evaluated only
    /// when the annotated variant triggers this action.
    Return {
        value: Option<Box<Expression>>,
    },
}

component_spans!(
    IntegerLiteral,
    FloatLiteral,
    BooleanLiteral,
    CharacterLiteral,
    StringLiteral,
    SizeLiteral,
    NameExpression,
    TypeLayoutExpression,
    SelfExpression,
    UnaryExpression,
    UnaryOperator,
    BinaryExpression,
    BinaryOperator,
    CallExpression,
    CallArgument,
    FieldAccessExpression,
    IndexExpression,
    RangeAccessExpression,
    TupleExpression,
    ClosureExpression,
    AwaitExpression,
    QuestionExpression,
    QuestionSuffix
);
variant_spans!(Expression {
    Unit,
    Literal,
    Name,
    TypeLayout,
    AddressOf,
    ValueOf,
    SelfValue,
    Unary,
    Binary,
    Call,
    FieldAccess,
    Index,
    RangeAccess,
    Tuple,
    Closure,
    Await,
    Question
});
variant_spans!(Literal {
    Integer,
    Float,
    Boolean,
    Character,
    String
});
variant_spans!(NumericLiteral { Integer, Float });

/// Consuming await, with its source syntax and locations already built by CST.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AwaitExpression {
    pub operand: Box<Expression>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

/// Native address operations are confined to an unchecked lexical boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressOfExpression {
    pub source: Box<Expression>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValueOfExpression {
    pub ty: Type,
    pub address: Box<Expression>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}
component_spans!(AddressOfExpression, ValueOfExpression);

/// A value with no payload, spelled `()`; distinct from multi-element tuples.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitExpression {
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}
component_spans!(UnitExpression);
