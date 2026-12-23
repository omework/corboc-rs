mod asynchronous;
mod callbacks;
mod enums;
mod evidence;
mod native;
mod ownership;
mod places;
mod sequences;
mod views;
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
        let ownership = memory.prepared_ownership();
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
        let mut finalizer_types = BTreeSet::new();
        let mut keys = vec![entry.effects.key.clone()];
        let mut queue = VecDeque::from([0]);
        while let Some(index) = queue.pop_front() {
            let effects = ownership.effects().get(&keys[index]).unwrap();
            if effects.is_async {
                include_finalizers(
                    ownership,
                    effects.return_type,
                    &mut finalizer_types,
                    &mut keys,
                    &mut queue,
                );
            }
            if let Some(body) = ownership.body(&keys[index]) {
                // Consumer-prepared callbacks may finalize an entire produced
                // value using its transported field evidence. Include that
                // same saved finalization equation and its cleanup entries.
                for callback in body.proof.callbacks.values().chain(body.proof.cancellation_callbacks.values())
                    .filter_map(|plan| plan.as_ref().ok()).flatten()
                {
                    if let crate::ownership::CallbackKind::Finalize(ty) = callback.kind {
                        include_finalizers(ownership, ty, &mut finalizer_types, &mut keys, &mut queue);
                    }
                }
                for action in body.proof.steps.iter().flat_map(|s| body.proof.actions(s)) {
                    if matches!(
                        action.kind,
                        crate::ownership::ActionKind::FinalizeElements
                            | crate::ownership::ActionKind::FinalizeRecursive
                    ) || (action.kind == crate::ownership::ActionKind::Destroy
                        && matches!(program.types().get(action.ty), Some(Type::Future(_))))
                    {
                        include_finalizers(
                            ownership,
                            action.ty,
                            &mut finalizer_types,
                            &mut keys,
                            &mut queue,
                        );
                    }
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
                    let value_type = match &instruction.instruction {
                        F::Bind {
                            value: V::Fresh(shape),
                            ..
                        }
                        | F::Rebind {
                            value: V::Fresh(shape),
                            ..
                        } => Some(shape.ty),
                        F::Bind {
                            value: V::Aggregate { ty, .. },
                            ..
                        }
                        | F::Rebind {
                            value: V::Aggregate { ty, .. },
                            ..
                        } => Some(*ty),
                        F::Capture { ty, .. } => Some(*ty),
                        _ => None,
                    };
                    if let Some(Type::Future(future)) =
                        value_type.and_then(|ty| program.types().get(ty))
                    {
                        let key = BodyKey {
                            declaration: future.declaration,
                            arguments: future.arguments.clone(),
                        };
                        if !keys.contains(&key) {
                            keys.push(key);
                            queue.push_back(keys.len() - 1);
                        }
                    }
                    if let Some(ty) =
                        value_type.filter(|_| !direct_callee(program, instruction.node))
                    {
                        if let Some(callee) =
                            saved_callable_key(program, ty).map_err(|message| {
                                vec![error(
                                    instruction.node,
                                    Some(effects.key.clone()),
                                    BackendErrorKind::InconsistentEvidence(message),
                                )]
                            })?
                        {
                            if !keys.contains(&callee) {
                                keys.push(callee);
                                queue.push_back(keys.len() - 1);
                            }
                        }
                    }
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
                sequence_slots: Default::default(),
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
        let finalizers = super::finalization::build(program, &keys, &functions, &finalizer_types)
            .map_err(|message| {
            vec![error(
                declaration,
                None,
                BackendErrorKind::InconsistentEvidence(message),
            )]
        })?;
        program.install_backend(BackendInfo {
            constants,
            target: memory.target,
            runtime,
            entry: 0,
            functions,
            finalizers,
        });
        Ok(())
    }
}

fn direct_callee(program: &Program, node: NodeId) -> bool {
    use crate::ast::Identified;
    program
        .parent(node)
        .and_then(|n| program.node(n))
        .and_then(|n| n.as_any().downcast_ref::<ast::CallExpression>())
        .is_some_and(|call| call.callee.node_id() == Some(node))
}
fn saved_callable_key(program: &Program, ty: TypeId) -> Result<Option<BodyKey>, String> {
    let Some(Type::Callable(callable)) = program.types().get(ty) else {
        return Ok(None);
    };
    // An open generic value is a known compile-time callable identity. Each
    // Invoke already names its exact specialization in the saved effects.
    if !callable.generic_parameters.is_empty()
        || crate::types::inference::dependent(program.types(), ty)
    {
        return Ok(None);
    }
    let mut keys = program
        .ownership()
        .unwrap()
        .effects()
        .iter()
        .filter(|body| {
            body.key.declaration == callable.declaration
                && body
                    .key
                    .arguments
                    .iter()
                    .all(|arg| callable.arguments.contains(arg))
        })
        .map(|body| body.key.clone());
    let key = keys
        .next()
        .ok_or_else(|| format!("no saved concrete callable body for {ty:?}"))?;
    if keys.next().is_some() {
        return Err(format!("ambiguous saved callable body for {ty:?}"));
    }
    Ok(Some(key))
}
type Error = (NodeId, BackendErrorKind);
fn visited_blocks(body: &BodyOwnership) -> BTreeSet<BlockId> {
    body.proof
        .steps
        .iter()
        .filter(|s| s.calls.is_empty() && s.source.body == body.effects.key)
        .map(|s| s.block)
        .chain(std::iter::once(body.effects.graph.entry))
        .collect()
}
struct Lowerer<'a> {
    program: &'a Program,
    body: &'a BodyOwnership,
    plan: &'a BodyMemoryPlan,
    keys: &'a [BodyKey],
    sequence_slots: std::cell::RefCell<BTreeMap<NodeId, (SlotId, SlotId)>>,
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
    fn callable_index(&self, ty: TypeId) -> Result<Option<usize>, Error> {
        saved_callable_key(self.program, ty)
            .map_err(|m| self.gap(m))?
            .map(|key| {
                self.keys
                    .iter()
                    .position(|k| *k == key)
                    .ok_or_else(|| self.gap("missing callable entry"))
            })
            .transpose()
    }
    fn value_kind(&self, ty: TypeId) -> Result<ValueKind, Error> {
        Ok(match self.program.types().get(ty) {
            Some(Type::Unit) => ValueKind::Unit,
            Some(Type::NativeAddress) => ValueKind::NativeAddress,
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
                B::Str => ValueKind::Aggregate,
            },
            Some(Type::Callable(c))
                if !c.generic_parameters.is_empty()
                    || crate::types::inference::dependent(self.program.types(), ty) =>
            {
                ValueKind::DirectCallable
            }
            Some(Type::Callable(_)) => ValueKind::Aggregate,
            Some(
                Type::Struct { .. } | Type::Tuple(_) | Type::Enum { .. } | Type::Partial { .. },
            ) => ValueKind::Aggregate,
            Some(Type::Sequence(_) | Type::Future(_)) => ValueKind::Aggregate,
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
        let return_kind = self.value_kind(effects.return_type)?;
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
                        F::SequenceQuery { output, shape, .. }
                        | F::AddressOf { output, shape, .. } => {
                            types.insert(*output, shape.ty);
                        }
                        F::Compute {
                            output,
                            computation,
                            ..
                        } => {
                            types.insert(*output, computation.shape.ty);
                        }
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
                        F::Capture { ty, output, .. } => {
                            types.insert(*output, *ty);
                        }
                        F::OpenCapture {
                            source, outputs, ..
                        } => {
                            if let Some(ty) = types.get(&source.slot).copied() {
                                let fields = &self
                                    .program
                                    .memory()
                                    .unwrap()
                                    .layouts
                                    .get(ty)
                                    .ok_or_else(|| self.gap("missing capture layout"))?
                                    .fields;
                                for (index, slot) in outputs.iter().enumerate() {
                                    if let Some(field) = fields
                                        .get(&crate::ownership::Component::Index(index as u64))
                                    {
                                        types.insert(*slot, field.ty);
                                    }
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
        self.prepare_sequence_slots(&mut types)?;
        let mut allocations = vec![];
        let mut sites_at: HashMap<(BlockId, usize), Vec<SiteId>> = HashMap::new();
        for site in &self.plan.sites {
            self.value_kind(site.key.ty)?;
            let mut selected = None;
            for placement in site.placements.iter().filter(|_| {
                site.key.body == effects.key
                    && !(site.key.kind == AllocationKind::CallResult && site.placements.len() > 1)
                    && !matches!(self.program.types().get(site.key.ty), Some(Type::Unit))
            }) {
                let storage = match placement {
                    SitePlacement::Component { .. } => Storage::PreparedComponent,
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
                    SitePlacement::StateFrame { offset } => Storage::StateFrame { offset: *offset },
                    SitePlacement::Result { offset } => Storage::Result { offset: *offset },
                    SitePlacement::Inline { container, offset } => Storage::Inline {
                        container: *container,
                        offset: *offset,
                    },
                    SitePlacement::Attached { requirement } => Storage::Attached {
                        requirement: self.requirement_index(requirement.0)?,
                        offset: 0,
                    },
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
            if !step.calls.is_empty() || step.source.body != effects.key {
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
                if !r.calls.is_empty()
                    && r.owner.is_none()
                    && !self.plan.reservation_dependencies.contains_key(&r.id)
                    && !matches!(r.kind, ReservationKind::Returned { .. })
                {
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
                    F::SequenceQuery {
                        source,
                        kind,
                        output,
                        ..
                    } => {
                        let (_, _, cell, _) =
                            self.sequence_layout(self.place_type(source, &types)?)?;
                        push(Instruction::SequenceQuery {
                            source: self.place(source, &types)?,
                            kind: *kind,
                            target: *output,
                            site: required(AllocationKind::Create)?,
                            stride: cell.size,
                        });
                    }
                    F::CaptureRegion { source, selection } => {
                        push(Instruction::Alias {
                            target: Place::whole(self.sequence_slots.borrow()[selection].0),
                            source: self.place(source, &types)?,
                            definitive: None,
                        });
                    }
                    F::SequenceIndex {
                        source,
                        index,
                        selection,
                        ..
                    } => {
                        push(self.sequence_element(source, index, *selection, &types)?);
                    }
                    F::FinishProjection(_)
                    | F::EnterScope(_)
                    | F::LeaveScope { .. }
                    | F::Finish { .. }
                    | F::Finalize(_)
                    | F::CheckTemporarySource(_)
                    | F::Expand { .. }
                    | F::RestrictAlternatives { .. }
                    | F::RestrictBoolean { .. }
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
                            for (_, action) in self.body.proof.regional_actions(row) {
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
                                // Preserve the saved usable capacity, separately
                                // from the initially empty initialized view. A
                                // zero-sized view cannot authorize later growth.
                                let mut backing_location = self.location(
                                    &backing.place,
                                    crate::memory::Layout {
                                        size: 0,
                                        align: region.element_cell.align,
                                    },
                                )?;
                                backing_location.extent = backing
                                    .size
                                    .fixed()
                                    .map(Extent::Fixed)
                                    .unwrap_or(Extent::Bound);
                                let initialization = Instruction::InitializeBytes {
                                    target: self.place(&source, &types)?,
                                    backing: backing_location,
                                };
                                if !initialized.contains(&initialization) {
                                    initialized.push(initialization.clone());
                                    push(initialization);
                                }
                            }
                        }
                    }
                    F::Capture {
                        ty,
                        operands,
                        output,
                        ..
                    } => {
                        let Some(Type::Future(future)) = self.program.types().get(*ty) else {
                            return Err(self.gap("deferred capture has no future type"));
                        };
                        let key = BodyKey {
                            declaration: future.declaration,
                            arguments: future.arguments.clone(),
                        };
                        let callee = self
                            .keys
                            .iter()
                            .position(|k| k == &key)
                            .ok_or_else(|| self.gap("missing deferred code"))?;
                        let site = required(AllocationKind::Create)?;
                        let record = self
                            .plan
                            .deferred_results
                            .iter()
                            .find(|r| r.created && r.site == site)
                            .ok_or_else(|| self.gap("missing reserved deferred output"))?;
                        let layout = self.program.memory().unwrap().layouts.get(*ty).unwrap();
                        let captures = operands
                            .iter()
                            .enumerate()
                            .map(|(index, operand)| {
                                Ok((
                                    self.cell(
                                        layout
                                            .fields
                                            .get(&crate::ownership::Component::Index(index as u64))
                                            .ok_or_else(|| {
                                                self.gap("missing captured operand layout")
                                            })?,
                                    )?,
                                    self.place(operand, &types)?,
                                ))
                            })
                            .collect::<Result<Vec<_>, Error>>()?;
                        let output_location = record
                            .reservation
                            .map(|id| {
                                self.location(
                                    &record.result,
                                    self.plan.reservations[id.0].layout.unwrap(),
                                )
                            })
                            .transpose()?;
                        push(Instruction::CaptureDeferred {
                            callee,
                            target: *output,
                            site,
                            captures,
                            output: output_location,
                            attachments: self.attachments(&key, n)?,
                            ownership: self.call_ownership(&key, operands, point, &types)?,
                            allocation_context: self.allocation_context(point),
                            is_send: self
                                .program
                                .send_types()
                                .status(*ty)
                                .map(|p| matches!(p, crate::types::SendStatus::Send))
                                .ok_or_else(|| self.gap("missing future send fact"))?,
                        });
                    }
                    F::OpenCapture {
                        source, outputs, ..
                    } => {
                        for (index, output) in outputs.iter().enumerate() {
                            push(Instruction::Alias {
                                target: Place::whole(*output),
                                source: self.place(
                                    &source.component(crate::ownership::Component::Index(
                                        index as u64,
                                    )),
                                    &types,
                                )?,
                                definitive: None,
                            });
                        }
                    }
                    F::AddressOf { source, output, .. } => push(Instruction::AddressOf {
                        source: self.place(source, &types)?,
                        target: *output,
                        site: required(AllocationKind::Create)?,
                    }),
                    F::OpaqueEffect { operands } => {
                        push(self.native_instruction(n, operands, point, &types)?)
                    }
                    F::Suspend => push(Instruction::Checkpoint {
                        node: n,
                        yielding: self
                            .program
                            .node(n)
                            .is_some_and(|node| node.as_any().is::<ast::YieldInstruction>()),
                    }),
                    F::AppendSequence {
                        sequence,
                        item,
                        selection,
                    } => {
                        push(self.append_sequence(sequence, item, *selection, point, &types)?);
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
                                definitive: None,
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
                            if let ConstantData::String(value) = value.data {
                                push(Instruction::String {
                                    target: *slot,
                                    bytes: value.into_bytes(),
                                    site: None,
                                });
                            } else {
                                push(Instruction::Constant {
                                    target: *slot,
                                    bits: self.bits(value.data)?,
                                    definitive: false,
                                });
                            }
                        }
                        V::Fresh(shape)
                            if matches!(
                                self.program.types().get(shape.ty),
                                Some(Type::Builtin(B::Str))
                            ) =>
                        {
                            let literal = self
                                .program
                                .node(n)
                                .and_then(|n| n.as_any().downcast_ref::<ast::StringLiteral>())
                                .ok_or_else(|| self.gap("missing saved string literal value"))?;
                            push(Instruction::String {
                                target: *slot,
                                bytes: literal.value.as_bytes().to_vec(),
                                site: Some(required(AllocationKind::Create)?),
                            });
                        }
                        V::Fresh(shape)
                            if matches!(
                                self.program.types().get(shape.ty),
                                Some(Type::Callable(_))
                            ) && direct_callee(self.program, n) =>
                        {
                            push(Instruction::Vacant(*slot))
                        }
                        V::Fresh(shape)
                            if self.value_kind(shape.ty)? == ValueKind::DirectCallable =>
                        {
                            let Some(Type::Callable(callable)) = self.program.types().get(shape.ty)
                            else {
                                unreachable!()
                            };
                            push(Instruction::Constant {
                                target: *slot,
                                bits: callable.declaration.index() as u64,
                                definitive: true,
                            });
                        }
                        V::Fresh(_) | V::Boolean(_, _) => {
                            let kind = kind(*slot)?;
                            if kind == ValueKind::Aggregate {
                                push(Instruction::Compose {
                                    target: *slot,
                                    site: required(AllocationKind::Create)?,
                                    fields: vec![],
                                    discriminant: if matches!(
                                        self.program.types().get(types[slot]),
                                        Some(Type::Enum { .. })
                                    ) {
                                        Some(self.creation_tag(block, ii, *slot, types[slot])?)
                                    } else {
                                        None
                                    },
                                    callable: self.callable_index(types[slot])?,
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
                        V::Move(source) => push(Instruction::Alias {
                            target: Place::whole(*slot),
                            source: self.place(source, &types)?,
                            definitive: None,
                        }),
                        V::Acquire { source, contract } => push(Instruction::Alias {
                            target: Place::whole(*slot),
                            source: self.place(source, &types)?,
                            definitive: Some(contract.retain),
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
                                callable: self.callable_index(*ty)?,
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
                        V::View { source, shape, .. } => {
                            push(self.view(*slot, source, shape, point, &types)?)
                        }
                    },
                    F::Assign {
                        target,
                        source,
                        effect,
                        acquired,
                    } => {
                        let target_kind = self.value_kind(self.place_type(target, &types)?)?;
                        if *acquired {
                            push(Instruction::AssignSelected {
                                receipt: self.place(target, &types)?,
                                candidates: self.assignment_candidates(target, point, &types)?,
                                source: self.place(source, &types)?,
                                alias: *effect == AssignmentEffect::Temporary
                                    || matches!(
                                        target_kind,
                                        ValueKind::Unit
                                            | ValueKind::Aggregate
                                            | ValueKind::DirectCallable
                                    )
                                    || *effect == AssignmentEffect::Produced,
                                definitive: (*effect == AssignmentEffect::Temporary)
                                    .then_some(false),
                                site: site(AllocationKind::Copy)?,
                                materialize: site(AllocationKind::Materialize)?,
                                kind: target_kind,
                            });
                        } else if *effect == AssignmentEffect::Temporary
                            || matches!(
                                target_kind,
                                ValueKind::Unit | ValueKind::Aggregate | ValueKind::DirectCallable
                            )
                            || *effect == AssignmentEffect::Produced
                        {
                            push(Instruction::Alias {
                                target: self.place(target, &types)?,
                                source: self.place(source, &types)?,
                                definitive: (*effect == AssignmentEffect::Temporary)
                                    .then_some(false),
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
                    F::Compute {
                        output,
                        computation,
                        ..
                    } => {
                        let mut inputs = vec![];
                        for operand in &computation.operands {
                            inputs.push(match operand {
                                crate::ownership::ScalarOperand::Place(p) => {
                                    ScalarInput::Place(self.place(p, &types)?)
                                }
                                crate::ownership::ScalarOperand::Bits(bits) => {
                                    ScalarInput::Bits(*bits)
                                }
                            });
                        }
                        push(Instruction::Value {
                            target: *output,
                            site: required(AllocationKind::Create)?,
                            kind: self.value_kind(computation.shape.ty)?,
                            value: Rvalue::ComputedBinary {
                                operator: computation.operator,
                                operands: inputs.try_into().unwrap(),
                                input: [
                                    self.value_kind(computation.operand_types[0])?,
                                    self.value_kind(computation.operand_types[1])?,
                                ],
                            },
                            register: n,
                        });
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
                        if self
                            .program
                            .ownership()
                            .unwrap()
                            .effects()
                            .get(callee)
                            .is_some_and(|c| c.is_async)
                        {
                            let source = block.instructions[..ii]
                                .iter()
                                .rev()
                                .find_map(|loc| match &loc.instruction {
                                    F::OpenCapture { source, .. } if loc.node == n => Some(source),
                                    _ => None,
                                })
                                .ok_or_else(|| self.gap("missing awaited capture source"))?;
                            push(Instruction::AwaitDeferred {
                                source: self.place(source, &types)?,
                                output: *output,
                            });
                        } else {
                            let mut arguments = arguments.clone();
                            if let Some(descriptor) = descriptor {
                                arguments.push(descriptor.clone());
                            }
                            push(Instruction::Call {
                                descriptor: descriptor
                                    .as_ref()
                                    .map(|p| self.place(p, &types))
                                    .transpose()?,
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
                                result: self.call_destination((bid, ii), callee)?,
                                attachments: self.attachments(callee, n)?,
                                ownership: self
                                    .call_ownership(callee, &arguments, point, &types)?,
                                allocation_context: self.allocation_context(point),
                            });
                        }
                    }
                    other => return Err(self.unsupported(n, format!("flow instruction {other:?}"))),
                }
                for evidence in self.evidence(point, &types)? {
                    push(evidence);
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
                            && r.source.body == effects.key
                            && r.mode == crate::ownership::EvolvingFlowMode::Running
                            && (r.block, r.instruction) == point
                            && r.endings.iter().any(|(when, _)|
                                self.body.proof.resources.guards.compatible(r.when, *when)
                                    .expect("sealed invocation reach"))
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
            for evidence in self.evidence((bid, None), &types)? {
                instructions.push(self.at(n, evidence));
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
                } if matches!(
                    self.program.types().get(self.place_type(source, &types)?),
                    Some(Type::Builtin(B::Str))
                ) =>
                {
                    let literal = self
                        .program
                        .node(*operand)
                        .and_then(|n| n.as_any().downcast_ref::<ast::StringLiteral>())
                        .ok_or_else(|| self.gap("missing decoded string pattern"))?;
                    Terminator::StringEqual {
                        source: self.place(source, &types)?,
                        bytes: literal.value.as_bytes().to_vec(),
                        yes: yes.target,
                        no: no.target,
                    }
                }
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
                crate::ownership::Terminator::Exit { value: Some(value), .. }
                    if !matches!(return_kind, ValueKind::Aggregate | ValueKind::Unit | ValueKind::DirectCallable) =>
                    Terminator::ReturnScalar { value: *value, kind: return_kind, layout: return_layout },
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
        let deferred = if effects.is_async {
            Some(self.deferred_function(&types, &blocks)?)
        } else {
            None
        };
        Ok(Function {
            entry_metadata: self.entry_metadata(&types)?,
            deferred,
            access: AccessContract { acquisitions },
            key: effects.key.clone(),
            entry: effects.graph.entry,
            parameters: effects.parameters.iter().map(|p| p.slot).collect(),
            descriptor: effects
                .parameters
                .iter()
                .find(|p| p.descriptor)
                .map(|p| p.slot),
            ownership_inputs: self.ownership_inputs(&effects.key),
            slots: types.keys().next_back().map(|s| s.0 + 1).unwrap_or(0),
            allocations,
            prologue,
            resource_slots: resources.len(),
            resources,
            requirements: self.requirements(self.plan),
            requirement_resources: self
                .requirements(self.plan)
                .iter()
                .enumerate()
                .map(|(id, required)| {
                    let r = &self.plan.reservations[*required];
                    let size = match &r.size {
                        crate::memory::AddressSize::Known(n) => CallbackSize::Fixed(*n),
                        crate::memory::AddressSize::Capacity(
                            crate::memory::RegionCapacity::Fixed(s),
                        ) => CallbackSize::Fixed(s.bytes),
                        crate::memory::AddressSize::Capacity(
                            crate::memory::RegionCapacity::Inherited { fallback },
                        ) => CallbackSize::CallerCapacity {
                            fallback: fallback.map(|s| s.bytes),
                        },
                    };
                    CallbackResource {
                        id,
                        size,
                        alignment: r.alignment,
                        tail: r.forbidden_tail,
                    }
                })
                .collect(),
            blocks,
            return_kind,
            return_layout,
        })
    }
}

fn include_finalizers(
    ownership: &crate::ownership::OwnershipInfo,
    ty: TypeId,
    types: &mut BTreeSet<TypeId>,
    keys: &mut Vec<BodyKey>,
    queue: &mut VecDeque<usize>,
) {
    let mut pending = vec![ty];
    while let Some(ty) = pending.pop() {
        if !types.insert(ty) {
            continue;
        }
        if let Some(contract) = ownership.effects().finalizer(ty) {
            pending.extend(contract.children.values().copied());
            pending.extend(contract.element);
            if let Some(key) = &contract.cleanup {
                if !keys.contains(key) {
                    keys.push(key.clone());
                    queue.push_back(keys.len() - 1);
                }
            }
        }
    }
}
