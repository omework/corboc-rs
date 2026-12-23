//! Located declaration/configuration annotations. Recognition preserves source
//! intent; it is not evidence that every annotation has executable support. A
//! responsible later stage must validate placement, resolved names, supported policy
//! and values before publishing success. In particular lock syntax does not itself
//! establish a synchronization contract.
//!
//! Return annotations are dedicated callable suffix components, separate from the
//! prefix Annotation enum. Their paths describe permitted input identity/containment,
//! not physical layout, a source reference, or a duplicate implementation body.

use super::*;

/// Prefix annotation forms recognized on permitted declarations/blocks. This
/// wrapper retains each concrete component for indexing, including configuration
/// that a later stage may explicitly reject as unsupported. Branch/join and the old
/// thread-transfer annotation are not alternatives in this language model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Annotation {
    /// Global datastack configuration to validate and convert with checked size arithmetic.
    DataStack(DataStackAnnotation),
    /// Written per-type async-pool configuration, not an implicit runtime implementation.
    AsyncPool(AsyncPoolAnnotation),
    /// A generic declaration optionally restricted by an is list.
    Type(TypeAnnotation),
    /// A generic declaration with method/function requirements, optionally conjoined with is
    /// alternatives.
    FeatureType(FeatureTypeAnnotation),
    /// Recognized lock request whose execution contract must be supported explicitly.
    Lock(LockAnnotation),
    /// Recognized target-specific lock request, retaining target and through-result intent.
    LockOn(LockOnAnnotation),
    /// Written reclamation request for the responsible memory/runtime policy stage.
    FreePages(FreePagesAnnotation),
    /// Permission marker allowing a constant to receive an explicit configuration override.
    Configurable(ConfigurableAnnotation),
    /// Block-scoped capacity policy for separately reserved sequence regions.
    StackRegion(StackRegionAnnotation),
    /// Target-system condition controlling compile-time inclusion.
    Conditional(ConditionalAnnotation),
    /// Explicit assignments to configurable constant declarations, resolved later.
    Override(OverrideAnnotation),
    /// Marks the enum alternative selected by question propagation/control syntax.
    QuestionVariant(QuestionVariantAnnotation),
}

/// Provisional callable suffix declaring permitted input possessions in its result.
/// Sources mean identity/containment, not equal copied contents. The declared set
/// may overapproximate actual body paths, and an independent return is also allowed.
/// Body conformance and caller masking use saved resolved paths, not source re-parsing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReturnAnnotation {
    /// Whether listed sources are alternatives or must be carried together on an input-carrying
    /// path.
    pub relationship: ReturnRelationship,
    /// Located formal/self paths describing permitted sources; they are unresolved source
    /// occurrences here.
    pub sources: Vec<ReturnSource>,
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
/// One permitted input origin in a provisional return annotation. The first path
/// segment names a formal input/self and remaining segments select fields. Resolution
/// saves parameter positions and field declarations; an unresolved name is not an
/// invitation to scan the function body for another source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReturnSource {
    /// Exact source path; a selected field must not silently widen to its parent or siblings.
    pub path: FieldPath,
    /// The public relationship permits a selected part of the source.
    pub partial: bool,
    /// A pure acquisition key, evaluated using the argument values at entry.
    pub unique: Option<Expression>,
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
/// How one return annotation groups its sources. Both forms still permit a fully
/// independent result; the distinction constrains paths that actually carry inputs.
/// This is a permitted relationship set, not a demanded implementation branch order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReturnRelationship {
    /// Each source is an alternative, as in a | b; caller facts must account for all remaining
    /// possibilities.
    OneOf,
    /// Sources form one joint group, as in (a, b); a carrying path must preserve all members
    /// together.
    Together,
}

/// Written global storage-policy assignments. Values remain size syntax for later
/// checked conversion, and unsupported properties must report a stage diagnostic.
/// Building or inspecting this node neither reserves virtual space nor commits pages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataStackAnnotation {
    /// Ordered property/value specifications, retaining individual diagnostics and
    /// duplicate/conflict detection inputs.
    pub regions: Vec<DataStackRegionSpec>,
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

/// One datastack property assignment, with a separate source node for its value.
/// Its enum key identifies the request without later parsing property text. Policy
/// validation determines support, allowed ranges and interaction with local overrides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataStackRegionSpec {
    /// Normalized requested property; recognition is separate from semantic support.
    pub property: DataStackProperty,
    /// Written size magnitude and suffix for checked policy conversion.
    pub value: SizeLiteral,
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

/// Recognized datastack configuration keys. This list describes source spellings,
/// not a claim that every key is implemented by the current numeric/native model.
/// The consuming planner rejects unsupported requests rather than ignoring them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataStackProperty {
    /// Requested global datastack capacity, distinct from on-demand committed pages.
    Size,
    /// Written region-stack capacity setting retained for explicit policy validation.
    RegionStackSize,
    /// Default usable capacity of a separately reserved growing region.
    RegionSize,
    /// Requested datastack reclamation threshold, subject to consumer support.
    ReclaimThreshold,
    /// Requested growing-region reclamation threshold, subject to consumer support.
    RegionReclaimThreshold,
}

/// A written list of per-type async pool counts. Target type names and numeric
/// counts remain source nodes for declaration/type resolution and configuration
/// validation. This does not select a scheduler, allocate task storage or implement
/// an executor inside the AST builder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AsyncPoolAnnotation {
    /// Ordered type/count requests with their own source locations.
    pub configurations: Vec<AsyncPoolConfiguration>,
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

/// One named async resource type and requested count. Resolving the type and
/// checking that a supported consumer can honor the request are later-stage tasks;
/// count spelling is not truncated to a host integer during AST construction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AsyncPoolConfiguration {
    /// Named type syntax to resolve in the annotation's declaration scope.
    pub ty: NamedType,
    /// Requested quantity as preserved integer digits for checked configuration conversion.
    pub count: IntegerLiteral,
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

/// A generic declaration with an optional finite is restriction. The declaration
/// introduces its outer name under the language's declaration-order rules; nested
/// argument names are not automatically invented as new parameters. Type analysis
/// saves the allowed semantic alternatives for concrete instantiations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeAnnotation {
    /// The written generic declaration and any argument names it depends on.
    pub declaration: GenericTypeDeclaration,
    /// Optional is alternatives; None leaves this declaration without that particular restriction.
    pub restriction: Option<TypeRestriction>,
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

/// A generic declaration constrained by required callable signatures in with blocks.
/// An optional is list precedes with and is conjoined with these requirements. No
/// trait implementation, runtime vtable or hidden dispatch is implied by this syntax;
/// type analysis resolves and checks the existing callable requirements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureTypeAnnotation {
    /// Generic name and written argument names registered using the ordinary annotation rules.
    pub declaration: GenericTypeDeclaration,
    /// Optional finite allowed-type list, required in addition to the selected feature
    /// requirements.
    pub restriction: Option<TypeRestriction>,
    /// Source-ordered with requirement blocks; their alternatives/grouping remain available to
    /// constraint analysis.
    pub blocks: Vec<FeatureTypeBlock>,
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

/// The nonempty A | B portion of an is constraint. These are allowed semantic
/// type alternatives to be resolved/substituted once, not identifiers re-tested by
/// spelling at every call. Method requirements, when present, remain additional
/// constraints rather than being replaced by this list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeRestriction {
    /// Written allowed types in source order; later tables retain their resolved TypeIds.
    pub alternatives: Vec<Type>,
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

/// A brace-delimited group of callable requirements without implementation bodies.
/// Each member reuses the ordinary header representation so argument qualifiers,
/// return types, generics and provisional return relationships are interpreted by
/// the same signature machinery as definitions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureTypeBlock {
    /// Function and method signature requirements belonging to this group.
    pub members: Vec<FeatureTypeMember>,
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

/// Callable requirement forms in a feature block. Reusing the header components
/// prevents feature checking from maintaining another parser or subtly different
/// read/retain/send and return-contract interpretation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeatureTypeMember {
    /// Receiver-free function header requirement, with no executable body.
    Function(FunctionHeaderDefinition),
    /// Associated/instance method header requirement, including its receiver contract where
    /// written.
    Method(MethodHeaderDefinition),
}

/// Recognized lock annotation syntax retained for diagnostics and placement checks.
/// It does not acquire a runtime lock or prove an execution contract. Current
/// ownership validation explicitly rejects unsupported synchronization annotations
/// rather than silently treating them as ordinary safe calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockAnnotation {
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

/// Recognized lock request naming a target and optional through-result intent.
/// Those source details are preserved even though execution still requires an
/// explicitly supported synchronization contract. Reading this component grants no
/// mutation, aliasing or restitution exception.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockOnAnnotation {
    /// Written local/self target to resolve if the relevant annotation contract is supported.
    pub target: OwnershipTarget,
    /// Written request to extend the lock relationship through the result; not an already proved
    /// lifetime.
    pub through_result: bool,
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

/// A source reclamation-policy request. It is metadata for a supported consuming
/// stage, not an immediate scope-exit action or proof that pages/values are dead.
/// Any implementation must preserve live bounds, cleanup and stable reservations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FreePagesAnnotation {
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

/// Explicit permission for a constant declaration to accept configuration overrides.
/// The marker changes what configuration may target, not the constant's ownership
/// into a mutable variable. Override values still require normal resolution, typing
/// and checked evaluation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigurableAnnotation {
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

/// Block-scoped capacity policy for growing sequence regions. The nearest active
/// max_size overrides the global default at creation; capacities belong to allocation
/// data and are preserved across transfers. This annotation is not a fixed-array
/// type argument and does not itself reserve or commit pages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StackRegionAnnotation {
    /// Maximum configured region size, retained for checked conversion.
    pub max_size: SizeLiteral,
    /// Optional written region-count request; a consumer must validate support rather than assume
    /// unlimited regions.
    pub count: Option<IntegerLiteral>,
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

/// Compile-time target predicate attached to a conditional source section. Its
/// condition is structural so target selection can evaluate it without reparsing
/// quoted values or the original annotation. It is not a runtime Boolean value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionalAnnotation {
    /// Target comparison/Boolean structure selecting active syntax for the compilation target.
    pub condition: SystemCondition,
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

/// Target-selection expression tree with explicit comparison, conjunction and
/// disjunction. Parenthesized/precedence structure has already been preserved by
/// the builder; target evaluation belongs to configuration/resolution, not a runtime
/// ownership branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SystemCondition {
    /// One supported target property compared with an admissible target value.
    Comparison(SystemComparison),
    /// All operands must hold for the section to be active.
    And(SystemAndCondition),
    /// At least one operand must hold for the section to be active.
    Or(SystemOrCondition),
}

/// One target property equality/inequality test. The builder classifies supported
/// property/value pairs, retaining the whole source range for errors. Evaluating it
/// must use the selected compilation target rather than silently testing the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemComparison {
    /// Target dimension being tested: OS, family or architecture.
    pub property: SystemProperty,
    /// Equality or inequality requested by the source.
    pub operator: SystemEquality,
    /// Normalized admissible target value for this property.
    pub value: SystemValue,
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

/// Supported target-selection dimensions. These identify compilation configuration,
/// not native runtime queries, and must be interpreted consistently for cross-target
/// compilation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemProperty {
    /// Specific target operating system.
    Os,
    /// Target operating-system family, such as Unix.
    Family,
    /// Target processor architecture independently of the compiler host.
    Arch,
}

/// Comparison operators accepted in target configuration predicates. They are
/// separate from expression BinaryOperatorKind because these conditions are evaluated
/// before active-code semantic analysis and do not produce runtime instructions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemEquality {
    /// Section predicate holds when the selected target property equals the value.
    Equal,
    /// Section predicate holds when the property differs from the value.
    NotEqual,
}

/// Normalized target values admitted by current conditional syntax. Their property
/// compatibility is checked while building a SystemComparison, so an OS value is not
/// silently accepted as a processor architecture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemValue {
    /// The Windows OS target value.
    Windows,
    /// The macOS OS target value.
    Macos,
    /// The Linux OS target value.
    Linux,
    /// The Unix target-family value.
    Unix,
    /// The x86-64 architecture value.
    X86_64,
    /// The AArch64 architecture value.
    Aarch64,
}

/// A source conjunction of target conditions kept as an ordered operand group.
/// Its node owns the enclosing range while each operand retains its own diagnostic
/// origin. It introduces no runtime control-flow scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemAndCondition {
    /// Conjuncts that must all be satisfied by the compilation target.
    pub operands: Vec<SystemCondition>,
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

/// A source disjunction of target conditions, distinct from runtime logical OR.
/// The original grouping remains available when evaluating conditional inclusion
/// and reporting an invalid or unsupported target condition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemOrCondition {
    /// Alternative target predicates; satisfying one selects the guarded section.
    pub operands: Vec<SystemCondition>,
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

/// Explicit configuration replacements for named configurable constants. Targets
/// remain qualified paths and values remain expression trees so ordinary resolution,
/// type checks, dependency/cycle checks and evaluation policy can validate them.
/// The builder does not mutate another declaration's initializer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverrideAnnotation {
    /// Ordered target/value requests, each retaining its own source and semantic expression
    /// structure.
    pub overrides: Vec<OverrideEntry>,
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

/// One configurable-constant target and candidate replacement expression. Name
/// resolution must identify an eligible declaration; merely matching a path string
/// is not enough. The proposed value is evaluated only by the responsible later pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverrideEntry {
    /// Qualified path identifying the declaration requested for override.
    pub target: Path,
    /// Replacement expression to resolve, type-check and evaluate under ordinary constant rules.
    pub value: Expression,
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

/// The #( ?) marker on an enum alternative, preserving its own identity and
/// location. It designates the alternative used by question propagation/control
/// selection; it does not prescribe a universal error type, conversion or automatic
/// error absorption policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionVariantAnnotation {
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

component_spans!(ReturnAnnotation);
component_spans!(ReturnSource);
