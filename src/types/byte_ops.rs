//! Compiler primitive interfaces for byte storage, independent of std type names.
use super::{
    inference::{InputKind, Session},
    *,
};
use crate::{
    ast::{self, Identified, NodeId},
    member_resolver::MemberErrorKind,
};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ByteRangeMember {
    pub receiver: NodeId,
    pub owner: TypeId,
}

pub(crate) fn select(
    s: &mut Session<'_>,
    output: &mut MemberTable,
    field: &ast::FieldAccessExpression,
    owner: TypeId,
) -> Result<bool, MemberErrorKind> {
    if field.field.text != "range"
        || !matches!(s.types.get(owner),Some(Type::Sequence(t)) if matches!(s.types.get(*t),Some(Type::Builtin(ast::BuiltinTypeKind::U8))))
    {
        return Ok(false);
    }
    let node = field.node_id().unwrap();
    if output.byte_ranges.contains_key(&node) {
        return Ok(true);
    }
    if !field.type_arguments.is_empty() {
        return Err(MemberErrorKind::FieldTypeArguments);
    }
    let call = s
        .program
        .parent(node)
        .and_then(|n| s.program.node(n))
        .and_then(|n| n.as_any().downcast_ref::<ast::CallExpression>())
        .filter(|c| c.callee.node_id() == Some(node));
    let Some(call) = call else {
        return Err(MemberErrorKind::TypeData(
            "byte range must be invoked directly".into(),
        ));
    };
    if call.arguments.len() != 2 {
        return Err(MemberErrorKind::TypeData(
            "byte range expects two integer arguments".into(),
        ));
    }
    let receiver = field.receiver.node_id().unwrap();
    let unit = s.types.intern(Type::Unit).unwrap();
    let prototype = s
        .types
        .intern(Type::Callable(CallableType {
            declaration: node,
            parameters: vec![unit; 2],
            partial_parameters: vec![],
            contracts: vec![
                ParameterContract {
                    retain: false,
                    read: true,
                    send: false
                };
                2
            ],
            return_type: owner,
            generic_parameters: vec![],
            arguments: vec![],
            is_async: false,
            return_contract: Some(super::ReturnContract {
                alternatives: vec![vec![super::ReturnSource::input(0)]],
            }),
        }))
        .unwrap();
    let mut slots: Vec<_> = call
        .arguments
        .iter()
        .map(|a| s.inputs[&a.value.node_id().unwrap()].slot)
        .collect();
    slots.push(s.graph.known(owner));
    let callable = s.graph.construct(prototype, slots);
    s.unify(callable, s.inputs[&node].slot, node);
    s.inputs.get_mut(&node).unwrap().kind = InputKind::Linked(vec![receiver]);
    output
        .byte_ranges
        .insert(node, ByteRangeMember { receiver, owner });
    output.deferred.remove(&node);
    Ok(true)
}
