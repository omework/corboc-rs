//! Resumes saved expression constraints to type builtin unary/binary operators.
//! No earlier pass, source parser, or expression collector is invoked.
use crate::{
    ast::{NodeId, Span},
    expression_typer::ExpressionTypeErrorKind,
    program::Program,
    types::{OperatorKind, inference::Session},
};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OperatorTypeErrorKind {
    ExpressionTypesRequired,
    InferenceRequired,
    InvalidInference,
    Constraint(ExpressionTypeErrorKind),
    InvalidOperands {
        kind: OperatorKind,
        operands: Vec<String>,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperatorTypeError {
    pub node_id: NodeId,
    pub span: Span,
    pub kind: OperatorTypeErrorKind,
}
impl fmt::Display for OperatorTypeError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}:{}: ", self.span.line, self.span.column)?;
        match &self.kind {
            OperatorTypeErrorKind::ExpressionTypesRequired => write!(
                out,
                "operator typing requires completed basic expression typing"
            ),
            OperatorTypeErrorKind::InferenceRequired => {
                write!(out, "missing saved expression constraints")
            }
            OperatorTypeErrorKind::InvalidInference => {
                write!(out, "invalid saved operator metadata")
            }
            OperatorTypeErrorKind::Constraint(error) => {
                write!(out, "operator type constraint failed: {error:?}")
            }
            OperatorTypeErrorKind::InvalidOperands { kind, operands } => {
                write!(out, "{kind:?} does not accept {}", operands.join(", "))
            }
        }
    }
}
impl std::error::Error for OperatorTypeError {}

#[derive(Clone, Copy, Debug, Default)]
pub struct OperatorTyper;
impl OperatorTyper {
    pub fn new() -> Self {
        Self
    }
    pub fn resolve(&self, program: &mut Program) -> Result<(), Vec<OperatorTypeError>> {
        let error = |kind| {
            vec![OperatorTypeError {
                node_id: program.root_node(),
                span: program.ast().span,
                kind,
            }]
        };
        if !program.has_expression_types() {
            return Err(error(OperatorTypeErrorKind::ExpressionTypesRequired));
        }
        let Some(plan) = program.expression_types().inference.as_deref().cloned() else {
            return Err(error(OperatorTypeErrorKind::InferenceRequired));
        };
        let mut session = Session::resume(program, plan);
        let output = crate::types::operations::refine(&mut session)?;
        session.publish();
        let Session {
            types,
            output: expressions,
            ..
        } = session;
        program.install_operator_types(types, expressions, output);
        Ok(())
    }
}
#[cfg(test)]
mod tests;
