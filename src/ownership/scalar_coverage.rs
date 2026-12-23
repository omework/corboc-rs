//! Coverage of scalar-only prefixes, derived from a successful primitive proof.
//! Complete returning witnesses remain authoritative for effects and placement.
use super::*;
use crate::types::{Type, TypeTable};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScalarPrefixCoverage {
    pub reachable_blocks: BTreeSet<BlockId>,
    pub return_type: TypeId,
}

fn scalar(types: &TypeTable, ty: TypeId) -> bool {
    matches!(types.get(ty), Some(Type::Builtin(kind)) if *kind != crate::ast::BuiltinTypeKind::Str)
}
fn whole(place: &Place) -> bool {
    place.path.is_empty()
}
fn shape(types: &TypeTable, shape: &ValueShape) -> bool {
    scalar(types, shape.ty) && !shape.opaque && shape.children.is_empty()
}
fn init(types: &TypeTable, value: &ValueInit, parameters: &[EffectParameter]) -> bool {
    match value {
        ValueInit::Fresh(s) | ValueInit::Boolean(s, _) => shape(types, s),
        ValueInit::Copy(p) => whole(p),
        // These slots can originate only from fresh/copy scalar initialization
        // in this whitelist. A parameter may instead be a constant at a call.
        ValueInit::Move(p) | ValueInit::Acquire { source: p, .. } => {
            whole(p) && parameters.iter().all(|input| input.slot != p.slot)
        }
        // Immutable operands depend on the provisional constant policy. Native
        // addresses and source captures have no eligibility shortcut here.
        _ => false,
    }
}
fn instruction(
    types: &TypeTable,
    instruction: &FlowInstruction,
    parameters: &[EffectParameter],
) -> bool {
    use FlowInstruction as F;
    match instruction {
        F::Compute { computation, .. } => {
            shape(types, &computation.shape)
                && computation
                    .operand_types
                    .iter()
                    .all(|&ty| scalar(types, ty))
                && computation.operands.iter().all(|operand| match operand {
                    ScalarOperand::Place(p) => whole(p),
                    ScalarOperand::Bits(_) => true,
                })
        }
        F::Reserve { shape: s, .. } => shape(types, s),
        F::Bind { value, .. } | F::Rebind { value, .. } => init(types, value, parameters),
        F::Assign {
            target,
            source,
            effect: AssignmentEffect::Definitive,
            ..
        } => whole(target) && whole(source),
        F::Access { source, .. } | F::Finalize(source) => whole(source),
        // Temporary acquisition, transfers, expansion and legacy position writes
        // can require an owned input where an actual argument is an immutable
        // constant. Entry readability alone does not cover those requirements.
        F::Finish { survivors, .. } => survivors.iter().all(whole),
        F::EnterScope(_) | F::LeaveScope { .. } => true,
        _ => false,
    }
}

/// Traverse saved edges, requiring a DAG whose every reachable leaf is a normal
/// value-returning exit. A forward join is not a cycle; an unvisited Halt is not
/// an execution path. Unknown/missing edges decline coverage.
fn blocks(code: &CallableEffects, types: &TypeTable) -> Option<BTreeSet<BlockId>> {
    fn visit(
        code: &CallableEffects,
        types: &TypeTable,
        colors: &mut [u8],
        id: BlockId,
    ) -> Option<()> {
        match *colors.get(id.0)? {
            1 => return None,
            2 => return Some(()),
            _ => {}
        }
        colors[id.0] = 1;
        let block = code.graph.blocks.get(id.0)?;
        if !block
            .instructions
            .iter()
            .all(|i| instruction(types, &i.instruction, &code.parameters))
        {
            return None;
        }
        let edges = match &block.terminator {
            Terminator::Jump(edge) => vec![edge],
            Terminator::Branch {
                truth: Truth::True,
                yes,
                ..
            } => vec![yes],
            Terminator::Branch {
                truth: Truth::False,
                no,
                ..
            } => vec![no],
            Terminator::Branch { yes, no, .. } => vec![yes, no],
            Terminator::TestBoolean { source, yes, no } if whole(source) => vec![yes, no],
            Terminator::Exit { value: Some(_), .. } => vec![],
            _ => return None,
        };
        for edge in edges {
            visit(code, types, colors, edge.target)?;
        }
        colors[id.0] = 2;
        Some(())
    }
    let mut colors = vec![0; code.graph.blocks.len()];
    visit(code, types, &mut colors, code.graph.entry)?;
    Some(
        colors
            .into_iter()
            .enumerate()
            .filter_map(|(i, color)| (color == 2).then_some(BlockId(i)))
            .collect(),
    )
}

pub(super) fn prove(
    code: &CallableEffects,
    proof: &GuardedBodyProof,
    ids: &OwnershipIdentities,
    types: &TypeTable,
    effects: &EffectTable,
) -> Option<ScalarPrefixCoverage> {
    if code.is_async || !code.captures.is_empty() || !scalar(types, code.return_type)
        || code.parameters.iter().any(|p| p.descriptor || !scalar(types, p.ty))
        || proof.root_returns.is_empty() || !proof.suspensions.is_empty()
        || proof.steps.iter().any(|row| !row.calls.is_empty() || row.source.body != code.key)
        || proof.resources.types.values().any(|&ty| !scalar(types, ty))
        || proof.resources.slots.any_value(|value| matches!(value, SavedSlotValue::Constant(_)))
    { return None; }
    let reachable_blocks = blocks(code, types)?;
    for &block in &reachable_blocks {
        let saved = code.graph.blocks.get(block.0)?;
        for (index, loc) in saved.instructions.iter().enumerate() {
            if !proof.steps.iter().any(|row| row.block == block && row.instruction == Some(index) && matches!(&row.operation, Some(ProofOperation::Instruction(actual)) if actual == loc) && !row.endings.is_empty()) { return None; }
        }
        if !proof.steps.iter().any(|row| row.block == block && row.instruction.is_none()) { return None; }
    }
    let access = proof.input_access_effects(ids, types, effects).ok()?;
    if !access.writes.is_empty() || access.reads.iter().any(|r| r.parameter >= code.parameters.len() || !r.path.is_empty()) { return None; }
    let r = &proof.resources;
    for &index in &proof.root_returns {
        let event = proof.events.get(index)?;
        if !reachable_blocks.contains(&r.points.get(event.point.ordinal())?.source.block) { return None; }
        let GuardedWitness::Return { when, positions, .. } = &event.witness else { return None; };
        if positions.is_empty() { return None; }
        for (under, position) in positions {
            let context = r.point_condition(event.point, *when).ok()?.and(&r.guards, *under).ok()??;
            let storage = r.storage.at(&r.guards, position, event.point, *when).ok()?;
            if storage.is_empty() { return None; }
            for (stored, &address) in storage {
                let Some(condition) = context.and(&r.guards, stored).ok()? else { continue; };
                if ids.address(address)?.ty != code.return_type || proof.entry.origins.contains_key(&address) { return None; }
                for column in [&r.initialized, &r.available] {
                    let flags = column.at(&r.guards, position, event.point, *when).ok()?.into_iter().map(|(g,_)| g).collect::<Vec<_>>();
                    if !condition.covered_by(&r.guards, &flags).ok()? { return None; }
                }
                let definitive = r.predecessor.at(&r.guards, position, event.point, *when).ok()?.into_iter().filter(|(_,p)| **p == SavedPredecessor::Definitive).map(|(g,_)| g).collect::<Vec<_>>();
                if !condition.covered_by(&r.guards, &definitive).ok()? { return None; }
                let bounds = r.bounds.at(&r.guards, position, event.point, *when).ok()?.into_iter().filter(|(_,b)| b.storage == address && !b.derived).map(|(g,_)| g).collect::<Vec<_>>();
                if !condition.covered_by(&r.guards, &bounds).ok()? { return None; }
            }
        }
    }
    Some(ScalarPrefixCoverage { reachable_blocks, return_type: code.return_type })
}

#[cfg(test)]
pub(super) fn prove_legacy(
    code: &CallableEffects,
    proof: &FlowResult,
    ids: &OwnershipIdentities,
    types: &TypeTable,
) -> Option<ScalarPrefixCoverage> {
    if code.is_async
        || !code.captures.is_empty()
        || !scalar(types, code.return_type)
        || code
            .parameters
            .iter()
            .any(|p| p.descriptor || !scalar(types, p.ty))
        || proof.exits.is_empty()
        || !proof.suspensions.is_empty()
    {
        return None;
    }
    let reachable_blocks = blocks(code, types)?;
    // Finalization can have an implicit callback even without an Invoke in the
    // source graph. The saved proof must contain only this activation's rows.
    if proof.steps.iter().any(|row| {
        !row.calls.is_empty() || row.context.as_ref().is_some_and(|key| key != &code.key)
    }) {
        return None;
    }
    // Inspect the saved successful proof, not another run of the body. This
    // closes indirect input-write aliases and untyped/malformed primitive gaps.
    // In this candidate DAG every instruction/exit has a successful step row;
    // Invoke, Halt, cycles and implicit callbacks already disqualify coverage.
    // Prefixes therefore need only their independently saved access effects,
    // not another copy of the corresponding row's ownership facts.
    for prefix in &proof.prefixes {
        if !prefix.effects.writes.is_empty()
            || prefix
                .effects
                .reads
                .iter()
                .any(|r| r.parameter >= code.parameters.len() || !r.path.is_empty())
        {
            return None;
        }
    }
    if proof.steps.iter().any(|row| {
        let points = row.resources.storage.expect("checked step points");
        let resources = proof.stream.0.borrow();
        resources.nonscalar.contains(points.before.ordinal())
            || resources.nonscalar.contains(points.after.ordinal())
    }) || proof
        .exits
        .iter()
        .any(|e| !current_is_scalar(&e.state, ids, types) || !e.state.effects.writes.is_empty())
    {
        return None;
    }
    for exit in &proof.exits {
        if !reachable_blocks.contains(&exit.block) {
            return None;
        }
        let label = exit.state.bindings.get(&exit.value?)?;
        let owner = exit.state.path.lookup(*label)?.owners?.stack.active()?;
        let tree = owner.tree();
        if owner.label() != *label
            || ids.address(tree.address())?.ty != code.return_type
            || tree.initialization() != Initialization::Initialized
            || tree.availability() != Availability::Available
            || !matches!(tree.possession(), Possession::Definitive)
            || tree.transfer().is_some()
            || tree.bounds().storage != tree.address()
            || exit.state.inputs.contains(&tree.address())
        {
            return None;
        }
    }
    Some(ScalarPrefixCoverage {
        reachable_blocks,
        return_type: code.return_type,
    })
}

#[cfg(test)]
pub(super) fn current_is_scalar(
    state: &CurrentOwnership,
    ids: &OwnershipIdentities,
    types: &TypeTable,
) -> bool {
    if !state.constants.is_empty()
        || !state.constant_fields.is_empty()
        || !state.selections.is_empty()
        || !state.projections.is_empty()
        || !state.captured_regions.is_empty()
    {
        return false;
    }
    for frame in state.path.scopes() {
        for stack in frame.ownership().owners().values() {
            for owner in stack.entries() {
                let tree = owner.tree();
                if !ids
                    .address(tree.address())
                    .is_some_and(|a| scalar(types, a.ty))
                    || !tree.children().is_empty()
                    || tree.is_opaque()
                {
                    return false;
                }
            }
        }
    }
    true
}
