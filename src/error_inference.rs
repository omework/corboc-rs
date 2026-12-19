//! Validates and publishes already-lowered error equations over saved types.
//! Source extraction, conversion selection and value lowering remain separate.
use crate::{
    Program,
    ast::{self, NodeId, Span},
    body_typer::BodyKey,
    types::{ErrorEquationError, ErrorEquations, ErrorTerm, Type, TypeId},
};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorInferenceErrorKind {
    TypeResolutionRequired,
    BodyTypesRequired,
    UnknownNode,
    InactiveNode,
    MissingBodyContext(BodyKey),
    InvalidType(TypeId),
    InvalidEquation(ErrorEquationError),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorInferenceError {
    pub node_id: NodeId,
    pub span: Span,
    pub kind: ErrorInferenceErrorKind,
}
impl fmt::Display for ErrorInferenceError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            out,
            "{}:{}: error inference: ",
            self.span.line, self.span.column
        )?;
        match &self.kind {
            ErrorInferenceErrorKind::TypeResolutionRequired => {
                write!(out, "completed type analysis is required")
            }
            ErrorInferenceErrorKind::BodyTypesRequired => {
                write!(out, "completed concrete body typing is required")
            }
            ErrorInferenceErrorKind::UnknownNode => write!(out, "missing saved source node"),
            ErrorInferenceErrorKind::InactiveNode => {
                write!(out, "error equation refers to inactive source")
            }
            ErrorInferenceErrorKind::MissingBodyContext(key) => {
                write!(out, "missing concrete body context {key:?}")
            }
            ErrorInferenceErrorKind::InvalidType(ty) => write!(out, "unknown type {}", ty.index()),
            ErrorInferenceErrorKind::InvalidEquation(e) => {
                write!(out, "invalid error equation: {e}")
            }
        }
    }
}
impl std::error::Error for ErrorInferenceError {}

#[derive(Clone, Copy, Debug, Default)]
pub struct ErrorInference;
impl ErrorInference {
    pub fn new() -> Self {
        Self
    }
    /// Semantic lowering supplies escaping-value equations; this stage never
    /// reparses, repeats type resolution or deduces runtime causal layouts.
    pub fn resolve(
        &self,
        program: &mut Program,
        equations: &ErrorEquations,
    ) -> Result<(), ErrorInferenceError> {
        if !program.has_type_resolution() {
            return Err(issue(
                program,
                program.root_node(),
                ErrorInferenceErrorKind::TypeResolutionRequired,
            ));
        }
        self.publish(program, equations)
    }
    fn publish(
        &self,
        program: &mut Program,
        equations: &ErrorEquations,
    ) -> Result<(), ErrorInferenceError> {
        for equation in equations.equations() {
            let variable = &equation.variable;
            validate_node(program, variable.node_id)?;
            let context = &variable.context;
            validate_node(program, context.declaration)?;
            for &(_, ty) in &context.arguments {
                if program.types().get(ty).is_none() {
                    return Err(issue(
                        program,
                        variable.node_id,
                        ErrorInferenceErrorKind::InvalidType(ty),
                    ));
                }
            }
            if program.body_types().get(context).is_none() {
                let signature = program.signature_of(context.declaration);
                let ordinary = context.arguments.is_empty()
                    && signature.is_some_and(|s| s.generic_parameters.is_empty());
                let closure = context.arguments.is_empty()
                    && program
                        .node(context.declaration)
                        .is_some_and(|n| n.as_any().is::<ast::ClosureExpression>())
                    && program
                        .type_of(context.declaration)
                        .and_then(|t| program.types().get(t))
                        .is_some_and(|t| matches!(t, Type::Callable(_)));
                if !ordinary && !closure {
                    return Err(issue(
                        program,
                        variable.node_id,
                        ErrorInferenceErrorKind::MissingBodyContext(context.clone()),
                    ));
                }
            }
            for term in &equation.terms {
                let origin = match term {
                    ErrorTerm::Concrete { origin, .. }
                    | ErrorTerm::Forward { origin, .. }
                    | ErrorTerm::Context { origin, .. } => *origin,
                };
                validate_node(program, origin)?;
            }
        }
        let sets = equations.solve(program.types()).map_err(|error| {
            let origin = match error {
                ErrorEquationError::InvalidType { origin, .. } => origin,
                _ => program.root_node(),
            };
            issue(
                program,
                origin,
                ErrorInferenceErrorKind::InvalidEquation(error),
            )
        })?;
        program.install_error_sets(sets);
        Ok(())
    }
}
fn validate_node(program: &Program, node: NodeId) -> Result<(), ErrorInferenceError> {
    if program.node(node).is_none() {
        Err(issue(program, node, ErrorInferenceErrorKind::UnknownNode))
    } else if program.is_active(node) != Some(true) {
        Err(issue(program, node, ErrorInferenceErrorKind::InactiveNode))
    } else {
        Ok(())
    }
}
fn issue(program: &Program, node_id: NodeId, kind: ErrorInferenceErrorKind) -> ErrorInferenceError {
    ErrorInferenceError {
        node_id,
        span: program.node(node_id).map(|n| n.span()).unwrap_or_default(),
        kind,
    }
}

#[cfg(test)]
mod tests;
