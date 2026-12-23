//! Compile the physical schedule against the original flow graph. A block
//! has one schedule even when it has several incoming edges or a back-edge.
//! Conditional proof rows stay indexed separately at the same coordinate.
use super::*;
use crate::{
    ast,
    ownership::{BlockId, LocatedInstruction, OwnershipScopeMutation as Ownership, ValueInit},
};
use MemoryScopeMutation as Update;

fn missing(message: &str) -> MemoryErrorKind {
    MemoryErrorKind::MissingEvidence(message.into())
}

/// A direct scalar initializer can run as emitted by the AST only when
/// all three actions refer to this evaluation and the same destination.
fn initializes(items: &[Update], source: NodeId, destination: NodeId) -> bool {
    let [reserve, initialize, bind] = items else {
        return false;
    };
    matches!(reserve, Update::Reserve { value_node_id, kind: AllocationKind::Copy | AllocationKind::Materialize } if *value_node_id == destination)
        && *initialize
            == Update::SetInitialized {
                value_node_id: destination,
                source_node_id: Some(source),
            }
        && *bind
            == Update::SetBinding {
                binding_node_id: destination,
                value_node_id: destination,
            }
}

impl LocatedInstruction {
    /// Complete the AST update at the instruction which actually performs it.
    /// A declaration has separate initializer, reservation, assignment and end
    /// instructions. Projecting it at every use of its NodeId would repeat work.
    pub(crate) fn memory_scope_mutation(
        &self,
        program: &Program,
        info: &MemoryOwnership,
        body: &BodyKey,
        block: BlockId,
        index: usize,
    ) -> Result<Option<Update>, MemoryErrorKind> {
        use FlowInstruction as F;
        if !matches!(
            self.instruction,
            F::Assign { .. }
                | F::EnterScope(_)
                | F::Bind {
                    value: ValueInit::Fresh(_) | ValueInit::Boolean(..),
                    ..
                }
                | F::Compute { .. }
                | F::AddressOf { .. }
        ) {
            return Ok(None);
        }
        let node = program
            .node(self.node)
            .ok_or_else(|| missing("unindexed flow occurrence"))?
            .as_any();
        let delta = match &self.instruction {
            F::Assign { .. } => {
                let rhs = info
                    .effects()
                    .rhs_mutation(body, block, index)
                    .ok_or_else(|| missing("assignment lacks a concrete RHS binding"))?;
                let (source, destination) = (rhs.source, rhs.receiver);
                // An identifier in a tuple is initialized from its saved element,
                // never by replaying the enclosing aggregate declaration.
                let declaration = program
                    .parent(self.node)
                    .and_then(|id| program.node(id))
                    .and_then(|n| n.as_any().downcast_ref::<ast::VariableDeclaration>())
                    .filter(|v| matches!(v.binding, ast::Binding::Name(_)));
                let request = if let Some(v) = declaration {
                    v.memory_scope_mutation()
                } else {
                    node.downcast_ref::<ast::Assignment>()
                        .and_then(|a| a.memory_scope_mutation())
                };
                let copy = match rhs.mutation {
                    Ownership::CreateValueFrom { .. } => true,
                    Ownership::PushOwner { .. }
                    | Ownership::ReplaceTopOwner { .. }
                    | Ownership::ReplaceDefinitiveTopOwner { .. } => false,
                    _ => return Err(missing("invalid assignment proof")),
                };
                match request {
                    Some(Update::Unresolved(ref need)) => match need.input {
                        MemoryInput::Rhs {
                            source: s,
                            destination: d,
                        }
                        | MemoryInput::Destination {
                            source: s,
                            destination: d,
                        } if (s, d) == (source, destination) => (),
                        _ => return Err(missing("unresolved or mismatched assignment operands")),
                    },
                    Some(Update::SetBinding {
                        binding_node_id,
                        value_node_id,
                    }) if !copy && (binding_node_id, value_node_id) == (destination, source) => {
                        return Ok(request);
                    }
                    Some(Update::Batch(ref items))
                        if copy && initializes(items, source, destination) =>
                    {
                        return Ok(request);
                    }
                    None => (),
                    _ => {
                        return Err(missing(
                            "AST storage mutation disagrees with saved assignment",
                        ));
                    }
                }
                if copy {
                    Some(Update::SetInitialized {
                        value_node_id: destination,
                        source_node_id: Some(source),
                    })
                } else {
                    Some(Update::SetBinding {
                        binding_node_id: destination,
                        value_node_id: source,
                    })
                }
            }
            F::EnterScope(scope) => {
                if let Some(block) = node.downcast_ref::<ast::Block>() {
                    let update = block.memory_scope_mutation();
                    if !program.introduced_scopes(self.node).contains(scope) {
                        return Err(missing("block entry disagrees with saved scope"));
                    }
                    update
                } else {
                    // Flow also introduces scopes for selected arms and loop bindings.
                    Some(Update::EnterScope {
                        scope_node_id: self.node,
                    })
                }
            }
            F::Bind {
                value: ValueInit::Fresh(_) | ValueInit::Boolean(..),
                ..
            }
            | F::Compute { .. }
            | F::AddressOf { .. } => {
                // Implicit compiler temporaries have proof events but no second
                // source expression. Only operate on the exact producing occurrence.
                macro_rules! result {
                    ($($ty:ty),*) => { None$(.or_else(|| node.downcast_ref::<$ty>().and_then(|v|v.memory_scope_mutation())))* };
                }
                result!(
                    ast::IntegerLiteral,
                    ast::BooleanLiteral,
                    ast::CharacterLiteral,
                    ast::FloatLiteral,
                    ast::StringLiteral,
                    ast::UnitExpression,
                    ast::AddressOfExpression,
                    ast::BinaryExpression,
                    ast::UnaryExpression
                )
            }
            // Explicit and implicit calls use CallStorage. Selection, captures,
            // unwind and suspension use the ordered events at this exact point.
            _ => None,
        };
        if let Some(update) = &delta {
            update
                .ensure_resolved()
                .map_err(|_| missing("incomplete memory mutation"))?;
        }
        Ok(delta)
    }
}

// A physical slot can have several proof witnesses. Preserve attachment
// origin, lexical invocation path and layout when grouping those witnesses.
fn same_reservation_role(a: &Reservation, b: &Reservation) -> bool {
    match (&a.kind, &b.kind) {
        (ReservationKind::Value, ReservationKind::Value) => true,
        (ReservationKind::Linked { source: a }, ReservationKind::Linked { source: b })
        | (ReservationKind::Returned { source: a }, ReservationKind::Returned { source: b }) => {
            a == b
        }
        (ReservationKind::CallDestination, ReservationKind::CallDestination) => true,
        (ReservationKind::Backing { .. }, ReservationKind::Backing { .. })
        | (ReservationKind::DeferredResult { .. }, ReservationKind::DeferredResult { .. }) => {
            a.holder == b.holder
                && a.size == b.size
                && a.alignment == b.alignment
                && a.forbidden_tail == b.forbidden_tail
        }
        _ => false,
    }
}

fn roots(plan: &BodyMemoryPlan) -> Vec<ReservationId> {
    let mut by_site = HashMap::<_, Vec<&Reservation>>::new();
    for r in &plan.reservations {
        if r.place.base == StorageBase::Reservation(r.id) {
            by_site.entry((r.site, &r.calls)).or_default().push(r);
        }
    }
    plan.reservations
        .iter()
        .map(|r| {
            by_site
                .get(&(r.site, &r.calls))
                .and_then(|records| records.iter().find(|other| same_reservation_role(other, r)))
                .map_or(r.id, |other| other.id)
        })
        .collect()
}

fn executable_events(
    program: &Program,
    plan: &BodyMemoryPlan,
    row: &StepPlan,
) -> (Vec<ReservationId>, Vec<ReservationId>) {
    let (mut before, mut after) = (vec![], vec![]);
    for event in &row.events {
        let (list, id) = match event {
            MemoryEvent::Reserve(id) => (&mut before, *id),
            MemoryEvent::Release(id) => (&mut after, *id),
            _ => continue,
        };
        let r = &plan.reservations[id.0];
        let StorageBase::Reservation(root) = r.place.base else {
            continue;
        };
        if matches!(
            program.types().get(plan.sites[r.site.0].key.ty),
            Some(crate::types::Type::Unit)
        ) {
            continue;
        }
        // Callee-local actions execute in that callable. Its requirements
        // supplied here belong to this caller and execute at the call site.
        if !r.calls.is_empty()
            && r.owner.is_none()
            && !plan.reservation_dependencies.contains_key(&r.id)
            && !matches!(r.kind, ReservationKind::Returned { .. })
        {
            continue;
        }
        let root = plan.roots[root.0];
        if !list.contains(&root) {
            list.push(root)
        }
    }
    (before, after)
}

#[cfg(test)]
impl MemoryOwnership {
    /// Tests of individual placement proofs stop before destination linking.
    pub(crate) fn walked(program: &Program) -> Self {
        let source = program.ownership_resource().unwrap();
        let mut info = Self::new(source.clone());
        let policies = AllocationPolicies::read(program).unwrap();
        for body in source.bodies() {
            let (body, _) = walk(program, &info, body, &policies).unwrap();
            info.publish(body);
        }
        info
    }
}

#[derive(Default)]
struct Visits {
    steps: Vec<usize>,
    points: Vec<StoragePointId>,
}

/// Dispatch by the actual flow graph. Occurrences of a loop instruction share
/// its mutation, but never its invocation, ending guard or address identity.
/// Nested contract witnesses retain their original coordinates and cannot
/// masquerade as an instruction in the invoking graph.
pub(super) fn walk(
    program: &Program,
    info: &MemoryOwnership,
    source: &BodyOwnership,
    policies: &AllocationPolicies,
) -> Result<(BodyOwnership, state::FlowState), (NodeId, MemoryErrorKind)> {
    let code = &source.effects;
    let graph = &code.graph;
    let ids = info.identities();
    let mut proof = ownership_consumers::open_body(&source.proof, code, ids);
    let mut state = state::FlowState::default();
    let root = proof.steps.first().and_then(|s| {
        frames(&proof.storage, s.before)
            .into_iter()
            .find(|f| f.scope == code.parameter_scope)
    });
    let local = |s: &crate::ownership::EvolvingFlowPoint| {
        (s.body == code.key && s.calls.is_empty()).then_some((s.block, s.instruction))
    };
    let mut groups = BTreeMap::<_, Visits>::new();
    let mut physical = vec![false; proof.resources.points.len()];
    for (i, step) in proof.steps.iter().enumerate() {
        let own = step.source.body == code.key
            && frames(&proof.storage, step.before)
                .into_iter()
                .rev()
                .find(|f| f.scope == code.parameter_scope)
                == root;
        state.own.push(own);
        if own && (!step.actions.is_empty() || !step.endings.is_empty()) {
            physical[step.before.ordinal()] = true;
            for end in after_points(step) {
                physical[end.ordinal()] = true;
            }
        }
        groups.entry(local(&step.source)).or_default().steps.push(i);
    }
    for point in &proof.resources.points {
        if point.runtime {
            physical[point.id.ordinal()] = true;
            state.lifetime_points.push(point.id);
        }
        groups
            .entry(local(&point.source))
            .or_default()
            .points
            .push(point.id);
    }
    let mut cursor = observations::Cursor::new(&source.proof.resources);
    let mut apply = |visits: Visits, mutation: Option<&Update>| {
        for &i in &visits.steps {
            ownership_consumers::bind_step(&mut proof, i, ids, program.types());
            let occurrence = state::Occurrence {
                program,
                info,
                policies,
                root,
                parameter_scope: code.parameter_scope,
                index: i,
            };
            state
                .apply(&occurrence, &mut proof, mutation)
                .map_err(|why| (proof.steps[i].node, why))?;
        }
        proof.bind_metadata(&visits.steps, ids, program.types(), info.effects());
        for point in visits.points {
            cursor.observe(
                point,
                &mut proof.storage,
                &mut state.observations,
                &mut state.parents,
                physical[point.ordinal()],
            );
        }
        Ok(())
    };
    let mut blocks: Vec<_> = graph
        .blocks
        .iter()
        .map(|b| BlockMemoryPlan {
            instructions: vec![InstructionMemoryPlan::default(); b.instructions.len()],
            ..Default::default()
        })
        .collect();
    let mut pending = vec![graph.entry];
    let mut visited = vec![false; blocks.len()];
    while let Some(block) = pending.pop() {
        if std::mem::replace(&mut visited[block.0], true) {
            continue;
        }
        let block_code = &graph.blocks[block.0];
        for (index, loc) in block_code.instructions.iter().enumerate() {
            let Some(visits) = groups.remove(&Some((block, Some(index)))) else {
                continue;
            };
            let item = &mut blocks[block.0].instructions[index];
            if !visits.steps.is_empty() {
                item.mutation = loc
                    .memory_scope_mutation(program, info, &code.key, block, index)
                    .map_err(|e| (loc.node, e))?;
            }
            apply(visits, item.mutation.as_ref())?;
        }
        if let Some(visits) = groups.remove(&Some((block, None))) {
            apply(visits, None)?;
        }
        pending.extend(super::successors(&block_code.terminator).into_iter().rev());
    }
    // Entry, nested invocation, cancellation and synthetic settlement points
    // have no separately executable instruction in this graph.
    for visits in groups.into_values() {
        apply(visits, None)?;
    }
    proof.bind_cancellation(program.types(), info.effects());
    state.blocks = blocks;
    Ok((
        BodyOwnership {
            effects: code.clone(),
            proof: Arc::new(proof),
        },
        state,
    ))
}

/// Resolve the symbolic schedule against all supplied slots after linking.
/// Every alternative retains its proof index. Each runtime point executes once.
pub(super) fn schedule(
    program: &Program,
    body: &BodyOwnership,
    plan: &mut BodyMemoryPlan,
) -> Result<(), (NodeId, MemoryErrorKind)> {
    plan.roots = roots(plan);
    let root = plan.key.declaration;
    let mut blocks = std::mem::take(&mut plan.blocks);
    for (index, row) in plan.steps.iter().enumerate() {
        let step = &body.proof.steps[row.proof_step];
        if !step.calls.is_empty() || step.source.body != plan.key {
            continue;
        }
        let block = &mut blocks[step.block.0];
        let point = match step.instruction {
            Some(i) => block
                .instructions
                .get_mut(i)
                .ok_or_else(|| (step.node, missing("unknown instruction point")))?,
            None => &mut block.terminator,
        };
        let (reserve, release) = executable_events(program, plan, row);
        if point.steps.is_empty() {
            point.reserve = reserve;
            point.release = release;
        } else if point.reserve != reserve || point.release != release {
            return Err((
                step.node,
                MemoryErrorKind::IncompatiblePlacement(
                    "inconsistent reservation order at a shared execution point".into(),
                ),
            ));
        }
        point.steps.push(index);
    }
    for site in &plan.sites {
        if let Some((block, index)) = site.key.point.filter(|_| site.key.body == plan.key) {
            blocks[block.0].instructions[index].sites.push(site.id);
        }
    }
    for (index, call) in plan.calls.iter().enumerate() {
        let (block, instruction) = call.point;
        let item = blocks
            .get_mut(block.0)
            .and_then(|b| b.instructions.get_mut(instruction))
            .ok_or_else(|| (call.node, missing("unknown call coordinate")))?;
        item.calls.push(index);
    }
    let mut candidates = BTreeMap::<AddressId, ReturnCandidate>::new();
    for (witness, exit) in body.proof.storage.exits.iter().enumerate() {
        let point = &body.proof.resources.points[exit.point.ordinal()].source;
        let selected = if let Some(value) = exit.value {
            let storage = plan
                .returned
                .get(&value)
                .ok_or_else(|| (root, MemoryErrorKind::UnresolvedEscape(value)))?;
            candidates
                .entry(value)
                .or_insert_with(|| ReturnCandidate {
                    value,
                    storage: storage.clone(),
                    exits: vec![],
                })
                .exits
                .push(witness);
            Some(storage.clone())
        } else {
            None
        };
        let block = blocks
            .get_mut(point.block.0)
            .ok_or_else(|| (root, missing("unknown return block")))?;
        block.exits.push(ExitMemoryPlan { witness, selected });
    }
    plan.candidates = candidates.into_values().collect();
    plan.blocks = blocks;
    Ok(())
}

/// Only whole independent roots supplied by this call can die on its return.
/// A projection, forwarded destination, capture or attached dependency stays
/// on the ordinary proved release schedule. No conclusion follows from a
/// merely different numerical pointer.
fn local_slots(
    plan: &BodyMemoryPlan,
    call: &CallStorage,
    callee: &BodyMemoryPlan,
) -> Option<Vec<ReservationId>> {
    if callee.candidates.len() < 2 {
        return None;
    }
    let destination = call.destination.as_ref()?;
    let StorageBase::Reservation(primary) = destination.base else {
        return None;
    };
    let root = &plan.reservations[primary.0];
    if root.owner.is_some()
        || root.scope.is_none()
        || destination.offset != 0
        || root.place != *destination
        || plan.sites[root.site.0].key.point != Some(call.point)
        || root.point != ReservationPoint::AtConstruction
    {
        return None;
    }
    let mut ids = BTreeSet::new();
    for candidate in &callee.candidates {
        if candidate.storage.offset != 0 {
            return None;
        }
        let id = match candidate.storage.base {
            StorageBase::Result => primary,
            StorageBase::Attached(required) => {
                let mut links = plan.owned_bindings.iter().filter(|binding| {
                    binding.body == call.callee
                        && binding.holder == *destination
                        && binding.requirement == required
                });
                let id = links.next()?.reservation;
                if links.any(|binding| binding.reservation != id) {
                    return None;
                }
                id
            }
            _ => return None,
        };
        let slot = &plan.reservations[id.0];
        if slot.place.base != StorageBase::Reservation(id)
            || slot.place.offset != 0
            || slot.scope != root.scope
            || slot.size != root.size
            || slot.alignment != root.alignment
            || slot.forbidden_tail != 0
            || (id != primary && slot.owner != Some(primary))
        {
            return None;
        }
        ids.insert(id);
    }
    if ids.len() < 2 || !ids.contains(&primary) {
        return None;
    }
    // An attachment outside the alternative set can still contain a selected
    // value. Its normal release remains tied to the complete holder lifetime.
    if plan
        .reservations
        .iter()
        .any(|r| r.owner.is_some_and(|id| ids.contains(&id)) && !ids.contains(&r.id))
        || plan
            .reservation_dependencies
            .iter()
            .any(|(a, b)| ids.contains(a) || ids.contains(b))
        || plan
            .sequence_insertions
            .iter()
            .any(|i| i.item == root.witness)
    {
        return None;
    }
    let (block, index) = call.point;
    let point = &plan.blocks[block.0].instructions[index];
    let slots: Vec<_> = point
        .reserve
        .iter()
        .copied()
        .filter(|id| ids.contains(id))
        .collect();
    if slots.len() != ids.len() {
        return None;
    }
    Some(slots)
}

pub(super) fn link_returns(info: &MemoryOwnership, bodies: &mut HashMap<BodyKey, BodyMemoryPlan>) {
    let mut linked = vec![];
    for plan in bodies.values() {
        let mut decisions = BTreeMap::new();
        for call in &plan.calls {
            // Even one alternative lacking this proof rules out a release
            // at the common call point.
            let slots = info
                .effects()
                .get(&call.callee)
                .filter(|f| {
                    !f.is_async
                        && f.return_contract
                            .as_ref()
                            .is_none_or(|c| c.alternatives.is_empty())
                })
                .and_then(|_| bodies.get(&call.callee))
                .and_then(|callee| local_slots(plan, call, callee));
            decisions
                .entry(call.point)
                .and_modify(|old| {
                    if *old != slots {
                        *old = None
                    }
                })
                .or_insert(slots);
        }
        for (point, slots) in decisions {
            if let Some(slots) = slots {
                linked.push((plan.key.clone(), point, slots))
            }
        }
    }
    for (key, (block, index), slots) in linked {
        bodies.get_mut(&key).unwrap().blocks[block.0].instructions[index].result_slots = slots;
    }
}
