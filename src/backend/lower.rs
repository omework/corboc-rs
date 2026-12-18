mod enums;
mod ownership;
mod places;
use super::*;
use crate::{
    Program,
    ast::BuiltinTypeKind as B,
    constant_eval::ConstantData,
    memory::{AllocationKind, BodyMemoryPlan, MemoryEvent, ReservationKind, SitePlacement},
    numeric_validator::NumericLiteralValue,
    ownership::{AssignmentEffect, BodyOwnership, FlowInstruction as F, ValueInit as V},
    program::OperatingSystem,
    types::{OperatorKind, Type, TypeId},
};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

#[derive(Clone, Copy, Debug, Default)]
pub struct Backend;
impl Backend {
    pub fn new() -> Self {
        Self
    }
    /// Publish only a complete reachable synchronous module.
    pub fn lower(&self, program: &mut Program) -> Result<(), Vec<BackendError>> {
        let error = |node, body, kind| BackendError {
            node,
            span: program.node(node).map(|n| n.span()).unwrap_or_default(),
            body,
            kind,
        };
        let constants = program.constant_resource().ok_or_else(|| {
            vec![error(
                program.root_node(),
                None,
                BackendErrorKind::ConstantsRequired,
            )]
        })?;
        let memory = program.memory().unwrap();
        if memory.target.os == OperatingSystem::Windows {
            return Err(vec![error(
                program.root_node(),
                None,
                BackendErrorKind::Unsupported(
                    "native backend currently requires a Unix GCC/Clang target".into(),
                ),
            )]);
        }
        let symbol = program
            .symbols()
            .lookup(
                program.entry_scope().unwrap_or(program.root_scope()),
                "main",
            )
            .ok_or_else(|| {
                vec![error(
                    program.root_node(),
                    None,
                    BackendErrorKind::EntryRequired,
                )]
            })?;
        let declaration = program.symbols().symbol(symbol).unwrap().declaration;
        let ownership = program.ownership().unwrap();
        let entry = ownership
            .bodies()
            .find(|b| {
                b.effects.key.declaration == declaration && b.effects.key.arguments.is_empty()
            })
            .ok_or_else(|| vec![error(declaration, None, BackendErrorKind::InvalidEntry)])?;
        if !entry.effects.parameters.is_empty() || entry.effects.is_async {
            return Err(vec![error(
                declaration,
                None,
                BackendErrorKind::InvalidEntry,
            )]);
        }
        let mut keys = vec![entry.effects.key.clone()];
        let mut queue = VecDeque::from([0]);
        while let Some(index) = queue.pop_front() {
            let effects = ownership.effects().get(&keys[index]).unwrap();
            if let Some(body) = ownership.body(&keys[index]) {
                for (_, action) in body.proof.steps.iter().flat_map(|s| &s.actions) {
                    if action.kind == crate::ownership::ActionKind::Clean {
                        if let Some(key) = ownership.effects().cleanup(action.ty) {
                            if !keys.contains(key) {
                                keys.push(key.clone());
                                queue.push_back(keys.len() - 1);
                            }
                        }
                    }
                }
            }
            let visited = visited_blocks(ownership.body(&keys[index]).unwrap());
            for (bi, block) in effects.graph.blocks.iter().enumerate() {
                if !visited.contains(&BlockId(bi)) {
                    continue;
                }
                for instruction in &block.instructions {
                    if let F::Invoke { callee, .. } = &instruction.instruction {
                        if !keys.contains(callee) {
                            keys.push(callee.clone());
                            queue.push_back(keys.len() - 1);
                        }
                    }
                }
            }
        }
        let mut functions = vec![];
        for key in &keys {
            let body = ownership.body(key).ok_or_else(|| {
                vec![error(
                    key.declaration,
                    Some(key.clone()),
                    BackendErrorKind::InconsistentEvidence("missing callable body".into()),
                )]
            })?;
            let plan = memory.body(key).unwrap();
            let lowered = Lowerer {
                program,
                body,
                plan,
                keys: &keys,
            }
            .lower()
            .map_err(|(node, kind)| vec![error(node, Some(key.clone()), kind)])?;
            functions.push(lowered);
        }
        if !matches!(
            functions[0].return_kind,
            ValueKind::Unit | ValueKind::Integer { .. }
        ) {
            return Err(vec![error(
                declaration,
                None,
                BackendErrorKind::InvalidEntry,
            )]);
        }
        let runtime = crate::runtime::RuntimeConfig::from_program(program).map_err(|e| {
            vec![error(
                declaration,
                None,
                BackendErrorKind::Unsupported(e.to_string()),
            )]
        })?;
        program.install_backend(BackendInfo {
            constants,
            target: memory.target,
            runtime,
            entry: 0,
            functions,
        });
        Ok(())
    }
}

type Error = (NodeId, BackendErrorKind);
fn visited_blocks(body: &BodyOwnership) -> BTreeSet<BlockId> {
    body.proof
        .steps
        .iter()
        .filter(|s| s.calls.is_empty() && s.context.as_ref().is_none_or(|k| k == &body.effects.key))
        .map(|s| s.block)
        .chain(std::iter::once(body.effects.graph.entry))
        .collect()
}
struct Lowerer<'a> {
    program: &'a Program,
    body: &'a BodyOwnership,
    plan: &'a BodyMemoryPlan,
    keys: &'a [BodyKey],
}
impl Lowerer<'_> {
    fn unsupported(&self, node: NodeId, message: impl Into<String>) -> Error {
        (node, BackendErrorKind::Unsupported(message.into()))
    }
    fn gap(&self, message: impl Into<String>) -> Error {
        (
            self.body.effects.key.declaration,
            BackendErrorKind::InconsistentEvidence(message.into()),
        )
    }
    fn value_kind(&self, ty: TypeId) -> Result<ValueKind, Error> {
        Ok(match self.program.types().get(ty) {
            Some(Type::Unit) => ValueKind::Unit,
            Some(Type::Builtin(b)) => match b {
                B::U8 => ValueKind::Integer {
                    signed: false,
                    bits: 8,
                },
                B::U16 => ValueKind::Integer {
                    signed: false,
                    bits: 16,
                },
                B::U32 => ValueKind::Integer {
                    signed: false,
                    bits: 32,
                },
                B::U64 | B::Usize => ValueKind::Integer {
                    signed: false,
                    bits: 64,
                },
                B::I8 => ValueKind::Integer {
                    signed: true,
                    bits: 8,
                },
                B::I16 => ValueKind::Integer {
                    signed: true,
                    bits: 16,
                },
                B::I32 => ValueKind::Integer {
                    signed: true,
                    bits: 32,
                },
                B::I64 | B::Isize => ValueKind::Integer {
                    signed: true,
                    bits: 64,
                },
                B::F32 => ValueKind::F32,
                B::F64 => ValueKind::F64,
                B::Bool => ValueKind::Bool,
                B::Char => ValueKind::Char,
                _ => {
                    return Err(self.unsupported(
                        self.body.effects.key.declaration,
                        "unsupported builtin storage",
                    ));
                }
            },
            Some(Type::Callable(_)) => ValueKind::DirectCallable,
            Some(Type::Struct { .. } | Type::Tuple(_) | Type::Enum { .. }) => ValueKind::Aggregate,
            Some(Type::Sequence(element))
                if matches!(
                    self.program.types().get(*element),
                    Some(Type::Builtin(B::U8))
                ) =>
            {
                ValueKind::Aggregate
            }
            _ => {
                return Err(self.unsupported(
                    self.body.effects.key.declaration,
                    format!("unsupported storage type {ty:?}"),
                ));
            }
        })
    }
    fn at(&self, node: NodeId, instruction: Instruction) -> LocatedInstruction {
        LocatedInstruction {
            node,
            span: self
                .program
                .node(node)
                .map(|n| n.span())
                .unwrap_or_default(),
            instruction,
        }
    }
    fn numeric(&self, node: NodeId) -> Option<&crate::numeric_validator::NumericValue> {
        self.program
            .body_types()
            .get(&self.body.effects.key)
            .and_then(|b| b.numeric.get(node))
            .or_else(|| self.program.numeric_values().get(node))
    }
    fn operator(&self, node: NodeId) -> Option<crate::types::OperatorTyping> {
        let context = self.program.body_types().get(&self.body.effects.key);
        if let Some(op) = context
            .and_then(|b| b.operators.get(node))
            .or_else(|| self.program.operator_types().get(node))
        {
            return Some(op.clone());
        }
        let assignment = context
            .and_then(|b| b.values.assignment(node))
            .or_else(|| self.program.value_types().assignment(node))?;
        use ast::{AssignmentOperatorKind as A, BinaryOperatorKind as O};
        let op = match assignment.operator {
            A::Assign | A::Temporary => return None,
            A::Add => O::Add,
            A::Subtract => O::Subtract,
            A::Multiply => O::Multiply,
            A::Divide => O::Divide,
            A::Remainder => O::Remainder,
            A::BitwiseAnd => O::BitwiseAnd,
            A::BitwiseOr => O::BitwiseOr,
            A::BitwiseXor => O::BitwiseXor,
            A::ShiftLeft => O::ShiftLeft,
            A::ShiftRight => O::ShiftRight,
        };
        let rhs = context
            .and_then(|b| b.type_of(assignment.value))
            .or_else(|| self.program.type_of(assignment.value))?;
        Some(crate::types::OperatorTyping {
            node_id: node,
            input: crate::types::OperatorInput {
                operator: node,
                kind: OperatorKind::Binary(op),
                operands: vec![node, assignment.value],
            },
            operands: vec![assignment.target, rhs],
            ty: assignment.target,
        })
    }
    fn bits(&self, data: ConstantData) -> Result<u64, Error> {
        Ok(match data {
            ConstantData::Integer(i) => i as u64,
            ConstantData::F32(v) => v.into(),
            ConstantData::F64(v) => v,
            ConstantData::Boolean(v) => v.into(),
            ConstantData::Character(v) => v as u64,
            ConstantData::String(_) => {
                return Err(self.gap("string constants require descriptor lowering"));
            }
        })
    }
    fn rvalue(&self, node: NodeId, kind: ValueKind) -> Result<Rvalue, Error> {
        if let Some(value) = self.numeric(node) {
            return Ok(Rvalue::Bits(match value.literal {
                NumericLiteralValue::Integer(i) => i,
                NumericLiteralValue::F32(i) => i.into(),
                NumericLiteralValue::F64(i) => i,
            }));
        }
        if let Some(c) = self
            .program
            .node(node)
            .and_then(|n| n.as_any().downcast_ref::<ast::CharacterLiteral>())
        {
            return Ok(Rvalue::Bits(c.value as u64));
        }
        if matches!(kind, ValueKind::Unit | ValueKind::DirectCallable) {
            return Ok(Rvalue::Bits(0));
        }
        if let Some(operator) = self.operator(node) {
            return Ok(match operator.input.kind {
                OperatorKind::Unary(operator_kind) => {
                    // The magnitude of a signed-minimum literal is valid only under
                    // this negation. Reuse its saved numeric payload, not a parsed spelling.
                    if operator_kind == ast::UnaryOperatorKind::Negate {
                        if let Some(v) = self.numeric(operator.input.operands[0]) {
                            if let NumericLiteralValue::Integer(i) = v.literal {
                                return Ok(Rvalue::Bits((-(i as i128)) as u64));
                            }
                        }
                    }
                    Rvalue::Unary {
                        operator: operator_kind,
                        input: self.value_kind(operator.operands[0])?,
                    }
                }
                OperatorKind::Binary(op) => Rvalue::Binary {
                    operator: op,
                    left: self.value_kind(operator.operands[0])?,
                    right: self.value_kind(operator.operands[1])?,
                },
            });
        }
        Err(self.unsupported(node, "missing executable scalar value"))
    }
    fn lower(&self) -> Result<Function, Error> {
        let effects = &self.body.effects;
        if effects.is_async {
            return Err(self.unsupported(
                effects.key.declaration,
                "async state-machine emission is not implemented",
            ));
        }
        if effects.parameters.iter().any(|p| p.descriptor) {
            return Err(self.unsupported(
                effects.key.declaration,
                "descriptor parameter emission is not implemented",
            ));
        }
        let return_kind = self.value_kind(effects.return_type)?;
        if return_kind == ValueKind::DirectCallable {
            return Err(self.unsupported(
                effects.key.declaration,
                "function-value results require descriptor emission",
            ));
        }
        let return_layout = self
            .program
            .memory()
            .unwrap()
            .layouts
            .get(effects.return_type)
            .ok_or_else(|| self.gap("missing return layout"))?
            .layout;
        let mut types = BTreeMap::new();
        for p in &effects.parameters {
            if self.value_kind(p.ty)? == ValueKind::DirectCallable {
                return Err(self.unsupported(
                    effects.key.declaration,
                    "function-value parameters require descriptor emission",
                ));
            }
            types.insert(p.slot, p.ty);
        }
        // Static slot types are saved on creations/signatures. Aliases propagate
        // only identity here; no type inference or ownership validation is run.
        for _ in 0..=effects
            .graph
            .blocks
            .iter()
            .map(|b| b.instructions.len())
            .sum::<usize>()
        {
            let before = types.len();
            for b in &effects.graph.blocks {
                for i in &b.instructions {
                    match &i.instruction {
                        F::Reserve { slot, shape, .. } => {
                            types.insert(*slot, shape.ty);
                        }
                        F::Bind { slot, value, .. } | F::Rebind { slot, value, .. } => {
                            let ty = match value {
                                V::Fresh(s)
                                | V::Boolean(s, _)
                                | V::Materialize { shape: s, .. } => Some(s.ty),
                                V::Constant(c) => Some(c.ty),
                                V::Copy(p) | V::Move(p) | V::Acquire { source: p, .. } => {
                                    self.place_type(p, &types).ok()
                                }
                                V::Aggregate { ty, .. } => Some(*ty),
                                V::View { shape, .. } => Some(shape.ty),
                            };
                            if let Some(ty) = ty {
                                types.insert(*slot, ty);
                            }
                        }
                        F::Unpack { source, components } => {
                            for (component, slot, _) in components {
                                let p = source.component(*component);
                                if let Ok(ty) = self.place_type(&p, &types) {
                                    types.insert(*slot, ty);
                                }
                            }
                        }
                        F::ByteRange { output, ty, .. } => {
                            types.insert(*output, *ty);
                        }
                        F::Invoke { output, callee, .. } => {
                            types.insert(
                                *output,
                                self.program
                                    .ownership()
                                    .unwrap()
                                    .effects()
                                    .get(callee)
                                    .ok_or_else(|| self.gap("missing callee signature"))?
                                    .return_type,
                            );
                        }
                        _ => {}
                    }
                }
            }
            if before == types.len() {
                break;
            }
        }
        let mut allocations = vec![];
        let mut sites_at: HashMap<(BlockId, usize), Vec<SiteId>> = HashMap::new();
        for site in &self.plan.sites {
            self.value_kind(site.key.ty)?;
            let mut selected = None;
            for placement in site.placements.iter().filter(|_| {
                site.key.body == effects.key
                    && !matches!(self.program.types().get(site.key.ty), Some(Type::Unit))
            }) {
                let storage = match placement {
                    SitePlacement::Datastack { .. } => {
                        let r = self
                            .plan
                            .reservations
                            .iter()
                            .find(|r| {
                                r.site == site.id
                                    && matches!(
                                        r.place.base,
                                        crate::memory::StorageBase::Reservation(_)
                                    )
                            })
                            .ok_or_else(|| self.gap("missing datastack root"))?;
                        let crate::memory::StorageBase::Reservation(id) = r.place.base else {
                            unreachable!()
                        };
                        Storage::Resource(self.resource(id.0))
                    }
                    SitePlacement::Result { offset } => Storage::Result { offset: *offset },
                    SitePlacement::Inline { container, offset } => Storage::Inline {
                        container: *container,
                        offset: *offset,
                    },
                    SitePlacement::Attached { requirement } => Storage::Attached {
                        requirement: self.requirement_index(requirement.0)?,
                        offset: 0,
                    },
                    _ => {
                        return Err(self.unsupported(
                            site.key.node,
                            "aggregate/frame/attached placement requires a later backend slice",
                        ));
                    }
                };
                if selected.is_some_and(|s| s != storage) {
                    return Err(self.gap(
                        "path-dependent storage placement requires an explicit runtime selection",
                    ));
                }
                selected = Some(storage);
            }
            let storage = if matches!(self.program.types().get(site.key.ty), Some(Type::Unit)) {
                Storage::Unit
            } else {
                selected.unwrap_or(Storage::EvidenceOnly)
            };
            let mut tail = None;
            for r in self
                .plan
                .reservations
                .iter()
                .filter(|r| r.site == site.id && r.calls.is_empty())
            {
                if r.kind != ReservationKind::Value {
                    continue;
                }
                if tail.is_some_and(|t| t != r.forbidden_tail) {
                    return Err(self.gap("inconsistent forbidden tails"));
                }
                tail = Some(r.forbidden_tail);
            }
            allocations.push(Allocation {
                site: site.id,
                layout: site.layout,
                forbidden_tail: tail.unwrap_or(0),
                storage,
            });
            if let Some(point) = site.key.point.filter(|_| site.key.body == effects.key) {
                sites_at.entry(point).or_default().push(site.id);
            }
        }
        // Collapse finite proof witnesses onto original CFG coordinates. Foreign
        // replay coordinates are never confused with the caller's source blocks.
        let mut before: BTreeMap<(BlockId, Option<usize>), Vec<usize>> = BTreeMap::new();
        let mut after: BTreeMap<(BlockId, Option<usize>), Vec<usize>> = BTreeMap::new();
        let mut schedules = HashMap::new();
        for row in &self.plan.steps {
            let step = &self.body.proof.steps[row.proof_step];
            if !step.calls.is_empty() || step.context.as_ref().is_some_and(|k| k != &effects.key) {
                continue;
            }
            let mut local_before = vec![];
            let mut local_after = vec![];
            for event in &row.events {
                let (reserve, id) = match event {
                    MemoryEvent::Reserve(id) => (true, *id),
                    MemoryEvent::Release(id) => (false, *id),
                    _ => continue,
                };
                let r = &self.plan.reservations[id.0];
                if self.unit_resource(r.id.0) {
                    continue;
                }
                if !r.calls.is_empty() && r.owner.is_none() {
                    continue;
                }
                let crate::memory::StorageBase::Reservation(root) = r.place.base else {
                    continue;
                };
                if reserve {
                    let id = self.resource(root.0);
                    if !local_before.contains(&id) {
                        local_before.push(id);
                    }
                } else {
                    let id = self.resource(root.0);
                    if !local_after.contains(&id) {
                        local_after.push(id);
                    }
                }
            }
            let point = (step.block, step.instruction);
            let schedule = (
                local_before.iter().copied().collect::<BTreeSet<_>>(),
                local_after.iter().copied().collect::<BTreeSet<_>>(),
            );
            if schedules.get(&point).is_some_and(|old| old != &schedule) {
                return Err(self.gap(
                    "path-dependent reservation/release schedule needs explicit CFG refinement",
                ));
            }
            schedules.insert(point, schedule);
            before.entry(point).or_insert(local_before);
            after.entry(point).or_insert(local_after);
        }
        let mut prologue = vec![];
        for event in &self.plan.entry {
            if let MemoryEvent::Reserve(id) = event {
                if self.unit_resource(id.0) {
                    continue;
                }
                if let crate::memory::StorageBase::Reservation(root) =
                    self.plan.reservations[id.0].place.base
                {
                    let id = self.resource(root.0);
                    if !prologue.contains(&id) {
                        prologue.push(id);
                    }
                }
            }
        }
        let resources = self
            .plan
            .reservations
            .iter()
            .filter(|r| {
                !self.unit_resource(r.id.0)
                    && r.place.base == crate::memory::StorageBase::Reservation(r.id)
                    && r.place.offset == 0
                    && self.canonical_resource(r.id.0) == r.id.0
            })
            .map(|r| {
                let size = r
                    .size
                    .fixed()
                    .ok_or_else(|| self.gap("dynamic resource size"))?;
                Ok(Resource {
                    id: self.resource(r.id.0),
                    layout: crate::memory::Layout {
                        size,
                        align: r.alignment,
                    },
                    tail: r.forbidden_tail,
                })
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let mut blocks = vec![];
        let mut snapshots: HashMap<NodeId, usize> = HashMap::new();
        // Successful proofs retain all visited source blocks. An enum constraint
        // can prove an entire arm unreachable; such an arm has no allocations
        // and must not be emitted as if it had a physical plan.
        let visited = visited_blocks(self.body);
        for (bi, block) in effects.graph.blocks.iter().enumerate() {
            let bid = BlockId(bi);
            if !visited.contains(&bid) {
                blocks.push(Block {
                    instructions: vec![],
                    terminator: Terminator::Unreachable,
                });
                continue;
            }
            let mut instructions = vec![];
            let mut diverges = false;
            for (ii, located) in block.instructions.iter().enumerate() {
                let n = located.node;
                let point = (bid, Some(ii));
                for &site in before.get(&point).into_iter().flatten() {
                    instructions.push(self.at(n, Instruction::Reserve(site)));
                }
                let cleanup = self.cleanups(point, &types)?;
                if !matches!(located.instruction, F::Invoke { .. }) {
                    for i in &cleanup {
                        instructions.push(self.at(n, i.clone()));
                    }
                }
                let mut push = |i| instructions.push(self.at(n, i));
                let site = |kind| -> Result<Option<SiteId>, Error> {
                    let values = sites_at
                        .get(&(bid, ii))
                        .into_iter()
                        .flatten()
                        .filter(|s| self.plan.sites[s.0].key.kind == kind)
                        .copied()
                        .collect::<Vec<_>>();
                    if values.len() > 1 {
                        return Err(
                            self.gap("multiple allocations of the same kind at one source point")
                        );
                    }
                    Ok(values.first().copied())
                };
                let required = |kind| {
                    site(kind)?.ok_or_else(|| {
                        self.gap(format!("missing {kind:?} allocation at {bid:?}/{ii}"))
                    })
                };
                let kind = |slot| {
                    self.value_kind(
                        *types
                            .get(&slot)
                            .ok_or_else(|| self.gap("slot has no saved type"))?,
                    )
                };
                match &located.instruction {
                    F::EnterScope(_)
                    | F::LeaveScope { .. }
                    | F::Finish { .. }
                    | F::Finalize(_)
                    | F::CheckTemporarySource(_)
                    | F::Expand { .. }
                    | F::RestrictAlternatives { .. }
                    | F::CompleteInitialization(_) => {}
                    F::Reserve { slot, .. } => {
                        if let Some(site) = site(AllocationKind::Reserve)? {
                            push(Instruction::BindStorage {
                                target: *slot,
                                site,
                            });
                        } else {
                            push(Instruction::Vacant(*slot));
                        }
                    }
                    F::BeginInitialization(target) => {
                        push(Instruction::Initialize {
                            target: self.place(target, &types)?,
                            fields: self.fields(self.place_type(target, &types)?)?,
                        });
                        let mut initialized = vec![];
                        for row in &self.body.proof.steps {
                            if (row.block, row.instruction) != point || !row.calls.is_empty() {
                                continue;
                            }
                            for (_, action) in &row.actions {
                                if action.kind != crate::ownership::ActionKind::InitializeSequence {
                                    continue;
                                }
                                let region = self
                                    .plan
                                    .regions
                                    .iter()
                                    .find(|r| r.descriptors.contains(&action.region))
                                    .ok_or_else(|| self.gap("byte sequence backing missing"))?;
                                let backing = &self.plan.reservations[region.reservation.0];
                                let source = crate::ownership::Place {
                                    slot: target.slot,
                                    path: action
                                        .position
                                        .path
                                        .iter()
                                        .copied()
                                        .map(crate::ownership::Projection::Static)
                                        .collect(),
                                };
                                let initialization = Instruction::InitializeBytes {
                                    target: self.place(&source, &types)?,
                                    backing: self.location(
                                        &backing.place,
                                        crate::memory::Layout { size: 0, align: 1 },
                                    )?,
                                };
                                if !initialized.contains(&initialization) {
                                    initialized.push(initialization.clone());
                                    push(initialization);
                                }
                            }
                        }
                    }
                    F::ByteRange {
                        source,
                        interval,
                        endpoints,
                        output,
                        ..
                    } => {
                        let endpoints = endpoints
                            .as_ref()
                            .map(|values| -> Result<_, Error> {
                                Ok([
                                    (
                                        self.place(&values[0], &types)?,
                                        self.value_kind(self.place_type(&values[0], &types)?)?,
                                    ),
                                    (
                                        self.place(&values[1], &types)?,
                                        self.value_kind(self.place_type(&values[1], &types)?)?,
                                    ),
                                ])
                            })
                            .transpose()?;
                        push(Instruction::ByteRange {
                            source: self.place(source, &types)?,
                            interval: *interval,
                            endpoints,
                            output: *output,
                            site: required(AllocationKind::Create)?,
                        });
                    }
                    F::Unpack { source, components } => {
                        for (component, slot, _) in components {
                            push(Instruction::Alias {
                                target: Place::whole(*slot),
                                source: self.place(&source.component(*component), &types)?,
                            });
                        }
                    }
                    F::Access {
                        source,
                        write: false,
                    } => {
                        if let Some(operator) = self.operator(n) {
                            let index = snapshots.entry(n).or_default();
                            if *index < operator.operands.len() {
                                let logical = matches!(
                                    operator.input.kind,
                                    OperatorKind::Binary(
                                        ast::BinaryOperatorKind::LogicalAnd
                                            | ast::BinaryOperatorKind::LogicalOr
                                    )
                                );
                                push(Instruction::Snapshot {
                                    register: n,
                                    index: *index,
                                    source: self.place(source, &types)?,
                                    kind: self.value_kind(self.place_type(source, &types)?)?,
                                    logical,
                                });
                                *index += 1;
                            }
                        }
                    }
                    F::Access { write: true, .. } => {}
                    F::Bind { slot, value, .. } | F::Rebind { slot, value, .. } => match value {
                        V::Constant(c) => {
                            let value = self
                                .program
                                .constants()
                                .unwrap()
                                .operand(c)
                                .ok_or_else(|| self.gap("constant operand was not evaluated"))?;
                            push(Instruction::Constant {
                                target: *slot,
                                bits: self.bits(value.data)?,
                            });
                        }
                        V::Fresh(_) | V::Boolean(_, _) => {
                            let kind = kind(*slot)?;
                            if kind == ValueKind::Aggregate {
                                push(Instruction::Compose {
                                    target: *slot,
                                    site: required(AllocationKind::Create)?,
                                    fields: vec![],
                                    discriminant: Some(self.creation_tag(
                                        block,
                                        ii,
                                        *slot,
                                        types[slot],
                                    )?),
                                });
                            } else {
                                let value = if let V::Boolean(_, v) = value {
                                    Rvalue::Bits((*v).into())
                                } else {
                                    self.rvalue(n, kind)?
                                };
                                push(Instruction::Value {
                                    target: *slot,
                                    site: required(AllocationKind::Create)?,
                                    kind,
                                    value,
                                    register: n,
                                });
                            }
                        }
                        V::Materialize { source, .. } => {
                            let value = self
                                .program
                                .constants()
                                .unwrap()
                                .operand(source)
                                .ok_or_else(|| self.gap("missing materialized constant"))?;
                            push(Instruction::Value {
                                target: *slot,
                                site: required(AllocationKind::Materialize)?,
                                kind: kind(*slot)?,
                                value: Rvalue::Bits(self.bits(value.data)?),
                                register: n,
                            });
                        }
                        V::Move(source) | V::Acquire { source, .. } => push(Instruction::Alias {
                            target: Place::whole(*slot),
                            source: self.place(source, &types)?,
                        }),
                        V::Copy(source) => push(Instruction::Copy {
                            target: *slot,
                            source: self.place(source, &types)?,
                            site: site(AllocationKind::Copy)?
                                .or(site(AllocationKind::Materialize)?)
                                .ok_or_else(|| self.gap("missing copy allocation"))?,
                            kind: kind(*slot)?,
                        }),
                        V::Aggregate { ty, components } => {
                            let layout = self
                                .program
                                .memory()
                                .unwrap()
                                .layouts
                                .get(*ty)
                                .ok_or_else(|| self.gap("aggregate layout missing"))?;
                            let fields = components
                                .iter()
                                .map(|(component, p)| {
                                    Ok((
                                        self.cell(
                                            layout
                                                .fields
                                                .get(component)
                                                .ok_or_else(|| self.gap("missing cell"))?,
                                        )?,
                                        self.place(p, &types)?,
                                    ))
                                })
                                .collect::<Result<_, Error>>()?;
                            push(Instruction::Compose {
                                target: *slot,
                                site: required(AllocationKind::Create)?,
                                fields,
                                discriminant: if matches!(
                                    self.program.types().get(*ty),
                                    Some(Type::Enum { .. })
                                ) {
                                    Some(self.creation_tag(block, ii, *slot, *ty)?)
                                } else {
                                    None
                                },
                            });
                        }
                        V::View { .. } => {
                            return Err(
                                self.unsupported(n, "partial views require descriptor lowering")
                            );
                        }
                    },
                    F::Assign {
                        target,
                        source,
                        effect,
                        acquired,
                    } => {
                        let actual = if *acquired {
                            self.assignment_target(target, point)?
                        } else {
                            target.clone()
                        };
                        let target = &actual;
                        let target_kind = self.value_kind(self.place_type(target, &types)?)?;
                        if target_kind == ValueKind::DirectCallable {
                            return Err(self.unsupported(
                                n,
                                "function-value bindings require descriptor emission",
                            ));
                        }
                        if *effect == AssignmentEffect::Temporary
                            || matches!(target_kind, ValueKind::Unit | ValueKind::Aggregate)
                            || *effect == AssignmentEffect::Produced
                        {
                            push(Instruction::Alias {
                                target: self.place(target, &types)?,
                                source: self.place(source, &types)?,
                            });
                        } else {
                            push(Instruction::Write {
                                target: self.place(target, &types)?,
                                source: self.place(source, &types)?,
                                site: site(AllocationKind::Copy)?,
                                materialize: site(AllocationKind::Materialize)?,
                                kind: target_kind,
                            });
                        }
                    }
                    F::Write { target, source } => push(Instruction::Write {
                        target: self.place(target, &types)?,
                        source: self.place(source, &types)?,
                        site: None,
                        materialize: None,
                        kind: self.value_kind(self.place_type(target, &types)?)?,
                    }),
                    F::Invoke {
                        callee,
                        arguments,
                        output,
                        descriptor,
                        ..
                    } => {
                        if descriptor.is_some() {
                            return Err(self.unsupported(n, "indirect callable invocation"));
                        }
                        push(Instruction::Call {
                            callee: self
                                .keys
                                .iter()
                                .position(|k| k == callee)
                                .ok_or_else(|| self.gap("unlinked callee"))?,
                            arguments: arguments
                                .iter()
                                .map(|p| self.place(p, &types))
                                .collect::<Result<_, _>>()?,
                            output: *output,
                            result_site: site(AllocationKind::CallResult)?,
                            attachments: self.attachments(callee, n)?,
                            ownership: self.call_ownership(callee, arguments, point)?,
                        });
                    }
                    other => return Err(self.unsupported(n, format!("flow instruction {other:?}"))),
                }
                if matches!(located.instruction, F::Invoke { .. }) {
                    for i in cleanup {
                        instructions.push(self.at(n, i));
                    }
                }
                for &site in after.get(&point).into_iter().flatten() {
                    instructions.push(self.at(n, Instruction::Release(site)));
                }
                if matches!(located.instruction, F::Invoke { .. })
                    && !self.body.proof.steps.iter().any(|r| {
                        r.calls.is_empty()
                            && r.context.as_ref().is_none_or(|k| k == &effects.key)
                            && (r.block, r.instruction) == point
                    })
                {
                    diverges = true;
                    break;
                }
            }
            if diverges {
                blocks.push(Block {
                    instructions,
                    terminator: Terminator::Unreachable,
                });
                continue;
            }
            let n = effects
                .origins
                .get(&bid)
                .copied()
                .unwrap_or(effects.key.declaration);
            for &site in before.get(&(bid, None)).into_iter().flatten() {
                instructions.push(self.at(n, Instruction::Reserve(site)));
            }
            for i in self.cleanups((bid, None), &types)? {
                instructions.push(self.at(n, i));
            }
            // Return/branch sources may be aliases to storage released by this
            // terminator only when validated impossible. Save the handle, never
            // read a value after destroying its owning allocation.
            for &site in after.get(&(bid, None)).into_iter().flatten() {
                instructions.push(self.at(n, Instruction::Release(site)));
            }
            let terminator = match &block.terminator {
                crate::ownership::Terminator::Jump(e) => Terminator::Jump(e.target),
                crate::ownership::Terminator::Branch { truth, yes, no } => match truth {
                    crate::ownership::Truth::True => Terminator::Jump(yes.target),
                    crate::ownership::Truth::False => Terminator::Jump(no.target),
                    _ => {
                        return Err(self.unsupported(n, "branch without a saved runtime predicate"));
                    }
                },
                crate::ownership::Terminator::TestBoolean { source, yes, no } => {
                    Terminator::Branch {
                        source: self.place(source, &types)?,
                        yes: yes.target,
                        no: no.target,
                    }
                }
                crate::ownership::Terminator::TestAlternative {
                    source,
                    alternative,
                    yes,
                    no,
                } => Terminator::Variant {
                    source: self.place(source, &types)?,
                    discriminant: self
                        .discriminant(self.place_type(source, &types)?, *alternative)?,
                    yes: yes.target,
                    no: no.target,
                },
                crate::ownership::Terminator::TestEqual {
                    source,
                    operand,
                    negative,
                    yes,
                    no,
                } => Terminator::Equal {
                    source: self.place(source, &types)?,
                    kind: self.value_kind(self.place_type(source, &types)?)?,
                    bits: self.pattern_bits(*operand, *negative)?,
                    yes: yes.target,
                    no: no.target,
                },
                crate::ownership::Terminator::Exit { value, .. } => Terminator::Return(*value),
                crate::ownership::Terminator::Halt => Terminator::Unreachable,
                _ => return Err(self.unsupported(n, "non-scalar branch selection")),
            };
            blocks.push(Block {
                instructions,
                terminator,
            });
        }
        let acquisitions = effects
            .parameters
            .iter()
            .filter_map(|p| {
                let kind = self.value_kind(p.ty).ok()?;
                if matches!(kind, ValueKind::Unit | ValueKind::DirectCallable) {
                    return None;
                }
                Some(Acquisition {
                    slot: p.slot,
                    kind,
                    contract: p.contract,
                })
            })
            .collect();
        Ok(Function {
            access: AccessContract { acquisitions },
            key: effects.key.clone(),
            entry: effects.graph.entry,
            parameters: effects.parameters.iter().map(|p| p.slot).collect(),
            ownership_inputs: self.ownership_inputs(&effects.key),
            slots: types.keys().next_back().map(|s| s.0 + 1).unwrap_or(0),
            allocations,
            prologue,
            resource_slots: resources.len(),
            resources,
            requirements: self.requirements(self.plan),
            blocks,
            return_kind,
            return_layout,
        })
    }
}
