use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub annotations: Vec<Annotation>,
    pub statements: Vec<Statement>,
    pub tail: Option<Box<Expression>>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Statement {
    Variable(VariableDeclaration),
    Assignment(Assignment),
    Expression(ExpressionStatement),
    Block(Block),
    If(Box<IfInstruction>),
    While(Box<WhileInstruction>),
    Loop(LoopInstruction),
    For(Box<ForInstruction>),
    Match(Box<MatchInstruction>),
    Break(BreakInstruction),
    Continue(ContinueInstruction),
    Yield(YieldInstruction),
    Return(ReturnInstruction),
    With(WithInstruction),
    Unchecked(UncheckedInstruction),
    Native(NativeInstruction),
    Conditional(ConditionalSection),
    Struct(StructDefinition),
    Enum(EnumDefinition),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariableDeclaration {
    pub binding: Binding,
    pub ty: Option<Type>,
    pub operator: AssignmentOperator,
    pub initializer: Expression,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Binding {
    Name(Identifier),
    Tuple(TupleBinding),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TupleBinding {
    pub names: Vec<Identifier>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assignment {
    pub target: PlaceExpression,
    pub operator: AssignmentOperator,
    pub value: Expression,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignmentOperator {
    pub kind: AssignmentOperatorKind,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssignmentOperatorKind {
    Assign,
    Temporary,
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    BitwiseAnd,
    BitwiseOr,
    BitwiseXor,
    ShiftLeft,
    ShiftRight,
}

/// A writable location has a name/self base and field or index projections.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaceExpression {
    pub base: OwnershipTarget,
    pub projections: Vec<PlaceProjection>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnershipTarget {
    Name(Identifier),
    SelfValue(SelfExpression),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlaceProjection {
    Field(FieldProjection),
    Index(IndexProjection),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldProjection {
    pub name: Identifier,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexProjection {
    pub index: Expression,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpressionStatement {
    pub expression: Expression,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Condition {
    Expression(Expression),
    Let(LetCondition),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LetCondition {
    pub binding: Identifier,
    pub call: Expression,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IfInstruction {
    pub condition: Condition,
    pub body: Block,
    pub otherwise: Option<ElseBranch>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ElseBranch {
    If(Box<IfInstruction>),
    Block(Block),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhileInstruction {
    pub condition: Condition,
    pub body: Block,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoopInstruction {
    pub body: Block,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForInstruction {
    pub binding: Identifier,
    pub iterator: ForIterator,
    pub body: Block,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForIterator {
    Expression(Expression),
    Range(RangeExpression),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeExpression {
    pub start: Expression,
    pub end: Expression,
    pub inclusive: bool,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchInstruction {
    pub value: Expression,
    pub arms: Vec<MatchArm>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchArm {
    pub pattern: Pattern,
    pub body: Block,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BreakInstruction {
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContinueInstruction {
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReturnInstruction {
    pub value: Option<Expression>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WithInstruction {
    pub bindings: Vec<WithBinding>,
    pub body: Block,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WithBinding {
    Whole(WholeWithBinding),
    Partial(PartialWithBinding),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WholeWithBinding {
    pub target: OwnershipTarget,
    pub contract: OwnershipContract,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartialWithBinding {
    pub target: OwnershipTarget,
    pub contract: PartialContract,
    pub fields: PartialFields,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UncheckedInstruction {
    pub body: Block,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

/// Opaque native code with already recognized, typed Corbo interpolations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeLanguage {
    C,
    Cpp,
    Assembly,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeInstruction {
    pub language: NativeLanguage,
    pub includes: Vec<StringLiteral>,
    pub parts: Vec<NativePart>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativePart {
    Text(NativeText),
    Operand(Expression),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeText {
    pub text: String,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionalSection {
    pub condition: ConditionalAnnotation,
    pub statements: Vec<Statement>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

component_spans!(
    Block,
    VariableDeclaration,
    TupleBinding,
    Assignment,
    AssignmentOperator,
    PlaceExpression,
    FieldProjection,
    IndexProjection,
    ExpressionStatement,
    LetCondition,
    IfInstruction,
    WhileInstruction,
    LoopInstruction,
    ForInstruction,
    RangeExpression,
    MatchInstruction,
    MatchArm,
    BreakInstruction,
    ContinueInstruction,
    YieldInstruction,
    ReturnInstruction,
    WithInstruction,
    WholeWithBinding,
    PartialWithBinding,
    UncheckedInstruction,
    NativeInstruction,
    NativeText,
    ConditionalSection
);
variant_spans!(Statement {
    Variable,
    Assignment,
    Expression,
    Block,
    If,
    While,
    Loop,
    For,
    Match,
    Break,
    Continue,
    Yield,
    Return,
    With,
    Unchecked,
    Native,
    Conditional,
    Struct,
    Enum
});
variant_spans!(Binding { Name, Tuple });
variant_spans!(OwnershipTarget { Name, SelfValue });
variant_spans!(PlaceProjection { Field, Index });
variant_spans!(Condition { Expression, Let });
variant_spans!(ElseBranch { If, Block });
variant_spans!(ForIterator { Expression, Range });
variant_spans!(WithBinding { Whole, Partial });

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YieldInstruction {
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

variant_spans!(NativePart { Text, Operand });
