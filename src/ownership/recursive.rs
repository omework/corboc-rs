//! Least fixed point of saved effect equations. Traces are finite witnesses of
//! semantic outcomes, not an expansion-depth proof. Recursive calls use the
//! currently known contracts; newly discovered outcomes feed their dependants.
use super::*;
use crate::ast::NodeId;
#[cfg(test)]
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
#[cfg(test)]
pub struct EffectTrace {
    pub steps: ProofLog<TraceStep>,
}
#[cfg(test)]
impl PartialEq for EffectTrace {
    fn eq(&self, other: &Self) -> bool {
        self.steps.shares_with(&other.steps) || self.steps == other.steps
    }
}
#[cfg(test)]
impl Eq for EffectTrace {}
#[cfg(test)]
impl EffectTrace {
    /// Replaying a complete witness validates every exact prefix it contains,
    /// including a prefix ending inside a nested invocation. Order and branch
    /// constraints must agree; a set of similar operations is insufficient.
    fn covers_prefix(&self, prefix: &Self) -> bool {
        if prefix.steps.len() > self.steps.len() {
            return false;
        }
        for (index, (full, short)) in self.steps.iter().zip(&prefix.steps).enumerate() {
            match (full, short) {
                (
                    TraceStep::Call {
                        node: a,
                        instruction: ai,
                        body: ab,
                    },
                    TraceStep::Call {
                        node: b,
                        instruction: bi,
                        body: bb,
                    },
                ) if a == b && ai == bi => {
                    if index + 1 == prefix.steps.len() {
                        if !ab.covers_prefix(bb) {
                            return false;
                        }
                    } else if ab != bb {
                        return false;
                    }
                }
                _ if full == short => {}
                _ => return false,
            }
        }
        true
    }
    fn requirements(&self) -> std::collections::BTreeSet<String> {
        let mut set = std::collections::BTreeSet::new();
        let mut pending: Vec<_> = self.steps.iter().collect();
        while let Some(step) = pending.pop() {
            match step {
                TraceStep::Instruction(i) => {
                    set.insert(format!("{}:{:?}", i.node.index(), i.instruction));
                }
                TraceStep::Call {
                    node,
                    instruction,
                    body,
                } => {
                    set.insert(format!("{}:{instruction:?}", node.index()));
                    pending.extend(&body.steps);
                }
                TraceStep::Unwind {
                    block,
                    unwind,
                    carry,
                } => {
                    set.insert(format!("unwind:{block:?}:{unwind}:{carry:?}"));
                }
                TraceStep::Exit { unwind, value } => {
                    set.insert(format!("exit:{unwind}:{value:?}"));
                }
            }
        }
        set
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(test)]
pub enum TraceStep {
    /// A scope-settlement edge retains its original CFG coordinate.
    Unwind {
        block: BlockId,
        unwind: usize,
        carry: Option<SlotId>,
    },
    Instruction(LocatedInstruction),
    Call {
        node: NodeId,
        instruction: FlowInstruction,
        body: Arc<EffectTrace>,
    },
    Exit {
        unwind: usize,
        value: Option<SlotId>,
    },
}

/// One guarded semantic outcome and its exact prerequisite/construction path.
/// The convergence signature is an ownership-stage deduplication key, not a
/// checkpoint or a source from which a caller reconstructs ownership state.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(test)]
pub struct ReturningEffect {
    pub postcondition_key: String,
    pub value: Option<SlotId>,
    pub requirements: Arc<EffectTrace>,
}
#[derive(Clone, Debug, Default)]
pub struct EffectContract {
    #[cfg(test)]
    pub(super) returns: BTreeMap<String, ReturningEffect>,
    #[cfg(test)]
    pub(super) prefixes: BTreeMap<String, Arc<EffectTrace>>,
    /// Shared guarded witness graph, never a set of complete returning traces.
    pub guarded_model: Option<Arc<GuardedBodyProof>>,
    pub candidate: Option<Arc<SimpleStateFunction>>,
    pub state_function: Option<Arc<ValidatedStateFunction>>,
    pub(super) equation_model: Option<Arc<GuardedContractModel>>,
    pub fixed_point: Option<Arc<ContractFixedPoint>>,
    pub scalar_prefix_coverage: Option<ScalarPrefixCoverage>,
    pub recursive: bool,
    pub proved: bool,
    /// Independent entry checks used to establish this contract. This is not
    /// a count of the nested graph walks in the historical application path.
    pub body_validations: usize,
    pub return_proof: Option<Arc<ReturnContractProof>>,
    pub reads: std::collections::BTreeSet<InputRegion>,
    pub writes: std::collections::BTreeSet<InputRegion>,
    /// Operand-form preconditions, distinct from parameter acquisition: an
    /// explicit temporary-source operation needs real restitutable storage.
    pub requires_storage: std::collections::BTreeSet<InputRegion>,
    /// Guarded boundary effects after saved per-invocation substitution. These
    /// preserve operation reach; the unguarded sets are summaries only.
    pub boundary_requirements: Option<Arc<BoundaryRequirements>>,
}

#[derive(Clone, Debug)]
pub struct BoundaryRequirements {
    pub guards: GuardProof,
    pub writes: std::collections::BTreeMap<InputRegion, GuardId>,
    /// Predicate identities from the attached local proof mapped into this
    /// saved equation domain. Later readers need not reconstruct their meaning.
    pub formal_bindings: std::collections::HashMap<PredicateId, GuardId>,
}
impl EffectContract {
    pub(super) fn absorb(
        &mut self,
        proof: &Arc<GuardedBodyProof>,
        ids: &OwnershipIdentities,
        code: &CallableEffects,
        types: &crate::types::TypeTable,
        hypotheses: &EffectTable,
    ) -> Result<bool, ValidationError> {
        let effects = proof.input_access_effects(ids, types, hypotheses)?;
        let before = (self.reads.len(), self.writes.len());
        self.reads.extend(effects.reads.iter().cloned());
        self.writes.extend(effects.writes.iter().cloned());
        let coverage = super::scalar_coverage::prove(code, proof, ids, types, hypotheses);
        let changed = self.scalar_prefix_coverage != coverage;
        self.scalar_prefix_coverage = coverage;
        self.guarded_model = Some(proof.clone());
        self.state_function = self
            .candidate
            .clone()
            .and_then(|function| ValidatedStateFunction::verify(function, proof));
        Ok(changed || before != (self.reads.len(), self.writes.len()))
    }
    pub fn return_sites(&self) -> impl ExactSizeIterator<Item = &GuardedProofEvent> {
        let (events, sites) = self
            .guarded_model
            .as_ref()
            .map(|proof| (proof.events.as_slice(), proof.root_returns.as_slice()))
            .unwrap_or((&[], &[]));
        sites.iter().map(move |&index| &events[index])
    }
    #[cfg(test)]
    pub fn returning_outcomes(&self) -> impl ExactSizeIterator<Item = &EffectTrace> {
        self.returns
            .values()
            .map(|outcome| outcome.requirements.as_ref())
    }
    #[cfg(test)]
    pub fn returning_effects(&self) -> impl ExactSizeIterator<Item = &ReturningEffect> {
        self.returns.values()
    }
    #[cfg(test)]
    pub fn checked_prefixes(&self) -> impl ExactSizeIterator<Item = &EffectTrace> {
        self.prefixes.values().map(Arc::as_ref)
    }
    #[cfg(test)]
    pub(super) fn absorb_legacy(
        &mut self,
        proof: &FlowResult,
        ids: &OwnershipIdentities,
        code: &CallableEffects,
        types: &crate::types::TypeTable,
    ) -> Result<bool, ValidationError> {
        let mut changed = false;
        for effects in proof
            .exits
            .iter()
            .map(|e| &e.state.effects)
            .chain(proof.prefixes.iter().map(|p| &p.effects))
        {
            self.reads.extend(effects.reads.iter().cloned());
            self.writes.extend(effects.writes.iter().cloned());
        }
        for exit in &proof.exits {
            let postcondition_key = super::canonical::key(&exit.state, ids)?;
            let key = format!("value{:?}:{}", exit.value, postcondition_key);
            if let std::collections::btree_map::Entry::Vacant(entry) = self.returns.entry(key) {
                entry.insert(ReturningEffect {
                    postcondition_key,
                    value: exit.value,
                    requirements: Arc::new(exit.evidence.trace.clone()),
                });
                changed = true;
            }
        }
        let coverage = super::scalar_coverage::prove_legacy(code, proof, ids, types);
        changed |= self.scalar_prefix_coverage != coverage;
        self.scalar_prefix_coverage = coverage;
        if self.scalar_prefix_coverage.is_some() {
            changed |= !self.prefixes.is_empty();
            self.prefixes.clear();
        } else {
            let before = self.prefixes.len();
            self.prefixes.retain(|_, prefix| {
                !self
                    .returns
                    .values()
                    .any(|trace| trace.requirements.covers_prefix(prefix))
            });
            changed |= self.prefixes.len() != before;
            // Prefixes establish input access requirements even for computations
            // that never return. Repeated recursive visits with the same requirements
            // add no new constraint and need no deeper witness.
            for prefix in &proof.prefixes {
                if self
                    .returns
                    .values()
                    .any(|trace| trace.requirements.covers_prefix(&prefix.trace))
                {
                    continue;
                }
                let key = format!(
                    "{:?}:{:?}:{:?}",
                    prefix.effects.reads,
                    prefix.effects.writes,
                    prefix.trace.requirements()
                );
                if let std::collections::btree_map::Entry::Vacant(entry) = self.prefixes.entry(key)
                {
                    entry.insert(Arc::new(prefix.trace.clone()));
                    changed = true;
                }
            }
        }
        if self.returns.len() + self.prefixes.len() > 4096 {
            return Err(super::lowering::gap(
                "recursive contract convergence limit exceeded; no proof published",
            ));
        }
        Ok(changed)
    }
}

#[cfg(test)]
impl FlowRunner<'_> {
    /// Reapply the witness through the shared engine to preserve the actual
    /// caller's restrictions and every nested obligation. No snapshot replaces
    /// caller ownership metadata and no callee AST is consulted.
    pub(super) fn replay(
        &mut self,
        trace: &EffectTrace,
        seed: FlowState,
    ) -> Result<FlowResult, ValidationError> {
        let entry = EntryResources::resolve(&seed);
        if self.stream.0.borrow().entry.is_none() {
            self.stream.0.borrow_mut().entry = Some(entry.clone());
        }
        let mut states = vec![seed];
        let mut proof = FlowResult {
            stream: self.stream.clone(),
            entry,
            ..FlowResult::default()
        };
        let prefixes = trace.steps.prefixes();
        for (index, (step, witness_prefix)) in trace.steps.iter().zip(prefixes).enumerate() {
            // Resource columns retain proof facts. Do not retain or rebuild
            // a complete conditional environment for every replay instruction.
            let mut successors = vec![];
            for state in states {
                let input_operation = ProofOperation::from(step);
                let prepared = super::resources::PreparedStep::new(
                    &state.facts,
                    Some(&input_operation),
                    self.engine.ids,
                    self.engine.types,
                    &self.stream,
                );
                match step {
                    TraceStep::Call {
                        node,
                        instruction:
                            FlowInstruction::Invoke {
                                callee,
                                arguments,
                                descriptor,
                                output,
                                cleanup,
                            },
                        body,
                    } => {
                        let alternatives = self.explore(&state, |runner, state| {
                            runner.invoke_trace(
                                state,
                                *node,
                                callee,
                                arguments,
                                descriptor.as_ref(),
                                *output,
                                cleanup,
                                Some(body),
                            )
                        })?;
                        for (_, call) in alternatives {
                            proof.steps.extend(call.steps);
                            proof.suspensions.extend(call.suspensions);
                            proof.prefixes.extend(call.prefixes);
                            for (mut next, actions) in call.outcomes {
                                next.evidence.trace.steps = witness_prefix.clone();
                                self.record_effects(&mut next, &actions);
                                // Preserve the same explicit invocation boundary
                                // as FlowRunner::run. Memory consumers must not
                                // reconstruct it from subsequent trace prefixes.
                                self.publish_cleanup(&mut proof);
                                proof.steps.push(
                                    FlowStep {
                                        resources: StepResources::default(),
                                        successor: None,
                                        block: BlockId(index),
                                        operation: next
                                            .evidence
                                            .trace
                                            .steps
                                            .last()
                                            .map(ProofOperation::from),
                                        call_requirements: next.call_requirements(),
                                        actions: actions.into_iter().map(|a| (*node, a)).collect(),
                                        instruction: Some(index),
                                        context: None,
                                        calls: vec![],
                                    }
                                    .complete_resources(
                                        &prepared,
                                        &next.facts,
                                        self.engine.ids,
                                        self.engine.types,
                                        &self.stream,
                                        self.effects,
                                    ),
                                );
                                successors.push(next);
                            }
                        }
                    }
                    TraceStep::Call { .. } => {
                        return Err(super::lowering::gap("invalid contract call instruction"));
                    }
                    TraceStep::Unwind {
                        block,
                        unwind,
                        carry,
                    } => {
                        for (mut next, actions) in self.explore(&state, |runner, next| {
                            let mut actions = vec![];
                            for _ in 0..*unwind {
                                actions.extend(runner.leave_scope(next, *carry)?);
                            }
                            next.record_trace_shared(step, witness_prefix.clone());
                            Ok(actions)
                        })? {
                            self.record_effects(&mut next, &actions);
                            self.publish_cleanup(&mut proof);
                            proof.steps.push(
                                FlowStep {
                                    resources: StepResources::default(),
                                    successor: None,
                                    block: *block,
                                    operation: next
                                        .evidence
                                        .trace
                                        .steps
                                        .last()
                                        .map(ProofOperation::from),
                                    call_requirements: next.call_requirements(),
                                    actions: actions
                                        .into_iter()
                                        .map(|a| (NodeId::new(0), a))
                                        .collect(),
                                    instruction: None,
                                    context: None,
                                    calls: vec![],
                                }
                                .complete_resources(
                                    &prepared,
                                    &next.facts,
                                    self.engine.ids,
                                    self.engine.types,
                                    &self.stream,
                                    self.effects,
                                ),
                            );
                            successors.push(next);
                        }
                    }
                    TraceStep::Instruction(located) => {
                        if matches!(located.instruction, FlowInstruction::Suspend) {
                            proof
                                .suspensions
                                .push(self.check_suspension(&state, located.node)?);
                        }
                        let alternatives = self.explore(&state, |runner, next| {
                            let actions = runner.execute(next, &located.instruction)?;
                            next.record_trace_shared(step, witness_prefix.clone());
                            Ok(actions)
                        });
                        let alternatives = match alternatives {
                            Err(ValidationError::ImpossibleAlternative) => continue,
                            result => result?,
                        };
                        for (mut next, actions) in alternatives {
                            self.record_effects(&mut next, &actions);
                            self.publish_cleanup(&mut proof);
                            proof.steps.push(
                                FlowStep {
                                    resources: StepResources::default(),
                                    successor: None,
                                    block: BlockId(index),
                                    operation: next
                                        .evidence
                                        .trace
                                        .steps
                                        .last()
                                        .map(ProofOperation::from),
                                    call_requirements: next.call_requirements(),
                                    actions: actions
                                        .into_iter()
                                        .map(|a| (located.node, a))
                                        .collect(),
                                    instruction: Some(index),
                                    context: None,
                                    calls: vec![],
                                }
                                .complete_resources(
                                    &prepared,
                                    &next.facts,
                                    self.engine.ids,
                                    self.engine.types,
                                    &self.stream,
                                    self.effects,
                                ),
                            );
                            successors.push(next);
                        }
                    }
                    TraceStep::Exit { unwind, value } => {
                        for (mut next, actions) in self.explore(&state, |runner, next| {
                            let mut actions = vec![];
                            for _ in 0..*unwind {
                                actions.extend(runner.leave_scope(next, *value)?);
                            }
                            next.record_trace_shared(step, witness_prefix.clone());
                            Ok(actions)
                        })? {
                            self.record_effects(&mut next, &actions);
                            self.publish_cleanup(&mut proof);
                            proof.exits.push(FlowExit {
                                block: BlockId(index),
                                state: next.checkpoint(),
                                evidence: next.evidence,
                                value: *value,
                            });
                        }
                    }
                }
            }
            states = successors;
        }
        proof.prefixes.extend(states.iter().map(FlowState::prefix));
        Ok(proof)
    }
}

pub(super) fn recursive_keys(
    table: &EffectTable,
) -> std::collections::HashSet<crate::body_typer::BodyKey> {
    let mut result = std::collections::HashSet::new();
    for root in table.entries.keys() {
        let mut pending = vec![root.clone()];
        let mut seen = std::collections::HashSet::new();
        while let Some(key) = pending.pop() {
            if !seen.insert(key.clone()) {
                continue;
            }
            if let Some(code) = table.get(&key) {
                for block in &code.graph.blocks {
                    for located in &block.instructions {
                        if let FlowInstruction::Invoke { callee, .. } = &located.instruction {
                            if callee == root {
                                result.insert(root.clone());
                            } else {
                                pending.push(callee.clone());
                            }
                        }
                    }
                }
            }
        }
    }
    result
}

#[cfg(test)]
mod history_tests {
    use super::*;

    #[test]
    fn shared_trace_histories_keep_exact_nested_prefix_and_order_requirements() {
        let event = |node, slot| {
            TraceStep::Instruction(LocatedInstruction {
                node: NodeId::new(node),
                instruction: FlowInstruction::Finalize(Place::whole(SlotId(slot))),
            })
        };
        let inner_short = EffectTrace {
            steps: [event(1, 0)].into_iter().collect(),
        };
        let mut inner_full = inner_short.clone();
        inner_full.steps.push(event(2, 1));
        inner_full.steps.push(TraceStep::Exit {
            unwind: 1,
            value: None,
        });
        assert!(std::ptr::eq(
            inner_short.steps.last().unwrap(),
            inner_full.steps.iter().next().unwrap()
        ));
        let call = |body| TraceStep::Call {
            node: NodeId::new(8),
            instruction: FlowInstruction::Invoke {
                callee: crate::body_typer::BodyKey {
                    declaration: NodeId::new(3),
                    arguments: vec![],
                },
                arguments: vec![Place::whole(SlotId(0))],
                descriptor: None,
                output: SlotId(2),
                cleanup: vec![],
            },
            body: Arc::new(body),
        };
        let full = EffectTrace {
            steps: [
                call(inner_full),
                TraceStep::Exit {
                    unwind: 1,
                    value: None,
                },
            ]
            .into_iter()
            .collect(),
        };
        let mut prefix = EffectTrace {
            steps: [call(inner_short)].into_iter().collect(),
        };
        assert!(full.covers_prefix(&prefix));
        assert!(!prefix.covers_prefix(&full));
        prefix.steps.push(TraceStep::Exit {
            unwind: 1,
            value: None,
        });
        assert!(!full.covers_prefix(&prefix)); // Partial call may only end a prefix.
        let wrong = EffectTrace {
            steps: [call(EffectTrace {
                steps: [event(2, 1), event(1, 0)].into_iter().collect(),
            })]
            .into_iter()
            .collect(),
        };
        assert!(!full.covers_prefix(&wrong));
    }
}
