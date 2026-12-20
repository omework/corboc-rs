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
        BodyOwnership, FlowInstruction, FlowState, Initialization, OwnershipTree, TraceStep,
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
        deferred::reserve_results(program, &layouts, &mut bodies)
            .map_err(|e| vec![error(None, program.root_node(), e)])?;
        deferred::route_outputs(&mut bodies)
            .map_err(|e| vec![error(None, program.root_node(), e)])?;
        owned::instantiate(program, &policies, layouts.abi.pointer_size, &mut bodies)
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
            for state in &plan.suspension_states {
                let mut places = BTreeSet::new();
                for address in &state.live {
                    if let Some(place) = plan.addresses.get(address) {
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
            ownership,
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
#[derive(Clone)]
struct Snapshot {
    live: BTreeSet<AddressId>,
    frames: Vec<ScopeInstance>,
    parents: BTreeMap<AddressId, (AddressId, Component)>,
    initialized: BTreeSet<AddressId>,
    pins: BTreeSet<AddressId>,
}
struct Pass<'a> {
    program: &'a Program,
    info: &'a OwnershipInfo,
    layouts: &'a LayoutTable,
    policies: &'a AllocationPolicies,
    body: &'a BodyOwnership,
    optimize: bool,
    births: BTreeMap<AddressId, Birth>,
    snapshots: Vec<Snapshot>,
    input: BTreeMap<AddressId, StoragePlace>,
    parents: BTreeMap<AddressId, BTreeSet<(AddressId, Component)>>,
    own: Vec<bool>,
    cyclic: HashSet<NodeId>,
    call_holds: Vec<(ScopeInstance, BTreeSet<AddressId>)>,
    region_policies: BTreeMap<AddressId, CapacitySetting>,
    proof_aliases: BTreeMap<AddressId, AddressId>,
    creation_origins: BTreeMap<AddressId, StorageOrigin>,
    reuse_proofs: std::cell::RefCell<HashMap<SiteKey, Option<RepeatReuseProof>>>,
}
fn frames(state: &FlowState) -> Vec<ScopeInstance> {
    state
        .path
        .scopes()
        .iter()
        .map(|f| ScopeInstance {
            scope: f.scope(),
            activation: f.activation(),
        })
        .collect()
}
fn trees<'a>(state: &'a FlowState) -> Vec<&'a OwnershipTree> {
    let mut seen = BTreeSet::new();
    let mut result = vec![];
    for frame in state.path.scopes().iter().rev() {
        for (&address, stack) in frame.ownership().owners() {
            if seen.insert(address) {
                if let Some(owner) = stack.active() {
                    result.push(owner.tree());
                }
            }
        }
    }
    result
}
fn snapshot(state: &FlowState) -> Snapshot {
    fn visit(tree: &OwnershipTree, parent: Option<(AddressId, Component)>, s: &mut Snapshot) {
        if tree.initialization() == Initialization::Ended {
            return;
        }
        if let Some(p) = parent {
            s.parents.insert(tree.address(), p);
        }
        s.live.insert(tree.address());
        if tree.initialization() == Initialization::Initialized {
            s.initialized.insert(tree.address());
        }
        for (&c, t) in tree.children() {
            if let Component::Alternative(tag, _) = c {
                if tree.alternatives().is_some_and(|tags| !tags.contains(&tag)) {
                    continue;
                }
            }
            visit(t, Some((tree.address(), c)), s);
        }
    }
    let mut s = Snapshot {
        live: BTreeSet::new(),
        frames: frames(state),
        parents: BTreeMap::new(),
        initialized: BTreeSet::new(),
        pins: BTreeSet::new(),
    };
    for tree in trees(state) {
        visit(tree, None, &mut s);
    }
    let mut opened = BTreeMap::new();
    for step in &state.trace.steps {
        match step {
            TraceStep::Instruction(i) => {
                if let FlowInstruction::OpenCapture { source, .. } = &i.instruction {
                    opened.insert(i.node, source.slot);
                }
            }
            TraceStep::Call { node, .. } => {
                opened.remove(node);
            }
            _ => {}
        }
    }
    for slot in opened.into_values() {
        if let Some(view) = state
            .bindings
            .get(&slot)
            .and_then(|label| state.path.lookup(*label))
        {
            s.pins.insert(view.address);
            s.live.insert(view.address);
        }
    }
    s
}
fn value_address(state: &FlowState, slot: crate::ownership::SlotId) -> Option<AddressId> {
    let label = *state.bindings.get(&slot)?;
    Some(
        state
            .path
            .lookup(label)?
            .owners?
            .stack
            .active()?
            .tree()
            .address(),
    )
}
fn constructed_path(
    state: &FlowState,
    slot: crate::ownership::SlotId,
    address: AddressId,
) -> Option<Vec<Component>> {
    fn find(tree: &OwnershipTree, address: AddressId, path: &mut Vec<Component>) -> bool {
        if tree.address() == address {
            return true;
        }
        for (component, child) in tree.children() {
            path.push(*component);
            if find(child, address, path) {
                return true;
            }
            path.pop();
        }
        false
    }
    let label = *state.bindings.get(&slot)?;
    let owner = state.path.lookup(label)?.owners?.stack.active()?;
    let mut path = vec![];
    find(owner.tree(), address, &mut path).then_some(path)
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
        info: &'a OwnershipInfo,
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
            snapshots: vec![],
            input: BTreeMap::new(),
            parents: BTreeMap::new(),
            own: vec![],
            cyclic: HashSet::new(),
            call_holds: vec![],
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
    fn physical_snapshot(&self, state: &FlowState) -> Snapshot {
        let mut s = snapshot(state);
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
        self.snapshots.iter().any(|s| {
            if same_call {
                s.initialized.contains(&a) && s.initialized.contains(&b)
            } else {
                s.live.contains(&a) && s.live.contains(&b)
            }
        })
    }
    fn add_snapshot(&mut self, state: &FlowState) {
        let s = snapshot(state);
        for (&a, &p) in &s.parents {
            self.parents.entry(a).or_default().insert(p);
        }
        self.snapshots.push(s);
    }
    fn collect(&mut self) -> Result<(), MemoryErrorKind> {
        let root = self.body.proof.steps.first().and_then(|s| {
            frames(&s.before)
                .into_iter()
                .find(|f| f.scope == self.body.effects.parameter_scope)
        });
        for (i, step) in self.body.proof.steps.iter().enumerate() {
            let fs = frames(&step.before);
            let last = fs
                .iter()
                .rev()
                .find(|f| f.scope == self.body.effects.parameter_scope);
            let own = step
                .context
                .as_ref()
                .is_none_or(|k| k == &self.body.effects.key)
                && last == root.as_ref();
            self.own.push(own);
            for (node, action) in &step.actions {
                if let Some(kind) = creation(action.kind) {
                    let context = step
                        .context
                        .clone()
                        .unwrap_or_else(|| self.body.effects.key.clone());
                    // Replay ordinals identify witnesses, not static CFG sites.
                    let point = if let Some(birth) = self.births.get(&action.region) {
                        birth.key.point
                    } else {
                        match step.after.trace.steps.last() {
                            Some(TraceStep::Unwind { .. }) => None,
                            Some(TraceStep::Instruction(loc)) => {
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
                            .unwrap_or(*node),
                    };
                    // A primitive can create an internal temporary without an AST
                    // declaration (e.g. scalar constant materialization). Its
                    // synthetic owner origin is not its construction location.
                    // Keep the origin, but use the saved instruction's source node
                    // when the origin lies outside this callable.
                    let source =
                        if enclosing_body(self.program, source) == Some(context.declaration) {
                            source
                        } else if let Some(TraceStep::Unwind { block, .. }) =
                            step.after.trace.steps.last()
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
                            *node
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
                            .or_else(|| self.policies.block_at(self.program, *node))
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
                        slot: instruction_slot(step.after.trace.steps.last()),
                        path: instruction_slot(step.after.trace.steps.last())
                            .and_then(|slot| constructed_path(&step.after, slot, action.region))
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
                        local: own
                            && enclosing_body(self.program, source)
                                == Some(self.body.effects.key.declaration),
                        call_frame: None,
                        calls: step.calls.clone(),
                    });
                }
            }
            self.add_snapshot(&step.before);
            self.add_snapshot(&step.after);
        }
        for exit in &self.body.proof.exits {
            self.add_snapshot(&exit.state);
        }
        for suspension in &self.body.proof.suspensions {
            self.add_snapshot(&suspension.state);
            for (state, _) in &suspension.destruction {
                self.add_snapshot(state);
            }
        }
        let mut call_results = vec![];
        // A new owned return uses caller-provided storage. Returning an acquisition
        // of an already live input never creates a new reservation.
        for (i, step) in self.body.proof.steps.iter().enumerate() {
            if let Some(TraceStep::Call {
                node,
                instruction: call @ FlowInstruction::Invoke { output, callee, .. },
                ..
            }) = step.after.trace.steps.last()
            {
                if let Some(code) = self.info.effects().get(callee) {
                    let frame = ScopeInstance {
                        scope: code.parameter_scope,
                        activation: step.before.path.next_activation_id(),
                    };
                    let pins = snapshot(&step.before).pins;
                    if !pins.is_empty() {
                        self.call_holds.push((frame, pins));
                    }
                }
                if let Some(address) = value_address(&step.after, *output) {
                    if !self.physical_snapshot(&step.before).live.contains(&address) {
                        let context = step
                            .context
                            .clone()
                            .unwrap_or_else(|| self.body.effects.key.clone());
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
                            birth.frames = frames(&step.before);
                            birth.local = self.own[i];
                            birth.calls = step.calls.clone();
                            birth.call_frame =
                                self.info.effects().get(callee).map(|c| ScopeInstance {
                                    scope: c.parameter_scope,
                                    activation: step.before.path.next_activation_id(),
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
        for snapshot in &mut self.snapshots {
            for (frame, held) in &self.call_holds {
                if snapshot.frames.contains(frame) {
                    snapshot.live.extend(held);
                    snapshot.pins.extend(held);
                }
            }
            for (&address, birth) in &self.births {
                if birth
                    .call_frame
                    .is_some_and(|frame| snapshot.frames.contains(&frame))
                {
                    snapshot.live.insert(address);
                }
            }
        }
        if let Some(first) = self.body.proof.steps.first() {
            for (index, &address) in first.before.inputs.iter().enumerate() {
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
            .exits
            .iter()
            .filter_map(|e| e.value.and_then(|s| value_address(&e.state, s)))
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
        for suspension in &self.body.proof.suspensions {
            for frame in suspension.state.path.scopes().iter().rev() {
                for stack in frame.ownership().owners().values() {
                    if let Some(owner) = stack.active() {
                        let address = owner.tree().address();
                        if !self.births.contains_key(&address) {
                            continue;
                        }
                        let origin = self.info.identities().label_origin(owner.label());
                        let node = match origin {
                            Some(LabelOrigin::Binding(s)) => {
                                self.program.symbols().symbol(s).map(|s| s.declaration)
                            }
                            Some(LabelOrigin::Temporary(n)) => {
                                Some(self.births.get(&address).map(|b| b.key.node).unwrap_or(n))
                            }
                            _ => None,
                        };
                        if let Some(node) = node {
                            locals
                                .insert(node, self.info.identities().address(address).unwrap().ty);
                        }
                    }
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
        for proof in &self.body.proof.suspensions {
            for frame in proof.state.path.scopes().iter().rev() {
                for stack in frame.ownership().owners().values() {
                    if let Some(owner) = stack.active() {
                        if owner.tree().address() == address {
                            match self.info.identities().label_origin(owner.label()) {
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
                let explicit_phase = self.body.proof.steps.iter().any(|s| {
                    s.actions
                        .iter()
                        .any(|(_, op)| op.region == a && op.kind == ActionKind::BeginInitialization)
                });
                let payload = self.snapshots.iter().any(|s| {
                    s.initialized.contains(&a)
                        || s.initialized
                            .iter()
                            .any(|child| s.parents.get(child).is_some_and(|(p, _)| *p == a))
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
                    .suspensions
                    .iter()
                    .any(|s| self.physical_snapshot(&s.state).live.contains(&a))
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
                    let before = self.physical_snapshot(&self.body.proof.steps[birth.step].before);
                    if before.parents.iter().any(|(&other, &p)| {
                        p == (parent, component)
                            && other != a
                            && before.initialized.contains(&other)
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
            .snapshots
            .iter()
            .flat_map(|s| s.live.iter().copied())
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
            let mut common = self.births[&r.witness].frames.clone();
            for s in &self.snapshots {
                let live = s.live.iter().any(|a| {
                    addresses.get(a).is_some_and(|p| {
                        reservation_base(p, &addresses, &mut BTreeSet::new()) == Some(r.id)
                    })
                });
                if live {
                    let prefix = common
                        .iter()
                        .zip(&s.frames)
                        .take_while(|(a, b)| a == b)
                        .count();
                    common.truncate(prefix);
                }
            }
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
        let mut entry = vec![];
        if let Some(frame) = self.body.proof.steps.first().and_then(|s| {
            frames(&s.before)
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
            if !self.own[i] {
                continue;
            }
            let before = self.physical_snapshot(&step.before);
            let after = self.physical_snapshot(&step.after);
            let mut events = vec![];
            for frame in &after.frames {
                if !before.frames.contains(frame) {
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
                        if after
                            .frames
                            .iter()
                            .any(|f| f.scope == scope && !before.frames.contains(f)) =>
                    {
                        events.push(MemoryEvent::Reserve(r.id))
                    }
                    _ => {}
                }
            }
            for &address in after.pins.difference(&before.pins) {
                events.push(MemoryEvent::Pin(address));
            }
            for action in 0..step.actions.len() {
                events.push(MemoryEvent::OwnershipAction { step: i, action });
            }
            for &address in before.pins.difference(&after.pins) {
                events.push(MemoryEvent::Unpin(address));
            }
            for (&child, &(parent, component)) in &after.parents {
                if before.parents.get(&child) != Some(&(parent, component)) {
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
                let held = |s: &Snapshot| {
                    s.live.iter().any(|a| {
                        addresses.get(a).is_some_and(|p| {
                            reservation_base(p, &addresses, &mut BTreeSet::new()) == Some(r.id)
                        })
                    })
                };
                let created = self.births[&r.witness].step == i;
                if (held(&before) || created) && !held(&after) {
                    events.push(MemoryEvent::Release(r.id));
                }
            }
            let resets = reset_events(&before, &after, &reservations, &addresses)?;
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
                before: StorageState {
                    parents: before.parents.clone(),
                    live: before.live.clone(),
                    scopes: before.frames.clone(),
                },
                after: StorageState {
                    parents: after.parents.clone(),
                    live: after.live.clone(),
                    scopes: after.frames.clone(),
                },
            });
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
        for suspension in &self.body.proof.suspensions {
            let live = self.physical_snapshot(&suspension.state).live;
            let mut places = BTreeSet::new();
            for a in live {
                if let Some(place) = addresses.get(&a) {
                    places.insert(place.clone());
                }
            }
            suspension_live.push(places);
        }
        let mut cancellations = vec![];
        for (suspension, proof) in self.body.proof.suspensions.iter().enumerate() {
            let before = self.physical_snapshot(&proof.state);
            for (outcome, (state, actions)) in proof.destruction.iter().enumerate() {
                let after = self.physical_snapshot(state);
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
                    let held = |s: &Snapshot| {
                        s.live.iter().any(|a| {
                            addresses.get(a).is_some_and(|p| {
                                reservation_base(p, &addresses, &mut BTreeSet::new()) == Some(r.id)
                            })
                        })
                    };
                    if held(&before) && !held(&after) {
                        events.push(MemoryEvent::Release(r.id));
                    }
                }
                events.extend(reset_events(&before, &after, &reservations, &addresses)?);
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
            if !step.calls.is_empty()
                || step
                    .context
                    .as_ref()
                    .is_some_and(|key| key != &self.body.effects.key)
            {
                continue;
            }
            let node = step
                .instruction
                .map(|index| self.body.effects.graph.blocks[step.block.0].instructions[index].node)
                .or_else(|| self.body.effects.origins.get(&step.block).copied())
                .unwrap_or(self.body.effects.key.declaration);
            let block = step
                .before
                .path
                .scopes()
                .iter()
                .rev()
                .find_map(|frame| self.policies.blocks.get(&frame.scope()))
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
            let Some(TraceStep::Call {
                node,
                instruction: instruction @ FlowInstruction::Invoke { callee, output, .. },
                ..
            }) = step.after.trace.steps.last()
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
            let source = step
                .before
                .trace
                .steps
                .iter()
                .rev()
                .find_map(|trace| {
                    let TraceStep::Instruction(loc) = trace else {
                        return None;
                    };
                    if loc.node != *node {
                        return None;
                    }
                    let FlowInstruction::OpenCapture { source, .. } = &loc.instruction else {
                        return None;
                    };
                    Some(source)
                })
                .ok_or_else(|| {
                    MemoryErrorKind::MissingEvidence(
                        "async invocation has no saved opened descriptor".into(),
                    )
                })?;
            let descriptor = step
                .before
                .bindings
                .get(&source.slot)
                .and_then(|label| step.before.path.lookup(*label))
                .map(|view| view.address)
                .ok_or_else(|| {
                    MemoryErrorKind::MissingEvidence(
                        "opened descriptor has no saved storage identity".into(),
                    )
                })?;
            let Some(output) = value_address(&step.after, *output) else {
                continue;
            };
            let context = step
                .context
                .clone()
                .unwrap_or_else(|| self.body.effects.key.clone());
            let point = self.source_point(&context, *node, instruction)?;
            let record = DeferredInvocation {
                node: *node,
                context,
                calls: step.calls.clone(),
                point,
                descriptor,
                output,
                fresh: !self.physical_snapshot(&step.before).live.contains(&output),
            };
            if !deferred_invocations.contains(&record) {
                deferred_invocations.push(record);
            }
        }
        let mut calls = vec![];
        for step in &self.body.proof.steps {
            if !step.calls.is_empty()
                || step
                    .context
                    .as_ref()
                    .is_some_and(|key| key != &self.body.effects.key)
            {
                continue;
            }
            let Some(TraceStep::Call {
                node,
                instruction:
                    instruction @ FlowInstruction::Invoke {
                        callee,
                        output,
                        arguments,
                        descriptor,
                        ..
                    },
                ..
            }) = step.after.trace.steps.last()
            else {
                continue;
            };
            let point = self.source_point(&self.body.effects.key, *node, instruction)?;
            let mut inputs = arguments
                .iter()
                .map(|p| {
                    let region = step.before.region(p).ok()?;
                    let owner = step
                        .before
                        .path
                        .lookup(region.label)?
                        .owners?
                        .stack
                        .entries()
                        .iter()
                        .find(|o| o.label() == region.label)?;
                    owner.tree().at(&region.path).map(|t| t.address())
                })
                .collect::<Vec<_>>();
            if let Some(p) = descriptor {
                let address = step.before.region(p).ok().and_then(|region| {
                    step.before
                        .path
                        .lookup(region.label)?
                        .owners?
                        .stack
                        .entries()
                        .iter()
                        .find(|o| o.label() == region.label)?
                        .tree()
                        .at(&region.path)
                        .map(|t| t.address())
                });
                inputs.push(address);
            }
            let output = value_address(&step.after, *output);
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
                inputs,
                destination,
                scopes: self.physical_snapshot(&step.before).frames,
            };
            if !calls.contains(&record) {
                calls.push(record);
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
            suspension_states: self
                .body
                .proof
                .suspensions
                .iter()
                .map(|proof| {
                    let state = self.physical_snapshot(&proof.state);
                    StorageState {
                        parents: state.parents,
                        live: state.live,
                        scopes: state.frames,
                    }
                })
                .collect(),
            cancellations,
            regions,
            sequence_insertions,
            owned_bindings: vec![],
            reservation_dependencies: BTreeMap::new(),
            allocation_contexts: self.region_policies.clone(),
            finalization_contexts,
            deferred_results: vec![],
            storage_states: self
                .snapshots
                .iter()
                .map(|state| StorageState {
                    parents: state.parents.clone(),
                    live: state.live.clone(),
                    scopes: state.frames.clone(),
                })
                .collect(),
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

fn instruction_slot(step: Option<&TraceStep>) -> Option<crate::ownership::SlotId> {
    match step {
        Some(TraceStep::Instruction(i)) => match &i.instruction {
            FlowInstruction::Bind { slot, .. }
            | FlowInstruction::Rebind { slot, .. }
            | FlowInstruction::Reserve { slot, .. } => Some(*slot),
            FlowInstruction::Compute { output, .. }
            | FlowInstruction::Capture { output, .. }
            | FlowInstruction::ByteRange { output, .. } => Some(*output),
            _ => None,
        },
        _ => None,
    }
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

fn reset_events(
    before: &Snapshot,
    after: &Snapshot,
    reservations: &[Reservation],
    addresses: &BTreeMap<AddressId, StoragePlace>,
) -> Result<Vec<MemoryEvent>, MemoryErrorKind> {
    let mut events = vec![];
    for frame in before
        .frames
        .iter()
        .rev()
        .filter(|f| !after.frames.contains(f))
    {
        let dead: Vec<_> = reservations
            .iter()
            .filter(|r| {
                r.scope == Some(*frame)
                    && matches!(r.place.base,StorageBase::Reservation(id) if id==r.id)
            })
            .map(|r| r.id)
            .collect();
        for &id in &dead {
            if after.live.iter().any(|a| {
                addresses.get(a).is_some_and(|p| {
                    reservation_base(p, addresses, &mut BTreeSet::new()) == Some(id)
                })
            }) {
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
#[cfg(test)]
pub(super) fn pinned_addresses(state: &FlowState) -> BTreeSet<AddressId> {
    snapshot(state).pins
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
