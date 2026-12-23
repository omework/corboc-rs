//! Effectful finalization uses the same primitive transaction as an explicit
//! operation. A choice tape enumerates cleanup outcomes; replay starts from the
//! original state and never commits an intermediate, partially settled boundary.
use super::*;
use crate::body_typer::BodyKey;

pub(super) struct CleanupChoice<'a> {
    pub stream: super::proof_stream::ProofStream,
    pub effects: &'a EffectTable,
    pub choices: Vec<usize>,
    pub cursor: usize,
    pub forks: Vec<Vec<usize>>,
    pub stack: Vec<BodyKey>,
    pub observations: Vec<FlowStep>,
}
impl CleanupChoice<'_> {
    /// Boundary exploration uses one tape for every semantic outcome, whether
    /// selected by a callback or by a sum value's active alternative.
    pub(super) fn choose(&mut self, count: usize) -> Result<usize, ValidationError> {
        let selected = self.choices.get(self.cursor).copied().unwrap_or(0);
        if selected >= count {
            return Err(super::lowering::gap("invalid boundary replay choice"));
        }
        if self.cursor >= self.choices.len() {
            for other in 1..count {
                let mut fork = self.choices.clone();
                fork.push(other);
                self.forks.push(fork);
            }
            self.choices.push(0);
        }
        self.cursor += 1;
        Ok(selected)
    }
}
impl Engine<'_> {
    pub(super) fn run_cleanup(
        &mut self,
        state: &mut PathState,
        position: &OwnershipPosition,
        actions: &mut Vec<Action>,
    ) -> Result<(), ValidationError> {
        let Some(mut choice) = self.cleanup.take() else {
            return Ok(());
        };
        let result = (|| {
            let tree = state
                .position(position)
                .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?;
            let ty = self.type_of(tree)?;
            let Some(key) = choice.effects.cleanup(ty).cloned() else {
                return Ok(());
            };
            let code = choice
                .effects
                .get(&key)
                .ok_or_else(|| super::lowering::gap("missing clean effect program"))?;
            if code.parameters.len() != 1
                || code.parameters[0].contract.retain
                || !matches!(
                    self.types.get(code.return_type),
                    Some(crate::types::Type::Unit)
                )
            {
                return Err(super::lowering::gap(
                    "clean must temporarily acquire self and return unit",
                ));
            }
            let owner = super::boundary::effective_owners(state)
                .into_iter()
                .find(|o| o.id() == position.owner)
                .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?;
            let node = key.declaration;
            let label = self.ids.fresh_label(LabelOrigin::Temporary(node));
            let mut input = FlowState::new(state.clone());
            let acquired = self.apply(
                &mut input.path,
                &Operation::Transfer {
                    source: Region {
                        label: owner.label(),
                        path: position.path.clone(),
                    },
                    destination: label,
                    contract: code.parameters[0].contract,
                },
            )?;
            input.bindings.insert(SlotId(0), label);
            let mut runner = FlowRunner::new(Engine::new(self.ids, self.symbols, self.types))
                .with_effects(choice.effects);
            runner.stream = choice.stream.clone();
            runner.call_stack = choice.stack.clone();
            let result = runner.invoke(
                &input,
                node,
                &key,
                &[Place::whole(SlotId(0))],
                None,
                SlotId(1),
                &[SlotId(0)],
            )?;
            if result.outcomes.is_empty() {
                return Err(ValidationError::DivergingCleanup);
            }
            let selected = choice.choose(result.outcomes.len())?;
            choice.observations.extend(result.steps);
            let (mut output, extra) = result.outcomes.into_iter().nth(selected).unwrap();
            let region = output.region(&Place::whole(SlotId(1)))?;
            let finalized = runner
                .engine
                .apply(&mut output.path, &Operation::Finalize { source: region })?;
            state.settle_context(output.facts.path)?;
            // These are effect facts for validation/reporting. The Clean action
            // itself is the code-generation call site; its compiled body is saved.
            actions.extend(acquired.actions);
            actions.extend(extra);
            actions.extend(finalized.actions);
            Ok(())
        })();
        self.cleanup = Some(choice);
        result
    }
}

impl FlowRunner<'_> {
    pub(super) fn explore<T>(
        &mut self,
        seed: &FlowState,
        mut operation: impl FnMut(&mut Self, &mut FlowState) -> Result<T, ValidationError>,
    ) -> Result<Vec<(FlowState, T)>, ValidationError> {
        let mut pending = vec![vec![]];
        let mut outcomes = vec![];
        while let Some(choices) = pending.pop() {
            if pending.len() + outcomes.len() > self.max_states {
                return Err(super::lowering::gap(
                    "cleanup path exploration limit exceeded",
                ));
            }
            self.engine.cleanup = self.effects.map(|effects| CleanupChoice {
                stream: self.stream.clone(),
                effects,
                choices,
                cursor: 0,
                forks: vec![],
                stack: self.call_stack.clone(),
                observations: vec![],
            });
            let mut next = seed.clone();
            let result = operation(self, &mut next);
            if let Some(choice) = self.engine.cleanup.take() {
                if choice.cursor > 0 {
                    next.booleans.clear();
                    next.boolean_snapshots.clear();
                }
                pending.extend(choice.forks);
                if result.is_ok() {
                    self.cleanup_observations.extend(choice.observations);
                }
            }
            match result {
                Ok(value) => outcomes.push((next, value)),
                Err(ValidationError::DivergingCleanup) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(outcomes)
    }
}
