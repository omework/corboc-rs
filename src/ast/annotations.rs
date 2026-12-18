use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Annotation {
    DataStack(DataStackAnnotation),
    AsyncPool(AsyncPoolAnnotation),
    Type(TypeAnnotation),
    FeatureType(FeatureTypeAnnotation),
    Lock(LockAnnotation),
    LockOn(LockOnAnnotation),
    FreePages(FreePagesAnnotation),
    Configurable(ConfigurableAnnotation),
    StackRegion(StackRegionAnnotation),
    Conditional(ConditionalAnnotation),
    Override(OverrideAnnotation),
    QuestionVariant(QuestionVariantAnnotation),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataStackAnnotation {
    pub regions: Vec<DataStackRegionSpec>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataStackRegionSpec {
    pub property: DataStackProperty,
    pub value: SizeLiteral,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataStackProperty {
    Size,
    RegionStackSize,
    RegionSize,
    ReclaimThreshold,
    RegionReclaimThreshold,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AsyncPoolAnnotation {
    pub configurations: Vec<AsyncPoolConfiguration>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AsyncPoolConfiguration {
    pub ty: NamedType,
    pub count: IntegerLiteral,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeAnnotation {
    pub declaration: GenericTypeDeclaration,
    pub restriction: Option<TypeRestriction>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureTypeAnnotation {
    pub declaration: GenericTypeDeclaration,
    pub restriction: Option<TypeRestriction>,
    pub blocks: Vec<FeatureTypeBlock>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeRestriction {
    pub alternatives: Vec<Type>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureTypeBlock {
    pub members: Vec<FeatureTypeMember>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeatureTypeMember {
    Function(FunctionHeaderDefinition),
    Method(MethodHeaderDefinition),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockAnnotation {
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockOnAnnotation {
    pub target: OwnershipTarget,
    pub through_result: bool,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FreePagesAnnotation {
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigurableAnnotation {
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StackRegionAnnotation {
    pub max_size: SizeLiteral,
    pub count: Option<IntegerLiteral>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionalAnnotation {
    pub condition: SystemCondition,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SystemCondition {
    Comparison(SystemComparison),
    And(SystemAndCondition),
    Or(SystemOrCondition),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemComparison {
    pub property: SystemProperty,
    pub operator: SystemEquality,
    pub value: SystemValue,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemProperty {
    Os,
    Family,
    Arch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemEquality {
    Equal,
    NotEqual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemValue {
    Windows,
    Macos,
    Linux,
    Unix,
    X86_64,
    Aarch64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemAndCondition {
    pub operands: Vec<SystemCondition>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemOrCondition {
    pub operands: Vec<SystemCondition>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverrideAnnotation {
    pub overrides: Vec<OverrideEntry>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverrideEntry {
    pub target: Path,
    pub value: Expression,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionVariantAnnotation {
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

component_spans!(
    DataStackAnnotation,
    DataStackRegionSpec,
    AsyncPoolAnnotation,
    AsyncPoolConfiguration,
    TypeAnnotation,
    TypeRestriction,
    FeatureTypeAnnotation,
    FeatureTypeBlock,
    LockAnnotation,
    LockOnAnnotation,
    FreePagesAnnotation,
    ConfigurableAnnotation,
    StackRegionAnnotation,
    ConditionalAnnotation,
    SystemComparison,
    SystemAndCondition,
    SystemOrCondition,
    OverrideAnnotation,
    OverrideEntry,
    QuestionVariantAnnotation
);
variant_spans!(Annotation {
    DataStack,
    AsyncPool,
    Type,
    FeatureType,
    Lock,
    LockOn,
    FreePages,
    Configurable,
    StackRegion,
    Conditional,
    Override,
    QuestionVariant
});
variant_spans!(FeatureTypeMember { Function, Method });
variant_spans!(SystemCondition {
    Comparison,
    And,
    Or
});
