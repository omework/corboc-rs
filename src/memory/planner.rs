use super::*;
mod backing;
mod calls;
mod deferred;
mod fallback;
mod lifetime;
mod owned;
mod reuse;
mod sequences;
use crate::{
    Program,
    ownership::{
        BodyOwnership, FlowInstruction, GuardedProofStep, GuardedStorage, ProofOperation,
        StoragePointId,
    },
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Clone, Copy, Debug)]
pub struct MemoryPlanner {
    pub abi: Abi,
    pub optimize: bool,
}
impl Default for MemoryPlanner {
    fn default() -> Self {
        Self {
            abi: Abi::default(),
            optimize: true,
        }
    }
}
impl MemoryPlanner {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn baseline() -> Self {
        Self {
            optimize: false,
            ..Self::default()
        }
    }
    pub fn plan(&self, program: &mut Program) -> Result<(), Vec<MemoryError>> {
        let error = |body, node, kind| MemoryError {
            body,
            node,
            span: program.node(node).map(|n| n.span()).unwrap_or_default(),
            kind,
        };
        let ownership = program.ownership_resource().ok_or_else(|| {
            vec![error(
                None,
                program.root_node(),
                MemoryErrorKind::OwnershipRequired,
            )]
        })?;
        if !ownership.is_complete() {
            return Err(vec![error(
                None,
                program.root_node(),
                MemoryErrorKind::OwnershipRequired,
            )]);
        }
        let target = program.target().ok_or_else(|| {
            vec![error(
                None,
                program.root_node(),
                MemoryErrorKind::TargetRequired,
            )]
        })?;
        let policies = AllocationPolicies::read(program).map_err(|error| vec![error])?;
        let semantic_ownership = ownership;
        let ownership = MemoryOwnership::prepare(semantic_ownership.clone(), program.types());
        let mut builder = layout::Builder::new(program, ownership.shapes(), self.abi)
            .map_err(|e| vec![error(None, program.root_node(), e)])?;
        for (ty, _) in ownership.shapes().iter() {
            builder.build(ty).map_err(|e| {
                let node = match &e {
                    MemoryErrorKind::RecursiveLayout(ty) => program
                        .types()
                        .get(*ty)
                        .and_then(|t| match t {
                            crate::types::Type::Struct { symbol, .. }
                            | crate::types::Type::Enum { symbol, .. } => {
                                program.symbols().symbol(*symbol).map(|s| s.declaration)
                            }
                            crate::types::Type::Callable(c) | crate::types::Type::Future(c) => {
                                Some(c.declaration)
                            }
                            _ => None,
                        })
                        .unwrap_or(program.root_node()),
                    _ => program.root_node(),
                };
                vec![error(None, node, e)]
            })?;
        }
        builder
            .finish_sequence_cells()
            .map_err(|e| vec![error(None, program.root_node(), e)])?;
        let layouts = builder.table;
        let constants = LayoutConstantTable::build(program, &layouts)
            .map_err(|(node, e)| vec![error(None, node, e)])?;
        let mut bodies = HashMap::new();
        let mut ordered: Vec<_> = ownership.bodies().collect();
        ordered.sort_by(|a, b| {
            a.effects
                .key
                .declaration
                .cmp(&b.effects.key.declaration)
                .then(a.effects.key.arguments.cmp(&b.effects.key.arguments))
        });
        for body in ordered {
            let key = body.effects.key.clone();
            let plan = Pass::new(
                program,
                &ownership,
                &layouts,
                &policies,
                body,
                self.optimize,
            )
            .run()
            .map_err(|e| vec![error(Some(key.clone()), key.declaration, e)])?;
            bodies.insert(key, plan);
        }
        deferred::reserve_results(program, &ownership, &layouts, &mut bodies)
            .map_err(|e| vec![error(None, program.root_node(), e)])?;
        deferred::route_outputs(&ownership, &mut bodies)
            .map_err(|e| vec![error(None, program.root_node(), e)])?;
        owned::instantiate(program, &ownership, &policies, layouts.abi.pointer_size, &mut bodies)
            .map_err(|e| vec![error(None, program.root_node(), e)])?;
        for plan in bodies.values_mut() {
            let body = ownership.body(&plan.key).ok_or_else(|| {
                vec![error(
                    Some(plan.key.clone()),
                    plan.key.declaration,
                    MemoryErrorKind::MissingEvidence("missing saved lifetime proof".into()),
                )]
            })?;
            lifetime::normalize(plan, body)
                .map_err(|e| vec![error(Some(plan.key.clone()), plan.key.declaration, e)])?;
        }
        // Validate persistence after all physical bindings (including deferred
        // outputs) are resolved. Intermediate candidates are not final plans.
        for plan in bodies.values_mut() {
            plan.suspension_live.clear();
            for &point in &plan.suspension_points {
                let mut places = BTreeSet::new();
                for address in plan.storage.live(point) {
                    if let Some(place) = plan.addresses.get(&address) {
                        if reservation_base(place, &plan.addresses, &mut BTreeSet::new()).is_some()
                        {
                            return Err(vec![error(Some(plan.key.clone()),plan.key.declaration,MemoryErrorKind::IncompatiblePlacement("suspending local storage needs a proved persistent frame destination".into()))]);
                        }
                        places.insert(place.clone());
                    }
                }
                plan.suspension_live.push(places);
            }
        }
        let addresses = AddressResource::build(&ownership, &layouts, &bodies, program.types())
            .map_err(|e| vec![error(None, program.root_node(), e)])?;
        program.install_memory(MemoryInfo {
            ownership: semantic_ownership,
            prepared: ownership,
            target,
            layouts,
            constants,
            policies,
            addresses,
            bodies,
        });
        Ok(())
    }
}

#[derive(Clone)]
struct Birth {
    key: SiteKey,
    step: usize,
    frames: Vec<ScopeInstance>,
    local: bool,
    call_frame: Option<ScopeInstance>,
    calls: Vec<NodeId>,
}
#[cfg(test)]
#[derive(Clone)]
struct Snapshot {
    live: BTreeSet<AddressId>,
    frames: Vec<ScopeInstance>,
    parents: BTreeSet<(AddressId, (AddressId, Component))>,
    pins: BTreeSet<AddressId>,
}
struct Pass<'a> {
    program: &'a Program,
    info: &'a MemoryOwnership,
    layouts: &'a LayoutTable,
    policies: &'a AllocationPolicies,
    body: &'a BodyOwnership,
    optimize: bool,
    births: BTreeMap<AddressId, Birth>,
    lifetime_points: Vec<StoragePointId>,
    input: BTreeMap<AddressId, StoragePlace>,
    parents: BTreeMap<AddressId, BTreeSet<(AddressId, Component)>>,
    own: Vec<bool>,
    cyclic: HashSet<NodeId>,
    call_holds: Vec<(ScopeInstance, BTreeSet<AddressId>)>,
    hold_frames: BTreeMap<AddressId, BTreeSet<ScopeInstance>>,
    region_policies: BTreeMap<AddressId, CapacitySetting>,
    proof_aliases: BTreeMap<AddressId, AddressId>,
    creation_origins: BTreeMap<AddressId, StorageOrigin>,
    reuse_proofs: std::cell::RefCell<HashMap<SiteKey, Option<RepeatReuseProof>>>,
}
fn before_point(row: &GuardedProofStep) -> StoragePointId {
    row.before
}
fn after_points(row: &GuardedProofStep) -> impl Iterator<Item = StoragePointId> + '_ {
    row.endings.iter().map(|(_, point)| *point)
}
fn frames(evidence: &GuardedStorage, point: StoragePointId) -> Vec<ScopeInstance> {
    evidence
        .frames(point)
        .into_iter()
        .map(|(scope, activation)| ScopeInstance { scope, activation })
        .collect()
}
#[cfg(test)]
fn occupancy(evidence: &GuardedStorage, point: StoragePointId) -> Snapshot {
    Snapshot {
        live: evidence.live(point).collect(),
        frames: frames(evidence, point),
        parents: evidence.parents(point).collect(),
        pins: evidence.pins(point).collect(),
    }
}
fn creation(kind: ActionKind) -> Option<AllocationKind> {
    Some(match kind {
        ActionKind::Reserve => AllocationKind::Reserve,
        ActionKind::Create | ActionKind::InitializeSequence | ActionKind::CreateInterval => {
            AllocationKind::Create
        }
        ActionKind::Copy => AllocationKind::Copy,
        ActionKind::Materialize => AllocationKind::Materialize,
        _ => return None,
    })
}
impl<'a> Pass<'a> {
    fn new(
        program: &'a Program,
        info: &'a MemoryOwnership,
        layouts: &'a LayoutTable,
        policies: &'a AllocationPolicies,
        body: &'a BodyOwnership,
        optimize: bool,
    ) -> Self {
        Self {
            program,
            info,
            layouts,
            policies,
            body,
            optimize,
            births: BTreeMap::new(),
            lifetime_points: vec![],
            input: BTreeMap::new(),
            parents: BTreeMap::new(),
            own: vec![],
            cyclic: HashSet::new(),
            call_holds: vec![],
            hold_frames: BTreeMap::new(),
            region_policies: BTreeMap::new(),
            proof_aliases: BTreeMap::new(),
            creation_origins: BTreeMap::new(),
            reuse_proofs: std::cell::RefCell::new(HashMap::new()),
        }
    }
    fn layout(&self, ty: TypeId) -> Result<Layout, MemoryErrorKind> {
        self.layouts
            .get(ty)
            .map(|l| l.layout)
            .ok_or(MemoryErrorKind::MissingLayout(ty))
    }
    fn source_point(
        &self,
        body: &BodyKey,
        node: NodeId,
        instruction: &FlowInstruction,
    ) -> Result<(crate::ownership::BlockId, usize), MemoryErrorKind> {
        let code =
            self.info.effects().get(body).ok_or_else(|| {
                MemoryErrorKind::MissingEvidence("missing saved caller graph".into())
            })?;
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
    fn site_repeated(&self, key: &SiteKey) -> bool {
        if key.body == self.body.effects.key {
            return self.cyclic.contains(&key.node);
        }
        let Some(code) = self.info.effects().get(&key.body) else {
            return true;
        };
        for (index, block) in code.graph.blocks.iter().enumerate() {
            if !block.instructions.iter().any(|i| i.node == key.node) {
                continue;
            }
            let mut pending = successors(&block.terminator);
            let mut seen = BTreeSet::new();
            while let Some(next) = pending.pop() {
                if next.0 == index {
                    return true;
                }
                if seen.insert(next) {
                    if let Some(b) = code.graph.blocks.get(next.0) {
                        pending.extend(successors(&b.terminator));
                    }
                }
            }
        }
        false
    }
    #[cfg(test)]
    fn physical_snapshot(&self, point: StoragePointId) -> Snapshot {
        let mut s = occupancy(&self.body.proof.storage, point);
        for (&address, birth) in &self.births {
            if birth
                .call_frame
                .is_some_and(|frame| s.frames.contains(&frame))
            {
                s.live.insert(address);
            }
        }
        for (frame, held) in &self.call_holds {
            if s.frames.contains(frame) {
                s.live.extend(held);
                s.pins.extend(held);
            }
        }
        s
    }
    fn same_invocation(&self, a: AddressId, b: AddressId) -> bool {
        self.births
            .get(&a)
            .zip(self.births.get(&b))
            .is_some_and(|(a, b)| {
                a.call_frame.is_some()
                    && a.call_frame == b.call_frame
                    && a.key == b.key
                    && a.calls == b.calls
            })
    }
    fn co_live(&self, a: AddressId, b: AddressId) -> bool {
        if a != b
            && canonical_address(a, &self.proof_aliases)
                == canonical_address(b, &self.proof_aliases)
        {
            return false;
        }
        // Alternative proof outcomes of one invocation share its output buffer.
        let same_call = self.same_invocation(a, b);
        self.lifetime_points.iter().any(|&point| {
            if same_call {
                self.body.proof.storage.coexist(a, b, point, true)
            } else {
                let holders = |address| {
                    self.births
                        .get(&address)
                        .and_then(|b| b.call_frame)
                        .into_iter()
                        .chain(
                            self.hold_frames
                                .get(&address)
                                .into_iter()
                                .flatten()
                                .copied(),
                        )
                        .map(|frame| frame.activation)
                        .collect::<Vec<_>>()
                };
                self.body
                    .proof
                    .storage
                    .coexist_with_scopes(a, b, point, &holders(a), &holders(b))
            }
        })
    }
    fn live_at(&self, address: AddressId, point: StoragePointId) -> bool {
        let evidence = &self.body.proof.storage;
        evidence.is_live(address, point)
            || self
                .births
                .get(&address)
                .and_then(|b| b.call_frame)
                .is_some_and(|frame| evidence.has_scope(frame.scope, frame.activation, point))
            || self.hold_frames.get(&address).is_some_and(|frames| {
                frames
                    .iter()
                    .any(|frame| evidence.has_scope(frame.scope, frame.activation, point))
            })
    }
    fn reservation_values(
        &self,
        id: ReservationId,
        addresses: &BTreeMap<AddressId, StoragePlace>,
    ) -> Vec<AddressId> {
        addresses
            .iter()
            .filter_map(|(&address, place)| {
                (reservation_base(place, addresses, &mut BTreeSet::new()) == Some(id))
                    .then_some(address)
            })
            .collect()
    }
    fn any_live_at(&self, point: StoragePointId, values: &[AddressId]) -> bool {
        values.iter().any(|&address| self.live_at(address, point))
    }
    fn common_live_scopes(
        &self,
        values: &[AddressId],
        initial: &[ScopeInstance],
    ) -> Vec<ScopeInstance> {
        let mut common = initial.to_vec();
        for &point in &self.lifetime_points {
            if !self.any_live_at(point, values) {
                continue;
            }
            let count = common
                .iter()
                .take_while(|scope| {
                    values.iter().all(|&address| {
                        let held = self
                            .births
                            .get(&address)
                            .and_then(|b| b.call_frame)
                            .into_iter()
                            .chain(
                                self.hold_frames
                                    .get(&address)
                                    .into_iter()
                                    .flatten()
                                    .copied(),
                            )
                            .map(|frame| frame.activation)
                            .collect::<Vec<_>>();
                        self.body.proof.storage.lifetime_within_scope(
                            address,
                            point,
                            scope.scope,
                            scope.activation,
                            &held,
                        )
                    })
                })
                .count();
            common.truncate(count);
            if common.is_empty() {
                break;
            }
        }
        common
    }
    fn add_lifetime_point(&mut self, point: StoragePointId) {
        if !self.body.proof.storage.is_runtime_observation(point) {
            return;
        }
        self.lifetime_points.push(point);
    }
    fn collect(&mut self) -> Result<(), MemoryErrorKind> {
        let root = self.body.proof.steps.first().and_then(|s| {
            frames(&self.body.proof.storage, before_point(s))
                .into_iter()
                .find(|f| f.scope == self.body.effects.parameter_scope)
        });
        for (i, step) in self.body.proof.steps.iter().enumerate() {
            let fs = frames(&self.body.proof.storage, before_point(step));
            let last = fs
                .iter()
                .rev()
                .find(|f| f.scope == self.body.effects.parameter_scope);
            let own = step.source.body == self.body.effects.key && last == root.as_ref();
            self.own.push(own);
            for (node, action) in self.body.proof.regional_actions(step) {
                if let Some(kind) = creation(action.kind) {
                    let fs = frames(&self.body.proof.storage, action.point);
                    let actual = &self.body.proof.resources.points[action.point.ordinal()].source;
                    let own = actual.body == self.body.effects.key
                        && fs
                            .iter()
                            .rev()
                            .find(|f| f.scope == self.body.effects.parameter_scope)
                            == root.as_ref();
                    let context = actual.body.clone();
                    // Replay ordinals identify witnesses, not static CFG sites.
                    let point = if let Some(birth) = self.births.get(&action.region) {
                        birth.key.point
                    } else {
                        match step.operation.as_ref() {
                            Some(ProofOperation::Unwind { .. }) => None,
                            Some(ProofOperation::Instruction(loc)) => {
                                Some(self.source_point(&context, loc.node, &loc.instruction)?)
                            }
                            _ => step.instruction.map(|index| (step.block, index)),
                        }
                    };
                    let origin = self
                        .info
                        .identities()
                        .owner_label(action.position.owner)
                        .and_then(|label| self.info.identities().label_origin(label))
                        .ok_or_else(|| {
                            MemoryErrorKind::MissingEvidence("missing saved owner origin".into())
                        })?;
                    let source = match origin {
                        LabelOrigin::Temporary(n) => n,
                        LabelOrigin::Binding(s) => self
                            .program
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
                    let source =
                        if enclosing_body(self.program, source) == Some(context.declaration) {
                            source
                        } else if let Some(ProofOperation::Unwind { block, .. }) =
                            step.operation.as_ref()
                        {
                            *self
                                .info
                                .effects()
                                .get(&context)
                                .and_then(|code| code.origins.get(block))
                                .ok_or_else(|| {
                                    MemoryErrorKind::MissingEvidence(
                                        "missing saved boundary origin".into(),
                                    )
                                })?
                        } else {
                            node
                        };
                    if matches!(
                        self.program.types().get(action.ty),
                        Some(crate::types::Type::Sequence(_) | crate::types::Type::Future(_))
                    ) {
                        if let Some(setting) = fs
                            .iter()
                            .rev()
                            .find_map(|frame| self.policies.blocks.get(&frame.scope))
                            .copied()
                            .or_else(|| self.policies.block_at(self.program, node))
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
                    self.creation_origins
                        .entry(action.region)
                        .or_insert(StorageOrigin {
                            site: key.clone(),
                            calls: step.calls.clone(),
                        });
                    self.births.entry(action.region).or_insert(Birth {
                        key,
                        step: i,
                        frames: fs.clone(),
                        // The saved primitive body/activation owns this birth.
                        // An internal temporary need not be an AST child (a
                        // closure's declaration node also names its descriptor).
                        local: own,
                        call_frame: None,
                        calls: step.calls.clone(),
                    });
                }
            }
            self.add_lifetime_point(before_point(step));
            for point in after_points(step) {
                self.add_lifetime_point(point);
            }
        }
        // Intermediate action/settlement coordinates also witness coexistence
        // inside a primitive or an unwind, without retaining its current state.
        for point in &self.body.proof.resources.points {
            self.add_lifetime_point(point.id);
        }
        let exit_points = self
            .body
            .proof
            .storage
            .exits
            .iter()
            .map(|e| e.point)
            .collect::<Vec<_>>();
        for point in exit_points {
            self.add_lifetime_point(point);
        }
        let suspension_points = self
            .body
            .proof
            .storage
            .suspensions
            .iter()
            .flat_map(|s| std::iter::once(s.point).chain(s.destruction.iter().copied()))
            .collect::<Vec<_>>();
        for point in suspension_points {
            self.add_lifetime_point(point);
        }

        // Each identity names one immutable successful resource observation.
        // Repeated references to it add no lifetime proof.
        self.lifetime_points.sort_by_key(|point| point.ordinal());
        self.lifetime_points.dedup();
        // Parent queries scan guarded structural columns. Query each immutable
        // observation only once, after deduplicating boundary/action/exit uses.
        // Keep the original point and all of its compatible relationships.
        for &point in &self.lifetime_points {
            for (address, parent) in self.body.proof.storage.parents(point) {
                self.parents.entry(address).or_default().insert(parent);
            }
        }

        let mut call_results = vec![];
        // A new owned return uses caller-provided storage. Returning an acquisition
        // of an already live input never creates a new reservation.
        for (i, step) in self.body.proof.steps.iter().enumerate() {
            if let Some(ProofOperation::Call {
                node,
                instruction: call @ FlowInstruction::Invoke { output, callee, .. },
                ..
            }) = step.operation.as_ref()
            {
                let invocation = step
                    .invocation
                    .as_ref()
                    .ok_or_else(|| {
                        MemoryErrorKind::MissingEvidence("missing invocation resource".into())
                    })?
                    .as_ref()
                    .map_err(|why| MemoryErrorKind::MissingEvidence(why.clone()))?;
                if let Some(code) = self.info.effects().get(callee) {
                    let frame = ScopeInstance {
                        scope: code.parameter_scope,
                        activation: invocation.activation,
                    };
                    let pins = self
                        .body
                        .proof
                        .storage
                        .pins(before_point(step))
                        .collect::<BTreeSet<_>>();
                    if !pins.is_empty() {
                        for &address in &pins {
                            self.hold_frames.entry(address).or_default().insert(frame);
                        }
                        self.call_holds.push((frame, pins));
                    }
                }
                for selected in &invocation.outputs {
                    let address = selected.value;
                    if !self.live_at(address, before_point(step)) {
                        let context = step.source.body.clone();
                        let point = self.source_point(&context, *node, call)?;
                        if let Some(birth) = self.births.get_mut(&address) {
                            let original = birth.key.clone();
                            birth.key = SiteKey {
                                body: context,
                                node: *node,
                                origin: LabelOrigin::Temporary(*node),
                                ty: birth.key.ty,
                                kind: AllocationKind::CallResult,
                                slot: Some(*output),
                                path: vec![],
                                point: Some(point),
                            };
                            birth.step = i;
                            birth.frames = frames(&self.body.proof.storage, before_point(step));
                            birth.local = self.own[i];
                            birth.calls = step.calls.clone();
                            birth.call_frame =
                                self.info.effects().get(callee).map(|c| ScopeInstance {
                                    scope: c.parameter_scope,
                                    activation: invocation.activation,
                                });
                            if let Some(frame) = birth.call_frame {
                                call_results.push((
                                    frame,
                                    original,
                                    birth.key.clone(),
                                    i,
                                    birth.frames.clone(),
                                    birth.local,
                                    birth.calls.clone(),
                                ));
                            }
                        }
                    }
                }
            }
        }
        // Effect contracts also retain partial-execution witnesses. Match the
        // same saved construction origin inside the same invocation frame to
        // its output buffer, even when that prefix has not returned yet.
        for (frame, original, key, step, caller_frames, local, calls) in call_results {
            for birth in self.births.values_mut() {
                if birth.call_frame.is_none()
                    && birth.frames.contains(&frame)
                    && birth.key.body == original.body
                    && birth.key.node == original.node
                    && birth.key.origin == original.origin
                    && birth.key.ty == original.ty
                    && birth.key.kind == original.kind
                {
                    birth.key = key.clone();
                    birth.step = step;
                    birth.frames = caller_frames.clone();
                    birth.local = local;
                    birth.calls = calls.clone();
                    birth.call_frame = Some(frame);
                }
            }
        }
        {
            for (index, &address) in self.body.proof.entry.roots.iter().enumerate() {
                self.input.insert(
                    address,
                    StoragePlace {
                        base: StorageBase::Input(index),
                        offset: 0,
                    },
                );
            }
        }
        // Static cycles conservatively block hoisting across their allocation scope.
        let graph = &self.body.effects.graph;
        for (index, block) in graph.blocks.iter().enumerate() {
            let mut todo = successors(&block.terminator);
            let mut visited = BTreeSet::new();
            let mut repeated = false;
            while let Some(next) = todo.pop() {
                if next.0 == index {
                    repeated = true;
                    break;
                }
                if visited.insert(next) {
                    if let Some(b) = graph.blocks.get(next.0) {
                        todo.extend(successors(&b.terminator));
                    }
                }
            }
            if repeated {
                self.cyclic
                    .extend(block.instructions.iter().map(|i| i.node));
            }
        }
        Ok(())
    }
    fn source_place(
        &self,
        address: AddressId,
        places: &BTreeMap<AddressId, StoragePlace>,
        seen: &mut BTreeSet<AddressId>,
    ) -> Result<Option<StoragePlace>, MemoryErrorKind> {
        if let Some(p) = places.get(&address).or_else(|| self.input.get(&address)) {
            return Ok(Some(p.clone()));
        }
        if !seen.insert(address) {
            return Err(MemoryErrorKind::IncompatiblePlacement(
                "cyclic storage containment".into(),
            ));
        }
        let Some(data) = self.info.identities().address(address) else {
            return Err(MemoryErrorKind::MissingEvidence(
                "unknown storage identity".into(),
            ));
        };
        if let Some((parent, component)) = data.parent {
            if self.source_place(parent, places, seen)?.is_some() {
                if matches!(
                    self.program
                        .types()
                        .get(self.info.identities().address(parent).unwrap().ty),
                    Some(crate::types::Type::Sequence(_))
                ) && matches!(component, Component::Index(_) | Component::Selected(_))
                {
                    return Ok(Some(StoragePlace {
                        base: StorageBase::Projection(parent, component),
                        offset: 0,
                    }));
                }
                if let Some(field) = self
                    .layouts
                    .get(self.info.identities().address(parent).unwrap().ty)
                    .and_then(|l| l.fields.get(&component))
                {
                    let _ = field;
                    return Ok(Some(StoragePlace {
                        base: StorageBase::Projection(parent, component),
                        offset: 0,
                    }));
                }
            }
        }
        Ok(None)
    }
    fn can_hoist(&self, scope: ScopeId, birth: &Birth) -> bool {
        if birth.key.body != self.body.effects.key {
            return false;
        }
        let graph = &self.body.effects.graph;
        let Some(target) = birth.key.point else {
            return false;
        };
        let start = if scope == self.body.effects.parameter_scope {
            Some((graph.entry, 0))
        } else {
            graph.blocks.iter().enumerate().find_map(|(block, b)| {
                b.instructions.iter().enumerate().find_map(|(i, loc)| {
                    matches!(loc.instruction,FlowInstruction::EnterScope(s) if s==scope)
                        .then_some((crate::ownership::BlockId(block), i + 1))
                })
            })
        };
        let Some(start) = start else {
            return false;
        };
        let mut pending = vec![(start, vec![scope])];
        let mut seen = BTreeSet::new();
        while let Some(((block, index), mut active)) = pending.pop() {
            if (block, index) == target {
                continue;
            }
            if !seen.insert((block, index, active.clone())) {
                return false;
            }
            let Some(b) = graph.blocks.get(block.0) else {
                return false;
            };
            if let Some(i) = b.instructions.get(index) {
                match i.instruction {
                    FlowInstruction::EnterScope(s) => active.push(s),
                    _ => return false,
                }
                pending.push(((block, index + 1), active));
                continue;
            }
            use crate::ownership::Terminator as T;
            let edges = match &b.terminator {
                T::Jump(e) => vec![e.clone()],
                T::Branch { truth, yes, no } => match truth {
                    crate::ownership::Truth::True => vec![yes.clone()],
                    crate::ownership::Truth::False => vec![no.clone()],
                    _ => vec![yes.clone(), no.clone()],
                },
                T::TestBoolean { yes, no, .. }
                | T::TestAlternative { yes, no, .. }
                | T::TestEqual { yes, no, .. } => {
                    vec![yes.clone(), no.clone()]
                }
                T::Choice(es) => es.clone(),
                _ => return false,
            };
            for edge in edges {
                if edge.unwind >= active.len() {
                    return false;
                }
                let mut scopes = active.clone();
                scopes.truncate(scopes.len() - edge.unwind);
                pending.push(((edge.target, 0), scopes));
            }
        }
        true
    }
    fn contains_address(&self, ancestor: AddressId, descendant: AddressId) -> bool {
        let mut pending = vec![descendant];
        let mut seen = BTreeSet::new();
        while let Some(node) = pending.pop() {
            if node == ancestor || self.same_invocation(node, ancestor) {
                return true;
            }
            if seen.insert(node) {
                if let Some(parents) = self.parents.get(&node) {
                    pending.extend(parents.iter().map(|(p, _)| *p));
                }
            }
        }
        false
    }
    fn returned(&self) -> BTreeSet<AddressId> {
        self.body
            .proof
            .storage
            .exits
            .iter()
            .filter_map(|e| e.value)
            .collect()
    }
    fn frame_layout(&self) -> Result<Option<FrameLayout>, MemoryErrorKind> {
        if !self.body.effects.is_async {
            return Ok(None);
        }
        for (ty, description) in self.program.types().iter() {
            if let crate::types::Type::Future(c) = description {
                if c.declaration == self.body.effects.key.declaration
                    && c.arguments == self.body.effects.key.arguments
                    && !crate::types::inference::dependent(self.program.types(), ty)
                {
                    let layout = self
                        .layouts
                        .get(ty)
                        .ok_or(MemoryErrorKind::MissingLayout(ty))?;
                    return Ok(Some(FrameLayout {
                        layout: layout.layout,
                        fields: layout.state_fields.clone(),
                    }));
                }
            }
        }
        let mut fields = BTreeMap::new();
        let mut cursor = self
            .layouts
            .abi
            .pointer_size
            .checked_mul(2)
            .ok_or(MemoryErrorKind::Overflow)?;
        let mut align = self.layouts.abi.pointer_align;
        for p in &self.body.effects.parameters {
            let l = self.layout(p.ty)?;
            cursor = Layout::align_up(cursor, self.layouts.abi.pointer_align)?
                .checked_add(self.layouts.abi.pointer_size)
                .ok_or(MemoryErrorKind::Overflow)?;
            cursor = Layout::align_up(cursor, l.align)?
                .checked_add(l.charge())
                .ok_or(MemoryErrorKind::Overflow)?;
            align = align.max(l.align);
        }
        let mut locals = BTreeMap::new();
        for suspension in &self.body.proof.storage.suspensions {
            for &(address, label) in &suspension.roots {
                if !self.births.contains_key(&address) {
                    continue;
                }
                let node = match self.info.identities().label_origin(label) {
                    Some(LabelOrigin::Binding(s)) => {
                        self.program.symbols().symbol(s).map(|s| s.declaration)
                    }
                    Some(LabelOrigin::Temporary(n)) => {
                        Some(self.births.get(&address).map(|b| b.key.node).unwrap_or(n))
                    }
                    _ => None,
                };
                if let Some(node) = node {
                    locals.insert(node, self.info.identities().address(address).unwrap().ty);
                }
            }
        }
        for block in &self.body.effects.graph.blocks {
            for loc in &block.instructions {
                if let FlowInstruction::Invoke { callee, .. } = &loc.instruction {
                    if let Some(code) = self.info.effects().get(callee).filter(|c| c.is_async) {
                        locals.insert(loc.node, code.return_type);
                    }
                }
            }
        }
        for (node, ty) in locals {
            let l = self.layout(ty)?;
            cursor = Layout::align_up(cursor, self.layouts.abi.pointer_align)?;
            let link_offset = cursor;
            cursor = cursor
                .checked_add(self.layouts.abi.pointer_size)
                .ok_or(MemoryErrorKind::Overflow)?;
            cursor = Layout::align_up(cursor, l.align)?;
            let inline_offset = cursor;
            cursor = cursor
                .checked_add(l.charge())
                .ok_or(MemoryErrorKind::Overflow)?;
            align = align.max(l.align);
            fields.insert(
                node,
                FieldLayout {
                    ty,
                    link_offset,
                    inline_offset: Some(inline_offset),
                    inline_layout: Some(l),
                },
            );
        }
        Ok(Some(FrameLayout {
            layout: Layout {
                size: Layout::align_up(cursor, align)?,
                align,
            },
            fields,
        }))
    }
    fn suspended_origins(&self, address: AddressId) -> BTreeSet<NodeId> {
        let mut nodes = BTreeSet::new();
        if let Some(b) = self.births.get(&address) {
            nodes.insert(b.key.node);
        }
        for proof in &self.body.proof.storage.suspensions {
            for &(stored, label) in &proof.roots {
                if stored != address {
                    continue;
                }
                match self.info.identities().label_origin(label) {
                    Some(LabelOrigin::Binding(symbol)) => {
                        if let Some(s) = self.program.symbols().symbol(symbol) {
                            nodes.insert(s.declaration);
                        }
                    }
                    Some(LabelOrigin::Temporary(node)) => {
                        nodes.insert(node);
                    }
                    _ => {}
                }
            }
        }
        nodes
    }
    fn run(mut self) -> Result<BodyMemoryPlan, MemoryErrorKind> {
        self.collect()?;
        let mut returned = self.returned();
        // An uninitialized binding position replaced by an acquired/produced value
        // never becomes value storage. Do not allocate merely for a new owner label.
        let vacant: BTreeSet<_> = self
            .births
            .iter()
            .filter_map(|(&a, b)| {
                if b.key.kind != AllocationKind::Reserve {
                    return None;
                }
                let explicit_phase = self.body.proof.steps.iter().any(|s| {
                    self.body.proof.actions(s).any(|op| {
                        op.region.iter().any(|(_, region)| *region == a)
                            && op.kind == ActionKind::BeginInitialization
                    })
                });
                let children: Vec<_> = self
                    .parents
                    .iter()
                    .filter_map(|(&child, parents)| {
                        parents
                            .iter()
                            .any(|(parent, _)| *parent == a)
                            .then_some(child)
                    })
                    .collect();
                let payload = self.lifetime_points.iter().any(|&point| {
                    let proof = &self.body.proof.storage;
                    proof.is_initialized(a, point)
                        || children.iter().any(|&child| {
                            proof.is_initialized(child, point) && proof.has_parent(child, a, point)
                        })
                });
                (b.key.kind == AllocationKind::Reserve && !explicit_phase && !payload).then_some(a)
            })
            .collect();
        let mut included: BTreeSet<_> = self
            .births
            .iter()
            .filter_map(|(&a, b)| (b.local && !vacant.contains(&a)).then_some(a))
            .collect();
        // Owned components of a returned call result are also part of its destination.
        loop {
            let old = included.len();
            for (&child, parents) in &self.parents {
                if self.births.contains_key(&child)
                    && !vacant.contains(&child)
                    && parents
                        .iter()
                        .any(|(p, _)| included.contains(p) || self.input.contains_key(p))
                {
                    included.insert(child);
                }
            }
            if included.len() == old {
                break;
            }
        }
        let mut sites = vec![];
        let mut keys = HashMap::new();
        let mut reservations = vec![];
        let mut addresses = self.input.clone();
        for &a in &vacant {
            addresses.insert(
                a,
                StoragePlace {
                    base: StorageBase::Vacant,
                    offset: 0,
                },
            );
        }
        for &address in &included {
            let b = &self.births[&address];
            let layout = self.layout(b.key.ty)?;
            let site = *keys.entry(b.key.clone()).or_insert_with(|| {
                let id = SiteId(sites.len());
                sites.push(AllocationSite {
                    id,
                    key: b.key.clone(),
                    layout,
                    reservation: ReservationPoint::AtConstruction,
                    repeated: self.site_repeated(&b.key),
                    placements: vec![],
                });
                id
            });
            let id = ReservationId(reservations.len());
            let place = StoragePlace {
                base: StorageBase::Reservation(id),
                offset: 0,
            };
            addresses.insert(address, place.clone());
            reservations.push(Reservation {
                id,
                site,
                witness: address,
                address: MemoryAddressId(id.0),
                kind: ReservationKind::Value,
                calls: b.calls.clone(),
                layout: Some(layout),
                size: AddressSize::Known(layout.size),
                alignment: layout.align,
                forbidden_tail: 0,
                owner: None,
                holder: None,
                retainer: None,
                scope: b.frames.last().copied(),
                place,
                point: ReservationPoint::AtConstruction,
                direct: false,
            });
        }
        // A declared result already has typed structural identities, without
        // pretending that each field was constructed at the call site. Resolve
        // their ordinary projections before a primitive asks for its receiver
        // binding. This is address derivation from saved identities/layouts,
        // not another construction, reservation or ownership check.
        for address in self.body.proof.storage.resource_ids() {
            if !addresses.contains_key(&address) {
                if let Some(place) = self.source_place(address, &addresses, &mut BTreeSet::new())? {
                    addresses.insert(address, place);
                }
            }
        }
        let sequence_insertions = self.plan_insertions(&addresses)?;
        let copied_elements: BTreeSet<_> = sequence_insertions
            .iter()
            .filter(|i| i.copy)
            .map(|i| i.item)
            .collect();
        // A worklist can expose several return outcomes for one invocation.
        // They are alternate witnesses for the same caller reservation, never
        // extra runtime buffers. Do not merge separate invocation instances.
        let mut aliases = BTreeMap::new();
        for (index, r) in reservations.iter().enumerate() {
            if let Some(first) = reservations[..index].iter().find(|other| {
                !copied_elements.contains(&r.witness)
                    && (self.same_invocation(r.witness, other.witness)
                        || (self.births[&r.witness].key == self.births[&other.witness].key
                            && self.births[&r.witness].key.kind == AllocationKind::Copy
                            && self.births[&r.witness].frames
                                == self.births[&other.witness].frames
                            && self.births[&r.witness].key.body == self.body.effects.key
                            && self.births[&r.witness].calls == self.births[&other.witness].calls
                            && !self.cyclic.contains(&self.births[&r.witness].key.node)))
                    && !self.co_live(r.witness, other.witness)
            }) {
                addresses.insert(r.witness, addresses[&first.witness].clone());
                aliases.insert(r.witness, first.witness);
            }
        }
        // A saved call outcome's corresponding constructed subregions are
        // alternative witnesses too. Follow proved output aliases structurally;
        // never merge independently co-live inputs or distinct source origins.
        for _ in 0..included.len() {
            let mut changed = false;
            for (index, r) in reservations.iter().enumerate() {
                if aliases.contains_key(&r.witness) {
                    continue;
                }
                let a = &self.births[&r.witness].key;
                let Some(parent) = common_parent(r.witness, &self.parents, &aliases) else {
                    continue;
                };
                if let Some(other) = reservations[..index].iter().find(|other| {
                    let b = &self.births[&other.witness].key;
                    self.births[&r.witness].calls == self.births[&other.witness].calls
                        && a.body == b.body
                        && a.node == b.node
                        && a.origin == b.origin
                        && a.ty == b.ty
                        && a.kind == b.kind
                        && a.path == b.path
                        && !self.co_live(r.witness, other.witness)
                        && self.parents.get(&r.witness) != self.parents.get(&other.witness)
                        && common_parent(other.witness, &self.parents, &aliases) == Some(parent)
                }) {
                    let representative = canonical_address(other.witness, &aliases);
                    aliases.insert(r.witness, representative);
                    addresses.insert(r.witness, addresses[&representative].clone());
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        self.proof_aliases = aliases.clone();
        // A returned outcome may be an alternate witness of a call result whose
        // representative was observed on a non-returning branch. The shared
        // physical root must receive the result destination too.
        returned.extend(
            returned
                .clone()
                .into_iter()
                .map(|a| canonical_address(a, &aliases)),
        );

        // A common destination must account for every outcome of the value,
        // including aliases of the same invocation's output witness.
        for (&alias, &canonical) in &aliases {
            if let Some(parents) = self.parents.get(&alias).cloned() {
                self.parents.entry(canonical).or_default().extend(parents);
            }
        }
        let baseline = addresses.clone();
        let mut placements = vec![];
        for insertion in &sequence_insertions {
            if insertion.copy {
                let after = StoragePlace {
                    base: StorageBase::Projection(insertion.sequence, insertion.component),
                    offset: 0,
                };
                let before = addresses.insert(insertion.item, after.clone()).unwrap();
                placements.push(Placement {
                    address: insertion.item,
                    before,
                    after,
                    reason: PlacementReason::InlineComponent {
                        parent: insertion.sequence,
                        component: insertion.component,
                    },
                });
            }
        }
        let frame = self.frame_layout()?;
        if let Some(frame) = &frame {
            for &a in &included {
                if returned.contains(&a) {
                    continue;
                }
                if !self
                    .body
                    .proof
                    .storage
                    .suspensions
                    .iter()
                    .any(|s| self.live_at(a, s.point))
                {
                    continue;
                }
                let ty = self.births[&a].key.ty;
                let origins = self.suspended_origins(a);
                if let Some((_, field)) = frame.fields.iter().find(|(node, field)| {
                    origins.contains(node) && field.ty == ty && field.inline_offset.is_some()
                }) {
                    let place = StoragePlace {
                        base: StorageBase::StateFrame,
                        offset: field.inline_offset.unwrap(),
                    };
                    let conflict = addresses
                        .iter()
                        .any(|(&other, p)| other != a && p == &place && self.co_live(a, other));
                    if conflict {
                        // This inline candidate is an optimization, not a
                        // required shared buffer. Keep independent storage or
                        // a later structural destination rather than overlap
                        // two simultaneously live values in one frame field.
                        continue;
                    }
                    addresses.insert(a, place);
                }
            }
        }
        if self.optimize {
            let fresh_results: Vec<_> = returned
                .iter()
                .copied()
                .filter(|a| included.contains(a))
                .collect();
            // One returned binding can select several co-live constructions.
            // Give interfering values distinct caller-supplied destinations;
            // mutually exclusive witnesses may share the same destination.
            let mut result_slots: Vec<Vec<AddressId>> = vec![];
            for a in fresh_results {
                let b = &self.births[&a];
                if b.key.ty != self.body.effects.return_type {
                    return Err(MemoryErrorKind::IncompatiblePlacement(
                        "result layout/type mismatch".into(),
                    ));
                }
                let color = result_slots
                    .iter()
                    .position(|slot| slot.iter().all(|other| !self.co_live(a, *other)))
                    .unwrap_or(result_slots.len());
                if color == result_slots.len() {
                    result_slots.push(vec![]);
                }
                let after = if color == 0 {
                    StoragePlace {
                        base: StorageBase::Result,
                        offset: 0,
                    }
                } else {
                    let representative = result_slots[color].first().copied().unwrap_or(a);
                    let id = reservations
                        .iter()
                        .find(|r| r.witness == representative)
                        .ok_or_else(|| {
                            MemoryErrorKind::MissingEvidence(
                                "missing result reservation witness".into(),
                            )
                        })?
                        .id;
                    let record = &mut reservations[id.0];
                    record.holder = Some(StoragePlace {
                        base: StorageBase::Result,
                        offset: 0,
                    });
                    record.retainer = record.holder.clone();
                    record.owner = None;
                    record.scope = None;
                    record.point = ReservationPoint::CallerResult;
                    StoragePlace {
                        base: StorageBase::Attached(id),
                        offset: 0,
                    }
                };
                result_slots[color].push(a);
                let before = addresses[&a].clone();
                addresses.insert(a, after.clone());
                placements.push(Placement {
                    address: a,
                    before,
                    after,
                    reason: PlacementReason::ResultDestination,
                });
            }
            // Choose a unique compatible structural destination. Alias fields remain
            // links when early inline placement cannot be established.
            for iteration in 0..=included.len() {
                let mut changed = false;
                for &a in &included {
                    if returned.contains(&a) || aliases.contains_key(&a) {
                        continue;
                    }
                    let Some(parents) = self.parents.get(&a) else {
                        continue;
                    };
                    let Some(&(mut parent, mut component)) = parents.first() else {
                        continue;
                    };
                    if parents.iter().any(|&(other, c)| {
                        c != component || addresses.get(&other) != addresses.get(&parent)
                    }) {
                        // A component may later be transported into another
                        // descriptor. Its original caller-provided result buffer
                        // still supplies a stable destination before construction.
                        // Select only the saved invocation ancestor, never a later
                        // holder from a different branch or lexical activation.
                        let birth = &self.births[&a];
                        let Some(&(root, field)) = parents.iter().find(|(p, _)| {
                            // An inner wrapper may have ended before this body's
                            // result is formed. Choose a represented ancestor;
                            // historical parents have no destination here.
                            included.contains(p)
                                && self.births.get(p).is_some_and(|b| {
                                    b.key.kind == AllocationKind::CallResult
                                        && birth.calls.starts_with(&b.calls)
                                        && birth.calls.get(b.calls.len()) == Some(&b.key.node)
                                })
                        }) else {
                            continue;
                        };
                        parent = root;
                        component = field;
                    }
                    if !included.contains(&parent) || a == parent {
                        continue;
                    }
                    let Some(parent_place) = addresses.get(&parent).cloned() else {
                        continue;
                    };
                    let parent_ty = self
                        .info
                        .identities()
                        .address(parent)
                        .ok_or(MemoryErrorKind::MissingEvidence(
                            "missing parent type".into(),
                        ))?
                        .ty;
                    let Some(field) = self
                        .layouts
                        .get(parent_ty)
                        .and_then(|l| l.fields.get(&component))
                    else {
                        continue;
                    };
                    let Some(offset) = field.inline_offset else {
                        continue;
                    };
                    if field.ty != self.births[&a].key.ty
                        || field.inline_layout != Some(self.layout(field.ty)?)
                    {
                        continue;
                    }
                    let birth = &self.births[&a];
                    if self.cyclic.contains(&birth.key.node) {
                        continue;
                    }
                    // Reject a destination that was occupied when the source was constructed.
                    let before = before_point(&self.body.proof.steps[birth.step]);
                    if self.body.proof.storage.parents(before).any(|(other, p)| {
                        p == (parent, component)
                            && other != a
                            && self.body.proof.storage.is_initialized(other, before)
                    }) {
                        continue;
                    }
                    let Some(parent_birth) = self.births.get(&parent) else {
                        continue;
                    };
                    // A previously constructed local can stay in its independent
                    // storage. Do not inline it into a later reservation if that
                    // would require an unproved hoist across a scope boundary.
                    if let StorageBase::Reservation(id) = parent_place.base {
                        let destination = &self.births[&reservations[id.0].witness];
                        if birth.local
                            && birth.step < destination.step
                            && birth.frames.last() != destination.frames.last()
                        {
                            let common = birth
                                .frames
                                .iter()
                                .zip(&destination.frames)
                                .take_while(|(a, b)| a == b)
                                .last()
                                .map(|(frame, _)| *frame);
                            if common.is_none_or(|frame| !self.can_hoist(frame.scope, destination))
                            {
                                continue;
                            }
                        }
                    }
                    // Bringing a containing reservation forward must stay in the same live
                    // activation or forward an explicit caller result destination.
                    if birth.frames.first() != parent_birth.frames.first() {
                        continue;
                    }
                    let mut after = parent_place;
                    after.offset = after
                        .offset
                        .checked_add(offset)
                        .ok_or(MemoryErrorKind::Overflow)?;
                    if matches!(after.base,StorageBase::Reservation(id) if reservations[id.0].witness==a)
                    {
                        continue;
                    }
                    let candidate_size = self.layout(self.births[&a].key.ty)?.size;
                    let conflict = included.iter().copied().any(|other| {
                        if other == a
                            || self.contains_address(a, other)
                            || self.contains_address(other, a)
                        {
                            return false;
                        }
                        let Some(place) = addresses.get(&other) else {
                            return false;
                        };
                        if place.base != after.base {
                            return false;
                        }
                        let size = self
                            .layouts
                            .get(self.births[&other].key.ty)
                            .unwrap()
                            .layout
                            .size;
                        let overlap = candidate_size > 0
                            && size > 0
                            && after.offset < place.offset.saturating_add(size)
                            && place.offset < after.offset.saturating_add(candidate_size);
                        overlap && self.co_live(a, other)
                    });
                    if conflict {
                        continue;
                    }
                    if addresses.get(&a) != Some(&after) {
                        let original = baseline[&a].clone();
                        addresses.insert(a, after.clone());
                        placements.retain(|p| p.address != a);
                        placements.push(Placement {
                            address: a,
                            before: original,
                            after,
                            reason: PlacementReason::InlineComponent { parent, component },
                        });
                        changed = true;
                    }
                }
                for (&alias, &canonical) in &aliases {
                    let place = addresses[&canonical].clone();
                    if addresses.get(&alias) != Some(&place) {
                        addresses.insert(alias, place);
                        changed = true;
                    }
                }
                if !changed {
                    break;
                }
                if iteration == included.len() {
                    return Err(MemoryErrorKind::IncompatiblePlacement(
                        "cyclic or conflicting structural destinations".into(),
                    ));
                }
            }
        }
        let all_addresses: BTreeSet<_> = self
            .body
            .proof
            .storage
            .resource_ids()
            .chain(self.births.keys().copied())
            .chain(self.hold_frames.keys().copied())
            .filter(|&address| {
                self.lifetime_points
                    .iter()
                    .any(|&point| self.live_at(address, point))
            })
            .chain(self.parents.keys().copied())
            .collect();
        for address in all_addresses {
            if !addresses.contains_key(&address) {
                if let Some(p) = self.source_place(address, &addresses, &mut BTreeSet::new())? {
                    addresses.insert(address, p);
                }
            }
        }
        self.plan_fallbacks(
            &sites,
            &mut reservations,
            &mut addresses,
            &baseline,
            &mut placements,
        )?;
        self.reuse_external_slots(
            &sites,
            &reservations,
            &mut addresses,
            &baseline,
            &mut placements,
        );
        // Re-evaluate each independent reservation's lifetime using every saved path.
        for r in &mut reservations {
            r.place = addresses[&r.witness].clone();
            r.direct = r.place != baseline[&r.witness];
            if r.owner.is_some() {
                continue;
            }
            if !matches!(r.place.base,StorageBase::Reservation(id) if id==r.id) {
                r.scope = None;
                r.point = ReservationPoint::CallerResult;
                continue;
            }
            let values = self.reservation_values(r.id, &addresses);
            let common = self.common_live_scopes(&values, &self.births[&r.witness].frames);
            let Some(scope) = common.last().copied() else {
                return Err(MemoryErrorKind::UnresolvedEscape(r.witness));
            };
            if common.len() < 2 {
                return Err(MemoryErrorKind::UnresolvedEscape(r.witness));
            }
            if r.scope != Some(scope) {
                if !self.optimize {
                    return Err(MemoryErrorKind::UnresolvedEscape(r.witness));
                }
                if sites[r.site.0].repeated {
                    return Err(MemoryErrorKind::RepeatedEscape(r.witness));
                }
                if !self.can_hoist(scope.scope, &self.births[&r.witness]) {
                    return Err(MemoryErrorKind::UnresolvedEscape(r.witness));
                }
                r.scope = Some(scope);
                r.point = ReservationPoint::ScopeEntry(scope.scope);
                sites[r.site.0].reservation = r.point.clone();
                placements.push(Placement {
                    address: r.witness,
                    before: baseline[&r.witness].clone(),
                    after: r.place.clone(),
                    reason: PlacementReason::EnclosingScope,
                });
            }
        }
        // If construction precedes aggregate assembly in the same activation,
        // reserve the aggregate immediately before that first construction. This
        // changes no lexical cursor boundary and does not initialize its fields.
        let mut first_steps: BTreeMap<SiteId, usize> = BTreeMap::new();
        for r in &reservations {
            let step = self.births[&r.witness].step;
            first_steps
                .entry(r.site)
                .and_modify(|old| *old = (*old).min(step))
                .or_insert(step);
        }
        for p in &placements {
            if let PlacementReason::InlineComponent { .. } = p.reason {
                if let StorageBase::Reservation(id) = p.after.base {
                    let child_site = reservations
                        .iter()
                        .find(|r| r.witness == p.address)
                        .map(|r| r.site)
                        .ok_or(MemoryErrorKind::MissingEvidence(
                            "missing construction site".into(),
                        ))?;
                    let r = &mut reservations[id.0];
                    let child = &self.births[&p.address];
                    let parent = &self.births[&r.witness];
                    if child.step < parent.step && child.local {
                        if sites[r.site.0].repeated {
                            return Err(MemoryErrorKind::RepeatedEscape(r.witness));
                        }
                        if child.frames.last() == parent.frames.last() {
                            let earlier = match r.point {
                                ReservationPoint::BeforeSite(old) => first_steps
                                    .get(&old)
                                    .is_some_and(|&step| step <= child.step),
                                _ => false,
                            };
                            if !earlier {
                                r.point = ReservationPoint::BeforeSite(child_site);
                                sites[r.site.0].reservation = r.point.clone();
                            }
                        } else {
                            let scope = r
                                .scope
                                .ok_or(MemoryErrorKind::UnresolvedEscape(r.witness))?;
                            if !self.can_hoist(scope.scope, parent) {
                                return Err(MemoryErrorKind::UnresolvedEscape(r.witness));
                            }
                            r.point = ReservationPoint::ScopeEntry(scope.scope);
                            sites[r.site.0].reservation = r.point.clone();
                        }
                    }
                }
            }
        }
        // Dependencies inherit the final lifetime/reservation point of their
        // containing reservation after its enclosing-scope placement is settled.
        for _ in 0..reservations.len() {
            let previous = reservations.clone();
            let mut changed = false;
            for r in &mut reservations {
                if let Some(owner) = r.owner {
                    let parent = &previous[owner.0];
                    if r.scope != parent.scope || r.point != parent.point {
                        r.scope = parent.scope;
                        r.point = parent.point.clone();
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        for site in &mut sites {
            for r in reservations.iter().filter(|r| r.site == site.id) {
                let placement = match r.place.base {
                    StorageBase::Projection(..) => SitePlacement::Component {
                        point: self.births[&r.witness].key.point.ok_or_else(|| {
                            MemoryErrorKind::MissingEvidence(
                                "component initialization has no source point".into(),
                            )
                        })?,
                    },
                    StorageBase::Result => SitePlacement::Result {
                        offset: r.place.offset,
                    },
                    StorageBase::StateFrame => SitePlacement::StateFrame {
                        offset: r.place.offset,
                    },
                    StorageBase::Attached(requirement) => SitePlacement::Attached { requirement },
                    StorageBase::Reservation(id) if id == r.id => SitePlacement::Datastack {
                        scope: r
                            .scope
                            .ok_or(MemoryErrorKind::UnresolvedEscape(r.witness))?
                            .scope,
                        point: r.point.clone(),
                    },
                    StorageBase::Reservation(id)
                        if reservations[id.0].site == site.id && r.place.offset == 0 =>
                    {
                        let root = &reservations[id.0];
                        SitePlacement::Datastack {
                            scope: root
                                .scope
                                .ok_or(MemoryErrorKind::UnresolvedEscape(root.witness))?
                                .scope,
                            point: root.point.clone(),
                        }
                    }
                    StorageBase::Reservation(id) => SitePlacement::Inline {
                        container: reservations[id.0].site,
                        offset: r.place.offset,
                    },
                    _ => {
                        return Err(MemoryErrorKind::IncompatiblePlacement(
                            "new value has no stable reservation template".into(),
                        ));
                    }
                };
                if !site.placements.contains(&placement) {
                    site.placements.push(placement);
                }
            }
            if site.key.body == self.body.effects.key
                && site.placements.len() > 1
                && site.key.kind != AllocationKind::CallResult
            {
                return Err(MemoryErrorKind::IncompatiblePlacement(
                    "one source site has incompatible physical destinations".into(),
                ));
            }
        }
        let mut scopes: BTreeMap<ScopeInstance, ScopeRange> = BTreeMap::new();
        let mut steps = vec![];
        let mut storage = PhysicalLifetimes::default();
        let physical_ids = self
            .body
            .proof
            .storage
            .resource_ids()
            .chain(self.births.keys().copied())
            .chain(self.hold_frames.keys().copied())
            .collect::<BTreeSet<_>>();
        let mut physical_points = HashMap::new();
        let mut record = |point: StoragePointId| {
            if let Some(&saved) = physical_points.get(&point) {
                return saved;
            }
            let scopes = frames(&self.body.proof.storage, point);
            let saved = storage.record_iter(
                &scopes,
                physical_ids
                    .iter()
                    .copied()
                    .filter(|&address| self.live_at(address, point)),
                self.body.proof.storage.parents(point),
            );
            physical_points.insert(point, saved);
            saved
        };
        let reservation_members = reservations
            .iter()
            .map(|r| (r.id, self.reservation_values(r.id, &addresses)))
            .collect::<BTreeMap<_, _>>();
        let mut entry = vec![];
        if let Some(frame) = self.body.proof.steps.first().and_then(|s| {
            frames(&self.body.proof.storage, before_point(s))
                .into_iter()
                .find(|f| f.scope == self.body.effects.parameter_scope)
        }) {
            scopes.insert(
                frame,
                ScopeRange {
                    instance: frame,
                    start_mark: frame.scope,
                    top: CursorBoundary::CurrentTop,
                    exits: vec![],
                },
            );
            entry.push(MemoryEvent::Enter(frame));
            for r in &reservations {
                if r.owner.is_none()
                    && matches!(r.point,ReservationPoint::ScopeEntry(scope) if scope==frame.scope)
                {
                    entry.push(MemoryEvent::Reserve(r.id));
                }
            }
        }
        for (i, step) in self.body.proof.steps.iter().enumerate() {
            if !self.body.proof.storage.is_runtime_observation(step.before)
                && step.actions.is_empty()
                && step.endings.is_empty()
            {
                continue;
            }
            if !self.own[i] {
                continue;
            }
            let before_point = before_point(step);
            let before_frames = frames(&self.body.proof.storage, before_point);
            let before_pins = self
                .body
                .proof
                .storage
                .pins(before_point)
                .collect::<BTreeSet<_>>();
            for end in after_points(step) {
                let after_frames = frames(&self.body.proof.storage, end);
                let after_pins = self.body.proof.storage.pins(end).collect::<BTreeSet<_>>();
                let mut events = vec![];
                for frame in &after_frames {
                    if !before_frames.contains(frame) {
                        scopes.entry(*frame).or_insert(ScopeRange {
                            instance: *frame,
                            start_mark: frame.scope,
                            top: CursorBoundary::CurrentTop,
                            exits: vec![],
                        });
                        events.push(MemoryEvent::Enter(*frame));
                    }
                }
                for r in &reservations {
                    if r.owner.is_some()
                        || !matches!(r.place.base,StorageBase::Reservation(id) if id==r.id)
                    {
                        continue;
                    }
                    let birth = &self.births[&r.witness];
                    match r.point {
                        ReservationPoint::AtConstruction
                            if birth.step == i
                                || reservations.iter().any(|alternative| {
                                    self.births[&alternative.witness].step == i
                                        && self.same_invocation(alternative.witness, r.witness)
                                }) =>
                        {
                            events.push(MemoryEvent::Reserve(r.id))
                        }
                        ReservationPoint::BeforeSite(site)
                            if reservations.iter().any(|source| {
                                source.site == site && self.births[&source.witness].step == i
                            }) =>
                        {
                            events.push(MemoryEvent::Reserve(r.id))
                        }
                        ReservationPoint::ScopeEntry(scope)
                            if after_frames
                                .iter()
                                .any(|f| f.scope == scope && !before_frames.contains(f)) =>
                        {
                            events.push(MemoryEvent::Reserve(r.id))
                        }
                        _ => {}
                    }
                }
                for &address in after_pins.difference(&before_pins) {
                    events.push(MemoryEvent::Pin(address));
                }
                for action in 0..step.actions.len() {
                    events.push(MemoryEvent::OwnershipAction { step: i, action });
                }
                for &address in before_pins.difference(&after_pins) {
                    events.push(MemoryEvent::Unpin(address));
                }
                for (child, (parent, component)) in self.body.proof.storage.parents(end) {
                    if !self
                        .body
                        .proof
                        .storage
                        .parents(before_point)
                        .any(|pair| pair == (child, (parent, component)))
                    {
                        if let Some(place) = addresses.get(&child) {
                            events.push(MemoryEvent::BindComponent {
                                parent,
                                component,
                                target: place.clone(),
                            });
                        }
                    }
                }
                for r in &reservations {
                    if r.owner.is_some()
                        || !matches!(r.place.base,StorageBase::Reservation(id) if id==r.id)
                    {
                        continue;
                    }
                    let created = self.births[&r.witness].step == i;
                    if (self.any_live_at(before_point, &reservation_members[&r.id]) || created)
                        && !self.any_live_at(end, &reservation_members[&r.id])
                    {
                        events.push(MemoryEvent::Release(r.id));
                    }
                }
                let resets =
                    self.reset_events_at(before_point, end, &reservations, &reservation_members)?;
                for event in &resets {
                    if let MemoryEvent::Reset { scope, .. } = event {
                        scopes
                            .entry(*scope)
                            .or_insert(ScopeRange {
                                instance: *scope,
                                start_mark: scope.scope,
                                top: CursorBoundary::CurrentTop,
                                exits: vec![],
                            })
                            .exits
                            .push(i);
                    }
                }
                events.extend(resets);
                steps.push(StepPlan {
                    proof_step: i,
                    events,
                    before: record(before_point),
                    after: record(end),
                });
            }
        }
        // A symbolic result/frame is external to this activation's cursor range.
        let mut result_bindings = BTreeMap::new();
        for a in returned {
            let place = addresses
                .get(&a)
                .cloned()
                .or(self.source_place(a, &addresses, &mut BTreeSet::new())?)
                .ok_or(MemoryErrorKind::MissingEvidence(
                    "missing returned storage".into(),
                ))?;
            if reservation_base(&place, &addresses, &mut BTreeSet::new()).is_some() {
                return Err(MemoryErrorKind::UnresolvedEscape(a));
            }
            result_bindings.insert(a, place);
        }
        let mut suspension_live = vec![];
        for suspension in &self.body.proof.storage.suspensions {
            let mut places = BTreeSet::new();
            for &a in physical_ids
                .iter()
                .filter(|&&a| self.live_at(a, suspension.point))
            {
                if let Some(place) = addresses.get(&a) {
                    places.insert(place.clone());
                }
            }
            suspension_live.push(places);
        }
        let mut cancellations = vec![];
        for (suspension, proof) in self.body.proof.suspensions.iter().enumerate() {
            let before = self.body.proof.storage.suspensions[suspension].point;
            for (outcome, &end) in proof.endings.iter().enumerate() {
                let actions = &proof.destruction;
                let mut events: Vec<_> = (0..actions.len())
                    .map(|action| MemoryEvent::CancellationAction {
                        suspension,
                        outcome,
                        action,
                    })
                    .collect();
                for r in &reservations {
                    if r.owner.is_some()
                        || !matches!(r.place.base,StorageBase::Reservation(id) if id==r.id)
                    {
                        continue;
                    }
                    if self.any_live_at(before, &reservation_members[&r.id])
                        && !self.any_live_at(end, &reservation_members[&r.id])
                    {
                        events.push(MemoryEvent::Release(r.id));
                    }
                }
                events.extend(self.reset_events_at(
                    before,
                    end,
                    &reservations,
                    &reservation_members,
                )?);
                cancellations.push(CancellationPlan {
                    suspension,
                    outcome,
                    events,
                });
            }
        }
        let regions = self.plan_regions(
            &sites,
            &mut reservations,
            &addresses,
            &mut entry,
            &mut steps,
            &mut cancellations,
        )?;
        let mut finalization_contexts = BTreeMap::new();
        for step in &self.body.proof.steps {
            if !step.calls.is_empty() || step.source.body != self.body.effects.key {
                continue;
            }
            let node = step
                .instruction
                .map(|index| self.body.effects.graph.blocks[step.block.0].instructions[index].node)
                .or_else(|| self.body.effects.origins.get(&step.block).copied())
                .unwrap_or(self.body.effects.key.declaration);
            let block = frames(&self.body.proof.storage, before_point(step))
                .iter()
                .rev()
                .find_map(|frame| self.policies.blocks.get(&frame.scope))
                .copied()
                .or_else(|| self.policies.block_at(self.program, node));
            let global = self
                .program
                .scope_of(node)
                .and_then(|scope| self.policies.global(self.program, scope))
                .and_then(|config| config.region_size);
            let capacity = AllocationContext { block, global };
            let point = (step.block, step.instruction);
            if finalization_contexts
                .get(&point)
                .is_some_and(|old| old != &capacity)
            {
                return Err(MemoryErrorKind::IncompatiblePlacement(
                    "path-dependent finalization allocation context".into(),
                ));
            }
            finalization_contexts.insert(point, capacity);
        }
        let mut deferred_invocations = vec![];
        for step in &self.body.proof.steps {
            let Some(ProofOperation::Call {
                node,
                instruction: instruction @ FlowInstruction::Invoke { callee, .. },
                ..
            }) = step.operation.as_ref()
            else {
                continue;
            };
            if !self
                .info
                .effects()
                .get(callee)
                .is_some_and(|code| code.is_async)
            {
                continue;
            }
            let call = step
                .invocation
                .as_ref()
                .ok_or_else(|| {
                    MemoryErrorKind::MissingEvidence("missing saved invocation resource".into())
                })?
                .as_ref()
                .map_err(|why| MemoryErrorKind::MissingEvidence(why.clone()))?;
            if call.opened_descriptors.is_empty() {
                return Err(MemoryErrorKind::MissingEvidence(
                    "async invocation has no opened descriptor".into(),
                ));
            }
            for &(under, descriptor) in &call.opened_descriptors {
                for output in &call.outputs {
                    if output
                        .condition
                        .and(&self.body.proof.resources.guards, under)
                        .map_err(|e| {
                            MemoryErrorKind::MissingEvidence(format!(
                                "invalid deferred output condition: {e:?}"
                            ))
                        })?
                        .is_none()
                    {
                        continue;
                    }
                    let context = step.source.body.clone();
                    let record = DeferredInvocation {
                        node: *node,
                        context: context.clone(),
                        calls: step.calls.clone(),
                        point: self.source_point(&context, *node, instruction)?,
                        descriptor,
                        output: output.value,
                        fresh: !self.live_at(output.value, before_point(step)),
                    };
                    if !deferred_invocations.contains(&record) {
                        deferred_invocations.push(record);
                    }
                }
            }
        }
        let mut calls = vec![];
        for step in &self.body.proof.steps {
            if !step.calls.is_empty() || step.source.body != self.body.effects.key {
                continue;
            }
            let Some(ProofOperation::Call {
                node,
                instruction: instruction @ FlowInstruction::Invoke { callee, .. },
                ..
            }) = step.operation.as_ref()
            else {
                continue;
            };
            let point = self.source_point(&self.body.effects.key, *node, instruction)?;
            let call = step
                .invocation
                .as_ref()
                .ok_or_else(|| {
                    MemoryErrorKind::MissingEvidence("missing saved invocation resource".into())
                })?
                .as_ref()
                .map_err(|why| MemoryErrorKind::MissingEvidence(why.clone()))?;
            let inputs = call
                .inputs
                .iter()
                .map(|values| values.iter().map(|v| v.value).collect::<BTreeSet<_>>())
                .collect::<Vec<_>>();
            let outputs = if call.outputs.is_empty() {
                vec![None]
            } else {
                call.outputs.iter().map(|v| Some(v.value)).collect()
            };
            for output in outputs {
                let destination = reservations
                    .iter()
                    .find(|r| {
                        r.kind == ReservationKind::Value
                            && r.calls.is_empty()
                            && sites[r.site.0].key.body == self.body.effects.key
                            && sites[r.site.0].key.kind == AllocationKind::CallResult
                            && sites[r.site.0].key.point == Some(point)
                    })
                    .map(|r| r.place.clone());
                let record = CallStorage {
                    node: *node,
                    point,
                    callee: callee.clone(),
                    output,
                    inputs: inputs.clone(),
                    destination,
                    scopes: frames(&self.body.proof.storage, before_point(step)),
                };
                if !calls.contains(&record) {
                    calls.push(record);
                }
            }
        }
        let mut repeat_reuse: Vec<_> = self
            .reuse_proofs
            .borrow()
            .values()
            .filter_map(Clone::clone)
            .collect();
        repeat_reuse.sort_by_key(|proof| {
            (
                proof.site.body.declaration,
                proof.site.body.arguments.clone(),
                proof.site.point,
                proof.site.slot,
            )
        });
        Ok(BodyMemoryPlan {
            repeat_reuse,
            key: self.body.effects.key.clone(),
            sites,
            reservations,
            addresses,
            scopes: scopes.into_values().collect(),
            frame,
            entry,
            steps,
            placements,
            returned: result_bindings,
            suspension_live,
            suspension_points: self
                .body
                .proof
                .storage
                .suspensions
                .iter()
                .map(|proof| record(proof.point))
                .collect(),
            cancellations,
            regions,
            sequence_insertions,
            owned_bindings: vec![],
            reservation_dependencies: BTreeMap::new(),
            allocation_contexts: self.region_policies.clone(),
            finalization_contexts,
            deferred_results: vec![],
            storage: {
                for &point in &self.lifetime_points {
                    record(point);
                }
                drop(record);
                storage
            },
            deferred_invocations,
            calls,
            supplied_bindings: BTreeMap::new(),
            origins: self.creation_origins.clone(),
        })
    }
}
fn successors(t: &crate::ownership::Terminator) -> Vec<crate::ownership::BlockId> {
    use crate::ownership::Terminator as T;
    match t {
        T::Jump(e) => vec![e.target],
        T::Branch { yes, no, .. }
        | T::TestBoolean { yes, no, .. }
        | T::TestEqual { yes, no, .. }
        | T::TestAlternative { yes, no, .. } => vec![yes.target, no.target],
        T::Choice(es) => es.iter().map(|e| e.target).collect(),
        _ => vec![],
    }
}

fn instruction_slot(step: Option<&ProofOperation>) -> Option<crate::ownership::SlotId> {
    step.and_then(ProofOperation::construction_slot)
}
fn enclosing_body(program: &Program, mut node: NodeId) -> Option<NodeId> {
    if program
        .node(node)
        .is_some_and(|n| n.as_any().is::<crate::ast::ClosureExpression>())
    {
        node = program.parent(node)?;
    }
    loop {
        if program.node(node).is_some_and(|n| {
            let a = n.as_any();
            a.is::<crate::ast::FunctionDefinition>()
                || a.is::<crate::ast::MethodDefinition>()
                || a.is::<crate::ast::ConstructorDefinition>()
                || a.is::<crate::ast::EnumVariant>()
                || a.is::<crate::ast::ClosureExpression>()
        }) {
            return Some(node);
        }
        node = program.parent(node)?;
    }
}

fn reservation_base(
    place: &StoragePlace,
    addresses: &BTreeMap<AddressId, StoragePlace>,
    seen: &mut BTreeSet<AddressId>,
) -> Option<ReservationId> {
    match place.base {
        StorageBase::Reservation(id) => Some(id),
        StorageBase::Component(ref parent, ..) => reservation_base(parent, addresses, seen),
        StorageBase::Projection(parent, _) => {
            if !seen.insert(parent) {
                return None;
            }
            reservation_base(addresses.get(&parent)?, addresses, seen)
        }
        _ => None,
    }
}

impl Pass<'_> {
    fn reset_events_at(
        &self,
        before: StoragePointId,
        after: StoragePointId,
        reservations: &[Reservation],
        members: &BTreeMap<ReservationId, Vec<AddressId>>,
    ) -> Result<Vec<MemoryEvent>, MemoryErrorKind> {
        let before_frames = frames(&self.body.proof.storage, before);
        let after_frames = frames(&self.body.proof.storage, after);
        let mut events = vec![];
        for frame in before_frames
            .iter()
            .rev()
            .filter(|frame| !after_frames.contains(frame))
        {
            let dead = reservations
                .iter()
                .filter(|r| {
                    r.scope == Some(*frame) && r.place.base == StorageBase::Reservation(r.id)
                })
                .map(|r| r.id)
                .collect::<Vec<_>>();
            for &id in &dead {
                if self.any_live_at(after, &members[&id]) {
                    return Err(MemoryErrorKind::UnresolvedEscape(
                        reservations[id.0].witness,
                    ));
                }
            }
            events.push(MemoryEvent::Reset {
                scope: *frame,
                dead,
            });
        }
        Ok(events)
    }
}

fn canonical_address(
    mut address: AddressId,
    aliases: &BTreeMap<AddressId, AddressId>,
) -> AddressId {
    while let Some(&next) = aliases.get(&address) {
        address = next;
    }
    address
}
fn common_parent(
    address: AddressId,
    parents: &BTreeMap<AddressId, BTreeSet<(AddressId, Component)>>,
    aliases: &BTreeMap<AddressId, AddressId>,
) -> Option<(AddressId, Component)> {
    let parents = parents.get(&address)?;
    let mut result = None;
    for &(parent, component) in parents {
        let current = (canonical_address(parent, aliases), component);
        if result.is_some_and(|previous| previous != current) {
            return None;
        }
        result = Some(current);
    }
    result
}

#[cfg(test)]
mod lifetime_query_tests;
