//! Transactional orchestration and completion checks for type resolution.
use crate::{
    ast::{self, NodeId, Span},
    body_typer::BodyKey,
    program::Program,
    types,
};
use std::fmt;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeAnalysisError {
    pub node_id: NodeId,
    pub span: Span,
    pub stage: &'static str,
    pub context: Option<BodyKey>,
    pub message: String,
}
impl fmt::Display for TypeAnalysisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}: {}: {}",
            self.span.line, self.span.column, self.stage, self.message
        )
    }
}
impl std::error::Error for TypeAnalysisError {}
#[derive(Clone, Copy, Debug, Default)]
pub struct TypeAnalyzer;
impl TypeAnalyzer {
    pub fn new() -> Self {
        Self
    }
    pub fn resolve(&self, program: &mut Program) -> Result<(), Vec<TypeAnalysisError>> {
        if !program.is_resolved() {
            return Err(vec![issue(
                program,
                program.root_node(),
                "prerequisite",
                "completed symbol resolution is required",
            )]);
        }
        let mut draft = crate::timing::measure("types.program_draft", || program.clone());
        macro_rules! stage {
            ($name:literal,$action:expr) => {
                crate::timing::measure(concat!("types.", $name), || $action).map_err(|errors| {
                    errors
                        .into_iter()
                        .map(|e| TypeAnalysisError {
                            node_id: e.node_id,
                            span: e.span,
                            stage: $name,
                            context: None,
                            message: e.to_string(),
                        })
                        .collect::<Vec<_>>()
                })?;
            };
        }
        stage!(
            "declarations",
            crate::type_resolver::TypeResolver::new().resolve(&mut draft)
        );
        stage!(
            "generics",
            crate::generic_resolver::GenericResolver::new().resolve(&mut draft)
        );
        stage!(
            "partial fields",
            crate::partial_resolver::PartialFieldResolver::new().resolve(&mut draft)
        );
        stage!(
            "features",
            crate::feature_checker::FeatureChecker::new().check(&mut draft)
        );
        stage!(
            "expressions",
            crate::expression_typer::ExpressionTyper::new().resolve(&mut draft)
        );
        stage!(
            "operators",
            crate::operator_typer::OperatorTyper::new().resolve(&mut draft)
        );
        stage!(
            "members",
            crate::member_resolver::MemberResolver::new().resolve(&mut draft)
        );
        stage!(
            "callables",
            crate::callable_resolver::CallableResolver::new().resolve(&mut draft)
        );
        stage!(
            "calls",
            crate::call_typer::CallTyper::new().resolve(&mut draft)
        );
        stage!(
            "values",
            crate::value_typer::ValueTyper::new().resolve(&mut draft)
        );
        stage!(
            "numeric values",
            crate::numeric_validator::NumericValidator::new().validate(&mut draft)
        );
        crate::timing::measure("types.generic_bodies", || {
            crate::body_typer::BodyTyper::new().resolve(&mut draft)
        })
        .map_err(|errors| {
            errors
                .into_iter()
                .map(|e| TypeAnalysisError {
                    node_id: e.node_id,
                    span: e.span,
                    stage: "generic bodies",
                    context: e.context.clone(),
                    message: e.to_string(),
                })
                .collect::<Vec<_>>()
        })?;
        crate::timing::measure("types.send", || {
            crate::send_checker::SendChecker::new().check(&mut draft)
        })
        .map_err(|errors| {
            errors
                .into_iter()
                .map(|e| TypeAnalysisError {
                    node_id: e.node_id,
                    span: e.span,
                    stage: "send contracts",
                    context: e.context.clone(),
                    message: e.to_string(),
                })
                .collect::<Vec<_>>()
        })?;
        crate::timing::measure("types.completion", || validate(&draft))?;
        draft.mark_type_resolution_complete();
        *program = draft;
        Ok(())
    }
}
fn issue(
    program: &Program,
    node: NodeId,
    stage: &'static str,
    message: impl Into<String>,
) -> TypeAnalysisError {
    TypeAnalysisError {
        node_id: node,
        span: program.node(node).unwrap().span(),
        stage,
        context: None,
        message: message.into(),
    }
}
pub(crate) fn template(program: &Program, mut node: NodeId) -> bool {
    loop {
        if program.body_types().templates().any(|&t| t == node) {
            return true;
        }
        if let Some(data) = program.node(node) {
            if data.as_any().is::<ast::StructDefinition>()
                || data.as_any().is::<ast::EnumDefinition>()
            {
                if program.declared_symbols(node).is_some_and(|ids| {
                    ids.iter().any(|&s| {
                        !program
                            .symbols()
                            .symbol(s)
                            .unwrap()
                            .generic_parameters
                            .is_empty()
                    })
                }) {
                    return true;
                }
            }
        }
        let Some(parent) = program.parent(node) else {
            return false;
        };
        node = parent;
    }
}
fn validate(program: &Program) -> Result<(), Vec<TypeAnalysisError>> {
    let mut errors = vec![];
    for op in program.operator_types().deferred() {
        if template(program, op.node_id) {
            continue;
        }
        if matches!(op.reason, types::PendingOperator::Capability(_)) {
            errors.push(issue(
                program,
                op.node_id,
                "completion",
                "operators on nominal and tuple values are not supported",
            ));
        }
    }
    for expression in program.expression_types().deferred() {
        if !template(program, expression.node_id) {
            errors.push(issue(
                program,
                expression.node_id,
                "completion",
                format!("unresolved expression type: {:?}", expression.reason),
            ));
        }
    }
    if let Some(plan) = program.call_types().inference.as_deref() {
        for &(_, _, node) in &plan.deferred_equalities {
            if !template(program, node) {
                errors.push(issue(
                    program,
                    node,
                    "completion",
                    "unresolved type equality",
                ));
            }
        }
    }
    for (node, pending) in program.numeric_values().deferred() {
        if !template(program, *node) {
            errors.push(issue(
                program,
                *node,
                "completion",
                format!("numeric value requires {:?}", pending),
            ));
        }
    }
    for table in [
        program.features(),
        program.callable_types().features(),
        program.call_types().features(),
    ] {
        for check in table.deferred() {
            if template(program, check.key.node_id)
                || types::inference::dependent(program.types(), check.actual)
                || check
                    .substitution
                    .iter()
                    .any(|(_, ty)| types::inference::dependent(program.types(), ty))
            {
                continue;
            }
            errors.push(issue(
                program,
                check.key.node_id,
                "completion",
                format!(
                    "unsupported concrete feature requirement: {:?}",
                    check.status
                ),
            ));
        }
    }
    errors.sort_by_key(|e| (e.node_id, e.message.clone()));
    errors.dedup();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}
#[cfg(test)]
mod tests;
