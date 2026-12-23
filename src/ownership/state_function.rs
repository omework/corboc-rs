//! Initial ownership-only callable state functions. These contain a boundary
//! mapping and its source-coordinate recipe, never a body CFG. Derivation reads
//! saved primitives; application uses the existing common primitive engine.
use super::*;
mod construction;
use crate::{
    ast::{NodeId, ScopeId},
    body_typer::BodyKey,
};
use std::sync::Arc;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParameterExit {
    /// The input is restored with its original predecessor relationships.
    Restituted,
    /// The declared retain contract promises no restitution.
    Retained,
    /// The result carries this input's possession and existing obligations.
    CarriedByResult,
}

#[derive(Clone, Debug)]
pub struct SimpleStateFunction {
    pub key: BodyKey,
    pub inputs: Vec<EffectParameter>,
    pub parameters: Vec<ParameterExit>,
    pub return_type: TypeId,
    pub result_parameter: Option<usize>,
    /// A result rooted in newly constructed storage, not a formal input.
    pub created_result: Option<SlotId>,
    /// New invocation-local bindings. Shared primitives allocate identities for
    /// fresh storage and preserve existing storage for transported possessions.
    pub entries: Vec<StateEntry>,
    pub(super) steps: Vec<BoundaryStep>,
    pub(super) block: BlockId,
    pub(super) exit_node: NodeId,
    pub(super) exit_value: Option<SlotId>,
    pub(super) unwind: usize,
}

/// A new binding declared by a state function. Vacant entries reserve an
/// initialization position; initialized entries use the ordinary value rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateEntry {
    pub slot: SlotId,
    pub origin: LabelOrigin,
    pub value: StateEntryValue,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StateEntryValue {
    Vacant(ValueShape),
    Initialized(ValueInit),
}

/// Construction transitions only. In particular there is no Invoke, branch,
/// loop, opaque operation, native operation or arbitrary body instruction.
#[derive(Clone, Debug)]
pub(super) enum BoundaryOperation {
    Enter(ScopeId),
    Leave,
    Entry(StateEntry),
    Begin(Place),
    Complete(Place),
    Assign {
        target: Place,
        source: Place,
        effect: AssignmentEffect,
        acquired: bool,
    },
    Expand {
        source: Place,
        shape: ValueShape,
    },
    CheckTemporary(Place),
    Finish {
        slots: Vec<SlotId>,
        survivors: Vec<Place>,
    },
    FinishProjection(Place),
    Finalize(Place),
    Alternatives {
        source: Place,
        allowed: std::collections::BTreeSet<crate::symbol::SymbolId>,
    },
}
#[derive(Clone, Debug)]
pub(super) struct BoundaryStep {
    pub node: NodeId,
    pub instruction: usize,
    pub operation: BoundaryOperation,
}
impl BoundaryStep {
    pub fn primitive(&self) -> FlowInstruction {
        match &self.operation {
            BoundaryOperation::Enter(scope) => FlowInstruction::EnterScope(*scope),
            BoundaryOperation::Leave => FlowInstruction::LeaveScope { carry: None },
            BoundaryOperation::Entry(entry) => match &entry.value {
                StateEntryValue::Vacant(shape) => FlowInstruction::Reserve {
                    slot: entry.slot,
                    origin: entry.origin,
                    shape: shape.clone(),
                },
                StateEntryValue::Initialized(value) => FlowInstruction::Bind {
                    slot: entry.slot,
                    origin: entry.origin,
                    value: value.clone(),
                },
            },
            BoundaryOperation::Begin(place) => FlowInstruction::BeginInitialization(place.clone()),
            BoundaryOperation::Complete(place) => {
                FlowInstruction::CompleteInitialization(place.clone())
            }
            BoundaryOperation::Assign {
                target,
                source,
                effect,
                acquired,
            } => FlowInstruction::Assign {
                target: target.clone(),
                source: source.clone(),
                effect: *effect,
                acquired: *acquired,
            },
            BoundaryOperation::Expand { source, shape } => FlowInstruction::Expand {
                source: source.clone(),
                shape: shape.clone(),
            },
            BoundaryOperation::CheckTemporary(source) => {
                FlowInstruction::CheckTemporarySource(source.clone())
            }
            BoundaryOperation::Finish { slots, survivors } => FlowInstruction::Finish {
                slots: slots.clone(),
                survivors: survivors.clone(),
            },
            BoundaryOperation::FinishProjection(source) => {
                FlowInstruction::FinishProjection(source.clone())
            }
            BoundaryOperation::Finalize(source) => FlowInstruction::Finalize(source.clone()),
            BoundaryOperation::Alternatives { source, allowed } => {
                FlowInstruction::RestrictAlternatives {
                    source: source.clone(),
                    allowed: allowed.clone(),
                }
            }
        }
    }
}

/// Private construction keeps a candidate mapping distinct from its successful
/// local body proof. Call receipts share this evidence instead of rechecking it.
#[derive(Clone)]
pub struct ValidatedStateFunction {
    function: Arc<SimpleStateFunction>,
    proof: Arc<GuardedBodyProof>,
}
impl std::fmt::Debug for ValidatedStateFunction {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("ValidatedStateFunction")
            .field("function", &self.function)
            .field("proof_key", &self.proof.key)
            .finish()
    }
}
impl ValidatedStateFunction {
    pub fn function(&self) -> &SimpleStateFunction {
        &self.function
    }
    pub fn proof(&self) -> &Arc<GuardedBodyProof> {
        &self.proof
    }
    pub(super) fn verify(
        function: Arc<SimpleStateFunction>,
        proof: &Arc<GuardedBodyProof>,
    ) -> Option<Arc<Self>> {
        if proof.key != function.key
            || proof.root_returns.len() != 1
            || !proof.resources.guards.is_true(proof.continuing).ok()?
            || !proof.loop_closures.is_empty()
            || !proof.suspensions.is_empty()
        {
            return None;
        }
        if function.created_result.is_some()
            && (function.created_result != function.exit_value
                || function.result_parameter.is_some())
        {
            return None;
        }
        let declared: Vec<_> = function
            .steps
            .iter()
            .filter_map(|step| match &step.operation {
                BoundaryOperation::Entry(entry) => Some(entry),
                _ => None,
            })
            .collect();
        if !declared.iter().copied().eq(function.entries.iter()) {
            return None;
        }
        // A later body must establish this actual mapping, not merely have
        // compatible header types or coincidentally similar final flags.
        let local: Vec<_> = proof
            .steps
            .iter()
            .filter(|step| step.source.body == function.key && step.source.calls.is_empty())
            .collect();
        if local.len() != function.steps.len() + 1 {
            return None;
        }
        for (observed, expected) in local.iter().zip(&function.steps) {
            if observed.source.block != function.block
                || observed.source.instruction != Some(expected.instruction)
                || !matches!(&observed.operation, Some(ProofOperation::Instruction(instruction))
                    if instruction.node == expected.node && instruction.instruction == expected.primitive())
            {
                return None;
            }
        }
        if local.last()?.source.block != function.block
            || local.last()?.source.node != function.exit_node
        {
            return None;
        }
        if !matches!(local.last()?.operation, Some(ProofOperation::Exit { unwind, value })
            if unwind == function.unwind && value == function.exit_value)
        {
            return None;
        }
        if proof.entry.roots.len() != function.inputs.len()
            || proof.entry.shadows.len() != function.inputs.len()
            || function.parameters.len() != function.inputs.len()
        {
            return None;
        }
        let event = proof.events.get(proof.root_returns[0])?;
        let GuardedWitness::Return {
            when,
            output,
            positions,
        } = &event.witness
        else {
            return None;
        };
        let resources = &proof.resources;
        let guards = &resources.guards;
        for (index, disposition) in function.parameters.iter().enumerate() {
            let shadow = &proof.entry.shadows[index];
            let active = resources
                .active
                .at(guards, shadow, event.point, *when)
                .ok()?
                .into_iter()
                .map(|(guard, ())| guard)
                .collect::<Vec<_>>();
            let initialized = resources
                .initialized
                .at(guards, shadow, event.point, *when)
                .ok()?
                .into_iter()
                .map(|(guard, ())| guard)
                .collect::<Vec<_>>();
            if *disposition == ParameterExit::CarriedByResult {
                // An ended retained input is not proof that the result carries
                // it: it may simply have been finalized. Match the actual live
                // output component storage under the same return guards.
                let expected = *proof.entry.roots.get(index)?;
                let mut carried = vec![];
                for (selected, root) in positions {
                    for position in std::iter::once(root)
                        .chain(resources.descendants.get(root).into_iter().flatten())
                    {
                        for (stored, address) in resources
                            .storage
                            .at(guards, position, event.point, *when)
                            .ok()?
                        {
                            if *address != expected {
                                continue;
                            }
                            for (live, ()) in resources
                                .active
                                .at(guards, position, event.point, *when)
                                .ok()?
                            {
                                for (ready, ()) in resources
                                    .initialized
                                    .at(guards, position, event.point, *when)
                                    .ok()?
                                {
                                    carried.push(vec![*selected, stored, live, ready]);
                                }
                            }
                        }
                    }
                }
                if !guards.all_imply_any_terms(&[*when], &carried).ok()? {
                    return None;
                }
            }
            match disposition {
                ParameterExit::Restituted => {
                    if !guards.all_imply_any(&[*when], &active).ok()?
                        || !guards.all_imply_any(&[*when], &initialized).ok()?
                    {
                        return None;
                    }
                }
                ParameterExit::Retained | ParameterExit::CarriedByResult => {
                    if active
                        .iter()
                        .any(|guard| guards.compatible(*when, *guard).unwrap_or(true))
                    {
                        return None;
                    }
                    if !function.inputs[index].contract.retain
                        && !guards.all_imply_any(&[*when], &initialized).ok()?
                    {
                        return None;
                    }
                }
            }
        }
        match function.result_parameter {
            None if function.created_result.is_some() => {
                // The exact construction transitions above must establish the
                // result. A new root must not reuse a formal input's storage;
                // its components can still carry the original temporary loans.
                if output.is_empty() {
                    return None;
                }
                for (selected, position) in positions {
                    for (under, storage) in resources
                        .storage
                        .at(guards, position, event.point, *when)
                        .ok()?
                    {
                        if proof.entry.roots.contains(storage)
                            && guards.all_compatible(&[*when, *selected, under]).ok()?
                        {
                            return None;
                        }
                    }
                }
            }
            None if output.is_empty() && positions.is_empty() => {}
            Some(parameter)
                if !positions.is_empty()
                    && output
                        .iter()
                        .all(|(_, value)| matches!(value, Operand::Owned(_))) =>
            {
                let expected = *proof.entry.roots.get(parameter)?;
                for (selected, position) in positions {
                    let mut matching = vec![];
                    for (under, storage) in resources
                        .storage
                        .at(guards, position, event.point, *when)
                        .ok()?
                    {
                        if *storage == expected {
                            matching.push(under);
                        } else if guards.all_compatible(&[*when, *selected, under]).ok()? {
                            return None;
                        }
                    }
                    if !guards.all_imply_any(&[*when, *selected], &matching).ok()? {
                        return None;
                    }
                }
            }
            _ => return None,
        }
        Some(Arc::new(Self {
            function,
            proof: proof.clone(),
        }))
    }
}
impl SimpleStateFunction {
    /// Construct a candidate from resolved primitives before any body checks.
    /// It may be assumed only in a private level draft; public success requires
    /// pairing with the later successful local proof and dependency discharge.
    pub(super) fn candidate(code: &CallableEffects) -> Option<Arc<Self>> {
        if code.is_async
            || !code.captures.is_empty()
            || code.parameters.iter().any(|p| p.descriptor)
            || code.graph.blocks.len() != 1
        {
            return None;
        }
        let block = code.graph.entry;
        let body = code.graph.blocks.get(block.0)?;
        let Terminator::Exit { unwind, value } = body.terminator else {
            return None;
        };
        construction::derive(code, block, body, unwind, value)
    }
}
