//! Least fixed point of saved effect equations. Traces are finite witnesses of
//! semantic outcomes, not an expansion-depth proof. Recursive calls use the
//! currently known contracts; newly discovered outcomes feed their dependants.
use super::*;
use crate::ast::NodeId;
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EffectTrace {
    pub steps: Vec<TraceStep>,
}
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EffectContract {
    pub(super) returns: BTreeMap<String, Arc<EffectTrace>>,
    pub(super) prefixes: BTreeMap<String, Arc<EffectTrace>>,
    pub recursive: bool,
    pub proved: bool,
    pub reads: std::collections::BTreeSet<InputRegion>,
    pub writes: std::collections::BTreeSet<InputRegion>,
}
impl EffectContract {
    pub fn returning_outcomes(&self) -> impl ExactSizeIterator<Item = &EffectTrace> {
        self.returns.values().map(Arc::as_ref)
    }
    pub fn checked_prefixes(&self) -> impl ExactSizeIterator<Item = &EffectTrace> {
        self.prefixes.values().map(Arc::as_ref)
    }
    pub(super) fn absorb(
        &mut self,
        proof: &FlowResult,
        ids: &OwnershipIdentities,
    ) -> Result<bool, ValidationError> {
        let mut changed = false;
        for state in proof.exits.iter().map(|e| &e.state).chain(&proof.prefixes) {
            self.reads.extend(state.reads.iter().cloned());
            self.writes.extend(state.writes.iter().cloned());
        }
        for exit in &proof.exits {
            let key = format!(
                "value{:?}:{}",
                exit.value,
                super::canonical::key(&exit.state, ids)?
            );
            if let std::collections::btree_map::Entry::Vacant(entry) = self.returns.entry(key) {
                entry.insert(Arc::new(exit.state.trace.clone()));
                changed = true;
            }
        }
        let before = self.prefixes.len();
        self.prefixes.retain(|_, prefix| {
            !self
                .returns
                .values()
                .any(|trace| trace.covers_prefix(prefix))
        });
        changed |= self.prefixes.len() != before;
        // Prefixes establish input access requirements even for computations
        // that never return. Repeated recursive visits with the same requirements
        // add no new constraint and need no deeper witness.
        for prefix in &proof.prefixes {
            if self
                .returns
                .values()
                .any(|trace| trace.covers_prefix(&prefix.trace))
            {
                continue;
            }
            let key = format!(
                "{:?}:{:?}:{:?}",
                prefix.reads,
                prefix.writes,
                prefix.trace.requirements()
            );
            if let std::collections::btree_map::Entry::Vacant(entry) = self.prefixes.entry(key) {
                entry.insert(Arc::new(prefix.trace.clone()));
                changed = true;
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

impl FlowRunner<'_> {
    /// Reapply the witness through the shared engine to preserve the actual
    /// caller's restrictions and every nested obligation. No snapshot replaces
    /// caller ownership metadata and no callee AST is consulted.
    pub(super) fn replay(
        &mut self,
        trace: &EffectTrace,
        seed: FlowState,
    ) -> Result<FlowResult, ValidationError> {
        let mut states = vec![seed];
        let mut proof = FlowResult::default();
        for (index, step) in trace.steps.iter().enumerate() {
            let mut successors = vec![];
            for state in states {
                let before = state.clone();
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
                                self.record_effects(&mut next, &actions);
                                // Preserve the same explicit invocation boundary
                                // as FlowRunner::run. Memory consumers must not
                                // reconstruct it from subsequent trace prefixes.
                                proof.steps.append(&mut self.cleanup_observations);
                                proof.steps.push(FlowStep {
                                    successor: None,
                                    block: BlockId(index),
                                    before: before.clone(),
                                    after: next.clone(),
                                    actions: actions.into_iter().map(|a| (*node, a)).collect(),
                                    instruction: Some(index),
                                    context: None,
                                    calls: vec![],
                                });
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
                            next.trace.steps.push(step.clone());
                            Ok(actions)
                        })? {
                            self.record_effects(&mut next, &actions);
                            proof.steps.append(&mut self.cleanup_observations);
                            proof.steps.push(FlowStep {
                                successor: None,
                                block: *block,
                                before: before.clone(),
                                after: next.clone(),
                                actions: actions.into_iter().map(|a| (NodeId::new(0), a)).collect(),
                                instruction: None,
                                context: None,
                                calls: vec![],
                            });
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
                            next.trace.steps.push(step.clone());
                            Ok(actions)
                        });
                        let alternatives = match alternatives {
                            Err(ValidationError::ImpossibleAlternative) => continue,
                            result => result?,
                        };
                        for (mut next, actions) in alternatives {
                            self.record_effects(&mut next, &actions);
                            proof.steps.append(&mut self.cleanup_observations);
                            proof.steps.push(FlowStep {
                                successor: None,
                                block: BlockId(index),
                                before: before.clone(),
                                after: next.clone(),
                                actions: actions.into_iter().map(|a| (located.node, a)).collect(),
                                instruction: Some(index),
                                context: None,
                                calls: vec![],
                            });
                            successors.push(next);
                        }
                    }
                    TraceStep::Exit { unwind, value } => {
                        for (mut next, actions) in self.explore(&state, |runner, next| {
                            let mut actions = vec![];
                            for _ in 0..*unwind {
                                actions.extend(runner.leave_scope(next, *value)?);
                            }
                            next.trace.steps.push(step.clone());
                            Ok(actions)
                        })? {
                            self.record_effects(&mut next, &actions);
                            proof.steps.append(&mut self.cleanup_observations);
                            proof.exits.push(FlowExit {
                                block: BlockId(index),
                                state: next,
                                value: *value,
                            });
                        }
                    }
                }
            }
            states = successors;
        }
        proof.prefixes.extend(states);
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
