//! Declarations introduce names and callable/type boundaries; they do not contain
//! resolved symbols, semantic TypeIds or executable ownership programs. Program
//! indexes the components, resolution registers their declarations/scopes, and later
//! passes save their own successful resources against those identities.
//!
//! Headers are separate components so a signature can be inspected without visiting
//! a body and can also appear as a feature requirement without an implementation.
//! All child lists preserve source order; no declaration is implicitly executed by
//! constructing or traversing this model.

use super::*;

/// Root of one already parsed source unit. It retains imports, declarations and
/// global annotations in their original order, including conditional sections.
/// A package may contribute several SourceFiles to Program; this root alone does
/// not load imports or merge modules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceFile {
    /// Ordered top-level syntax. Resolution later decides which conditional items are active.
    pub items: Vec<Item>,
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

/// Alternatives permitted at file/package level. This wrapper delegates identity,
/// span and traversal to its concrete child instead of creating a second node.
/// Annotation and conditional items remain explicit so configuration can be applied
/// by its responsible pass before ordinary declaration analysis.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// An import request retained as syntax; filesystem/module loading belongs to package
    /// orchestration.
    Import(Import),
    /// A named compile-time value whose initializer remains an expression until constant
    /// evaluation.
    Constant(ConstantDefinition),
    /// A callable definition with a separately inspectable header and body.
    Function(FunctionDefinition),
    /// A nominal stored type, its fields and associated declarations.
    Struct(StructDefinition),
    /// A nominal tagged alternative type; payload layout is established later.
    Enum(EnumDefinition),
    /// File-level configuration that must remain visible to the stage interpreting it.
    Annotation(Annotation),
    /// An ordered group of declarations guarded by a target condition, retained even before target
    /// selection.
    Conditional(ConditionalPackageSection),
}

/// A source `use` instruction. Its structured path preserves grouped imports and
/// individual identifier locations for resolution diagnostics. It does not own the
/// imported module or prove that any requested name exists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    /// Requested qualified prefix and optional nested import group; resolution binds the resulting
    /// names.
    pub path: ImportPath,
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

/// One branch of a possibly grouped import, such as the prefix and children in
/// `std::encoding::{hex, other}`. Segments remain identifiers rather than a joined
/// string so each segment can receive its own source diagnostic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportPath {
    /// Ordered path prefix before an optional group; nested paths are interpreted relative to this
    /// prefix.
    pub segments: Vec<Identifier>,
    /// Further alternatives sharing the prefix. None denotes a single requested path.
    pub group: Option<ImportGroup>,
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

/// Brace-delimited import branches sharing their enclosing ImportPath prefix.
/// Groups may nest; flattening them is a resolver task and must retain the original
/// branch locations when reporting a missing or conflicting import.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportGroup {
    /// Branches within this group, in source order; each can carry its own nested group.
    pub paths: Vec<ImportPath>,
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

/// A named callable implementation. Its header supplies the declared interface
/// before ownership checks enter the body, while the body retains instructions for
/// separate conformance checking and later lowering. Building this node neither
/// infers effects from the implementation nor validates its contract.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionDefinition {
    /// Declared callable interface; later stages resolve its names and concrete type/contract
    /// resources.
    pub header: FunctionHeaderDefinition,
    /// Implementation to validate against the saved interface, with its own lexical block identity.
    pub body: Block,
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

/// Source interface of a free function or a bodyless feature requirement. Parameter
/// order determines contract positions. An omitted return type denotes the existing
/// Unit convention; it is not permission to infer an arbitrary body return type.
/// Resolved generics, types and return-source bindings belong to Program resources.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionHeaderDefinition {
    /// Declaration name used to register the callable symbol.
    pub name: Identifier,
    /// Source export intent; accessible scopes are checked by resolution.
    pub visibility: Visibility,
    /// Requests lazy future/state-machine semantics; it does not by itself require send.
    pub is_async: bool,
    /// Prefix generic/feature/configuration syntax attached to this header.
    pub annotations: Vec<Annotation>,
    /// Explicit arguments in declaration order, with their own type and ownership contracts.
    pub parameters: Vec<Parameter>,
    /// Written result type; None preserves omission, which means Unit.
    pub return_type: Option<Type>,
    /// Optional provisional suffix describing which input possessions the result may carry.
    pub return_annotation: Option<ReturnAnnotation>,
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

/// Dedicated `new(...) { ... }` construction phase rather than an ordinary method
/// with a user-written receiver or return type. The builder creates an implicit self
/// component using the NEW token as provenance. Ownership reserves its destination,
/// checks field initialization and completes it at every successful constructor exit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstructorDefinition {
    /// The reserved new declaration token, retained as an identifier for normal indexing and
    /// diagnostics.
    pub name: Identifier,
    /// Compiler-supplied self syntax for the initialization destination; absent from the source
    /// argument list.
    pub receiver: WholeSelfParameter,
    /// Controls access to Type::new independently of the containing type visibility.
    pub visibility: Visibility,
    /// User-written constructor inputs; the implicit destination is not one of these positions.
    pub parameters: Vec<Parameter>,
    /// Optional relationship between inputs and the completed instance, using the normal
    /// return-contract syntax.
    pub return_annotation: Option<ReturnAnnotation>,
    /// Initialization instructions. Successful completion must establish a complete self value.
    pub body: Block,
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

/// An associated callable implementation. Receiver presence is a header property,
/// so this model covers both instance and receiver-free associated methods. Later
/// call resolution chooses the declaration and concrete generic context; this node
/// keeps the original interface/body boundary intact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MethodDefinition {
    /// Declared method signature, including an optional explicit self contract.
    pub header: MethodHeaderDefinition,
    /// Implementation checked and lowered in the method callable scope.
    pub body: Block,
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

/// Interface shared by associated implementations and feature method requirements.
/// A receiver, when present, precedes explicit parameters in resolved contract
/// positions. A missing receiver describes an associated call rather than inventing
/// an implicit source self argument.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MethodHeaderDefinition {
    /// Associated declaration name within the containing nominal/feature member scope.
    pub name: Identifier,
    /// Source accessibility request for this member.
    pub visibility: Visibility,
    /// Marks an async method whose arguments and receiver are acquired at future creation.
    pub is_async: bool,
    /// Prefix declarations such as method generic constraints.
    pub annotations: Vec<Annotation>,
    /// Explicit whole or partial self parameter; None identifies a receiver-free associated method.
    pub receiver: Option<SelfParameter>,
    /// Remaining explicit inputs, ordered after any receiver.
    pub parameters: Vec<Parameter>,
    /// Written result type; source omission has Unit semantics.
    pub return_type: Option<Type>,
    /// Provisional suffix linking permitted result sources to receiver/parameter paths.
    pub return_annotation: Option<ReturnAnnotation>,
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

/// A generic name declaration used inside type annotations and enum syntax.
/// The outer name and any argument names are kept distinct: this syntax alone does
/// not declare every nested identifier as another parameter. Resolution establishes
/// which names are introduced here and which must already be in scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenericTypeDeclaration {
    /// The name introduced by this declaration, or the enum name in an enum declaration.
    pub name: Identifier,
    /// Ordered names inside angle brackets; their binding rules are established by declaration
    /// resolution.
    pub parameters: Vec<Identifier>,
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

/// A named constant with an unevaluated expression tree. Declaration/type passes
/// establish its identity and type; the dedicated later constant pass evaluates
/// dependencies, layout queries and arithmetic. The AST does not replace the
/// initializer with a host-language value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstantDefinition {
    /// Declaration name, explicit type, visibility and optional configuration permission.
    pub header: ConstantHeader,
    /// Initializer expression retained for typing, dependency analysis and checked constant
    /// evaluation.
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

/// The interface of a compile-time constant, separated from its initializer so
/// resolution and configuration can register it first. Configurability is explicit;
/// reading this header does not evaluate an initializer or apply an override.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstantHeader {
    /// Declared constant identifier with its own diagnostic location.
    pub name: Identifier,
    /// Whether another module may resolve this constant through the ordinary visibility rules.
    pub visibility: Visibility,
    /// Explicit source type that the initializer and any override must satisfy.
    pub ty: Type,
    /// Presence authorizes configuration overrides; absence must not be interpreted as implicit
    /// permission.
    pub configurable: Option<ConfigurableAnnotation>,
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

/// Explicit type-level `: read` restriction on completed struct/enum instances.
/// Unlike a read parameter contract, this restriction belongs to the nominal type
/// and propagates through its completed stored components. The AST records the
/// written qualifier; semantic propagation and construction privilege are checked later.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadQualifier {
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

/// Explicit nominal `!send` opt-out. Stored fields, enum payloads and captures may
/// also derive non-sendness without this token being present. Those derived facts
/// belong to the semantic send table; later passes must not synthesize source
/// qualifiers on unmarked outer declarations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NonSendQualifier {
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

/// A scoped declaration limits newly constructed instances to the active
/// creation scope. Holders may also inherit a limit without this marker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopedQualifier {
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

/// A nominal aggregate declaration with ordered storage fields and associated
/// constants/callables. Its AST contains source membership, not offsets, padding or
/// reservation decisions. Type analysis derives stored restrictions; memory planning
/// later computes the finite compiler-ABI layout from saved semantic types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructDefinition {
    /// Nominal type name registered in the declaration scope.
    pub name: Identifier,
    /// Source export intent for the type itself.
    pub visibility: Visibility,
    /// Written generic constraints and other supported declaration annotations.
    pub annotations: Vec<Annotation>,
    /// Explicit send opt-out, distinct from non-sendness derived from stored members.
    pub not_send: Option<NonSendQualifier>,
    /// Explicit creation-scope limit and the source of its diagnostic.
    pub scoped: Option<ScopedQualifier>,
    /// Intrinsic restriction applied to completed instances; constructors use the separate
    /// initialization phase.
    pub read: Option<ReadQualifier>,
    /// Ordered fields and associated declarations; only fields contribute stored instance
    /// components.
    pub members: Vec<StructMember>,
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

/// Distinguishes per-instance storage from declarations associated with a type.
/// Constants, methods and constructors are members for lookup but are not extra
/// stored fields in each instance. Traversal still exposes each concrete member to
/// indexing and the responsible later pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StructMember {
    /// A component stored in each instance and included in type layout/initialization checks.
    Field(StructFieldDefinition),
    /// An associated compile-time declaration, not per-instance storage.
    Constant(ConstantDefinition),
    /// An associated callable, optionally with an explicit receiver.
    Method(MethodDefinition),
    /// The dedicated new phase that establishes instance initialization.
    Constructor(ConstructorDefinition),
}

/// A declared instance storage component. Field identity, visibility and resolved
/// type are established before ownership can select a partial path or memory can
/// compute a byte offset. There is no implicit reference or special growing flag:
/// a resolved sequence type determines its own backing-region requirements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructFieldDefinition {
    /// Stable declaration origin for resolved field paths and later component-cell layouts.
    pub name: Identifier,
    /// Member visibility checked against the defining module rules.
    pub visibility: Visibility,
    /// Written stored type; finite layout and propagated read/send properties are later semantic
    /// obligations.
    pub ty: Type,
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

/// A nominal sum declaration with generic annotation syntax and ordered variants.
/// Variant order is preserved for later discriminant assignment; no runtime tag or
/// payload storage is allocated here. Intrinsic read/send qualifiers use the same
/// syntax and propagation responsibilities as struct declarations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumDefinition {
    /// Enum generic declarations and their is/with restrictions, retained before signature
    /// registration.
    pub annotations: Vec<Annotation>,
    /// Written !send marker; payload-derived non-sendness remains a separate semantic fact.
    pub not_send: Option<NonSendQualifier>,
    /// Explicit creation-scope limit and the source of its diagnostic.
    pub scoped: Option<ScopedQualifier>,
    /// Written intrinsic read qualifier governing completed enum instances.
    pub read: Option<ReadQualifier>,
    /// Export intent for the nominal enum declaration.
    pub visibility: Visibility,
    /// Enum name and its written generic argument names, before resolution assigns identities.
    pub declaration: GenericTypeDeclaration,
    /// Source-ordered alternatives used by constructor signatures, pattern checking and later
    /// discriminants.
    pub variants: Vec<EnumVariant>,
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

/// One alternative and its positional payload types. An empty payload denotes a
/// payload-free case rather than a Unit argument inserted by the builder. The
/// optional question marker identifies an alternative participating in explicit
/// propagation/control selection; later stages check how it can be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumVariant {
    /// Variant declaration identifier resolved in the enum member scope.
    pub name: Identifier,
    /// Ordered payload type syntax; positions remain meaningful through selection and layout.
    pub payload: Vec<Type>,
    /// Written #( ?) marker on this alternative; it does not itself execute a control-flow exit.
    pub question: Option<QuestionVariantAnnotation>,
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

/// A target-conditional group of top-level items. The AST preserves the whole
/// section so configuration can mark inactive components without deleting source
/// identities. It represents compile-time inclusion, not a runtime if instruction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionalPackageSection {
    /// Target property expression evaluated by conditional selection before ordinary active-code
    /// analysis.
    pub condition: ConditionalAnnotation,
    /// Ordered declarations/imports governed by this condition.
    pub items: Vec<Item>,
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
    NonSendQualifier,
    ScopedQualifier,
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
