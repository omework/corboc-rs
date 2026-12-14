//! Typed language components and construction from recognized CSTs.
//!
//! Every concrete component owns its originating CST node alongside its typed
//! values and span. No source, parser, or builder is needed to inspect it later.
//! Folded components retain the enclosing CST production; their span identifies
//! the covered range within that production.

pub use crate::source::Span;

/// A node's index within its owning `Program`. Assigned when the AST is indexed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(usize);

impl NodeId {
    pub const fn new(index: usize) -> Self {
        Self(index)
    }

    pub const fn index(self) -> usize {
        self.0
    }
}

/// An opaque index into a compilation's scope table. Parent/child relationships
/// belong to that table and are not encoded in the ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ScopeId(usize);

impl ScopeId {
    pub const fn new(index: usize) -> Self {
        Self(index)
    }

    pub const fn index(self) -> usize {
        self.0
    }
}

pub trait Spanned {
    fn span(&self) -> Span;
}

pub trait Identified {
    fn node_id(&self) -> Option<NodeId>;
    fn set_node_id(&mut self, node_id: Option<NodeId>);
}

/// Readable AST structure used by the program's node index. Children are the
/// existing typed components; enumerating them does not build or parse syntax.
pub trait Component: Identified + Spanned + Scoped + HasSyntax + std::fmt::Debug {
    fn as_any(&self) -> &dyn std::any::Any;
    fn child(&self, index: usize) -> Option<&dyn Component>;
    fn child_mut(&mut self, index: usize) -> Option<&mut dyn Component>;
    fn children(&self) -> Vec<&dyn Component>;
    fn children_mut(&mut self) -> Vec<&mut dyn Component>;
}

/// The scope containing this component. CST-to-AST construction leaves it
/// unassigned; the resolver assigns it when visiting the component.
pub trait Scoped {
    fn scope_id(&self) -> Option<ScopeId>;

    /// Updates this component only, without assigning scopes to its children.
    fn set_scope_id(&mut self, scope_id: Option<ScopeId>);
}

/// Access syntax already carried by this component, without invoking any stage.
/// For a folded component this may be its enclosing CST production; use its
/// `Span` for the precise range represented by the AST component.
pub trait HasSyntax {
    fn syntax(&self) -> &crate::cst::Node;
}

macro_rules! component_spans {
    ($($component:ty),+ $(,)?) => {
        $(impl Spanned for $component {
            fn span(&self) -> Span { self.span }
        }
        impl HasSyntax for $component {
            fn syntax(&self) -> &crate::cst::Node { &self.syntax }
        }
        impl Scoped for $component {
            fn scope_id(&self) -> Option<ScopeId> { self.scope_id }
            fn set_scope_id(&mut self, scope_id: Option<ScopeId>) {
                self.scope_id = scope_id;
            }
        }
        impl Identified for $component {
            fn node_id(&self) -> Option<NodeId> { self.node_id }
            fn set_node_id(&mut self, node_id: Option<NodeId>) {
                self.node_id = node_id;
            }
        }
        impl children::ChildNodes for $component {
            const SINGLE: bool = true;
            fn count(&self) -> usize { 1 }
            fn at(&self, index: usize) -> Option<&dyn Component> {
                if index == 0 { Some(self) } else { None }
            }
            fn at_mut(&mut self, index: usize) -> Option<&mut dyn Component> {
                if index == 0 { Some(self) } else { None }
            }
            fn append<'a>(&'a self, nodes: &mut Vec<&'a dyn Component>) {
                nodes.push(self);
            }
            fn append_mut<'a>(&'a mut self, nodes: &mut Vec<&'a mut dyn Component>) {
                nodes.push(self);
            }
        }
        )+
    };
}

macro_rules! variant_spans {
    ($component:ident { $($variant:ident),+ $(,)? }) => {
        impl $component {
            /// Views the existing concrete node behind this enum wrapper.
            pub fn as_component(&self) -> &dyn Component {
                children::ChildNodes::at(self, 0).expect("AST enum wraps one component")
            }
        }
        impl Spanned for $component {
            fn span(&self) -> Span {
                match self { $(Self::$variant(node) => node.span()),+ }
            }
        }
        impl HasSyntax for $component {
            fn syntax(&self) -> &crate::cst::Node {
                match self { $(Self::$variant(node) => node.syntax()),+ }
            }
        }
        impl Scoped for $component {
            fn scope_id(&self) -> Option<ScopeId> {
                match self { $(Self::$variant(node) => node.scope_id()),+ }
            }
            fn set_scope_id(&mut self, scope_id: Option<ScopeId>) {
                match self { $(Self::$variant(node) => node.set_scope_id(scope_id)),+ }
            }
        }
        impl Identified for $component {
            fn node_id(&self) -> Option<NodeId> {
                match self { $(Self::$variant(node) => node.node_id()),+ }
            }
            fn set_node_id(&mut self, node_id: Option<NodeId>) {
                match self { $(Self::$variant(node) => node.set_node_id(node_id)),+ }
            }
        }
        impl children::ChildNodes for $component {
            const SINGLE: bool = true;
            fn count(&self) -> usize { 1 }
            fn at(&self, index: usize) -> Option<&dyn Component> {
                match self { $(Self::$variant(node) => children::ChildNodes::at(node, index)),+ }
            }
            fn at_mut(&mut self, index: usize) -> Option<&mut dyn Component> {
                match self { $(Self::$variant(node) => children::ChildNodes::at_mut(node, index)),+ }
            }
            fn append<'a>(&'a self, nodes: &mut Vec<&'a dyn Component>) {
                match self { $(Self::$variant(node) => children::ChildNodes::append(node, nodes)),+ }
            }
            fn append_mut<'a>(&'a mut self, nodes: &mut Vec<&'a mut dyn Component>) {
                match self { $(Self::$variant(node) => children::ChildNodes::append_mut(node, nodes)),+ }
            }
        }
    };
}

mod annotations;
pub mod builder;
mod children;
mod declarations;
mod expressions;
mod patterns;
mod statements;
mod types;
pub use builder::{BuildError, Builder};

pub use annotations::*;
pub use declarations::*;
pub use expressions::*;
pub use patterns::*;
pub use statements::*;
pub use types::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identifier {
    pub text: String,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Path {
    pub segments: Vec<PathSegment>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathSegment {
    pub name: Identifier,
    pub type_arguments: Vec<Type>,
    pub syntax: crate::cst::Node,
    pub node_id: Option<NodeId>,
    pub scope_id: Option<ScopeId>,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Visibility {
    #[default]
    Private,
    Public,
}

/// Categories for APIs that accept different parts of an AST.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    SourceFile(SourceFile),
    Item(Item),
    Statement(Statement),
    Expression(Expression),
    Type(Type),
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
