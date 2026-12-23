//! Cancellation is a proof at an actual suspension. It drives the ordinary
//! exit/finalizer cursors in the permitted suspended context, then resumes the
//! running ledger. No per-instruction context copies or cleanup choice tapes.
use super::access::{guard_error, invalid};
use super::*;

#[derive(Debug)]
pub enum CancellationEvent {
    Effect(FinalizationEvent),
    ScopeExit {
        activation: ActivationId,
        continuing: GuardId,
        scope: ScopeSettlement,
    },
}
#[derive(Debug)]
pub struct EvolvingCancellation {
    pub actions: Vec<EvolvingAction>,
    pub exits: Vec<(ActivationId, GuardId)>,
    pub continuing: GuardId,
}
impl Engine<'_> {
    /// `handle` is the normal effect dispatcher/publisher: clean requests must
    /// execute their saved body and return its continuing guard. Returning None
    /// for a clean request is an error, never proof that cleanup was performed.
    pub fn cancellation_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        base_depth: usize,
        effects: &EffectTable,
        mut handle: impl FnMut(
            &mut Self,
            &mut EvolvingScopeState,
            CancellationEvent,
        ) -> Result<Option<GuardId>, ValidationError>,
    ) -> Result<EvolvingCancellation, ValidationError> {
        if base_depth == 0 || base_depth > state.frames.len() {
            return Err(ValidationError::ImplementationGap(
                "invalid async cancellation base".into(),
            ));
        }
        state.suspension_context(|state| {
            let mut proof = EvolvingCancellation {
                actions: vec![],
                exits: vec![],
                continuing: state.reachable(),
            };
            while state.frames.len() > base_depth
                && !state
                    .guards
                    .is_false(state.reachable())
                    .map_err(guard_error)?
            {
                let activation = state.activation();
                let mut cursor = self.begin_scope_exit_evolving(state, &[])?;
                loop {
                    match cursor.next(self, state, effects)? {
                        SettlementEvent::Effect(FinalizationEvent::Action(action)) => {
                            proof.actions.push(action.clone());
                            if handle(
                                self,
                                state,
                                CancellationEvent::Effect(FinalizationEvent::Action(action)),
                            )?
                            .is_some()
                            {
                                return Err(ValidationError::ImplementationGap(
                                    "action observation returned a cleanup continuation".into(),
                                ));
                            }
                        }
                        SettlementEvent::Effect(FinalizationEvent::Clean {
                            key,
                            position,
                            when,
                        }) => {
                            let continuing = handle(
                                self,
                                state,
                                CancellationEvent::Effect(FinalizationEvent::Clean {
                                    key,
                                    position,
                                    when,
                                }),
                            )?
                            .ok_or_else(|| {
                                ValidationError::ImplementationGap(
                                    "cancellation clean body was not executed".into(),
                                )
                            })?;
                            cursor.resume(state, continuing)?;
                        }
                        SettlementEvent::Effect(FinalizationEvent::Alternatives {
                            position,
                            when,
                        }) => {
                            state.set_reachable(when).map_err(invalid)?;
                            self.partition_evolving_alternatives(state, &position)?;
                            if handle(
                                self,
                                state,
                                CancellationEvent::Effect(FinalizationEvent::Alternatives {
                                    position,
                                    when,
                                }),
                            )?
                            .is_some()
                            {
                                return Err(ValidationError::ImplementationGap(
                                    "variant observation returned a cleanup continuation".into(),
                                ));
                            }
                            cursor.resume(state, when)?;
                        }
                        SettlementEvent::Effect(FinalizationEvent::Done { .. }) => {
                            return Err(ValidationError::ImplementationGap(
                                "finalizer completion escaped its settlement".into(),
                            ));
                        }
                        SettlementEvent::Done {
                            scope, continuing, ..
                        } => {
                            let scope = scope.ok_or_else(|| {
                                ValidationError::ImplementationGap(
                                    "cancellation did not settle its scope".into(),
                                )
                            })?;
                            if matches!(scope, ScopeSettlement::Pending { .. }) {
                                return Err(ValidationError::ImplementationGap(
                                    "cancellation retained an unreachable scope arm".into(),
                                ));
                            }
                            proof.exits.push((activation, continuing));
                            proof.continuing = continuing;
                            if handle(
                                self,
                                state,
                                CancellationEvent::ScopeExit {
                                    activation,
                                    continuing,
                                    scope,
                                },
                            )?
                            .is_some()
                            {
                                return Err(ValidationError::ImplementationGap(
                                    "scope observation returned a cleanup continuation".into(),
                                ));
                            }
                            break;
                        }
                    }
                }
            }
            Ok(proof)
        })
    }
}
