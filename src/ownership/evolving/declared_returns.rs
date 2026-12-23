//! A declared interface partitions only its own return alternatives. It does
//! not execute a callee, create an output, or claim a physical return witness.
use super::access::guard_error;
use super::*;
use crate::{body_typer::BodyKey, types::ReturnContract};

#[derive(Clone, Debug)]
pub struct DeclaredReturnChoice {
    pub alternative: usize,
    pub when: GuardId,
}
#[derive(Clone, Debug)]
pub struct DeclaredReturnChoices {
    pub callee: BodyKey,
    pub incoming: GuardId,
    pub carried: Vec<DeclaredReturnChoice>,
    /// Independent returns are permitted even under an explicit annotation.
    pub independent: GuardId,
}

impl Engine<'_> {
    /// Inputs are the active, already-evaluated formal operands, in declaration
    /// order, including a receiver. Choices express the declared source set,
    /// without deriving a selection from input Boolean values. Their internal
    /// guards share the scope arena and preserve mutually exclusive alternatives.
    pub fn declared_return_choices_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        callee: &BodyKey,
        contract: &ReturnContract,
        inputs: &[ConditionalFact<Option<Operand>>],
    ) -> Result<DeclaredReturnChoices, ValidationError> {
        self.evolving_transaction(state, |_, state| {
            let incoming = state.reachable();
            // Validate the interface before changing any resource/predicate.
            if contract
                .alternatives
                .iter()
                .flatten()
                .any(|source| source.parameter >= inputs.len())
            {
                return Err(ValidationError::ImplementationGap(
                    "declared return source outside formal interface".into(),
                ));
            }
            for input in inputs {
                let present = input
                    .predicate(&mut state.guards, Option::is_some)
                    .map_err(guard_error)?;
                if !state
                    .guards
                    .implies(incoming, present)
                    .map_err(guard_error)?
                {
                    return Err(ValidationError::ImplementationGap(
                        "missing evaluated formal operand".into(),
                    ));
                }
            }
            if contract.alternatives.iter().any(Vec::is_empty) {
                return Err(ValidationError::ImplementationGap(
                    "empty declared source group".into(),
                ));
            }
            let mut remaining = incoming;
            let mut carried = vec![];
            for alternative in 0..contract.alternatives.len() {
                if state.guards.is_false(remaining).map_err(guard_error)? {
                    continue;
                }
                // The value of an input is not the choice itself. In particular
                // a broad a | b contract has no implicit flag/source mapping.
                let selection = state.declared_return_predicate(callee.clone(), alternative);
                let when = state
                    .guards
                    .and(remaining, selection)
                    .map_err(guard_error)?;
                let outside = state.guards.not(when).map_err(guard_error)?;
                remaining = state.guards.and(remaining, outside).map_err(guard_error)?;
                carried.push(DeclaredReturnChoice { alternative, when });
            }
            Ok(DeclaredReturnChoices {
                callee: callee.clone(),
                incoming,
                carried,
                independent: remaining,
            })
        })
    }
}
