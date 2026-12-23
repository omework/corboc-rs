//! One entry point for the saved primitive operation vocabulary. Effectful
//! operations yield the same cleanup requests; no choice tape or replay draft.
use super::access::{guard_error, invalid};
use super::*;
use std::collections::VecDeque;

#[derive(Debug)]
enum Pending {
    Ready {
        actions: VecDeque<EvolvingAction>,
        value: ConditionalFact<Option<OwnershipPosition>>,
        continuing: GuardId,
    },
    Assignment(EvolvingAssignment),
    Insertion(EvolvingInsertion),
    Unpack(EvolvingUnpack),
    Finalize(EvolvingFinalization),
}
#[derive(Debug)]
pub struct EvolvingOperation {
    pending: Pending,
    completed: bool,
}
#[derive(Debug)]
pub enum OperationEvent {
    Effect(FinalizationEvent),
    Done {
        value: ConditionalFact<Option<OwnershipPosition>>,
        continuing: GuardId,
    },
}
impl EvolvingOperation {
    pub(super) fn assignment(cursor: EvolvingAssignment) -> Self {
        Self {
            pending: Pending::Assignment(cursor),
            completed: false,
        }
    }
    pub(super) fn insertion(cursor: EvolvingInsertion) -> Self {
        Self {
            pending: Pending::Insertion(cursor),
            completed: false,
        }
    }
    pub(super) fn unpack(cursor: EvolvingUnpack) -> Self {
        Self {
            pending: Pending::Unpack(cursor),
            completed: false,
        }
    }

    /// Binding's primitive vocabulary is synchronous. Keep that contract
    /// explicit rather than silently skipping a newly effectful operation.
    pub(super) fn into_immediate(self) -> Result<EvolvingTransition, ValidationError> {
        if self.completed {
            return Err(ValidationError::ImplementationGap(
                "operation is already complete".into(),
            ));
        }
        match self.pending {
            Pending::Ready { actions, value, .. } => Ok(EvolvingTransition {
                value,
                actions: actions.into(),
            }),
            _ => Err(ValidationError::ImplementationGap(
                "binding requires a synchronous primitive".into(),
            )),
        }
    }
    pub(super) fn ready(continuing: GuardId, transition: EvolvingTransition) -> Self {
        Self {
            pending: Pending::Ready {
                actions: transition.actions.into(),
                value: transition.value,
                continuing,
            },
            completed: false,
        }
    }
    pub fn resume(
        &mut self,
        state: &mut EvolvingScopeState,
        continuing: GuardId,
    ) -> Result<(), ValidationError> {
        if self.completed {
            return Err(ValidationError::ImplementationGap(
                "operation is already complete".into(),
            ));
        }
        match &mut self.pending {
            Pending::Assignment(c) => c.resume(state, continuing),
            Pending::Insertion(c) => c.resume(state, continuing),
            Pending::Unpack(c) => c.resume(state, continuing),
            Pending::Finalize(c) => c.resume(state, continuing),
            Pending::Ready { .. } => Err(ValidationError::ImplementationGap(
                "operation has no suspended effect".into(),
            )),
        }
    }
    pub fn next(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        effects: &EffectTable,
    ) -> Result<OperationEvent, ValidationError> {
        if self.completed {
            return Err(ValidationError::ImplementationGap(
                "operation is already complete".into(),
            ));
        }
        let event = match &mut self.pending {
            Pending::Ready {
                actions,
                value,
                continuing,
            } => match actions.pop_front() {
                Some(action) => OperationEvent::Effect(FinalizationEvent::Action(action)),
                None => OperationEvent::Done {
                    value: value.clone(),
                    continuing: *continuing,
                },
            },
            Pending::Assignment(c) => match c.next(engine, state, effects)? {
                AssignmentEvent::Effect(e) => OperationEvent::Effect(e),
                AssignmentEvent::Done { value, continuing } => {
                    OperationEvent::Done { value, continuing }
                }
            },
            Pending::Insertion(c) => match c.next(engine, state, effects)? {
                InsertionEvent::Effect(e) => OperationEvent::Effect(e),
                InsertionEvent::Done { value, continuing } => {
                    OperationEvent::Done { value, continuing }
                }
            },
            Pending::Unpack(c) => match c.next(engine, state, effects)? {
                UnpackEvent::Effect(e) => OperationEvent::Effect(e),
                UnpackEvent::Done { value, continuing } => {
                    OperationEvent::Done { value, continuing }
                }
            },
            Pending::Finalize(c) => match c.next(engine, state, effects)? {
                FinalizationEvent::Done { continuing } => OperationEvent::Done {
                    value: ConditionalFact::known(None),
                    continuing,
                },
                e => OperationEvent::Effect(e),
            },
        };
        if let OperationEvent::Done { .. } = event {
            self.completed = true;
        }
        Ok(event)
    }
}
impl Engine<'_> {
    pub fn begin_operation_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        operation: &Operation,
    ) -> Result<EvolvingOperation, ValidationError> {
        let continuing = state.reachable();
        let ready =
            |transition: EvolvingTransition| EvolvingOperation::ready(continuing, transition);
        if state.guards.is_false(continuing).map_err(guard_error)? {
            return Ok(ready(EvolvingTransition::default()));
        }
        let transition = match operation {
            Operation::SelectElement {
                source,
                index,
                selection,
                shape,
            } => self.select_element_evolving(state, source, *index, *selection, shape)?,
            Operation::BindAddressRange {
                source,
                address_range,
                bounds,
            } => self.bind_bounds_evolving(state, source, *address_range, *bounds)?,
            Operation::UpdateBounds { source, bounds } => {
                self.update_bounds_evolving(state, source, *bounds)?
            }
            Operation::SelectInterval {
                source,
                interval,
                selection,
            } => self.interval_evolving(state, source, *interval, *selection)?,
            Operation::SelectDynamicInterval { source, selection } => {
                self.dynamic_interval_evolving(state, source, *selection)?
            }
            Operation::InitializeSequence { source } => {
                self.initialize_sequence_evolving(state, source)?
            }
            Operation::BeginInitialization { source } => {
                self.begin_initialization_evolving(state, source)?
            }
            Operation::CompleteInitialization { source } => {
                self.complete_initialization_evolving(state, source)?
            }
            Operation::AccessOperand {
                source: Operand::Owned(source),
                write,
            }
            | Operation::Access { source, write } => self.access_evolving(state, source, *write)?,
            Operation::AccessOperand {
                source: Operand::Constant(value),
                write,
            } => {
                self.check_constant(*value)?;
                if *write {
                    return Err(ValidationError::ConstantReadOnly(*value));
                }
                EvolvingTransition::default()
            }
            Operation::Materialize {
                source,
                destination,
                shape,
            } => self.materialize_evolving(state, *source, *destination, shape)?,
            Operation::Reserve { destination, shape } => {
                self.create_evolving(state, *destination, shape, true)?
            }
            Operation::CheckTemporarySource { source } => {
                self.check_temporary_source_evolving(state, source)?;
                EvolvingTransition::default()
            }
            Operation::Create { destination, shape } => {
                self.create_evolving(state, *destination, shape, false)?
            }
            Operation::Write { target, source } => self.write_evolving(state, target, source)?,
            Operation::Copy {
                source,
                destination,
            } => self.copy_evolving(state, source, *destination)?,
            Operation::RestrictAlternatives { source, allowed } => {
                self.restrict_evolving(state, source, allowed)?
            }
            Operation::Transfer {
                source,
                destination,
                contract,
            } => self.transfer_evolving(state, source, *destination, *contract)?,
            Operation::AcquireView {
                source,
                destination,
                shape,
                read,
            } => self.acquire_view_evolving(state, source, *destination, shape, *read)?,
            Operation::Relocate { source, activation } => {
                self.relocate_evolving(state, source, *activation)?
            }
            Operation::Move {
                source,
                destination,
            } => self.move_evolving(state, source, *destination)?,
            Operation::Expand { source, shape } => self.expand_evolving(state, source, shape)?,
            Operation::PruneSelections => {
                self.prune_selections_evolving(state)?;
                EvolvingTransition::default()
            }
            Operation::Compose {
                destination,
                ty,
                components,
            } => self.compose_evolving(state, *destination, *ty, components)?,
            Operation::Select {
                source,
                selection,
                shape,
            } => self.select_evolving(state, source, *selection, shape)?,
            Operation::Restore { source } => self.restore_evolving(state, source)?,
            Operation::AppendSequence {
                sequence,
                item,
                selection,
            } => {
                return Ok(EvolvingOperation {
                    pending: Pending::Insertion(
                        self.begin_insertion_evolving(state, sequence, item, *selection)?,
                    ),
                    completed: false,
                });
            }
            Operation::Assign {
                target,
                source,
                effect,
            } => {
                return Ok(EvolvingOperation {
                    pending: Pending::Assignment(
                        self.begin_assignment_evolving(state, target, source, *effect)?,
                    ),
                    completed: false,
                });
            }
            Operation::Replace { target, source } => {
                return Ok(EvolvingOperation {
                    pending: Pending::Assignment(
                        self.begin_replacement_evolving(state, target, source)?,
                    ),
                    completed: false,
                });
            }
            Operation::Unpack {
                source,
                destinations,
            } => {
                return Ok(EvolvingOperation {
                    pending: Pending::Unpack(self.begin_unpack_evolving(
                        state,
                        source,
                        destinations,
                    )?),
                    completed: false,
                });
            }
            Operation::Destroy { source } => {
                return Ok(EvolvingOperation {
                    pending: Pending::Finalize(self.begin_destruction_evolving(state, source)?),
                    completed: false,
                });
            }
            Operation::Finalize { source } => {
                return Ok(EvolvingOperation {
                    pending: Pending::Finalize(self.begin_finalization_evolving(state, source)?),
                    completed: false,
                });
            }
            Operation::EnterScope(scope) | Operation::EnterEffectScope(scope) => {
                let mut resume = state.cursor().clone();
                resume.instruction = resume.instruction.checked_add(1).ok_or_else(|| {
                    ValidationError::ImplementationGap("instruction cursor overflow".into())
                })?;
                if matches!(operation, Operation::EnterEffectScope(_)) {
                    state
                        .enter_call_scope(self.symbols, *scope, resume)
                        .map_err(invalid)?;
                } else {
                    state
                        .enter_scope(self.symbols, *scope, resume)
                        .map_err(invalid)?;
                }
                EvolvingTransition::default()
            }
        };
        Ok(ready(transition))
    }
}
