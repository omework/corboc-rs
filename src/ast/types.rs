//! Written type and parameter syntax, kept separate from resolved semantic types.
//! A Type here records what the programmer wrote; later resolution assigns TypeIds,
//! substitutes concrete generics and checks stored layouts. Inspecting these nodes
//! must not perform that work again.
//!
//! Whole, partial and inferred parameter forms stay distinct because they impose
//! different source contracts. All contract flags describe requested behavior;
//! actual ownership, read and send checks belong to their shared semantic passes.

use super::*;

/// Source-level type alternatives usable in ordinary type positions. This enum
/// is a transparent wrapper over a concrete located component, not a resolved type
/// universe. Partial type syntax has a separate node because it is admitted only
/// in specific contract/layout positions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Type {
    /// Explicit no-payload type spelling (), separate from a multi-element tuple.
    Unit(UnitType),
    /// A language primitive recognized by its grammar production.
    Builtin(BuiltinType),
    /// A name/path needing declaration resolution and possibly generic substitution.
    Named(NamedType),
    /// Contextual Self whose target comes from the surrounding nominal/feature context.
    SelfType(SelfType),
    /// An ordered heterogeneous product; element order affects typing and layout.
    Tuple(TupleType),
    /// Unsized `[T]` storage syntax; capacity is allocation configuration rather than a type
    /// argument.
    Sequence(SequenceType),
}

/// A primitive type occurrence with its own source origin. Kind classifies the
/// language spelling; machine width, alignment, numeric ranges and copy eligibility
/// are decided by the corresponding semantic/compiler-ABI rules, not Rust's layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuiltinType {
    /// Primitive category selected by the CST production, without host-type conversion.
    pub kind: BuiltinTypeKind,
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

/// Closed set of primitive type spellings recognized by this AST. Pointer-sized
/// integers use the selected compilation target, and str is a text descriptor over
/// byte storage. Membership here must not be used as a blanket scalar-copy rule:
/// semantic analysis distinguishes numeric/bool/char values from non-copy str.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BuiltinTypeKind {
    /// Unsigned 8-bit integer; checked numeric conversion establishes its range.
    U8,
    /// Unsigned 16-bit integer, distinct from host C/Rust integer aliases.
    U16,
    /// Unsigned 32-bit integer used with the same builtin arithmetic rules.
    U32,
    /// Unsigned 64-bit integer; literal overflow is checked after type selection.
    U64,
    /// Target-address-sized unsigned integer used for sizes and compiler layout constants.
    Usize,
    /// Signed 8-bit integer with target-independent language width.
    I8,
    /// Signed 16-bit integer; sign/range checks belong to numeric typing/evaluation.
    I16,
    /// Signed 32-bit integer, not the current default for unconstrained integer literals.
    I32,
    /// Signed 64-bit integer and the default for unconstrained integer literals.
    I64,
    /// Target-address-sized signed integer; width follows compilation target rather than host.
    Isize,
    /// 32-bit floating-point type; parsing preserves spelling until this type is selected.
    F32,
    /// 64-bit floating-point type and the default for unconstrained floating literals.
    F64,
    /// Language text descriptor over byte data; not a user String container or a source reference.
    Str,
    /// Logical truth values used by conditions and shared value-predicate tracking.
    Bool,
    /// A character value; the builder requires one decoded Unicode scalar rather than one byte.
    Char,
}

/// A type use whose declaration is not selected by the builder. Qualified names
/// and each segment's type arguments remain structural, allowing later resolution
/// to report an error at the exact failed segment and save a concrete semantic type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedType {
    /// Qualified declaration spelling, including written generic argument syntax.
    pub path: Path,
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

/// Contextual Self type use. A feature block binds it to its feature target;
/// nominal contexts use their corresponding type. The AST intentionally carries
/// no guessed target because that depends on resolved lexical/type context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelfType {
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

/// Ordered product type syntax with at least two elements in normal construction.
/// The explicit unit spelling has its own UnitType node, and parentheses around a
/// single type are not manufactured into a one-element tuple by the builder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TupleType {
    /// Written component types in storage/tuple-position order.
    pub elements: Vec<Type>,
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

/// Unsized `[T]` type syntax. Its descriptor is fixed-size while stored elements
/// use a separate bounded growing region under the memory model. No capacity or
/// fixed-array length is inferred here; the resolved element type later supplies
/// cell stride and finalization behavior.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SequenceType {
    /// Type of each stored element, retained recursively for generic resolution and layout.
    pub element: Box<Type>,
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

/// A same-base-type selection of declared fields for a partial contract. The
/// selection restricts which existing components are acquired; it does not create
/// an anonymous struct or a source reference type. Later resolution binds every
/// field segment and preserves holes rather than widening to the whole aggregate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartialType {
    /// Written nominal or Self owner of the selected fields.
    pub base: PartialTypeBase,
    /// Exact selected source paths whose identities and disjointness are checked later.
    pub fields: PartialFields,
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

/// Base spellings eligible for partial field selection. Keeping this narrower
/// than Type prevents the builder from inventing field-selection contracts for
/// arbitrary numeric/tuple/sequence syntax.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartialTypeBase {
    /// A nominal owner that must resolve before its field paths can be checked.
    Named(NamedType),
    /// The current Self owner, determined by the enclosing method/feature context.
    SelfType(SelfType),
}

/// Nonempty brace-delimited list of field paths in a partial selection. Source
/// order and individual paths survive construction; resolution checks actual
/// membership/visibility and ownership determines overlap using shared regions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartialFields {
    /// Written selections, including nested paths; these are not precomputed byte ranges.
    pub paths: Vec<FieldPath>,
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

/// Identifier segments selecting a nested declaration path. Used by partial
/// contracts and provisional return annotations. Segments remain source occurrences,
/// not SymbolIds; the responsible resolver saves declaration identities separately.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldPath {
    /// Ordered path steps. Return paths may begin with a formal name/self; partial paths begin with
    /// a field.
    pub segments: Vec<Identifier>,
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

/// Whole-value parameter or block-acquisition qualifiers. Their source order is
/// fixed by the grammar, while these flags provide normalized syntax data. Retain
/// means no restitution of the acquired root and never erases contained obligations;
/// read is exclusive read-only acquisition, and send is a transfer-eligibility check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnershipContract {
    /// Explicit non-restitution contract for the acquired whole value; existing obligations remain
    /// enforceable.
    pub retain: bool,
    /// Forbids modification through this acquisition and nested uses; does not make ownership
    /// shared.
    pub read: bool,
    /// Requires the resolved value/captures to be send; ordinary async execution alone does not
    /// impose it.
    pub send: bool,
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

/// Qualifiers for selected components that must be restituted. Retain is absent
/// from this representation because a partial acquisition cannot permanently detach
/// those regions. Read and send retain their ordinary contract meanings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartialContract {
    /// Requests read-only use of the selected regions while keeping exclusive acquisition.
    pub read: bool,
    /// Requests send eligibility for the selected value under the ordinary stored-component rules.
    pub send: bool,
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

/// Explicit named callable input, preserving whether the source requests a whole
/// value or a field-restricted partial. The declaration is later registered in a
/// callable scope; parameter order establishes the positions used by resolved contracts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Parameter {
    /// A complete type plus whole-value qualifiers.
    Whole(WholeParameter),
    /// A partial type with restitution-required qualifiers and exact selected paths.
    Partial(PartialParameter),
}

/// A named explicitly typed input, including qualifiers written after the colon.
/// Type resolution establishes its concrete interface type before ownership applies
/// that interface to an actual argument; the AST does not choose an owner or copy it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WholeParameter {
    /// Parameter declaration name used by body resolution and return-source annotations.
    pub name: Identifier,
    /// Written type to resolve/substitute for each concrete callable instance.
    pub ty: Type,
    /// Normalized source qualifiers governing the argument acquisition.
    pub contract: OwnershipContract,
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

/// A named input exposing only selected components of its nominal base. This
/// retains both source-level type selection and the partial acquisition contract;
/// checking it must not silently widen access to the full input value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartialParameter {
    /// Local declaration name for the partial acquisition.
    pub name: Identifier,
    /// Nominal base and exact field selection available inside the callable.
    pub ty: PartialType,
    /// Restitution-required qualifiers; no retain bit is representable.
    pub contract: PartialContract,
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

/// Explicit receiver forms for instance methods and feature method requirements.
/// The receiver's nominal type comes from the enclosing declaration rather than a
/// repeated written type after self. Whole and partial contracts remain distinct.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelfParameter {
    /// Acquires the complete receiver under ordinary whole-value qualifiers.
    Whole(WholeSelfParameter),
    /// Exposes only the written receiver field paths and requires restitution.
    Partial(PartialSelfParameter),
}

/// Whole receiver contract, including bare self and self: read/send forms.
/// Constructors also carry an implicit instance of this component for indexing, but
/// that construction destination is distinguished by ConstructorDefinition and is
/// not a caller-supplied argument.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WholeSelfParameter {
    /// Receiver acquisition flags; enclosing declarations establish the semantic receiver type.
    pub contract: OwnershipContract,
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

/// Receiver syntax restricting a method to selected self fields. Resolution
/// uses the enclosing nominal type to bind these paths; ownership then applies the
/// same region primitives used for any other partial parameter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartialSelfParameter {
    /// Read/send qualifiers for the selected receiver regions.
    pub contract: PartialContract,
    /// Written self components available under this contract, without implicit parent access.
    pub fields: PartialFields,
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

/// A closure input may be explicitly typed or acquire its type from a resolved
/// call context. Inference affects the type only; a written ownership contract must
/// survive either form and cannot be guessed from how the body happens to use it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClosureParameter {
    /// An explicit whole/partial parameter using the same structure as named functions.
    Typed(Parameter),
    /// A name and contract whose type is supplied by later contextual inference.
    Inferred(InferredParameter),
}

/// A closure input with no written type. Its name still has a declaration identity,
/// and its contract is explicit syntax even when every qualifier is absent. Later
/// typing must establish the concrete type before ownership/body lowering consumes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InferredParameter {
    /// Closure-local input declaration introduced by the resolver.
    pub name: Identifier,
    /// Source qualifiers retained independently of contextual type inference.
    pub contract: OwnershipContract,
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

/// Explicit () type occurrence. It resolves to the same semantic Unit used by
/// callable headers with an omitted return annotation, while retaining the written
/// location for nested uses such as a generic type argument.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitType {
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
component_spans!(UnitType);
