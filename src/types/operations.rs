//! Shared builtin operator constraints and proof materialization over saved data.
use crate::{
    ast::{BinaryOperatorKind as Bin, BuiltinTypeKind as B, NodeId, UnaryOperatorKind as Un},
    operator_typer::{OperatorTypeError, OperatorTypeErrorKind},
    types::{
        DeferredOperator, OperatorInput, OperatorKind, OperatorTypeTable, OperatorTyping,
        PendingExpression, PendingOperator, Type,
        inference::{InputKind, Session},
    },
};
use std::collections::HashSet;
pub(crate) fn constrain_all(session: &mut Session<'_>) {
    let mut inputs: Vec<_> = session
        .inputs
        .iter()
        .filter_map(|(&n, input)| {
            if !session.includes(n) {
                return None;
            }
            if let InputKind::Operator(op) = &input.kind {
                Some((n, op.clone()))
            } else {
                None
            }
        })
        .collect();
    inputs.sort_by_key(|(n, _)| *n);
    for (node, input) in inputs {
        constrain(session, node, &input);
    }
}
pub(crate) fn refine(
    session: &mut Session<'_>,
) -> Result<OperatorTypeTable, Vec<OperatorTypeError>> {
    let program = session.program;
    let mut operators: Vec<_> = session
        .inputs
        .iter()
        .filter_map(|(&node, input)| {
            if !session.includes(node) {
                return None;
            }
            if let InputKind::Operator(operator) = &input.kind {
                Some((node, operator.clone()))
            } else {
                None
            }
        })
        .collect();
    operators.sort_by_key(|(node, _)| *node);
    for (node, input) in &operators {
        let arity = match input.kind {
            OperatorKind::Unary(_) => 1,
            OperatorKind::Binary(_) => 2,
        };
        if input.operands.len() != arity
            || program.node(input.operator).is_none()
            || input
                .operands
                .iter()
                .any(|operand| !session.inputs.contains_key(operand))
        {
            return Err(vec![OperatorTypeError {
                node_id: *node,
                span: program.node(*node).unwrap().span(),
                kind: OperatorTypeErrorKind::InvalidInference,
            }]);
        }
    }
    // Constraints precede fallback defaults; aliases and tuple projections
    // participate through the graph already built by the basic pass.
    for (node, input) in &operators {
        constrain(session, *node, input);
    }
    let inference = Box::new(session.snapshot());
    if session.errors.is_empty() {
        session.finish_numeric();
    }
    let mut errors: Vec<_> = session
        .errors
        .iter()
        .map(|error| OperatorTypeError {
            node_id: error.node_id,
            span: error.span,
            kind: OperatorTypeErrorKind::Constraint(error.kind.clone()),
        })
        .collect();
    if !errors.is_empty() {
        return Err(errors);
    }
    for (node, input) in &operators {
        let types: Option<Vec<_>> = input
            .operands
            .iter()
            .map(|operand| {
                session
                    .graph
                    .resolve(session.inputs[operand].slot, &mut session.types)
            })
            .collect();
        if let Some(types) = types {
            // Non-builtin capability selection is not guessed from a nominal
            // name, a generic bound or a structurally matching tuple.
            if types
                .iter()
                .any(|&ty| !matches!(session.types.get(ty), Some(Type::Builtin(_))))
            {
                continue;
            }
            let kinds: Vec<_> = types
                .iter()
                .map(|&ty| match session.types.get(ty).unwrap() {
                    Type::Builtin(kind) => *kind,
                    _ => unreachable!(),
                })
                .collect();
            if !valid(input.kind, &kinds) {
                errors.push(OperatorTypeError {
                    node_id: input.operator,
                    span: program.node(input.operator).unwrap().span(),
                    kind: OperatorTypeErrorKind::InvalidOperands {
                        kind: input.kind,
                        operands: types.iter().map(|&ty| session.type_name(ty)).collect(),
                    },
                });
                continue;
            }
            // A context may have deferred constraint propagation because its
            // shape was non-builtin. Concrete builtin operands settle that.
            let result = if boolean_result(input.kind) {
                session.builtin(B::Bool)
            } else {
                types[0]
            };
            let result = session.graph.known(result);
            session.unify(session.inputs[node].slot, result, input.operator);
            session.valid_operators.insert(*node);
        }
    }
    errors.extend(session.errors.iter().map(|e| OperatorTypeError {
        node_id: e.node_id,
        span: e.span,
        kind: OperatorTypeErrorKind::Constraint(e.kind.clone()),
    }));
    if !errors.is_empty() {
        return Err(errors);
    }
    let mut output = OperatorTypeTable {
        inference: Some(inference),
        ..OperatorTypeTable::default()
    };
    for (node, input) in operators {
        let operand_types: Vec<_> = input
            .operands
            .iter()
            .map(|operand| {
                session
                    .graph
                    .resolve(session.inputs[operand].slot, &mut session.types)
            })
            .collect();
        if session.ready(node, &[], &mut HashSet::new()) {
            let ty = session
                .graph
                .resolve(session.inputs[&node].slot, &mut session.types)
                .unwrap();
            output.resolved.insert(
                node,
                OperatorTyping {
                    node_id: node,
                    input,
                    operands: operand_types.into_iter().map(Option::unwrap).collect(),
                    ty,
                },
            );
        } else {
            let missing: Vec<_> = input
                .operands
                .iter()
                .copied()
                .filter(|&operand| !session.ready(operand, &[], &mut HashSet::new()))
                .collect();
            let capabilities: Vec<_> = operand_types
                .into_iter()
                .flatten()
                .filter(|&ty| !matches!(session.types.get(ty), Some(Type::Builtin(_))))
                .collect();
            let reason = if !missing.is_empty() {
                PendingOperator::Operands(missing)
            } else {
                PendingOperator::Capability(capabilities)
            };
            let pending = match &reason {
                PendingOperator::Operands(nodes) => {
                    PendingExpression::OperatorOperands(nodes.clone())
                }
                PendingOperator::Capability(types) => {
                    PendingExpression::OperatorCapability(types.clone())
                }
            };
            session.operator_pending.insert(node, pending);
            let expected = session
                .graph
                .resolve(session.inputs[&node].slot, &mut session.types);
            output.deferred.insert(
                node,
                DeferredOperator {
                    node_id: node,
                    input,
                    expected,
                    reason,
                },
            );
        }
    }
    Ok(output)
}
fn boolean_result(kind: OperatorKind) -> bool {
    matches!(
        kind,
        OperatorKind::Unary(Un::LogicalNot)
            | OperatorKind::Binary(
                Bin::Equal
                    | Bin::NotEqual
                    | Bin::LessThan
                    | Bin::LessOrEqual
                    | Bin::GreaterThan
                    | Bin::GreaterOrEqual
                    | Bin::LogicalAnd
                    | Bin::LogicalOr
            )
    )
}
fn constrain(session: &mut Session<'_>, node: NodeId, input: &OperatorInput) {
    let result = session.inputs[&node].slot;
    if boolean_result(input.kind) {
        let boolean = session.builtin(B::Bool);
        let boolean = session.graph.known(boolean);
        session.unify(result, boolean, input.operator);
    }
    let slots: Vec<_> = input
        .operands
        .iter()
        .map(|operand| session.inputs[operand].slot)
        .collect();
    let non_builtin = slots.iter().any(|&slot| {
        session.graph.is_tuple(slot, &session.types)
            || session
                .graph
                .resolve(slot, &mut session.types)
                .is_some_and(|ty| !matches!(session.types.get(ty), Some(Type::Builtin(_))))
    });
    let non_builtin_result = session.graph.is_tuple(result, &session.types)
        || session
            .graph
            .resolve(result, &mut session.types)
            .is_some_and(|ty| !matches!(session.types.get(ty), Some(Type::Builtin(_))));
    if non_builtin || non_builtin_result {
        return;
    }
    match input.kind {
        OperatorKind::Unary(Un::LogicalNot) => {
            let boolean = session.builtin(B::Bool);
            let boolean = session.graph.known(boolean);
            session.unify(boolean, slots[0], input.operator);
        }
        OperatorKind::Unary(_) => session.unify(result, slots[0], input.operator),
        OperatorKind::Binary(Bin::LogicalAnd | Bin::LogicalOr) => {
            let boolean = session.builtin(B::Bool);
            let boolean = session.graph.known(boolean);
            for slot in slots {
                session.unify(boolean, slot, input.operator);
            }
        }
        OperatorKind::Binary(Bin::ShiftLeft | Bin::ShiftRight) => {
            session.unify(result, slots[0], input.operator)
        }
        OperatorKind::Binary(_) => {
            session.unify(slots[0], slots[1], input.operator);
            if !boolean_result(input.kind) {
                session.unify(result, slots[0], input.operator);
            }
        }
    }
}
pub(crate) fn integer(kind: B) -> bool {
    matches!(
        kind,
        B::U8 | B::U16 | B::U32 | B::U64 | B::Usize | B::I8 | B::I16 | B::I32 | B::I64 | B::Isize
    )
}
fn numeric(kind: B) -> bool {
    integer(kind) || matches!(kind, B::F32 | B::F64)
}
fn signed(kind: B) -> bool {
    matches!(
        kind,
        B::I8 | B::I16 | B::I32 | B::I64 | B::Isize | B::F32 | B::F64
    )
}
pub(crate) fn valid(kind: OperatorKind, operands: &[B]) -> bool {
    let left = operands[0];
    match kind {
        OperatorKind::Unary(Un::Negate) => signed(left),
        OperatorKind::Unary(Un::BitwiseNot) => integer(left),
        OperatorKind::Unary(Un::LogicalNot) => left == B::Bool,
        OperatorKind::Binary(op) => {
            let right = operands[1];
            if matches!(op, Bin::ShiftLeft | Bin::ShiftRight) {
                return integer(left) && integer(right);
            }
            if left != right {
                return false;
            }
            match op {
                Bin::Add | Bin::Subtract | Bin::Multiply | Bin::Divide => numeric(left),
                Bin::Remainder | Bin::BitwiseAnd | Bin::BitwiseOr | Bin::BitwiseXor => {
                    integer(left)
                }
                Bin::Equal | Bin::NotEqual => true,
                Bin::LessThan | Bin::LessOrEqual | Bin::GreaterThan | Bin::GreaterOrEqual => {
                    numeric(left) || left == B::Char
                }
                Bin::LogicalAnd | Bin::LogicalOr => left == B::Bool,
                Bin::ShiftLeft | Bin::ShiftRight => unreachable!(),
            }
        }
    }
}
