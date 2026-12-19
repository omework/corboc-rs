//! Builds typed AST components from recognized CST productions and values.

use super::*;
use crate::cst::{self, TokenValue};
use std::fmt;

mod annotations;
mod declarations;
mod expressions;
mod statements;
mod types;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildError {
    pub production: String,
    pub span: Span,
    pub message: String,
}

impl fmt::Display for BuildError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            out,
            "{} at {}:{}: {}",
            self.production, self.span.line, self.span.column, self.message
        )
    }
}
impl std::error::Error for BuildError {}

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

impl Builder {
    pub fn new() -> Self {
        Self
    }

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

    fn identifier(&self, node: &cst::Node) -> Result<Identifier> {
        match node.production_name() {
            "NAME"
            | "NEW"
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

fn error(node: &cst::Node, message: impl Into<String>) -> BuildError {
    BuildError {
        production: node.production_name().into(),
        span: node.span(),
        message: message.into(),
    }
}

fn require(node: &cst::Node, name: &str) -> Result<()> {
    if node.production_name() == name {
        Ok(())
    } else {
        Err(error(node, format!("expected {name}")))
    }
}

fn text(node: &cst::Node) -> String {
    let mut value = String::new();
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

/// Reads the CST's explicit trivia classification and keeps every other child.
struct Cursor<'a> {
    parent: &'a cst::Node,
    children: Vec<&'a cst::Node>,
    at: usize,
}

impl<'a> Cursor<'a> {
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
    fn peek(&self) -> Option<&'a cst::Node> {
        self.children.get(self.at).copied()
    }
    fn is(&self, name: &str) -> bool {
        self.peek()
            .is_some_and(|node| node.production_name() == name)
    }
    fn next(&mut self) -> Result<&'a cst::Node> {
        let node = self
            .peek()
            .ok_or_else(|| error(self.parent, "unexpected end of CST component"))?;
        self.at += 1;
        Ok(node)
    }
    fn take(&mut self, name: &str) -> Option<&'a cst::Node> {
        if self.is(name) {
            let node = self.peek();
            self.at += 1;
            node
        } else {
            None
        }
    }
    fn expect(&mut self, name: &str) -> Result<&'a cst::Node> {
        let node = self.next()?;
        if node.production_name() == name {
            Ok(node)
        } else {
            Err(error(node, format!("expected {name}")))
        }
    }
    fn word(&mut self, spelling: &str) -> Result<&'a cst::Node> {
        let node = self.next()?;
        if text(node) == spelling {
            Ok(node)
        } else {
            Err(error(node, format!("expected {spelling:?}")))
        }
    }
    fn finish(self) -> Result<()> {
        match self.peek() {
            None => Ok(()),
            Some(node) => Err(error(node, "unexpected CST child")),
        }
    }
}

fn single(node: &cst::Node) -> Result<&cst::Node> {
    let mut cursor = Cursor::new(node);
    let child = cursor.next()?;
    cursor.finish()?;
    Ok(child)
}
