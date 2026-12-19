//! Saved primitive interface on semantic sequence storage, independent of std
//! container names. Subsequent stages consume this record, not a name lookup.
use super::{
    inference::{InputKind, Session},
    *,
};
use crate::{
    ast::{self, Identified, NodeId},
    member_resolver::MemberErrorKind,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SequencePushMember {
    pub receiver: NodeId,
    pub owner: TypeId,
    pub element: TypeId,
}

pub(crate) fn select(
    s: &mut Session<'_>,
    output: &mut MemberTable,
    field: &ast::FieldAccessExpression,
    owner: TypeId,
) -> Result<bool, MemberErrorKind> {
    let Some(Type::Sequence(element)) = s.types.get(owner) else {
        return Ok(false);
    };
    if field.field.text != "push" {
        return Ok(false);
    }
    let element = *element;
    let node = field.node_id().unwrap();
    if output.sequence_pushes.contains_key(&node) {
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
            "sequence push must be invoked directly".into(),
        ));
    };
    if call.arguments.len() != 1 {
        return Err(MemberErrorKind::TypeData(
            "sequence push expects one item".into(),
        ));
    }
    let receiver = field.receiver.node_id().unwrap();
    let unit = s.types.intern(Type::Unit).unwrap();
    let prototype = s
        .types
        .intern(Type::Callable(CallableType {
            declaration: node,
            parameters: vec![element],
            partial_parameters: vec![],
            contracts: vec![ParameterContract {
                retain: true,
                read: false,
                send: false,
            }],
            return_type: unit,
            generic_parameters: vec![],
            arguments: vec![],
            is_async: false,
        }))
        .unwrap();
    let known = s.graph.known(prototype);
    s.unify(known, s.inputs[&node].slot, node);
    s.inputs.get_mut(&node).unwrap().kind = InputKind::Linked(vec![receiver]);
    output.sequence_pushes.insert(
        node,
        SequencePushMember {
            receiver,
            owner,
            element,
        },
    );
    output.deferred.remove(&node);
    Ok(true)
}
