//! Compile the physical schedule against the original flow graph. A block
//! has one schedule even when it has several incoming edges or a back-edge.
//! Conditional resolved rows stay indexed separately at the same coordinate.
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
        effects: &crate::ownership::execution::FlowCode,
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
                let rhs = effects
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
                    _ => return Err(missing("invalid assignment resolved")),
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
                // Implicit compiler temporaries have resolved events but no second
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

// A physical slot can have several resolved witnesses. Preserve attachment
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
impl Planning {
    /// Tests of individual placement proofs stop before destination linking.
    pub(crate) fn walked(program: &Program) -> Self {
        let source = program.execution_flow().unwrap();
        let mut info = Self::new(source.clone());
        let raw = AllocationPolicies::read(program).unwrap();
        let policies = ScopedPolicies::new(program, &raw);
        for body in source.bodies.values() {
            let (body, _) = walk(program, &info, body, &policies).unwrap();
            info.publish(body);
        }
        info
    }
}

#[derive(Default)]
struct Visits {
    returns: Vec<usize>,
    suspensions: Vec<usize>,
    steps: Vec<usize>,
    points: Vec<StoragePointId>,
}

/// A suspended caller keeps its own cursor and state. A call to an active
/// specialization records an ordinary call site and leaves the back edge for
/// linking. In particular recursion never unrolls the compiler's host stack.
struct Frame<'a> {
    source: &'a BodyFlow,
    resolved: BodyState,
    root: Option<ScopeInstance>,
    state: state::FlowState,
    groups: BTreeMap<Option<(BlockId, Option<usize>)>, Visits>,
    physical: Vec<bool>,
    storage: storage_mutations::StorageMutations,
    masks: masks::MaskOrigins<'a>,
    pending: Vec<BlockId>,
    visited: Vec<bool>,
    position: Option<(BlockId, usize)>,
}

impl<'a> Frame<'a> {
    fn new(source: &'a BodyFlow, info: &Planning) -> Self {
        let code = &source.effects;
        let graph = &code.graph;
        let resolved = BodyState::open(source, info);
        let mut state = state::FlowState::default();
        let root = resolved.steps.first().and_then(|s| {
            frames(&resolved.storage, s.before)
                .into_iter()
                .find(|f| f.scope == code.parameter_scope)
        });
        let local = |s: &crate::ownership::EvolvingFlowPoint| {
            (s.body == code.key && s.calls.is_empty()).then_some((s.block, s.instruction))
        };
        let mut groups = BTreeMap::<_, Visits>::new();
        let mut physical = vec![false; resolved.bindings.points.len()];
        for (i, step) in resolved.steps.iter().enumerate() {
            let own = step.source.body == code.key
                && frames(&resolved.storage, step.before)
                    .into_iter()
                    .rev()
                    .find(|f| f.scope == code.parameter_scope)
                    == root;
            state.own.push(own);
            if own && (!step.creations.is_empty() || !step.endings.is_empty()) {
                physical[step.before.ordinal()] = true;
                for end in after_points(step) {
                    physical[end.ordinal()] = true;
                }
            }
            groups.entry(local(&step.source)).or_default().steps.push(i);
        }
        // Index control locations only. A return does not select storage
        // until its own terminator is visited.
        for (index, exit) in source.updates.returns.iter().enumerate() {
            let at = &resolved.bindings.points[exit.point.ordinal()].source;
            groups.entry(local(at)).or_default().returns.push(index);
        }
        for (index, suspension) in source.updates.suspensions.iter().enumerate() {
            groups
                .entry(local(&suspension.source))
                .or_default()
                .suspensions
                .push(index);
        }
        for point in &resolved.bindings.points {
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
        let blocks: Vec<_> = graph
            .blocks
            .iter()
            .map(|b| BlockMemoryPlan {
                instructions: vec![InstructionMemoryPlan::default(); b.instructions.len()],
                ..Default::default()
            })
            .collect();

        let visited = vec![false; blocks.len()];
        state.blocks = blocks;
        let storage = storage_mutations::StorageMutations::new(source, &mut state.storage);
        Self {
            source,
            resolved,
            root,
            state,
            groups,
            physical,
            storage,
            masks: masks::MaskOrigins::new(&source.bindings),
            pending: vec![graph.entry],
            visited,
            position: None,
        }
    }

    /// Yield each instruction and terminator once, in execution graph order.
    /// The caller resumes at the instruction following the invocation.
    fn next(&mut self) -> Option<(BlockId, Option<usize>)> {
        let graph = &self.source.effects.graph;
        loop {
            if let Some((block, index)) = self.position {
                let code = &graph.blocks[block.0];
                if index < code.instructions.len() {
                    self.position = Some((block, index + 1));
                    return Some((block, Some(index)));
                }
                self.position = None;
                self.pending
                    .extend(super::successors(&code.terminator).into_iter().rev());
                return Some((block, None));
            }
            let block = self.pending.pop()?;
            if !std::mem::replace(&mut self.visited[block.0], true) {
                self.position = Some((block, 0));
            }
        }
    }

    fn apply(
        &mut self,
        program: &Program,
        info: &Planning,
        policies: &ScopedPolicies<'_>,
        point: Option<(BlockId, Option<usize>)>,
    ) -> Result<(), (NodeId, MemoryErrorKind)> {
        let code = &self.source.effects;
        let ids = info.identities();
        let Some(visits) = self.groups.remove(&point) else {
            return Ok(());
        };
        let mutation = match point {
            Some((block, Some(index))) if !visits.steps.is_empty() => {
                let loc = &code.graph.blocks[block.0].instructions[index];
                loc.memory_scope_mutation(program, info.effects(), &code.key, block, index)
                    .map_err(|why| (loc.node, why))?
            }
            _ => None,
        };
        let Self {
            resolved,
            state,
            storage,
            physical,
            ..
        } = self;
        for &i in &visits.steps {
            resolved.steps[i].resolve(
                &resolved.bindings,
                &self.source.descriptors,
                ids,
                &mut self.masks,
            );
            let occurrence = state::Occurrence {
                program,
                info,
                policies,
                root: self.root,
                parameter_scope: code.parameter_scope,
                body_key: &code.key,
                index: i,
            };
            state
                .apply(&occurrence, resolved, mutation.as_ref())
                .map_err(|why| (resolved.steps[i].node, why))?;
        }

        for index in visits.returns {
            let exit = &self.source.updates.returns[index];
            resolved
                .storage
                .bind_return(exit.point, &exit.positions, |position| {
                    self.masks.resolve(position, exit.point, exit.when)
                })
                .map_err(|why| {
                    (
                        resolved.bindings.points[exit.point.ordinal()].source.node,
                        missing(&format!("invalid return storage: {why:?}")),
                    )
                })?;
        }
        for index in visits.suspensions {
            let suspension = &self.source.updates.suspensions[index];
            resolved
                .storage
                .bind_suspension(suspension.point, &suspension.endings, ids);
        }
        for point in visits.points {
            let physical = physical[point.ordinal()];
            let mutation = storage.resolve(resolved, point, physical);
            state
                .storage
                .apply(mutation, &mut state.lifetimes, &mut state.parents, resolved);
        }

        if let Some((block, Some(index))) = point {
            state.blocks[block.0].instructions[index].mutation = mutation;
        }
        Ok(())
    }

    fn finish(
        mut self,
        program: &Program,
        info: &Planning,
        policies: &ScopedPolicies<'_>,
    ) -> Result<(PlannedFlow, state::FlowState), (NodeId, MemoryErrorKind)> {
        while let Some(&point) = self.groups.keys().next() {
            self.apply(program, info, policies, point)?;
        }

        std::mem::take(&mut self.state.storage).finish(&mut self.state.lifetimes);

        // CFG visitation order may differ from the execution coordinates.
        // Keep alternatives at one location in their original guard order.
        self.resolved
            .storage
            .exits
            .sort_by_key(|exit| exit.point.ordinal());
        self.resolved
            .storage
            .suspensions
            .sort_by_key(|s| s.point.ordinal());

        Ok((
            PlannedFlow {
                effects: self.source.effects.clone(),
                state: Arc::new(self.resolved),
            },
            self.state,
        ))
    }
}

#[cfg(test)]
pub(super) fn walk(
    program: &Program,
    info: &Planning,
    source: &BodyFlow,
    policies: &ScopedPolicies<'_>,
) -> Result<(PlannedFlow, state::FlowState), (NodeId, MemoryErrorKind)> {
    let mut frame = Frame::new(source, info);
    while let Some(point) = frame.next() {
        frame.apply(program, info, policies, Some(point))?;
    }
    frame.finish(program, info, policies)
}

/// Enter main first. A library may also have concrete roots that are never
/// invoked by main. Their flow must be planned with the same machinery.
pub(super) fn traverse(
    program: &Program,
    source: &ExecutionFlow,
    info: &mut Planning,
    policies: &ScopedPolicies<'_>,
    layouts: &LayoutTable,
    optimize: bool,
) -> Result<HashMap<BodyKey, BodyMemoryPlan>, (BodyKey, NodeId, MemoryErrorKind)> {
    let main = program
        .symbols()
        .lookup(
            program.entry_scope().unwrap_or(program.root_scope()),
            "main",
        )
        .and_then(|id| program.symbols().symbol(id))
        .map(|s| s.declaration);
    let mut roots: Vec<_> = source.code.iter().map(|code| &code.key).collect();
    roots.sort_by_key(|key| {
        (
            Some(key.declaration) != main,
            key.declaration,
            &key.arguments,
        )
    });
    let mut entered = HashSet::new();
    let mut done = HashMap::with_capacity(roots.len());
    let mut stack = Vec::new();
    for key in roots {
        if !entered.insert(key.clone()) {
            continue;
        }
        let body = source.bodies.get(key).ok_or_else(|| {
            (
                key.clone(),
                key.declaration,
                missing("missing callable flow"),
            )
        })?;
        stack.push(Frame::new(body, info));
        while let Some(frame) = stack.last_mut() {
            let code = &frame.source.effects;
            let key = &code.key;
            let Some(point) = frame.next() else {
                let (body, state) = stack
                    .pop()
                    .unwrap()
                    .finish(program, info, policies)
                    .map_err(|(node, why)| (key.clone(), node, why))?;
                info.publish(body);
                let _placement = crate::timing::Span::new("memory.placement");
                let local = info.body(key).expect("just published the body");
                let plan = Pass::new(program, info, layouts, policies, local, optimize, state)
                    .run(&done)
                    .map_err(|why| (key.clone(), key.declaration, why))?;
                done.insert(key.clone(), plan);
                continue;
            };
            if let (block, Some(index)) = point {
                let loc = &code.graph.blocks[block.0].instructions[index];
                if let FlowInstruction::Invoke { callee, .. } = &loc.instruction
                    && entered.insert(callee.clone())
                {
                    let child = source.bodies.get(callee).ok_or_else(|| {
                        (key.clone(), loc.node, missing("missing invocation flow"))
                    })?;
                    // The next visit resumes exactly this instruction with
                    // the completed callee plan available.
                    frame.position = Some((block, index));
                    stack.push(Frame::new(child, info));
                    continue;
                }
            }
            frame
                .apply(program, info, policies, Some(point))
                .map_err(|(node, why)| (key.clone(), node, why))?;
        }
    }
    Ok(done)
}

/// Resolve the symbolic schedule against all supplied slots after linking.
/// Every alternative retains its resolved index. Each runtime point executes once.
pub(super) fn schedule(
    program: &Program,
    plan: &mut BodyMemoryPlan,
) -> Result<(), (NodeId, MemoryErrorKind)> {
    plan.roots = roots(plan);
    let root = plan.key.declaration;
    let mut blocks = std::mem::take(&mut plan.blocks);
    for (index, row) in plan.steps.iter().enumerate() {
        let step = &row.location;
        if !step.calls.is_empty() || step.body != plan.key {
            continue;
        }
        let block = &mut blocks[step.block.0];
        let point = match step.instruction {
            Some(i) => block
                .instructions
                .get_mut(i)
                .ok_or_else(|| (row.node, missing("unknown instruction point")))?,
            None => &mut block.terminator,
        };
        let (reserve, release) = executable_events(program, plan, row);
        if point.steps.is_empty() {
            point.reserve = reserve;
            point.release = release;
        } else if point.reserve != reserve || point.release != release {
            return Err((
                row.node,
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
    for (witness, &(block_id, _, value)) in plan.returns.iter().enumerate() {
        let selected = if let Some(value) = value {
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
            .get_mut(block_id.0)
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

pub(super) fn link_returns(
    effects: &crate::ownership::execution::FlowCode,
    bodies: &mut HashMap<BodyKey, BodyMemoryPlan>,
) {
    let mut linked = vec![];
    for plan in bodies.values() {
        let mut decisions = BTreeMap::new();
        for call in &plan.calls {
            // Even one alternative lacking this resolved rules out a release
            // at the common call point.
            // The executed body determines its actual candidates. An
            // annotation can admit sources never used by any return.
            // local_slots requires every exit to select a supplied root.
            let slots = effects
                .get(&call.callee)
                .filter(|f| !f.is_async)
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

#[test]
fn assignment_updates_the_open_frame_before_the_next_instruction() {
    let program = crate::memory::tests::typed("fn main(){let a=42;let b=a;}");
    let source = program.execution_flow().unwrap();
    let info = Planning::new(source.clone());
    let raw = AllocationPolicies::read(&program).unwrap();
    let policies = ScopedPolicies::new(&program, &raw);
    let body = source.bodies.values().next().unwrap();
    let mut frame = Frame::new(body, &info);
    assert!(frame.state.births.is_empty());
    assert!(frame.state.initialized.is_empty());

    while let Some(point @ (block, index)) = frame.next() {
        frame
            .apply(&program, &info, &policies, Some(point))
            .unwrap();
        let Some(i) = index else { continue };
        let instructions = &frame.state.blocks[block.0].instructions;
        if matches!(instructions[i].mutation, Some(Update::Batch(_))) {
            // Stop before advancing the cursor, finishing the frame or placing slots.
            assert!(instructions[i + 1..].iter().all(|p| p.mutation.is_none()));
            assert!(frame.state.births.iter().any(|(address, birth)| {
                birth.key.point == Some((block, i)) && frame.state.initialized.contains(address)
            }));
            return;
        }
    }
    panic!("expected a scalar initialization batch");
}

#[test]
fn return_storage_is_selected_at_the_reached_terminator() {
    let program =
        crate::memory::tests::typed("fn choose(flag:bool)i64{if flag{return 11;}return 22;}");
    let source = program.execution_flow().unwrap();
    let info = Planning::new(source.clone());
    let raw = AllocationPolicies::read(&program).unwrap();
    let policies = ScopedPolicies::new(&program, &raw);
    let body = source.bodies.values().next().unwrap();
    let mut frame = Frame::new(body, &info);
    assert!(frame.resolved.storage.exits.is_empty());
    let mut exits = 0;
    while let Some(point) = frame.next() {
        frame
            .apply(&program, &info, &policies, Some(point))
            .unwrap();
        let storage = &frame.resolved.storage;
        if storage.exits.len() > exits {
            assert!(point.1.is_none());
            assert_eq!(storage.exits.len(), exits + 1);
            let exit = &storage.exits[exits];
            assert_eq!(
                frame.resolved.bindings.points[exit.point.ordinal()]
                    .source
                    .block,
                point.0
            );
            assert!(storage.is_initialized(exit.value.unwrap(), exit.point));
            exits += 1;
        }
    }
    assert_eq!(exits, 2);
}
