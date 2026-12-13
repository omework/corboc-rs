use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Annotation {
    DataStack(DataStackAnnotation),
    AsyncPool(AsyncPoolAnnotation),
    Thread(ThreadAnnotation),
    Type(TypeAnnotation),
    FeatureType(FeatureTypeAnnotation),
    Branch(BranchAnnotation),
    BranchJoin(BranchJoinAnnotation),
    BranchAwaitJoin(BranchAwaitJoinAnnotation),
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
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataStackRegionSpec {
    pub property: DataStackProperty,
    pub value: SizeLiteral,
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
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AsyncPoolConfiguration {
    pub ty: NamedType,
    pub count: IntegerLiteral,
    pub span: Span,
}

/// The grammar's `thread(transfer=false)` annotation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadAnnotation {
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeAnnotation {
    pub declaration: GenericTypeDeclaration,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureTypeAnnotation {
    pub declaration: GenericTypeDeclaration,
    pub blocks: Vec<FeatureTypeBlock>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureTypeBlock {
    pub members: Vec<FeatureTypeMember>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeatureTypeMember {
    Function(FunctionHeaderDefinition),
    Method(MethodHeaderDefinition),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchAnnotation {
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchJoinAnnotation {
    pub join: CallExpression,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchAwaitJoinAnnotation {
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockAnnotation {
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockOnAnnotation {
    pub target: OwnershipTarget,
    pub through_result: bool,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FreePagesAnnotation {
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigurableAnnotation {
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StackRegionAnnotation {
    pub max_size: SizeLiteral,
    pub count: Option<IntegerLiteral>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionalAnnotation {
    pub condition: SystemCondition,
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
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemOrCondition {
    pub operands: Vec<SystemCondition>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverrideAnnotation {
    pub overrides: Vec<OverrideEntry>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverrideEntry {
    pub target: Path,
    pub value: Expression,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionVariantAnnotation {
    pub span: Span,
}

component_spans!(
    DataStackAnnotation,
    DataStackRegionSpec,
    AsyncPoolAnnotation,
    AsyncPoolConfiguration,
    ThreadAnnotation,
    TypeAnnotation,
    FeatureTypeAnnotation,
    FeatureTypeBlock,
    BranchAnnotation,
    BranchJoinAnnotation,
    BranchAwaitJoinAnnotation,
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
    Thread,
    Type,
    FeatureType,
    Branch,
    BranchJoin,
    BranchAwaitJoin,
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
