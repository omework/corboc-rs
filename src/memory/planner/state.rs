//! Symbolic storage decisions made while walking a callable. Physical offsets
//! wait for all possible result destinations and invocation links.
use super::*;
use crate::ownership::{GuardedBodyProof, Place};

#[derive(Default)]
pub(super) struct FlowState {
    pub blocks: Vec<BlockMemoryPlan>,
    pub lifetime_points: Vec<StoragePointId>,
    pub observations: observations::Observations,
    pub own: Vec<bool>,
    pub invocations: BTreeSet<usize>,
    pub parents: BTreeMap<AddressId, BTreeSet<(AddressId, Component)>>,
    pub births: BTreeMap<AddressId, Birth>,
    pub initialized: BTreeSet<AddressId>,
    pub scopes: BTreeMap<ScopeInstance, ScopeRange>,
    pub region_policies: BTreeMap<AddressId, CapacitySetting>,
    pub creation_origins: BTreeMap<AddressId, StorageOrigin>,
}

pub(super) fn source_point(
    info: &MemoryOwnership,
    body: &BodyKey,
    node: NodeId,
    instruction: &FlowInstruction,
) -> Result<(crate::ownership::BlockId, usize), MemoryErrorKind> {
    let code = info
        .effects()
        .get(body)
        .ok_or_else(|| MemoryErrorKind::MissingEvidence("missing saved caller graph".into()))?;
    let mut points = code.graph.blocks.iter().enumerate().flat_map(|(block, b)| {
        b.instructions
            .iter()
            .enumerate()
            .filter_map(move |(index, i)| {
                (i.node == node && &i.instruction == instruction)
                    .then_some((crate::ownership::BlockId(block), index))
            })
    });
    let point = points.next().ok_or_else(|| {
        MemoryErrorKind::MissingEvidence("missing saved source instruction".into())
    })?;
    if points.next().is_some() {
        return Err(MemoryErrorKind::MissingEvidence(
            "ambiguous saved source instruction".into(),
        ));
    }
    Ok(point)
}

/// Evidence for the current instruction only. No state is copied at an edge.
pub(super) struct Occurrence<'a> {
    pub program: &'a Program,
    pub info: &'a MemoryOwnership,
    pub policies: &'a AllocationPolicies,
    pub root: Option<ScopeInstance>,
    pub parameter_scope: ScopeId,
    pub index: usize,
}

impl FlowState {
    pub(super) fn apply(
        &mut self,
        current: &Occurrence<'_>,
        proof: &mut GuardedBodyProof,
        mutation: Option<&MemoryScopeMutation>,
    ) -> Result<(), MemoryErrorKind> {
        let i = current.index;
        if matches!(proof.steps[i].operation, Some(ProofOperation::Call { .. })) {
            self.invocations.insert(i);
        }
        // An implicit temporary, a nested construction and a source value
        // use the same reservation primitive. Consume each address once.
        let mut reserved = false;
        let mut bound = false;
        if let Some(update) = mutation {
            self.mutate(current, proof, update, &mut reserved, &mut bound)?;
        }
        if !reserved
            && proof
                .actions(&proof.steps[i])
                .any(|a| creation(a.kind).is_some() || a.kind == ActionKind::BeginInitialization)
        {
            self.reserve(current, proof)?;
        }
        if !bound
            && matches!(&proof.steps[i].operation,Some(ProofOperation::Instruction(loc))
            if matches!(loc.instruction, FlowInstruction::Assign {acquired:true,..}))
        {
            ownership_consumers::bind_destination(proof, i);
        }
        Ok(())
    }

    fn mutate(
        &mut self,
        current: &Occurrence<'_>,
        proof: &mut GuardedBodyProof,
        update: &MemoryScopeMutation,
        reserved: &mut bool,
        bound: &mut bool,
    ) -> Result<(), MemoryErrorKind> {
        use MemoryScopeMutation as M;
        let i = current.index;
        let step = &proof.steps[i];
        match update {
            M::Batch(items) => {
                for item in items {
                    self.mutate(current, proof, item, reserved, bound)?;
                }
            }
            M::Reserve { .. } => {
                if !*reserved {
                    self.reserve(current, proof)?;
                    *reserved = true;
                }
            }
            M::EnterScope { .. } => {
                if self.own[i] {
                    let before = frames(&proof.storage, step.before);
                    for end in after_points(step) {
                        for frame in frames(&proof.storage, end) {
                            if !before.contains(&frame) {
                                self.scopes.entry(frame).or_insert(ScopeRange {
                                    instance: frame,
                                    start_mark: frame.scope,
                                    top: CursorBoundary::CurrentTop,
                                    exits: vec![],
                                });
                            }
                        }
                    }
                }
            }
            M::SetBinding { .. } => {
                // Transport the original storage. A receipt can bind a
                // caller's place without allocating a local value.
                ownership_consumers::bind_destination(proof, i);
                *bound = true;
            }
            M::SetInitialized { .. } => {
                // Initializing a reserved inline destination does not create
                // another allocation. Resolve the saved target on each exit.
                let Some(ProofOperation::Instruction(loc)) = &step.operation else {
                    return Ok(());
                };
                let destination = match &loc.instruction {
                    FlowInstruction::Assign { target, .. } => target.clone(),
                    FlowInstruction::Bind { slot, .. }
                    | FlowInstruction::Compute { output: slot, .. }
                    | FlowInstruction::AddressOf { output: slot, .. } => Place::whole(*slot),
                    _ => return Ok(()),
                };
                let r = &proof.resources;
                for &(guard, end) in &step.endings {
                    if !proof.storage.is_runtime_observation(end) {
                        continue;
                    }
                    for target in r
                        .storage_at(r.points[end.ordinal()].namespace, &destination, end, guard)
                        .map_err(|why| {
                            MemoryErrorKind::MissingEvidence(format!(
                                "initialization destination {why:?}"
                            ))
                        })?
                    {
                        if proof.storage.is_initialized(target.value, end) {
                            self.initialized.insert(target.value);
                        }
                    }
                }
            }

            M::Unresolved(_) => {
                return Err(MemoryErrorKind::MissingEvidence(
                    "unresolved storage mutation".into(),
                ));
            }
        }
        Ok(())
    }

    fn reserve(
        &mut self,
        current: &Occurrence<'_>,
        proof: &GuardedBodyProof,
    ) -> Result<(), MemoryErrorKind> {
        let Occurrence {
            program,
            info,
            policies,
            root,
            parameter_scope,
            index: i,
        } = *current;
        let step = &proof.steps[i];
        // The instruction gives the static request. The saved action gives
        // each concrete address, including implicit construction and cleanup.
        for (node, action) in proof.regional_actions(step) {
            if action.kind == ActionKind::BeginInitialization {
                self.initialized.insert(action.region);
            }
            if let Some(kind) = creation(action.kind) {
                let fs = frames(&proof.storage, action.point);
                let actual = &proof.resources.points[action.point.ordinal()].source;
                let own = actual.body == proof.key
                    && fs.iter().rev().find(|f| f.scope == parameter_scope) == root.as_ref();
                let context = actual.body.clone();
                // Replay ordinals identify witnesses, not static CFG sites.
                if self.births.get(&action.region).is_some_and(|b| b.step <= i) {
                    continue;
                }
                let point = {
                    match step.operation.as_ref() {
                        Some(ProofOperation::Unwind { .. }) => None,
                        Some(ProofOperation::Instruction(loc)) => {
                            Some(source_point(info, &context, loc.node, &loc.instruction)?)
                        }
                        _ => step.instruction.map(|index| (step.block, index)),
                    }
                };
                let origin = info
                    .identities()
                    .owner_label(action.position.owner)
                    .and_then(|label| info.identities().label_origin(label))
                    .ok_or_else(|| {
                        MemoryErrorKind::MissingEvidence("missing saved owner origin".into())
                    })?;
                let source = match origin {
                    LabelOrigin::Temporary(n) => n,
                    LabelOrigin::Binding(s) => program
                        .symbols()
                        .symbol(s)
                        .map(|s| s.declaration)
                        .unwrap_or(node),
                };
                // A primitive can create an internal temporary without an AST
                // declaration (e.g. scalar constant materialization). Its
                // synthetic owner origin is not its construction location.
                // Keep the origin, but use the saved instruction's source node
                // when the origin lies outside this callable.
                let source = if enclosing_body(program, source) == Some(context.declaration) {
                    source
                } else if let Some(ProofOperation::Unwind { block, .. }) = step.operation.as_ref() {
                    *info
                        .effects()
                        .get(&context)
                        .and_then(|code| code.origins.get(block))
                        .ok_or_else(|| {
                            MemoryErrorKind::MissingEvidence("missing saved boundary origin".into())
                        })?
                } else {
                    node
                };
                if matches!(
                    program.types().get(action.ty),
                    Some(crate::types::Type::Sequence(_) | crate::types::Type::Future(_))
                ) {
                    if let Some(setting) = fs
                        .iter()
                        .rev()
                        .find_map(|frame| policies.blocks.get(&frame.scope))
                        .copied()
                        .or_else(|| policies.block_at(program, node))
                    {
                        self.region_policies.entry(action.region).or_insert(setting);
                    }
                }
                let key = SiteKey {
                    body: context,
                    node: source,
                    origin,
                    ty: action.ty,
                    kind,
                    slot: instruction_slot(step.operation.as_ref()),
                    path: step
                        .created_paths
                        .as_ref()
                        .map_err(|why| MemoryErrorKind::MissingEvidence(why.clone()))?
                        .get(&action.region)
                        .cloned()
                        .unwrap_or_else(|| action.position.path.clone()),
                    point,
                };
                self.creation_origins.insert(
                    action.region,
                    StorageOrigin {
                        site: key.clone(),
                        calls: step.calls.clone(),
                    },
                );
                self.births.insert(
                    action.region,
                    Birth {
                        key,
                        step: i,
                        frames: fs.clone(),
                        // The saved primitive body/activation owns this birth.
                        // An internal temporary need not be an AST child (a
                        // closure's declaration node also names its descriptor).
                        local: own,
                        call_frame: None,
                        calls: step.calls.clone(),
                    },
                );
            }
        }

        Ok(())
    }
}
