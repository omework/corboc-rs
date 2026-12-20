//! Index/protocol/control inference over already indexed syntax and semantic data.
use crate::{
    ast::{self, Identified, NodeId},
    symbol::SymbolId,
    types::{
        MemberTable, Type, TypeId,
        inference::{InputKind, Session},
    },
};
use std::collections::{HashMap, HashSet};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexTyping {
    pub node_id: NodeId,
    pub receiver: TypeId,
    pub index: TypeId,
    pub result: TypeId,
    pub method: Option<SymbolId>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AwaitTyping {
    pub node_id: NodeId,
    pub future: TypeId,
    pub result: TypeId,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ValueTable {
    pub(crate) indices: HashMap<NodeId, IndexTyping>,
    /// A range syntax node links to the ordinary call built in the AST. All
    /// types, contracts and substitutions remain in the shared CallTable.
    pub(crate) range_calls: HashMap<NodeId, NodeId>,
    pub(crate) awaits: HashMap<NodeId, AwaitTyping>,
    pub(crate) complete: bool,
    pub(crate) assignments: HashMap<NodeId, AssignmentTyping>,
    pub(crate) variants: HashMap<NodeId, SymbolId>,
    pub(crate) place_members: HashMap<NodeId, SymbolId>,
    pub(crate) constrained: HashSet<NodeId>,
    pub(crate) bindings: HashMap<NodeId, TypeId>,
    pub(crate) questions: HashMap<NodeId, QuestionTyping>,
    pub(crate) iterations: HashMap<NodeId, IterationTyping>,
    pub(crate) with_views: HashMap<NodeId, TypeId>,
    pub(crate) initializations: HashMap<NodeId, InitializationTyping>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitializationTyping {
    pub node_id: NodeId,
    pub ty: TypeId,
    pub value: NodeId,
    pub operator: ast::AssignmentOperatorKind,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionTyping {
    /// Validated enclosing result type for ordinary propagation.
    pub propagation: Option<TypeId>,
    pub node_id: NodeId,
    pub source: TypeId,
    pub value: TypeId,
    pub success: SymbolId,
    pub failure: SymbolId,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IterationTyping {
    pub node_id: NodeId,
    pub source: TypeId,
    pub element: TypeId,
    pub iter: Option<SymbolId>,
    pub next: Option<SymbolId>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignmentTyping {
    pub node_id: NodeId,
    pub target: TypeId,
    pub value: NodeId,
    pub operator: ast::AssignmentOperatorKind,
}
impl ValueTable {
    pub fn range_call(&self, node: NodeId) -> Option<NodeId> {
        self.range_calls.get(&node).copied()
    }

    pub fn awaiting(&self, node: NodeId) -> Option<&AwaitTyping> {
        self.awaits.get(&node)
    }
    pub fn initialization(&self, node: NodeId) -> Option<&InitializationTyping> {
        self.initializations.get(&node)
    }
    pub fn with_view(&self, node: NodeId) -> Option<TypeId> {
        self.with_views.get(&node).copied()
    }
    pub fn variant(&self, node: NodeId) -> Option<SymbolId> {
        self.variants.get(&node).copied()
    }
    pub fn place_member(&self, node: NodeId) -> Option<SymbolId> {
        self.place_members.get(&node).copied()
    }
    pub fn assignment(&self, node: NodeId) -> Option<&AssignmentTyping> {
        self.assignments.get(&node)
    }
    pub fn binding(&self, node: NodeId) -> Option<TypeId> {
        self.bindings.get(&node).copied()
    }
    pub fn question(&self, node: NodeId) -> Option<&QuestionTyping> {
        self.questions.get(&node)
    }
    pub fn iteration(&self, node: NodeId) -> Option<&IterationTyping> {
        self.iterations.get(&node)
    }
    pub fn index(&self, node: NodeId) -> Option<&IndexTyping> {
        self.indices.get(&node)
    }
    pub fn indices(&self) -> impl ExactSizeIterator<Item = &IndexTyping> {
        self.indices.values()
    }
}
/// Finalize the syntax protocol using the already resolved invocation. This
/// checks only range argument categories; ownership and method contracts use
/// the same resources and machinery as any other call.
pub(crate) fn range_calls(
    s: &Session<'_>,
    calls: &super::CallTable,
    output: &mut ValueTable,
) -> Result<(), (NodeId, String)> {
    let mut nodes: Vec<_> = s.inputs.keys().copied().collect();
    nodes.sort();
    for node in nodes {
        if !s.includes(node) {
            continue;
        }
        let Some(range) = s
            .program
            .node(node)
            .unwrap()
            .as_any()
            .downcast_ref::<ast::RangeAccessExpression>()
        else {
            continue;
        };
        let call_node = id(&range.call);
        let Some(call) = calls.get(call_node) else {
            continue;
        };
        if calls.byte_range(call_node).is_none()
            && !s
                .program
                .signature_of(call.declaration)
                .is_some_and(|signature| signature.receiver.is_some())
        {
            return Err((node, "range requires an instance method".into()));
        }
        for (argument, &ty) in range.call.arguments.iter().zip(&call.parameters) {
            if !integer(s.types.get(ty).unwrap()) && !super::inference::dependent(&s.types, ty) {
                return Err((
                    id(&argument.value),
                    "range endpoints must be integers".into(),
                ));
            }
        }
        output.range_calls.insert(node, call_node);
    }
    for (&node, _) in &calls.byte_ranges {
        let call = calls.get(node).unwrap();
        for &ty in &call.parameters {
            if !integer(s.types.get(ty).unwrap()) && !super::inference::dependent(&s.types, ty) {
                return Err((node, "range endpoints must be integers".into()));
            }
        }
    }
    Ok(())
}

pub(crate) fn constrain(
    s: &mut Session<'_>,
    members: &mut MemberTable,
    output: &mut ValueTable,
) -> Result<bool, (NodeId, String)> {
    let mut changed = control(s, members, output)?;
    for node in s.program.node_ids() {
        if !s.includes(node)
            || s.program.is_active(node) == Some(false)
            || !s
                .program
                .node(node)
                .unwrap()
                .as_any()
                .is::<ast::YieldInstruction>()
        {
            continue;
        }
        let mut parent = s.program.parent(node);
        let mut asynchronous = false;
        while let Some(p) = parent {
            if s.program
                .node(p)
                .unwrap()
                .as_any()
                .is::<ast::ClosureExpression>()
            {
                break;
            }
            if let Some(sig) = s.program.signature_of(p) {
                asynchronous = sig.is_async;
                break;
            }
            parent = s.program.parent(p);
        }
        if !asynchronous {
            return Err((node, "yield requires an async body".into()));
        }
    }

    let mut nodes: Vec<_> = s.inputs.keys().copied().collect();
    nodes.sort();
    for node in nodes {
        if let Some(awaited) = s
            .program
            .node(node)
            .unwrap()
            .as_any()
            .downcast_ref::<ast::AwaitExpression>()
        {
            let operand = id(&*awaited.operand);
            let mut parent = s.program.parent(node);
            let mut asynchronous = false;
            while let Some(p) = parent {
                if s.program
                    .node(p)
                    .unwrap()
                    .as_any()
                    .is::<ast::ClosureExpression>()
                {
                    break;
                }
                if let Some(signature) = s.program.signature_of(p) {
                    asynchronous = signature.is_async;
                    break;
                }
                parent = s.program.parent(p);
            }
            if !asynchronous {
                return Err((node, "await requires an async body".into()));
            }
            if !matches!(s.inputs[&node].kind, InputKind::Linked(_)) {
                if let Some(result) = s.graph.future_result(s.inputs[&operand].slot, &s.types) {
                    s.unify(result, s.inputs[&node].slot, node);
                    s.inputs.get_mut(&node).unwrap().kind = InputKind::Linked(vec![operand]);
                    changed = true;
                } else if let Some(ty) = s.graph.resolve(s.inputs[&operand].slot, &mut s.types) {
                    if !matches!(s.types.get(ty), Some(Type::Parameter { .. })) {
                        return Err((node, "await requires a future".into()));
                    }
                }
            }
            if let Some(future) = s.graph.resolve(s.inputs[&operand].slot, &mut s.types) {
                if let Some(Type::Future(c)) = s.types.get(future) {
                    output.awaits.insert(
                        node,
                        AwaitTyping {
                            node_id: node,
                            future,
                            result: c.return_type,
                        },
                    );
                }
            }
            continue;
        }
        let Some(index) = s
            .program
            .node(node)
            .unwrap()
            .as_any()
            .downcast_ref::<ast::IndexExpression>()
        else {
            continue;
        };
        if output.indices.contains_key(&node) {
            continue;
        }
        let receiver = id(&*index.receiver);
        let position = id(&*index.index);
        let Some(owner) = s.graph.resolve(s.inputs[&receiver].slot, &mut s.types) else {
            continue;
        };
        let usize = s.builtin(ast::BuiltinTypeKind::Usize);
        let (result, method) = if let Some(Type::Sequence(element)) = s.types.get(owner) {
            (*element, None)
        } else {
            let Some(member) = super::member_ops::select_named(
                s,
                members,
                node,
                node,
                receiver,
                "index",
                &[],
                owner,
            )
            .map_err(|e| (node, format!("{e:?}")))?
            else {
                continue;
            };
            let signature = member
                .signature
                .as_ref()
                .ok_or((node, "index must be an instance method".into()))?;
            let (c, _) = crate::callable_resolver::interface(s, signature, Some(receiver), &[])
                .map_err(|e| (node, format!("{e:?}")))?;
            if !c.generic_parameters.is_empty() || c.parameters != vec![usize] || c.is_async {
                return Err((
                    node,
                    "index must have signature index(self, position: usize) with a result type"
                        .into(),
                ));
            }
            (c.return_type, Some(member.symbol))
        };
        let expected = s.graph.known(usize);
        s.unify(expected, s.inputs[&position].slot, position);
        let expected = s.graph.known(result);
        s.unify(expected, s.inputs[&node].slot, node);
        s.inputs.get_mut(&node).unwrap().kind = InputKind::Linked(vec![receiver, position]);
        output.indices.insert(
            node,
            IndexTyping {
                node_id: node,
                receiver: owner,
                index: usize,
                result,
                method,
            },
        );
        changed = true;
    }
    Ok(changed)
}
pub(crate) fn validate(
    s: &mut Session<'_>,
    output: &mut ValueTable,
) -> Result<(), (NodeId, String)> {
    for iteration in output.iterations.values() {
        if iteration.iter.is_none()
            && !super::inference::dependent(&s.types, iteration.element)
            && !integer(s.types.get(iteration.element).unwrap())
        {
            return Err((
                iteration.node_id,
                "range endpoints must have the same integer type".into(),
            ));
        }
    }
    for assignment in output.assignments.values() {
        use ast::{AssignmentOperatorKind as A, BinaryOperatorKind as B};
        let kind = match assignment.operator {
            A::Assign | A::Temporary => continue,
            A::Add => B::Add,
            A::Subtract => B::Subtract,
            A::Multiply => B::Multiply,
            A::Divide => B::Divide,
            A::Remainder => B::Remainder,
            A::BitwiseAnd => B::BitwiseAnd,
            A::BitwiseOr => B::BitwiseOr,
            A::BitwiseXor => B::BitwiseXor,
            A::ShiftLeft => B::ShiftLeft,
            A::ShiftRight => B::ShiftRight,
        };
        let Some(rhs) = s
            .graph
            .resolve(s.inputs[&assignment.value].slot, &mut s.types)
        else {
            continue;
        };
        if let (Some(Type::Builtin(a)), Some(Type::Builtin(b))) =
            (s.types.get(assignment.target), s.types.get(rhs))
        {
            if !super::operations::valid(super::OperatorKind::Binary(kind), &[*a, *b]) {
                return Err((
                    assignment.node_id,
                    "invalid operands for compound assignment".into(),
                ));
            }
        } else if !super::inference::dependent(&s.types, assignment.target)
            && !super::inference::dependent(&s.types, rhs)
        {
            return Err((
                assignment.node_id,
                "compound assignment needs an operator capability".into(),
            ));
        }
    }
    output.complete = true;
    Ok(())
}
fn id<T: Identified + ?Sized>(v: &T) -> NodeId {
    v.node_id().unwrap()
}

fn integer(ty: &Type) -> bool {
    use ast::BuiltinTypeKind as B;
    matches!(
        ty,
        Type::Builtin(
            B::U8
                | B::U16
                | B::U32
                | B::U64
                | B::Usize
                | B::I8
                | B::I16
                | B::I32
                | B::I64
                | B::Isize
        )
    )
}
fn provide(
    s: &mut Session<'_>,
    output: &mut ValueTable,
    name: NodeId,
    ty: TypeId,
) -> Result<(), (NodeId, String)> {
    let symbol = s
        .program
        .declared_symbols(name)
        .and_then(|v| v.first())
        .copied()
        .or_else(|| {
            s.program
                .parent(name)
                .and_then(|p| s.program.declared_symbols(p))
                .and_then(|v| v.first())
                .copied()
        })
        .or_else(|| s.program.symbol_of(name))
        .ok_or((name, "missing binding symbol".into()))?;
    let slot = *s.symbols.entry(symbol).or_insert_with(|| s.graph.unknown());
    let known = s.graph.known(ty);
    s.unify(known, slot, name);
    s.provided.insert(symbol, (name, slot));
    output.bindings.insert(name, ty);
    s.add_node(name, ty);
    Ok(())
}
fn result_type(s: &mut Session<'_>, mut node: NodeId) -> Option<TypeId> {
    while let Some(p) = s.program.parent(node) {
        node = p;
        let any = s.program.node(node)?.as_any();
        if any.is::<ast::ClosureExpression>() {
            return s
                .graph
                .callable_parts(s.inputs[&node].slot, &s.types)
                .and_then(|(_, _, slot)| s.graph.resolve(slot, &mut s.types));
        }
        if any.is::<ast::ConstructorDefinition>() {
            return Some(s.types.intern(Type::Unit).unwrap());
        }
        if any.is::<ast::FunctionDefinition>() || any.is::<ast::MethodDefinition>() {
            let ty = s
                .program
                .signature_of(node)?
                .return_type
                .unwrap_or_else(|| s.types.intern(Type::Unit).unwrap());
            return Some(s.contextual_type(ty));
        }
    }
    None
}
fn expect(s: &mut Session<'_>, node: NodeId, ty: TypeId) {
    let known = s.graph.known(ty);
    s.unify(known, s.inputs[&node].slot, node);
}
fn control(
    s: &mut Session<'_>,
    members: &mut MemberTable,
    output: &mut ValueTable,
) -> Result<bool, (NodeId, String)> {
    let mut changed = false;
    let program = s.program;
    for node in program.node_ids() {
        if program.is_active(node) != Some(true)
            || !s.includes(node)
            || output.constrained.contains(&node)
        {
            continue;
        }
        let any = program.node(node).unwrap().as_any();
        if let Some(variable) = any.downcast_ref::<ast::VariableDeclaration>() {
            if !matches!(
                variable.operator.kind,
                ast::AssignmentOperatorKind::Assign | ast::AssignmentOperatorKind::Temporary
            ) {
                return Err((node, "declaration requires = or :=".into()));
            }
            let value = id(&variable.initializer);
            let Some(ty) = s.graph.resolve(s.inputs[&value].slot, &mut s.types) else {
                continue;
            };
            output.initializations.insert(
                node,
                InitializationTyping {
                    node_id: node,
                    ty,
                    value,
                    operator: variable.operator.kind,
                },
            );
        } else if let Some(enumeration) = any.downcast_ref::<ast::EnumDefinition>() {
            let annotated = enumeration
                .variants
                .iter()
                .filter(|v| v.question.is_some())
                .count();
            if annotated > 0 && (annotated != 1 || enumeration.variants.len() != 2) {
                return Err((
                    node,
                    "#(?) requires exactly two variants and one annotated variant".into(),
                ));
            }
        } else if let Some(q) = any.downcast_ref::<ast::QuestionExpression>() {
            let operand = id(&*q.operand);
            let Some(source) = s.graph.resolve(s.inputs[&operand].slot, &mut s.types) else {
                continue;
            };
            if matches!(s.types.get(source), Some(Type::Parameter { .. })) {
                continue;
            }
            let (success, failure, payload, fail_payload) = question_parts(s, node, source)?;
            let value = payload_type(s, &payload);
            expect(s, node, value);
            s.inputs.get_mut(&node).unwrap().kind = InputKind::Linked(vec![operand]);
            let mut propagation = None;
            match &q.suffix.action {
                ast::QuestionAction::Propagate => {
                    let Some(target) = result_type(s, node) else {
                        continue;
                    };
                    let (_, _, _, target_payload) = question_parts(s, node, target)?;
                    propagation = Some(target);
                    if s.types.get(source).unwrap().symbol()
                        != s.types.get(target).unwrap().symbol()
                    {
                        return Err((node,"propagated failure variant is incompatible with the enclosing return type".into()));
                    }
                    if fail_payload != target_payload {
                        return Err((node, "propagated failure payload must match the declared error type; construct and return the destination error explicitly".into()));
                    }
                }
                ast::QuestionAction::Return { value } => {
                    if let Some(expected) = result_type(s, node) {
                        if let Some(value) = value {
                            expect(s, id(&**value), expected);
                        } else {
                            let unit = s.types.intern(Type::Unit).unwrap();
                            if expected != unit {
                                return Err((
                                    node,
                                    "return without a value requires a Unit result".into(),
                                ));
                            }
                        }
                    } else {
                        continue;
                    }
                }
                _ => {}
            }
            output.questions.insert(
                node,
                QuestionTyping {
                    propagation,
                    node_id: node,
                    source,
                    value,
                    success,
                    failure,
                },
            );
        } else if let Some(c) = any.downcast_ref::<ast::LetCondition>() {
            let call = id(&c.call);
            let Some(source) = s.graph.resolve(s.inputs[&call].slot, &mut s.types) else {
                continue;
            };
            if matches!(s.types.get(source), Some(Type::Parameter { .. })) {
                continue;
            }
            let (success, failure, payload, _) = question_parts(s, node, source)?;
            let value = payload_type(s, &payload);
            provide(s, output, id(&c.binding), value)?;
            s.add_node(node, value);
            output.questions.insert(
                node,
                QuestionTyping {
                    propagation: None,
                    node_id: node,
                    source,
                    value,
                    success,
                    failure,
                },
            );
        } else if let Some(binding) = any.downcast_ref::<ast::PartialWithBinding>() {
            let symbol = program
                .symbol_of(node)
                .ok_or((node, "with target is unresolved".into()))?;
            let base = s
                .symbols
                .get(&symbol)
                .and_then(|&slot| s.graph.resolve(slot, &mut s.types))
                .or_else(|| s.base_symbols.get(&symbol).copied())
                .or_else(|| program.type_of_symbol(symbol));
            let Some(base) = base else {
                continue;
            };
            let base = s.contextual_type(base);
            let partial = super::PartialTypeSignature {
                node_id: node,
                base,
                fields: id(&binding.fields),
            };
            let selected = super::selection::resolve_selection(
                program,
                &mut s.types,
                &mut members.selections,
                partial,
            )
            .map_err(|errors| {
                (
                    node,
                    errors
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join("; "),
                )
            })?;
            let Some(selected) = selected else {
                continue;
            };
            output.with_views.insert(node, selected);
        } else if let Some(f) = any.downcast_ref::<ast::ForInstruction>() {
            let (source, element, iter, next) = match &f.iterator {
                ast::ForIterator::Range(range) => {
                    let a = id(&range.start);
                    let b = id(&range.end);
                    let symbol = program.declared_symbols(id(&f.binding)).unwrap()[0];
                    let slot = *s.symbols.entry(symbol).or_insert_with(|| s.graph.unknown());
                    s.unify(slot, s.inputs[&a].slot, node);
                    if s.provided.insert(symbol, (id(&f.binding), slot)).is_none() {
                        changed = true;
                    }

                    s.unify(s.inputs[&a].slot, s.inputs[&b].slot, node);
                    let Some(element) = s.graph.resolve(s.inputs[&a].slot, &mut s.types) else {
                        continue;
                    };
                    (element, element, None, None)
                }
                ast::ForIterator::Expression(expr) => {
                    let receiver = id(expr);
                    let Some(source) = s.graph.resolve(s.inputs[&receiver].slot, &mut s.types)
                    else {
                        continue;
                    };
                    let Some(iter) = protocol(s, members, node, receiver, source, "iter")? else {
                        continue;
                    };
                    let Some(next) = protocol(s, members, node, receiver, iter.1, "next")? else {
                        continue;
                    };
                    if matches!(s.types.get(next.1), Some(Type::Parameter { .. })) {
                        continue;
                    }
                    let (_, _, payload, _) = question_parts(s, node, next.1)?;
                    (
                        source,
                        payload_type(s, &payload),
                        Some(iter.0),
                        Some(next.0),
                    )
                }
            };
            provide(s, output, id(&f.binding), element)?;
            output.iterations.insert(
                node,
                IterationTyping {
                    node_id: node,
                    source,
                    element,
                    iter,
                    next,
                },
            );
        } else if let Some(m) = any.downcast_ref::<ast::MatchInstruction>() {
            let Some(ty) = s.graph.resolve(s.inputs[&id(&m.value)].slot, &mut s.types) else {
                continue;
            };
            if matches!(s.types.get(ty), Some(Type::Parameter { .. })) {
                continue;
            }
            for arm in &m.arms {
                pattern(s, output, &arm.pattern, ty)?;
            }
        } else if let Some(c) = any.downcast_ref::<ast::IfInstruction>() {
            if let ast::Condition::Expression(expr) = &c.condition {
                let bool = s.builtin(ast::BuiltinTypeKind::Bool);
                expect(s, id(expr), bool);
            }
        } else if let Some(c) = any.downcast_ref::<ast::WhileInstruction>() {
            if let ast::Condition::Expression(expr) = &c.condition {
                let bool = s.builtin(ast::BuiltinTypeKind::Bool);
                expect(s, id(expr), bool);
            }
        } else if let Some(assignment) = any.downcast_ref::<ast::Assignment>() {
            let place = &assignment.target;
            let base = program
                .symbol_of(id(place))
                .ok_or((node, "missing assignment target binding".into()))?;
            let slot = if let Some(&slot) = s.symbols.get(&base) {
                slot
            } else if let Some(&ty) = s.base_symbols.get(&base) {
                s.graph.known(ty)
            } else {
                continue;
            };
            if place.projections.is_empty() {
                // Connect the target before defaults, even if a local variable
                // still has an unresolved initializer type.
                let rhs = s.inputs[&id(&assignment.value)].slot;
                if !matches!(
                    assignment.operator.kind,
                    ast::AssignmentOperatorKind::ShiftLeft
                        | ast::AssignmentOperatorKind::ShiftRight
                ) {
                    s.unify(slot, rhs, node);
                }
            }
            let Some(mut target) = s.graph.resolve(slot, &mut s.types) else {
                continue;
            };
            for projection in &place.projections {
                match projection {
                    ast::PlaceProjection::Field(field) => {
                        let member = super::member_ops::select_named(
                            s,
                            members,
                            id(field),
                            id(&field.name),
                            id(place),
                            &field.name.text,
                            &[],
                            target,
                        )
                        .map_err(|e| (node, format!("{e:?}")))?
                        .ok_or((node, "unresolved field assignment target".into()))?;
                        output.place_members.insert(id(field), member.symbol);
                        target = member
                            .ty
                            .ok_or((node, "cannot assign to a method".into()))?;
                        s.add_node(id(&field.name), target);
                        s.add_node(id(field), target);
                    }
                    ast::PlaceProjection::Index(index) => {
                        let usize = s.builtin(ast::BuiltinTypeKind::Usize);
                        expect(s, id(&index.index), usize);
                        let receiver = target;
                        target = if let Some(Type::Sequence(element)) = s.types.get(target) {
                            let result = *element;
                            output.indices.insert(
                                id(index),
                                IndexTyping {
                                    node_id: id(index),
                                    receiver,
                                    index: usize,
                                    result,
                                    method: None,
                                },
                            );
                            result
                        } else {
                            let member = super::member_ops::select_named(
                                s,
                                members,
                                id(index),
                                id(index),
                                id(place),
                                "index",
                                &[],
                                target,
                            )
                            .map_err(|e| (node, format!("{e:?}")))?
                            .ok_or((node, "unresolved index assignment target".into()))?;
                            let sig = member
                                .signature
                                .as_ref()
                                .ok_or((node, "index must be an instance method".into()))?;
                            if sig.parameters.len() != 1
                                || sig.parameters[0].ty.type_id() != Some(usize)
                                || !sig.generic_parameters.is_empty()
                            {
                                return Err((node, "invalid index method signature".into()));
                            }
                            let result = sig
                                .return_type
                                .unwrap_or_else(|| s.types.intern(Type::Unit).unwrap());
                            output.indices.insert(
                                id(index),
                                IndexTyping {
                                    node_id: id(index),
                                    receiver,
                                    index: usize,
                                    result,
                                    method: Some(member.symbol),
                                },
                            );
                            result
                        };
                        s.add_node(id(index), target);
                    }
                }
            }
            if !matches!(
                assignment.operator.kind,
                ast::AssignmentOperatorKind::ShiftLeft | ast::AssignmentOperatorKind::ShiftRight
            ) {
                expect(s, id(&assignment.value), target);
            }
            s.add_node(id(place), target);
            output.assignments.insert(
                node,
                AssignmentTyping {
                    node_id: node,
                    target,
                    value: id(&assignment.value),
                    operator: assignment.operator.kind,
                },
            );
        } else if let Some(ret) = any.downcast_ref::<ast::ReturnInstruction>() {
            if ret.value.is_some() {
                let mut enclosing = program.parent(node);
                while let Some(parent) = enclosing {
                    if program
                        .node(parent)
                        .unwrap()
                        .as_any()
                        .is::<ast::ClosureExpression>()
                    {
                        break;
                    }
                    if program.signature_of(parent).is_some() {
                        if program.constructor_of(parent).is_some() {
                            return Err((node, "constructor returns its initialized self implicitly; use return; without a value".into()));
                        }
                        break;
                    }
                    enclosing = program.parent(parent);
                }
            }

            if let Some(expected) = result_type(s, node) {
                if let Some(value) = &ret.value {
                    expect(s, id(value), expected);
                } else {
                    let unit = s.types.intern(Type::Unit).unwrap();
                    if expected != unit {
                        return Err((
                            node,
                            "return requires a value of the declared result type".into(),
                        ));
                    }
                }
            } else {
                continue;
            }
        } else if let Some(block) = any.downcast_ref::<ast::Block>() {
            let named = program.parent(node).is_some_and(|p| {
                let a = program.node(p).unwrap().as_any();
                a.is::<ast::FunctionDefinition>()
                    || a.is::<ast::MethodDefinition>()
                    || a.is::<ast::ConstructorDefinition>()
            });
            if !named {
                continue;
            }
            if let Some(tail) = &block.tail {
                if let Some(expected) = result_type(s, node) {
                    expect(s, id(&**tail), expected);
                }
            }
        } else {
            continue;
        }
        output.constrained.insert(node);
        changed = true;
    }
    Ok(changed)
}
fn protocol(
    s: &mut Session<'_>,
    members: &mut MemberTable,
    node: NodeId,
    receiver: NodeId,
    owner: TypeId,
    name: &str,
) -> Result<Option<(SymbolId, TypeId)>, (NodeId, String)> {
    let Some(member) =
        super::member_ops::select_named(s, members, node, node, receiver, name, &[], owner)
            .map_err(|e| (node, format!("{e:?}")))?
    else {
        return Ok(None);
    };
    let signature = member
        .signature
        .as_ref()
        .ok_or((node, format!("{name} must be an instance method")))?;
    if !signature.parameters.is_empty()
        || !signature.generic_parameters.is_empty()
        || signature.is_async
    {
        return Err((
            node,
            format!("{name} requires a synchronous zero-argument instance method"),
        ));
    }
    // The next receiver is the value produced by iter, not the original source
    // expression; select_named already specializes self to that exact owner.
    let result = signature
        .return_type
        .unwrap_or_else(|| s.types.intern(Type::Unit).unwrap());
    let result = s.contextual_type(result);
    Ok(Some((member.symbol, result)))
}
fn question_parts(
    s: &mut Session<'_>,
    node: NodeId,
    ty: TypeId,
) -> Result<(SymbolId, SymbolId, Vec<TypeId>, Vec<TypeId>), (NodeId, String)> {
    let Some(Type::Enum { symbol, arguments }) = s.types.get(ty).cloned() else {
        return Err((
            node,
            "question/let/next requires a two-variant enum with one #(?) variant".into(),
        ));
    };
    let definition = s
        .program
        .declaration(symbol)
        .unwrap()
        .as_any()
        .downcast_ref::<ast::EnumDefinition>()
        .unwrap();
    if definition.variants.len() != 2
        || definition
            .variants
            .iter()
            .filter(|v| v.question.is_some())
            .count()
            != 1
    {
        return Err((
            node,
            "question enum must have exactly two variants and one #(?) annotation".into(),
        ));
    }
    let data = s.program.symbols().symbol(symbol).unwrap();
    let mut env = super::Substitution::default();
    for (&formal, actual) in data.generic_parameters.iter().zip(arguments) {
        env.insert(formal, actual);
    }
    let mut values = vec![];
    for variant in &definition.variants {
        let symbol = s.program.declared_symbols(id(variant)).unwrap()[0];
        let signature = s.program.signatures().variant(symbol).unwrap();
        let payload = signature
            .payload
            .iter()
            .map(|&t| {
                env.apply_inner(&mut s.types, t, &mut HashMap::new())
                    .map_err(|e| (node, e.to_string()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        values.push((symbol, variant.question.is_some(), payload));
    }
    if values[0].1 {
        values.swap(0, 1);
    }
    let failure = values.pop().unwrap();
    let success = values.pop().unwrap();
    Ok((success.0, failure.0, success.2, failure.2))
}
fn payload_type(s: &mut Session<'_>, payload: &[TypeId]) -> TypeId {
    match payload {
        [] => s.types.intern(Type::Unit).unwrap(),
        [one] => *one,
        _ => s.types.intern(Type::Tuple(payload.to_vec())).unwrap(),
    }
}
fn pattern(
    s: &mut Session<'_>,
    output: &mut ValueTable,
    p: &ast::Pattern,
    ty: TypeId,
) -> Result<(), (NodeId, String)> {
    let node = id(p);
    s.add_node(node, ty);
    match p {
        ast::Pattern::Wildcard(_) => {}
        ast::Pattern::Binding(b) => provide(s, output, id(&b.name), ty)?,
        ast::Pattern::Literal(p) => literal_pattern(s, &p.literal, ty, node, false)?,
        ast::Pattern::Negative(p) => {
            let integer = matches!(p.literal, ast::NumericLiteral::Integer(_));
            let valid = match s.types.get(ty) {
                Some(Type::Builtin(
                    ast::BuiltinTypeKind::I8
                    | ast::BuiltinTypeKind::I16
                    | ast::BuiltinTypeKind::I32
                    | ast::BuiltinTypeKind::I64
                    | ast::BuiltinTypeKind::Isize,
                )) => integer,
                Some(Type::Builtin(ast::BuiltinTypeKind::F32 | ast::BuiltinTypeKind::F64)) => {
                    !integer
                }
                _ => false,
            };
            if !valid {
                return Err((node, "negative pattern type mismatch".into()));
            }
            s.add_node(id(&p.literal), ty);
        }
        ast::Pattern::Variant(p) => {
            let Some(Type::Enum { symbol, arguments }) = s.types.get(ty).cloned() else {
                return Err((node, "variant pattern requires an enum value".into()));
            };
            let data = s.program.symbols().symbol(symbol).unwrap();
            let name = &p.path.segments.last().unwrap().name.text;
            let variant = s
                .program
                .symbols()
                .lookup_local(data.member_scope.unwrap(), name)
                .ok_or((node, "unknown enum variant".into()))?;
            if s.program
                .symbol_of(node)
                .is_some_and(|bound| bound != variant)
            {
                return Err((node, "variant belongs to a different enum".into()));
            }
            output.variants.insert(node, variant);
            let signature = s
                .program
                .signatures()
                .variant(variant)
                .ok_or((node, "pattern name is not an enum variant".into()))?;
            if signature.payload.len() != p.arguments.len() {
                return Err((node, "variant pattern payload arity mismatch".into()));
            }
            let mut env = super::Substitution::default();
            for (&formal, actual) in data.generic_parameters.iter().zip(arguments) {
                env.insert(formal, actual);
            }
            for (p, &t) in p.arguments.iter().zip(&signature.payload) {
                let t = env
                    .apply_inner(&mut s.types, t, &mut HashMap::new())
                    .map_err(|e| (node, e.to_string()))?;
                pattern(s, output, p, t)?;
            }
        }
    }
    Ok(())
}
fn literal_pattern(
    s: &mut Session<'_>,
    literal: &ast::Literal,
    ty: TypeId,
    node: NodeId,
    _negative: bool,
) -> Result<(), (NodeId, String)> {
    let valid = match literal {
        ast::Literal::Integer(_) => integer(s.types.get(ty).unwrap()),
        ast::Literal::Float(_) => matches!(
            s.types.get(ty),
            Some(Type::Builtin(
                ast::BuiltinTypeKind::F32 | ast::BuiltinTypeKind::F64
            ))
        ),
        ast::Literal::Boolean(_) => matches!(
            s.types.get(ty),
            Some(Type::Builtin(ast::BuiltinTypeKind::Bool))
        ),
        ast::Literal::Character(_) => matches!(
            s.types.get(ty),
            Some(Type::Builtin(ast::BuiltinTypeKind::Char))
        ),
        ast::Literal::String(_) => matches!(
            s.types.get(ty),
            Some(Type::Builtin(ast::BuiltinTypeKind::Str))
        ),
    };
    if !valid {
        return Err((node, "literal pattern type mismatch".into()));
    }
    s.add_node(id(literal), ty);
    Ok(())
}
