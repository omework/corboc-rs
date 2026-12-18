use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceFile {
    pub items: Vec<Item>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Import(Import),
    Constant(ConstantDefinition),
    Function(FunctionDefinition),
    Struct(StructDefinition),
    Enum(EnumDefinition),
    Annotation(Annotation),
    Conditional(ConditionalPackageSection),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    pub path: ImportPath,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportPath {
    pub segments: Vec<Identifier>,
    pub group: Option<ImportGroup>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportGroup {
    pub paths: Vec<ImportPath>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionDefinition {
    pub header: FunctionHeaderDefinition,
    pub body: Block,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionHeaderDefinition {
    pub name: Identifier,
    pub visibility: Visibility,
    pub is_async: bool,
    pub annotations: Vec<Annotation>,
    pub parameters: Vec<Parameter>,
    pub return_type: Option<Type>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

/// Dedicated construction phase. `receiver` is implicit and retains the NEW
/// token as its source origin; it is not an explicit input parameter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstructorDefinition {
    pub name: Identifier,
    pub receiver: WholeSelfParameter,
    pub visibility: Visibility,
    pub parameters: Vec<Parameter>,
    pub body: Block,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MethodDefinition {
    pub header: MethodHeaderDefinition,
    pub body: Block,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MethodHeaderDefinition {
    pub name: Identifier,
    pub visibility: Visibility,
    pub is_async: bool,
    pub annotations: Vec<Annotation>,
    pub receiver: Option<SelfParameter>,
    pub parameters: Vec<Parameter>,
    pub return_type: Option<Type>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenericTypeDeclaration {
    pub name: Identifier,
    pub parameters: Vec<Identifier>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstantDefinition {
    pub header: ConstantHeader,
    pub value: Expression,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstantHeader {
    pub name: Identifier,
    pub visibility: Visibility,
    pub ty: Type,
    pub configurable: Option<ConfigurableAnnotation>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

/// Intrinsic read restriction on completed instances, independent of input contracts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadQualifier {
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

/// Explicit `: !send` source qualifier. Derived restrictions live in SendTable;
/// they never synthesize qualifiers on unmarked outer AST definitions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NonSendQualifier {
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructDefinition {
    pub name: Identifier,
    pub visibility: Visibility,
    pub annotations: Vec<Annotation>,
    pub not_send: Option<NonSendQualifier>,
    pub read: Option<ReadQualifier>,
    pub members: Vec<StructMember>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StructMember {
    Field(StructFieldDefinition),
    Constant(ConstantDefinition),
    Method(MethodDefinition),
    Constructor(ConstructorDefinition),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructFieldDefinition {
    pub name: Identifier,
    pub visibility: Visibility,
    pub ty: Type,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumDefinition {
    pub annotations: Vec<Annotation>,
    pub not_send: Option<NonSendQualifier>,
    pub read: Option<ReadQualifier>,
    pub visibility: Visibility,
    pub declaration: GenericTypeDeclaration,
    pub variants: Vec<EnumVariant>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumVariant {
    pub name: Identifier,
    pub payload: Vec<Type>,
    pub question: Option<QuestionVariantAnnotation>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionalPackageSection {
    pub condition: ConditionalAnnotation,
    pub items: Vec<Item>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

component_spans!(
    NonSendQualifier,
    ReadQualifier,
    SourceFile,
    Import,
    ImportPath,
    ImportGroup,
    FunctionDefinition,
    FunctionHeaderDefinition,
    MethodDefinition,
    ConstructorDefinition,
    MethodHeaderDefinition,
    GenericTypeDeclaration,
    ConstantDefinition,
    ConstantHeader,
    StructDefinition,
    StructFieldDefinition,
    EnumDefinition,
    EnumVariant,
    ConditionalPackageSection
);
variant_spans!(Item {
    Import,
    Constant,
    Function,
    Struct,
    Enum,
    Annotation,
    Conditional
});
variant_spans!(StructMember {
    Field,
    Constant,
    Method,
    Constructor
});
