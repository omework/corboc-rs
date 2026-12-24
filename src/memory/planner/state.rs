//! Symbolic storage decisions made while walking a callable. Physical offsets
//! wait for all possible result destinations and invocation links.
use super::*;
use crate::ownership::Place;

#[derive(Default)]
pub(super) struct FlowState {
    pub blocks: Vec<BlockMemoryPlan>,
    pub lifetime_points: Vec<StoragePointId>,
    pub lifetimes: lifetimes::Lifetimes,
    pub storage: storage_mutations::StorageState,
    pub own: Vec<bool>,
    pub invocations: BTreeSet<usize>,
    pub parents: BTreeMap<AddressId, BTreeSet<(AddressId, Component)>>,
    pub births: BTreeMap<AddressId, Birth>,
    pub initialized: BTreeSet<AddressId>,
    pub scopes: BTreeMap<ScopeInstance, ScopeRange>,
    pub region_policies: BTreeMap<AddressId, CapacitySetting>,
    pub creation_origins: BTreeMap<AddressId, StorageOrigin>,
}

/// The graph already supplied the occurrence. Two identical instructions
/// at different sites must never be disambiguated by comparing their syntax.
pub(super) fn source_point(
    effects: &crate::ownership::execution::FlowCode,
    source: &crate::ownership::EvolvingFlowPoint,
    node: NodeId,
    instruction: &FlowInstruction,
) -> Result<(crate::ownership::BlockId, usize), MemoryErrorKind> {
    let point = source.instruction.and_then(|index| {
        let block = effects
            .get(&source.body)?
            .graph
            .blocks
            .get(source.block.0)?;
        let located = block.instructions.get(index)?;
        (located.node == node && &located.instruction == instruction)
            .then_some((source.block, index))
    });
    point.ok_or_else(|| MemoryErrorKind::MissingEvidence("invalid execution coordinate".into()))
}

/// Evidence for the current instruction only. No state is copied at an edge.
pub(super) struct Occurrence<'a> {
    pub program: &'a Program,
    pub info: &'a Planning,
    pub policies: &'a ScopedPolicies<'a>,
    pub root: Option<ScopeInstance>,
    pub parameter_scope: ScopeId,
    pub body_key: &'a BodyKey,
    pub index: usize,
}

impl FlowState {
    pub(super) fn apply(
        &mut self,
        current: &Occurrence<'_>,
        body: &BodyState,
        mutation: Option<&MemoryScopeMutation>,
    ) -> Result<(), MemoryErrorKind> {
        let i = current.index;
        if matches!(
            body.steps[i].operation,
            Some(LocatedInstruction {
                instruction: FlowInstruction::Invoke { .. },
                ..
            })
        ) {
            self.invocations.insert(i);
        }
        // An implicit temporary, a nested construction and a source value
        // use the same reservation primitive. Consume each address once.
        let mut reserved = false;
        if let Some(update) = mutation {
            self.mutate(current, body, update, &mut reserved)?;
        }
        if !reserved && !body.steps[i].creations.is_empty() {
            self.reserve(current, body)?;
        }
        Ok(())
    }

    fn mutate(
        &mut self,
        current: &Occurrence<'_>,
        body: &BodyState,
        update: &MemoryScopeMutation,
        reserved: &mut bool,
    ) -> Result<(), MemoryErrorKind> {
        use MemoryScopeMutation as M;
        let i = current.index;
        let step = &body.steps[i];
        match update {
            M::Batch(items) => {
                for item in items {
                    self.mutate(current, body, item, reserved)?;
                }
            }
            M::Reserve { .. } => {
                if !*reserved {
                    self.reserve(current, body)?;
                    *reserved = true;
                }
            }
            M::EnterScope { .. } => {
                if self.own[i] {
                    let before = frames(&body.storage, step.before);
                    for end in after_points(step) {
                        for frame in frames(&body.storage, end) {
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
            M::SetBinding { .. } | M::SetInitialized { .. } => {
                // Both mutations install a destination. A transfer keeps the
                // address while a scalar write can initialize reserved storage.
                // Neither allocates a second copy of the destination.
                let Some(loc) = &step.operation else {
                    return Ok(());
                };
                let destination = match &loc.instruction {
                    FlowInstruction::Assign { target, .. } => target.clone(),
                    FlowInstruction::Bind { slot, .. }
                    | FlowInstruction::Compute { output: slot, .. }
                    | FlowInstruction::AddressOf { output: slot, .. } => Place::whole(*slot),
                    _ => return Ok(()),
                };
                let r = &body.bindings;
                for &(guard, end) in &step.endings {
                    if !body.storage.is_runtime_observation(end) {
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
                        if body.storage.is_initialized(target.value, end) {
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
        body: &BodyState,
    ) -> Result<(), MemoryErrorKind> {
        let Occurrence {
            program,
            info,
            policies,
            root,
            parameter_scope,
            index: i,
            ..
        } = *current;
        let step = &body.steps[i];
        // The instruction gives the static request. Its storage edits give
        // each concrete address, including implicit construction and cleanup.
        let node = step.node;
        for edit in &step.creations {
            if edit.kind == CreationKind::BeginInitialization {
                self.initialized.insert(edit.region);
            }
            if let Some(kind) = creation(edit.kind) {
                let fs = frames(&body.storage, edit.point);
                let actual = &body.bindings.points[edit.point.ordinal()].source;
                let own = &actual.body == current.body_key
                    && fs.iter().rev().find(|f| f.scope == parameter_scope) == root.as_ref();
                let context = actual.body.clone();
                // The first creation fixes the storage site across visits.
                if self.births.get(&edit.region).is_some_and(|b| b.step <= i) {
                    continue;
                }
                let point = {
                    match step.operation.as_ref() {
                        Some(loc) => Some(source_point(
                            info.effects(),
                            &step.source,
                            loc.node,
                            &loc.instruction,
                        )?),
                        _ => step.instruction.map(|index| (step.block, index)),
                    }
                };
                let origin = info
                    .identities()
                    .owner_label(edit.position.owner)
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
                } else {
                    node
                };
                if matches!(
                    program.types().get(edit.ty),
                    Some(crate::types::Type::Sequence(_) | crate::types::Type::Future(_))
                ) {
                    if let Some(setting) = fs
                        .iter()
                        .rev()
                        .find_map(|frame| policies.blocks.get(&frame.scope))
                        .copied()
                        .or_else(|| policies.block_at(program, node))
                    {
                        self.region_policies.entry(edit.region).or_insert(setting);
                    }
                }
                let key = SiteKey {
                    body: context,
                    node: source,
                    origin,
                    ty: edit.ty,
                    kind,
                    slot: step
                        .operation
                        .as_ref()
                        .and_then(|op| op.instruction.construction_slot()),
                    path: step
                        .created_paths
                        .as_ref()
                        .map_err(|why| MemoryErrorKind::MissingEvidence(why.clone()))?
                        .get(&edit.region)
                        .cloned()
                        .unwrap_or_else(|| edit.position.path.clone()),
                    point,
                };
                self.creation_origins.insert(
                    edit.region,
                    StorageOrigin {
                        site: key.clone(),
                        calls: step.calls.clone(),
                    },
                );
                self.births.insert(
                    edit.region,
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
