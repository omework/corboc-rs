//! Calls and closures refine saved constraints without invoking earlier passes.
use crate::{
    ast::{NodeId, Span},
    program::Program,
    symbol::SymbolId,
    types,
};
use std::fmt;
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallErrorKind {
    CallableTypesRequired,
    InferenceRequired,
    NotCallable(String),
    Arity { expected: usize, actual: usize },
    CannotInfer(Vec<SymbolId>),
    Constraint(String),
    Member(String),
    Callable(String),
    Operator(String),
    Value(String),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallError {
    pub node_id: NodeId,
    pub span: Span,
    pub kind: CallErrorKind,
}
impl fmt::Display for CallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}: call typing: {:?}",
            self.span.line, self.span.column, self.kind
        )
    }
}
impl std::error::Error for CallError {}
#[derive(Clone, Copy, Debug, Default)]
pub struct CallTyper;
impl CallTyper {
    pub fn new() -> Self {
        Self
    }
    pub fn resolve(&self, program: &mut Program) -> Result<(), Vec<CallError>> {
        let error = |node, kind| CallError {
            node_id: node,
            span: program.node(node).unwrap().span(),
            kind,
        };
        if !program.has_callable_types() {
            return Err(vec![error(
                program.root_node(),
                CallErrorKind::CallableTypesRequired,
            )]);
        }
        let Some(baseline) = program
            .call_types()
            .baseline
            .as_deref()
            .or(program.callable_types().inference.as_deref())
            .cloned()
        else {
            return Err(vec![error(
                program.root_node(),
                CallErrorKind::InferenceRequired,
            )]);
        };
        let draft = types::execution::analyze(program, baseline, false)?;
        let types::execution::Draft {
            types,
            expressions,
            operators,
            members,
            callables,
            calls,
            ..
        } = draft;
        program.install_call_types(types, expressions, operators, members, callables, calls);
        Ok(())
    }
}
#[cfg(test)]
mod tests;
