//! Typed language components and construction from recognized CSTs.

pub use crate::source::Span;

pub trait Spanned {
    fn span(&self) -> Span;
}

macro_rules! component_spans {
    ($($component:ty),+ $(,)?) => {
        $(impl Spanned for $component {
            fn span(&self) -> Span { self.span }
        })+
    };
}

macro_rules! variant_spans {
    ($component:ident { $($variant:ident),+ $(,)? }) => {
        impl Spanned for $component {
            fn span(&self) -> Span {
                match self { $(Self::$variant(node) => node.span()),+ }
            }
        }
    };
}

mod annotations;
pub mod builder;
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
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Path {
    pub segments: Vec<PathSegment>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathSegment {
    pub name: Identifier,
    pub type_arguments: Vec<Type>,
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
