//! Receiver-dependent member selection over saved expression constraints.
use crate::{
    ast::{self, Identified, NodeId, Span},
    program::Program,
    symbol::SymbolId,
    types::{
        self, DeferredMember, MemberTable, PendingExpression, PendingMember, Type,
        inference::{InputKind, Session},
    },
};
use std::{collections::HashSet, fmt};
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemberErrorKind {
    OperatorTypesRequired,
    InferenceRequired,
    IncompatibleRequirements(String),
    UnknownMember { owner: SymbolId, name: String },
    NotNamespace(String),
    NotInstanceMember(SymbolId),
    PrivateMember(SymbolId),
    UnselectedField(SymbolId),
    FieldTypeArguments,
    MissingType(SymbolId),
    MissingSignature(SymbolId),
    InvalidGenericArguments(SymbolId),
    TypeData(String),
    Operator(String),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberError {
    pub node_id: NodeId,
    pub span: Span,
    pub kind: MemberErrorKind,
}
impl fmt::Display for MemberError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            out,
            "{}:{}: member resolution: {:?}",
            self.span.line, self.span.column, self.kind
        )
    }
}
impl std::error::Error for MemberError {}
#[derive(Clone, Copy, Debug, Default)]
pub struct MemberResolver;
impl MemberResolver {
    pub fn new() -> Self {
        Self
    }
    pub fn resolve(&self, program: &mut Program) -> Result<(), Vec<MemberError>> {
        let error = |node, kind| MemberError {
            node_id: node,
            span: program.node(node).unwrap().span(),
            kind,
        };
        if !program.has_operator_types() {
            return Err(vec![error(
                program.root_node(),
                MemberErrorKind::OperatorTypesRequired,
            )]);
        }
        let baseline = program
            .member_types()
            .baseline
            .as_deref()
            .or(program.operator_types().inference.as_deref())
            .cloned();
        let Some(baseline) = baseline else {
            return Err(vec![error(
                program.root_node(),
                MemberErrorKind::InferenceRequired,
            )]);
        };
        let original = program.expression_types().inference.clone();
        let mut session = Session::resume(program, baseline.clone());
        let mut output = MemberTable {
            baseline: Some(Box::new(baseline)),
            selections: program.features().selections().clone(),
            ..MemberTable::default()
        };
        let mut fields: Vec<_> = session
            .inputs
            .keys()
            .copied()
            .filter(|&node| {
                program
                    .node(node)
                    .unwrap()
                    .as_any()
                    .is::<ast::FieldAccessExpression>()
            })
            .collect();
        fields.sort();
        let mut errors = vec![];
        loop {
            let mut changed = false;
            for &node in &fields {
                if output.resolved.contains_key(&node)
                    || output.byte_ranges.contains_key(&node)
                    || output.sequence_push(node).is_some()
                {
                    continue;
                }
                let field = program
                    .node(node)
                    .unwrap()
                    .as_any()
                    .downcast_ref::<ast::FieldAccessExpression>()
                    .unwrap();
                let receiver = id(&*field.receiver);
                let Some(owner) = session
                    .graph
                    .resolve(session.inputs[&receiver].slot, &mut session.types)
                else {
                    continue;
                };
                match types::member_ops::select(&mut session, &mut output, field, owner) {
                    Ok(Some(member)) => {
                        if let Some(ty) = member.ty {
                            let expected = session.graph.known(ty);
                            session.unify(expected, session.inputs[&node].slot, id(&field.field));
                            session.inputs.get_mut(&node).unwrap().kind =
                                InputKind::Linked(vec![receiver]);
                            session.add_node(id(&field.field), ty);
                        } else {
                            session.inputs.get_mut(&node).unwrap().kind = InputKind::Name {
                                symbol: member.symbol,
                                blocked: Some(PendingExpression::CallableType(member.symbol)),
                            };
                        }
                        output.resolved.insert(node, member);
                        changed = true;
                    }
                    Ok(None) => {
                        changed |= output.byte_ranges.contains_key(&node)
                            || output.sequence_push(node).is_some();
                    }
                    Err(kind) => errors.push(error(id(&field.field), kind)),
                }
            }
            if !errors.is_empty() {
                return Err(errors);
            }
            if !changed {
                break;
            }
        }
        if !session.errors.is_empty() {
            return Err(session
                .errors
                .iter()
                .map(|e| error(e.node_id, MemberErrorKind::TypeData(e.to_string())))
                .collect());
        }
        let operators = types::operations::refine(&mut session).map_err(|errors| {
            errors
                .into_iter()
                .map(|e| error(e.node_id, MemberErrorKind::Operator(e.to_string())))
                .collect::<Vec<_>>()
        })?;
        for node in fields {
            if output.resolved.contains_key(&node)
                || output.byte_ranges.contains_key(&node)
                || output.sequence_push(node).is_some()
            {
                continue;
            }
            let field = program
                .node(node)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::FieldAccessExpression>()
                .unwrap();
            let receiver = id(&*field.receiver);
            let ty = session
                .graph
                .resolve(session.inputs[&receiver].slot, &mut session.types);
            let reason = if let Some(ty) = ty {
                if matches!(session.types.get(ty), Some(Type::Parameter { .. })) {
                    PendingMember::GenericReceiver(ty)
                } else if session.ready(receiver, &[], &mut HashSet::new()) {
                    return Err(vec![error(
                        id(&field.field),
                        MemberErrorKind::NotNamespace(session.type_name(ty)),
                    )]);
                } else {
                    PendingMember::Receiver(receiver)
                }
            } else {
                PendingMember::Receiver(receiver)
            };
            output.deferred.insert(
                node,
                DeferredMember {
                    node_id: node,
                    name: id(&field.field),
                    reason,
                },
            );
        }
        output.inference = operators.inference.clone();
        session.publish();
        session.output.inference = original;
        let Session {
            types,
            output: expressions,
            ..
        } = session;
        program.install_member_types(types, expressions, operators, output);
        Ok(())
    }
}
fn id<T: Identified + ?Sized>(v: &T) -> NodeId {
    v.node_id().expect("Program indexes the AST")
}
#[cfg(test)]
mod tests;
