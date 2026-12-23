//! Convert recognized CST components into self-contained language AST nodes.
//! The builder consumes saved token values, child productions, trivia classification
//! and source locations. It never asks a parser/source/grammar to redo recognition.
//! Returned nodes clone their existing CST provenance, start with unassigned IDs/
//! scopes, and keep numeric spelling until the appropriate later semantic pass.
//!
//! Structured conversions validate their expected productions/delimiters and
//! finish their child cursors. Malformed structures report located BuildErrors
//! rather than silently accepting a recognized prefix and dropping extra children.
//! This module contains structural normalization only, not symbol/type resolution,
//! ownership validation, allocation or code generation.

use super::*;
use crate::cst::{self, TokenValue};
use std::fmt;

/// Conversions for recognized configuration, generic and provisional return annotations.
mod annotations;
/// File/member conversion, retaining header/body boundaries and dedicated constructor syntax.
mod declarations;
/// Precedence folding, postfix chains and literal decoding over existing CST values.
mod expressions;
/// Instruction, place, pattern and block conversion with explicit lexical/control structure.
mod statements;
/// Written type/path/parameter conversion and strict qualifier-form matching.
mod types;

#[cfg(test)]
/// Source-driven and malformed-CST regressions proving structure, origin retention and strict
/// consumption.
mod tests;

#[derive(Clone, Debug, PartialEq, Eq)]
/// Structural conversion failure carrying the production and original location.
/// This reports malformed/unsupported CST input, not a Corbo type or ownership
/// verdict. Owning the message and production spelling makes it independent of
/// the lifetime of the recognized tree that caused it.
pub struct BuildError {
    /// Recognized production that could not be converted; retained after the CST is dropped.
    pub production: String,
    /// Original offending component/child range used for line/column diagnostics.
    pub span: Span,
    /// Specific structural expectation or unsupported-form explanation, not a later semantic error.
    pub message: String,
}

/// Render the already captured production/range/message without depending on the input CST's
/// lifetime.
impl fmt::Display for BuildError {
    /// Format the original production and line/column followed by the construction
    /// failure. The error already owns its diagnostic data, so displaying it needs
    /// neither a CST/source lookup nor another builder pass.
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            out,
            "{} at {}:{}: {}",
            self.production, self.span.line, self.span.column, self.message
        )
    }
}
/// Expose construction failures through standard Rust error APIs without adding another cause or
/// invoking another compiler stage.
impl std::error::Error for BuildError {}

/// Internal result shorthand ensuring every conversion failure retains its BuildError provenance.
type Result<T> = std::result::Result<T, BuildError>;

/// The builder requires only a CST; source text and grammar are not inputs.
/// Every returned component retains its CST origin and is independent of the
/// lifetime of the input CST or the builder.
///
/// ```
/// use corboc_rs::{ast, cst, source::Span};
/// use ast::HasSyntax;
///
/// let span = Span { start: 10, end: 12, line: 3, column: 5 };
/// let cst = cst::Node::from_word("LITERAL_INT", "42", span);
/// let node = ast::Builder::new().build(&cst)?;
/// drop(cst);
/// assert_eq!(node.syntax().token_value(), Some(cst::TokenValue::Word("42")));
/// assert!(matches!(node,
///     ast::Node::Expression(ast::Expression::Literal(ast::Literal::Integer(value)))
///     if value.digits == "42" && value.span == span
/// ));
/// # Ok::<(), ast::BuildError>(())
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct Builder;

/// Entry-point/category conversion and identifier construction over recognized CST data.
/// The specialized declaration/type/expression modules supply the remaining methods.
impl Builder {
    /// Create the stateless CST converter. No grammar, source buffer, Program,
    /// resolution tables or numeric target are initialized here; all construction
    /// inputs are supplied as already recognized CST nodes to individual entry points.
    pub fn new() -> Self {
        Self
    }

    /// Dispatch a recognized CST root into the corresponding broad AST category.
    /// Production identity selects the typed conversion; unsupported/malformed contents
    /// produce BuildError with existing source locations. This is not a fallback parser
    /// and does not retry another grammar or assign Program node/scope identities.
    pub fn build(&self, node: &cst::Node) -> Result<Node> {
        let name = node.production_name();
        Ok(match name {
            "source_file" => Node::SourceFile(self.source_file(node)?),
            "package_instruction"
            | "import"
            | "const_definition"
            | "function_definition"
            | "struct_definition"
            | "enum_definition"
            | "global_annotation"
            | "conditional_package_section" => Node::Item(self.item(node)?),
            "instruction"
            | "bloc"
            | "assignment"
            | "var_declaration"
            | "if_instruction"
            | "while_instruction"
            | "loop_instruction"
            | "for_instruction"
            | "match_instruction"
            | "break_instruction"
            | "continue_instruction"
            | "return_instruction"
            | "range_instruction"
            | "question_instruction"
            | "with_instruction"
            | "unchecked_instruction"
            | "native_instruction"
            | "conditional_section" => Node::Statement(self.statement(node)?),
            "TYPE" | "NUMERIC_TYPE" | "REMOTE_TYPE" | "SPECIALIZED_STRUCT" | "TYPE_SELF"
            | "TYPE_U8" | "TYPE_U16" | "TYPE_U32" | "TYPE_U64" | "TYPE_USIZE" | "TYPE_I8"
            | "TYPE_I16" | "TYPE_I32" | "TYPE_I64" | "TYPE_ISIZE" | "TYPE_F32" | "TYPE_F64"
            | "TYPE_BOOL" | "TYPE_CHAR" | "TYPE_STR" => Node::Type(self.ty(node)?),
            "match_pattern" | "variant_pattern" => Node::Pattern(self.pattern(node)?),
            _ => Node::Expression(self.expression(node)?),
        })
    }

    /// Accept identifier-bearing CST productions and copy their existing spelling,
    /// syntax and location into a detached occurrence. Reserved new/self productions
    /// are admitted for their dedicated AST contexts; lexical binding and general
    /// identifier-position legality still belong to grammar/resolution.
    fn identifier(&self, node: &cst::Node) -> Result<Identifier> {
        match node.production_name() {
            "NAME"
            | "NEW"
            | "SELF"
            | "STRUCT_NAME"
            | "CONST_NAME"
            | "UNDERSCORED_CONST_NAME"
            | "TYPE_SELF" => Ok(Identifier {
                text: text(node),
                syntax: node.clone(),
                node_id: None,
                scope_id: None,
                span: node.span(),
            }),
            _ => Err(error(node, "expected an identifier")),
        }
    }
}

/// Capture a construction failure at the offending recognized component.
/// The error owns production spelling and location, allowing it to survive after
/// the input CST or builder is dropped without retaining a parser session.
fn error(node: &cst::Node, message: impl Into<String>) -> BuildError {
    BuildError {
        production: node.production_name().into(),
        span: node.span(),
        message: message.into(),
    }
}

/// Enforce a typed entry point's required CST production before reading children.
/// An alias or arbitrary sibling component must be forwarded deliberately by the
/// caller; accepting any similarly shaped tree would hide malformed CST input.
fn require(node: &cst::Node, name: &str) -> Result<()> {
    if node.production_name() == name {
        Ok(())
    } else {
        Err(error(node, format!("expected {name}")))
    }
}

/// Recover spelling from saved Char/Word token values and recognized child order.
/// The helper honors the CST's trivia classification rather than guessing from
/// whitespace. It is not a lexer and does not request the original source text.
fn text(node: &cst::Node) -> String {
    let mut value = String::new();
    /// Walk recognized token values into the supplied spelling buffer in child order.
    /// Only explicit CST trivia is skipped. Native text and literal content preserve
    /// whitespace carried as actual token data; no source characters are re-lexed.
    fn append(node: &cst::Node, value: &mut String) {
        if node.is_trivia() {
            return;
        }
        match node.token_value() {
            Some(TokenValue::Char(char)) => value.push(char),
            Some(TokenValue::Word(word)) => value.push_str(word),
            None => {
                for child in node.children() {
                    append(child, value);
                }
            }
        }
    }
    append(node, &mut value);
    value
}

/// A local cursor over references to one component's nontrivia children.
/// The filtered view is built once on entry; it neither consumes the CST nor owns
/// parser progress. Every successful conversion must call finish() so unsupported
/// trailing syntax cannot disappear from the AST.
struct Cursor<'a> {
    /// Enclosing recognized component used as the error origin when a required child is absent.
    parent: &'a cst::Node,
    /// Borrowed nontrivia children in their recognized order; filtering never changes the input
    /// CST.
    children: Vec<&'a cst::Node>,
    /// Next unread child offset in this local filtered view; it is not a source character offset.
    at: usize,
}

/// Local structured-consumption helpers. Optional tests preserve position on a
/// mismatch; required reads and final consumption checks produce located errors.
impl<'a> Cursor<'a> {
    /// Build a borrowed nontrivia view of one parent and begin at its first child.
    /// Filtering uses CST classification, so meaningful literal/native whitespace is
    /// not guessed away. Parent is kept only to locate errors when required children
    /// are missing; no source or grammar state is involved.
    fn new(parent: &'a cst::Node) -> Self {
        Self {
            parent,
            children: parent
                .children()
                .iter()
                .filter(|node| !node.is_trivia())
                .collect(),
            at: 0,
        }
    }
    /// Inspect the next nontrivia child without consuming it. End-of-component is
    /// represented by None so optional grammar portions can be recognized without
    /// catching a required-child error or resetting the cursor.
    fn peek(&self) -> Option<&'a cst::Node> {
        self.children.get(self.at).copied()
    }
    /// Compare the next child's production identity without advancing the cursor.
    /// This tests recognized CST structure, not its raw text, and is used to distinguish
    /// optional punctuation/alternatives before a typed conversion consumes them.
    fn is(&self, name: &str) -> bool {
        self.peek()
            .is_some_and(|node| node.production_name() == name)
    }
    /// Consume one required nontrivia child. Reaching the end reports an error on
    /// the enclosing component, because no missing child exists to provide a more
    /// specific span. It never advances past a failed end-of-component read.
    fn next(&mut self) -> Result<&'a cst::Node> {
        let node = self
            .peek()
            .ok_or_else(|| error(self.parent, "unexpected end of CST component"))?;
        self.at += 1;
        Ok(node)
    }
    /// Consume the next child only when its production matches the optional name.
    /// A mismatch leaves cursor position unchanged, making optional grammar sections
    /// explicit instead of using speculative parsing or rebuilding input children.
    fn take(&mut self, name: &str) -> Option<&'a cst::Node> {
        if self.is(name) {
            let node = self.peek();
            self.at += 1;
            node
        } else {
            None
        }
    }
    /// Consume and validate one required production. A wrong child reports its own
    /// source location, while missing input reports the parent's location through next().
    /// The method does not silently skip an unexpected recognized component.
    fn expect(&mut self, name: &str) -> Result<&'a cst::Node> {
        let node = self.next()?;
        if node.production_name() == name {
            Ok(node)
        } else {
            Err(error(node, format!("expected {name}")))
        }
    }
    /// Consume a required child whose recognized token spelling equals the requested
    /// keyword/punctuation. Used where a shared CST production needs an exact label;
    /// comparison uses saved token values rather than another source scan.
    fn word(&mut self, spelling: &str) -> Result<&'a cst::Node> {
        let node = self.next()?;
        if text(node) == spelling {
            Ok(node)
        } else {
            Err(error(node, format!("expected {spelling:?}")))
        }
    }
    /// Require complete consumption of this CST component after a typed conversion.
    /// Unexpected trailing children are diagnosed at their own span instead of being
    /// ignored, preventing superficially valid prefixes from becoming successful ASTs.
    fn finish(self) -> Result<()> {
        match self.peek() {
            None => Ok(()),
            Some(node) => Err(error(node, "unexpected CST child")),
        }
    }
}

/// Unwrap a grammar forwarding component that must contain exactly one nontrivia
/// child. Missing or extra children are errors; this makes removal of CST-only
/// layers explicit without inventing a syntax node or losing the original child.
fn single(node: &cst::Node) -> Result<&cst::Node> {
    let mut cursor = Cursor::new(node);
    let child = cursor.next()?;
    cursor.finish()?;
    Ok(child)
}
