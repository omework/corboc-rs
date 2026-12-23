//! Self-contained language syntax after construction from a recognized CST.
//! "Typed components" here means Rust types for syntax categories, not successful
//! Corbo type resolution. Semantic TypeIds, symbols, call bindings and proof results
//! are produced by later passes and saved in Program.
//!
//! Every concrete component owns its original CST, source range and optional node/
//! scope identities. Builder output starts without IDs; Program indexes occurrences
//! and resolution assigns their containing lexical scopes. An ID is meaningful only
//! inside its owning Program. Enum wrappers are transparent and do not duplicate
//! the concrete node's identity or add a scope.
//!
//! Component provides structural inspection over existing AST children. Traversal
//! never invokes the parser, resolves a name or reruns an earlier semantic stage.
//! Folded expression nodes may retain an enclosing CST production; their Span is
//! the precise covered range. Shared CST provenance never implies shared evaluation,
//! ownership, or AST occurrence identity.
//!
//! Inherent scope_mutation methods expose direct ownership-record deltas without
//! a context object. They do not execute state transitions. Missing saved facts
//! remain explicit upper-stage markers. Inherent memory_scope_mutation methods
//! describe storage updates independently. Component stays purely structural.

/// Use the shared source-location contract already populated by CST recognition;
/// AST components do not maintain a second line/column computation.
pub use crate::source::Span;

/// Opaque identity of one concrete AST occurrence within its owning Program.
/// Program assigns it while building the node index, including occurrences in loaded
/// modules. It is not a symbol/type identity, source byte offset or globally unique
/// handle; use Program's index to reach the corresponding existing component.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(usize);

/// Allocation-free handle operations. Program owns registration/index consistency;
/// constructing a numeric handle here does not create an AST occurrence.
impl NodeId {
    /// Create an opaque handle for an index supplied by the owning Program/table.
    /// This does not allocate or register a node/scope and does not check membership;
    /// the caller must preserve the identity rules of the compilation that owns it.
    pub const fn new(index: usize) -> Self {
        Self(index)
    }

    /// Expose the table offset for indexing inside the owning compilation.
    /// The number is not a source coordinate, tree-traversal path or identity that can
    /// be compared meaningfully with handles from an unrelated Program.
    pub const fn index(self) -> usize {
        self.0
    }
}

/// Opaque key for one lexical scope in a Program's symbol/scope resources.
/// Parent/child relations are stored in that table, not encoded as numeric prefixes
/// or a chain of identifier names. A component's containing scope differs from any
/// scope it introduces for its children.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ScopeId(usize);

/// Scope-table key operations independent of lexical tree structure.
/// Parent traversal and declaration visibility require Program's saved scope data.
impl ScopeId {
    /// Create an opaque handle for an index supplied by the owning Program/table.
    /// This does not allocate or register a node/scope and does not check membership;
    /// the caller must preserve the identity rules of the compilation that owns it.
    pub const fn new(index: usize) -> Self {
        Self(index)
    }

    /// Expose the table offset for indexing inside the owning compilation.
    /// The number is not a source coordinate, tree-traversal path or identity that can
    /// be compared meaningfully with handles from an unrelated Program.
    pub const fn index(self) -> usize {
        self.0
    }
}

/// Uniform source-location access for diagnostics over heterogeneous AST components.
/// The returned range is already owned source metadata; callers must not recover
/// it by concatenating tokens or reparsing syntax. A folded component's range may
/// be narrower than its retained CST production.
pub trait Spanned {
    /// Return the precise source range already stored on the concrete component.
    /// Transparent enum wrappers delegate to that same child; no token traversal,
    /// source lookup or location reconstruction is performed.
    fn span(&self) -> Span;
}

/// Occurrence identity assigned by Program indexing rather than the CST builder.
/// An absent ID is normal for newly built/detached syntax. The setter changes only
/// this component; uniqueness, node paths and reindexing remain Program responsibilities.
pub trait Identified {
    /// Read the occurrence identity installed by Program indexing, if assigned.
    /// Transparent wrappers expose their concrete child's ID rather than introducing
    /// a separate identity for the wrapper itself.
    fn node_id(&self) -> Option<NodeId>;
    /// Replace only this component's occurrence ID (or clear it for detached syntax).
    /// The method does not rebuild Program's index or update descendants; callers
    /// performing structural changes must maintain those resources explicitly.
    fn set_node_id(&mut self, node_id: Option<NodeId>);
}

/// Object-safe structural view used by Program indexing and AST visitors. Direct
/// children are concrete semantic-syntax components selected by children.rs, not
/// CST punctuation/trivia or a recursive list of all descendants. Child order is
/// stable across immutable/mutable traversal and matters to Program's stored paths.
/// This interface provides no implicit name/type resolution or stage execution.
pub trait Component: Identified + Spanned + Scoped + HasSyntax + std::fmt::Debug {
    /// Expose this existing concrete component for Rust downcasting in visitors.
    /// A successful downcast selects its syntax category; it neither resolves a Corbo
    /// type nor creates another AST/CST node.
    fn as_any(&self) -> &dyn std::any::Any;
    /// Borrow one direct semantic child by its stable traversal index.
    /// This avoids allocating the children Vec when a caller already knows the index;
    /// None means the index lies outside the declared child sequence.
    fn child(&self, index: usize) -> Option<&dyn Component>;
    /// Borrow one existing direct child for an in-place update using the same order
    /// as child(). This does not assign new IDs/scopes or refresh Program's paths after
    /// a structural edit; the responsible caller must preserve those invariants.
    fn child_mut(&mut self, index: usize) -> Option<&mut dyn Component>;
    /// Collect direct AST children in the order declared by the component traversal.
    /// Punctuation, trivia and provenance/identity fields are excluded. This allocates
    /// a Vec of borrowed nodes; it neither recursively flattens the tree nor builds syntax.
    fn children(&self) -> Vec<&dyn Component>;
    /// Collect disjoint mutable views of the existing direct children, in the same
    /// order as children(). Enumeration does not recursively change identities/scopes;
    /// structural edits remain the responsibility of the stage holding the AST.
    fn children_mut(&mut self) -> Vec<&mut dyn Component>;
}

/// Access to the containing lexical scope assigned by resolution. A fresh AST
/// component has None until it is scoped; copying a component does not create a new
/// lexical scope. Introduced callable/block/arm scopes are recorded separately by
/// Program and must not be inferred from this field alone.
pub trait Scoped {
    /// Read the containing lexical scope assigned by resolution, if available.
    /// This is not the scope opened for a function body, block or match arm; consult
    /// Program's saved introduced-scope resources for those boundaries.
    fn scope_id(&self) -> Option<ScopeId>;

    /// Update this component's containing-scope annotation only.
    /// Resolution visits descendants separately and Program synchronizes its node/scope
    /// map; this setter does not create scopes or recursively propagate one ID.
    fn set_scope_id(&mut self, scope_id: Option<ScopeId>);
}

/// Borrow the recognized CST provenance already owned by a component. Later
/// stages and tools can inspect the original syntax after the source/parser/builder
/// have been dropped. For folded/synthetic wrapper components use Span to find the
/// precise represented range within a larger retained production.
pub trait HasSyntax {
    /// Borrow the original recognized CST owned by the concrete node.
    /// It stays available after the builder/input CST is dropped. Use span() for the
    /// precise folded range when this provenance covers a larger enclosing production.
    fn syntax(&self) -> &crate::cst::Node;
}

/// Implement common provenance/identity traits for structs that own metadata fields.
/// The generated ChildNodes adapter contributes the struct itself as one atom to its
/// parent's traversal. Actual child-field selection is supplied separately by
/// component_children!, preventing metadata/CST trees from becoming AST descendants.
macro_rules! component_spans {
    ($($component:ty),+ $(,)?) => {
        $(impl Spanned for $component {
            /// Return the precise source range already stored on the concrete component.
            /// Transparent enum wrappers delegate to that same child; no token traversal,
            /// source lookup or location reconstruction is performed.
            fn span(&self) -> Span { self.span }
        }
        impl HasSyntax for $component {
            /// Borrow the original recognized CST owned by the concrete node.
            /// It stays available after the builder/input CST is dropped. Use span() for the
            /// precise folded range when this provenance covers a larger enclosing production.
            fn syntax(&self) -> &crate::cst::Node { &self.syntax }
        }
        impl Scoped for $component {
            /// Read the containing lexical scope assigned by resolution, if available.
            /// This is not the scope opened for a function body, block or match arm; consult
            /// Program's saved introduced-scope resources for those boundaries.
            fn scope_id(&self) -> Option<ScopeId> { self.scope_id }
            /// Update this component's containing-scope annotation only.
            /// Resolution visits descendants separately and Program synchronizes its node/scope
            /// map; this setter does not create scopes or recursively propagate one ID.
            fn set_scope_id(&mut self, scope_id: Option<ScopeId>) {
                self.scope_id = scope_id;
            }
        }
        impl Identified for $component {
            /// Read the occurrence identity installed by Program indexing, if assigned.
            /// Transparent wrappers expose their concrete child's ID rather than introducing
            /// a separate identity for the wrapper itself.
            fn node_id(&self) -> Option<NodeId> { self.node_id }
            /// Replace only this component's occurrence ID (or clear it for detached syntax).
            /// The method does not rebuild Program's index or update descendants; callers
            /// performing structural changes must maintain those resources explicitly.
            fn set_node_id(&mut self, node_id: Option<NodeId>) {
                self.node_id = node_id;
            }
        }
        impl children::ChildNodes for $component {
            /// One wrapper/component occupies one direct-child traversal slot.
            const SINGLE: bool = true;
            /// Treat a concrete component or transparent enum wrapper as exactly one child.
            /// The count concerns the current flattened child slot, not the number of nested
            /// descendants inside that component.
            fn count(&self) -> usize { 1 }
            /// Expose the existing concrete node at index zero and reject other indices.
            /// Transparent enum wrappers forward the request, so traversal never inserts a
            /// second occurrence solely for a syntactic alternative enum.
            fn at(&self, index: usize) -> Option<&dyn Component> {
                if index == 0 { Some(self) } else { None }
            }
            /// Mutably expose that same single concrete node at index zero.
            /// No wrapper, CST node or identity is constructed by this traversal adapter.
            fn at_mut(&mut self, index: usize) -> Option<&mut dyn Component> {
                if index == 0 { Some(self) } else { None }
            }
            /// Append this one existing concrete child to a caller-provided traversal buffer.
            /// The buffer holds borrowed views only; the AST and its source/identity data remain
            /// owned by the original component.
            fn append<'a>(&'a self, nodes: &mut Vec<&'a dyn Component>) {
                nodes.push(self);
            }
            /// Append an exclusive view of this one child to the traversal buffer.
            /// The method changes neither syntax structure nor identity metadata while exposing
            /// nodes for a later visitor.
            fn append_mut<'a>(&'a mut self, nodes: &mut Vec<&'a mut dyn Component>) {
                nodes.push(self);
            }
        }
        )+
    };
}

/// Delegate common traits through enums whose alternatives wrap one AST component.
/// No wrapper ID, scope or syntax is manufactured: every operation reaches the
/// existing concrete child. This keeps Node/Expression/Statement alternatives
/// transparent to Program indexing while preserving their strongly typed APIs.
macro_rules! variant_spans {
    ($component:ident { $($variant:ident),+ $(,)? }) => {
        impl $component {
            /// Reach the already-owned concrete component through transparent enum layers.
            /// Every alternative represents one node, so index zero must exist; violating that
            /// internal ChildNodes invariant is a programming error rather than malformed source.
            pub fn as_component(&self) -> &dyn Component {
                children::ChildNodes::at(self, 0).expect("AST enum wraps one component")
            }

            /// Describe this concrete occurrence's direct ownership record changes.
            /// Delegation preserves identity and never evaluates children, resolves
            /// types or interprets a callable body. Missing prerequisites remain explicit.
            pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation> {
                match self { $(Self::$variant(node) => node.scope_mutation()),+ }
            }

            /// Forward the existing occurrence's storage updates without opening
            /// a scope for this wrapper or scheduling another evaluation.
            pub fn memory_scope_mutation(&self) -> Option<MemoryScopeMutation> {
                match self { $(Self::$variant(node) => node.memory_scope_mutation()),+ }
            }
        }
        impl Spanned for $component {
            /// Return the precise source range already stored on the concrete component.
            /// Transparent enum wrappers delegate to that same child; no token traversal,
            /// source lookup or location reconstruction is performed.
            fn span(&self) -> Span {
                match self { $(Self::$variant(node) => node.span()),+ }
            }
        }
        impl HasSyntax for $component {
            /// Borrow the original recognized CST owned by the concrete node.
            /// It stays available after the builder/input CST is dropped. Use span() for the
            /// precise folded range when this provenance covers a larger enclosing production.
            fn syntax(&self) -> &crate::cst::Node {
                match self { $(Self::$variant(node) => node.syntax()),+ }
            }
        }
        impl Scoped for $component {
            /// Read the containing lexical scope assigned by resolution, if available.
            /// This is not the scope opened for a function body, block or match arm; consult
            /// Program's saved introduced-scope resources for those boundaries.
            fn scope_id(&self) -> Option<ScopeId> {
                match self { $(Self::$variant(node) => node.scope_id()),+ }
            }
            /// Update this component's containing-scope annotation only.
            /// Resolution visits descendants separately and Program synchronizes its node/scope
            /// map; this setter does not create scopes or recursively propagate one ID.
            fn set_scope_id(&mut self, scope_id: Option<ScopeId>) {
                match self { $(Self::$variant(node) => node.set_scope_id(scope_id)),+ }
            }
        }
        impl Identified for $component {
            /// Read the occurrence identity installed by Program indexing, if assigned.
            /// Transparent wrappers expose their concrete child's ID rather than introducing
            /// a separate identity for the wrapper itself.
            fn node_id(&self) -> Option<NodeId> {
                match self { $(Self::$variant(node) => node.node_id()),+ }
            }
            /// Replace only this component's occurrence ID (or clear it for detached syntax).
            /// The method does not rebuild Program's index or update descendants; callers
            /// performing structural changes must maintain those resources explicitly.
            fn set_node_id(&mut self, node_id: Option<NodeId>) {
                match self { $(Self::$variant(node) => node.set_node_id(node_id)),+ }
            }
        }
        impl children::ChildNodes for $component {
            /// One wrapper/component occupies one direct-child traversal slot.
            const SINGLE: bool = true;
            /// Treat a concrete component or transparent enum wrapper as exactly one child.
            /// The count concerns the current flattened child slot, not the number of nested
            /// descendants inside that component.
            fn count(&self) -> usize { 1 }
            /// Expose the existing concrete node at index zero and reject other indices.
            /// Transparent enum wrappers forward the request, so traversal never inserts a
            /// second occurrence solely for a syntactic alternative enum.
            fn at(&self, index: usize) -> Option<&dyn Component> {
                match self { $(Self::$variant(node) => children::ChildNodes::at(node, index)),+ }
            }
            /// Mutably expose that same single concrete node at index zero.
            /// No wrapper, CST node or identity is constructed by this traversal adapter.
            fn at_mut(&mut self, index: usize) -> Option<&mut dyn Component> {
                match self { $(Self::$variant(node) => children::ChildNodes::at_mut(node, index)),+ }
            }
            /// Append this one existing concrete child to a caller-provided traversal buffer.
            /// The buffer holds borrowed views only; the AST and its source/identity data remain
            /// owned by the original component.
            fn append<'a>(&'a self, nodes: &mut Vec<&'a dyn Component>) {
                match self { $(Self::$variant(node) => children::ChildNodes::append(node, nodes)),+ }
            }
            /// Append an exclusive view of this one child to the traversal buffer.
            /// The method changes neither syntax structure nor identity metadata while exposing
            /// nodes for a later visitor.
            fn append_mut<'a>(&'a mut self, nodes: &mut Vec<&'a mut dyn Component>) {
                match self { $(Self::$variant(node) => children::ChildNodes::append_mut(node, nodes)),+ }
            }
        }
    };
}

/// Declaration/configuration annotation nodes; recognition is distinct from later semantic support.
mod annotations;
/// CST-to-AST construction entry points, with no source loading, name resolution or semantic
/// execution.
pub mod builder;
/// Explicit direct-child traversal used to index nodes and revisit their stored paths consistently.
mod children;
/// Top-level/member declarations and interfaces shared by definitions and feature requirements.
mod declarations;
/// Precedence-resolved value syntax, literals, calls and postfix operations.
mod expressions;
/// Match tests and successful-arm binding syntax, before variant/type resolution.
mod patterns;
/// Instruction, lexical-scope and control-flow syntax consumed by later lowering.
mod statements;
/// Written types and ownership qualifiers, independent of resolved semantic TypeIds.
mod types;
/// Context-free, inherent ownership-delta methods on the language components.
mod ownership;
/// Inherent symbolic memory updates, separate from ownership validation.
mod memory;
#[cfg(test)]
mod test_support;
/// Storage update produced by a concrete occurrence or transparent wrapper.
pub use crate::memory::MemoryScopeMutation;
/// Shared record-update representation returned by AST ownership methods.
pub use crate::ownership::OwnershipScopeMutation;
/// Expose the CST conversion entry point and its self-contained diagnostic type alongside the
/// model.
pub use builder::{BuildError, Builder};

/// Make annotation components available through ast while their implementation stays grouped by
/// responsibility.
pub use annotations::*;
/// Expose declaration/header components used by Program registration and later interface
/// inspection.
pub use declarations::*;
/// Expose value syntax and located operators without exposing builder internals.
pub use expressions::*;
/// Expose match-pattern components for binding, typing and later shared control lowering.
pub use patterns::*;
/// Expose lexical/control instructions and structured places consumed by semantic lowering.
pub use statements::*;
/// Expose written types/contracts; resolved semantic types remain in the separate types resources.
pub use types::*;

/// One located identifier occurrence before name resolution. The same text can
/// name different declarations in different scopes, and declaration/use distinctions
/// come from the containing AST component. Semantic passes save SymbolIds rather
/// than using this text as an ownership or storage identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identifier {
    /// CST-derived name spelling, preserved independently of its later declaration binding.
    pub text: String,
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

/// An ordered qualified name whose segments can carry distinct generic arguments.
/// It is used for both declarations/types and value-like lookups through their
/// containing component. Resolution walks the saved segments once and retains the
/// result; joining the path into a string is insufficient to identify a symbol.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Path {
    /// Located path steps in qualification order; each owns its own specialization syntax.
    pub segments: Vec<PathSegment>,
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

/// One name and its written type arguments within a qualified path. Keeping
/// arguments here distinguishes specialization of an owner from specialization of
/// an associated member. Actual binding/substitution is saved later per concrete
/// callable context, not guessed by the builder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathSegment {
    /// Located name occurrence for this step of qualification.
    pub name: Identifier,
    /// Explicit written arguments on this segment; empty leaves ordinary unspecialized/inferred
    /// lookup.
    pub type_arguments: Vec<Type>,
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

/// Source-level export intent shared by declarations and members. Private is the
/// default and is interpreted under the defining-module rules by resolution; it is
/// not an encoded scope ID or an ownership restriction on values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Visibility {
    /// No pub marker; ordinary module visibility rules govern access.
    #[default]
    Private,
    /// Explicit pub marker allowing access when module/declaration resolution otherwise succeeds.
    Public,
}

/// Category wrapper returned by the builder's generic entry point. It lets tools
/// accept different recognized CST roots without losing concrete language types.
/// The wrapper delegates identity, source and traversal through its inner enum/node;
/// it does not create another Program occurrence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    /// A complete parsed source-unit root before module registration.
    SourceFile(SourceFile),
    /// One top-level declaration/import/configuration alternative.
    Item(Item),
    /// One instruction or lexical/control boundary valid inside a block.
    Statement(Statement),
    /// A value-producing syntax component.
    Expression(Expression),
    /// An ordinary written type occurrence, still awaiting semantic resolution.
    Type(Type),
    /// A selection test/binding syntax component for match analysis.
    Pattern(Pattern),
}

component_spans!(Identifier, Path, PathSegment);
variant_spans!(Node {
    SourceFile,
    Item,
    Statement,
    Expression,
    Type,
    Pattern
});
