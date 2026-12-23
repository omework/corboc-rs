//! Freeze one evaluated receiver across index evaluation. These are operand
//! identities, not an instruction's ownership environment or a source reference.
use super::access::{guard_error, invalid};
use super::*;
use crate::ast::NodeId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluatedReceiver {
    pub when: GuardId,
    pub regions: ConditionalFact<Option<Region>>,
    pub positions: ConditionalFact<Option<OwnershipPosition>>,
    pub storage: ConditionalFact<Option<AddressId>>,
}
impl EvolvingScopeState {
    pub fn evaluated_receiver(&self, node: NodeId) -> Option<&EvaluatedReceiver> {
        for frame in self.frames.iter().rev() {
            if let Some(value) = frame.receivers.get(&node) {
                return Some(value);
            }
            if frame.call_boundary {
                break;
            }
        }
        None
    }
    fn set_evaluated_receiver(
        &mut self,
        node: NodeId,
        value: EvaluatedReceiver,
    ) -> Result<(), EvolvingError> {
        let when = self.reachable();
        let old = self
            .evaluated_receiver(node)
            .cloned()
            .unwrap_or(EvaluatedReceiver {
                when: self.guards.falsehood(),
                regions: ConditionalFact::known(None),
                positions: ConditionalFact::known(None),
                storage: ConditionalFact::known(None),
            });
        let value = EvaluatedReceiver {
            when: self.guards.select(when, value.when, old.when)?,
            regions: ConditionalFact::select(&self.guards, when, &value.regions, &old.regions)?,
            positions: ConditionalFact::select(
                &self.guards,
                when,
                &value.positions,
                &old.positions,
            )?,
            storage: ConditionalFact::select(&self.guards, when, &value.storage, &old.storage)?,
        };
        let index = self.frames.len() - 1;
        // Keep a cleared entry as an explicit tombstone in a child frame; an
        // absent map key would incorrectly reveal its parent's consumed operand.
        let previous = self.frames[index].receivers.insert(node, value);
        self.note_edit(Edit::Receiver(index, node, previous));
        Ok(())
    }
}
impl Engine<'_> {
    pub fn evaluated_place_evolving(
        &self,
        state: &mut EvolvingScopeState,
        source: &Place,
    ) -> Result<EvaluatedReceiver, ValidationError> {
        let when = state.reachable();
        let operands = self.operand_evolving(state, source)?;
        let mut regions = ConditionalFact::known(None);
        let mut positions = ConditionalFact::known(None);
        for (under, operand) in operands
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            let region = match operand.as_ref().unwrap() {
                Operand::Owned(region) => region,
                Operand::Constant(value) => {
                    return Err(ValidationError::ConstantAssignment(*value));
                }
            };
            state.set_reachable(under).map_err(invalid)?;
            let selected = self.resolve_evolving_parent(state, region)?;
            regions = ConditionalFact::select(
                &state.guards,
                under,
                &ConditionalFact::known(Some(region.clone())),
                &regions,
            )
            .map_err(guard_error)?;
            positions = ConditionalFact::select(&state.guards, under, &selected, &positions)
                .map_err(guard_error)?;
        }
        state.set_reachable(when).map_err(invalid)?;
        let storage = self.evolving_storage(state, &positions, when)?;
        Ok(EvaluatedReceiver {
            when,
            regions,
            positions,
            storage,
        })
    }
    pub fn capture_receiver_evolving(
        &self,
        state: &mut EvolvingScopeState,
        source: &Place,
        node: NodeId,
    ) -> Result<EvaluatedReceiver, ValidationError> {
        state.transaction(|state| {
            let when = state.reachable();
            if let Some(old) = state.evaluated_receiver(node) {
                let overlap = state.guards.and(when, old.when).map_err(guard_error)?;
                if !state.guards.is_false(overlap).map_err(guard_error)? {
                    return Err(ValidationError::ImplementationGap(
                        "evaluated receiver is already pending".into(),
                    ));
                }
            }
            let receiver = self.evaluated_place_evolving(state, source)?;
            state
                .set_evaluated_receiver(node, receiver.clone())
                .map_err(invalid)?;
            Ok(receiver)
        })
    }
    pub fn take_receiver_evolving(
        &self,
        state: &mut EvolvingScopeState,
        source: &Place,
        node: NodeId,
    ) -> Result<EvaluatedReceiver, ValidationError> {
        state.transaction(|state| {
            let when = state.reachable();
            let saved = state.evaluated_receiver(node).cloned().ok_or_else(|| {
                ValidationError::ImplementationGap("missing captured indexing receiver".into())
            })?;
            if !state
                .guards
                .implies(when, saved.when)
                .map_err(guard_error)?
            {
                return Err(ValidationError::ImplementationGap(
                    "captured indexing receiver is absent on a reachable guard".into(),
                ));
            }
            let current = self.evaluated_place_evolving(state, source)?;
            fn equality<T: Eq>(
                arena: &mut GuardArena,
                left: &ConditionalFact<T>,
                right: &ConditionalFact<T>,
            ) -> Result<GuardId, ValidationError> {
                let equal = left
                    .bind::<bool, GuardError>(arena, |left, _| Ok(right.map(|right| left == right)))
                    .map_err(guard_error)?;
                equal.predicate(arena, |same| *same).map_err(guard_error)
            }
            let same_region = equality(&mut state.guards, &saved.regions, &current.regions)?;
            let same_position = equality(&mut state.guards, &saved.positions, &current.positions)?;
            let same_storage = equality(&mut state.guards, &saved.storage, &current.storage)?;
            let valid = state
                .guards
                .and(same_region, same_position)
                .map_err(guard_error)?;
            let valid = state.guards.and(valid, same_storage).map_err(guard_error)?;
            if !state.guards.implies(when, valid).map_err(guard_error)? {
                let invalid = state.guards.not(valid).map_err(guard_error)?;
                let invalid = state.guards.and(when, invalid).map_err(guard_error)?;
                let source = saved
                    .regions
                    .guarded_values(&mut state.guards, invalid)
                    .map_err(guard_error)?;
                return Err(ValidationError::Inactive(
                    source[0].1.as_ref().unwrap().clone(),
                ));
            }
            state
                .set_evaluated_receiver(
                    node,
                    EvaluatedReceiver {
                        when: state.guards.falsehood(),
                        regions: ConditionalFact::known(None),
                        positions: ConditionalFact::known(None),
                        storage: ConditionalFact::known(None),
                    },
                )
                .map_err(invalid)?;
            Ok(EvaluatedReceiver {
                when,
                regions: ConditionalFact::select(
                    &state.guards,
                    when,
                    &saved.regions,
                    &ConditionalFact::known(None),
                )
                .map_err(guard_error)?,
                positions: ConditionalFact::select(
                    &state.guards,
                    when,
                    &saved.positions,
                    &ConditionalFact::known(None),
                )
                .map_err(guard_error)?,
                storage: ConditionalFact::select(
                    &state.guards,
                    when,
                    &saved.storage,
                    &ConditionalFact::known(None),
                )
                .map_err(guard_error)?,
            })
        })
    }
}
