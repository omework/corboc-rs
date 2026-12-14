//! Completes value protocols and control bindings over saved type constraints.
use crate::{
    call_typer::{CallError, CallErrorKind},
    program::Program,
    types,
};
#[derive(Clone, Copy, Debug, Default)]
pub struct ValueTyper;
impl ValueTyper {
    pub fn new() -> Self {
        Self
    }
    pub fn resolve(&self, program: &mut Program) -> Result<(), Vec<CallError>> {
        if !program.has_call_types() {
            return Err(vec![CallError {
                node_id: program.root_node(),
                span: program.ast().span,
                kind: CallErrorKind::Value("call typing is required".into()),
            }]);
        }
        let Some(baseline) = program.call_types().baseline.as_deref().cloned() else {
            return Err(vec![CallError {
                node_id: program.root_node(),
                span: program.ast().span,
                kind: CallErrorKind::InferenceRequired,
            }]);
        };
        let types::execution::Draft {
            types,
            expressions,
            operators,
            members,
            callables,
            calls,
            values,
            ..
        } = types::execution::analyze(program, baseline, true)?;
        program.install_value_types(
            types,
            expressions,
            operators,
            members,
            callables,
            calls,
            values,
        );
        Ok(())
    }
}
#[cfg(test)]
mod tests;
