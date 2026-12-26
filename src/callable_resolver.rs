//! Materializes callable items from saved declaration/member signatures.
use crate::{
    ast::{self, Identified, NodeId, Span},
    program::Program,
    symbol::{SymbolId, SymbolKind},
    types::{
        self, CallableTable, CallableType, CallableValue, FunctionSignature, ParameterContract,
        PendingCallable, SignatureType, Substitution, Type, TypeId, TypeKind,
        inference::{InputKind, Session},
    },
};
use std::{collections::HashMap, fmt};
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallableErrorKind {
    MemberTypesRequired,
    InferenceRequired,
    MissingSignature(SymbolId),
    MissingType(NodeId),
    GenericArity { expected: usize, actual: usize },
    GenericKind,
    ReceiverType,
    TypeData(String),
    Operator(String),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallableError {
    pub node_id: NodeId,
    pub span: Span,
    pub kind: CallableErrorKind,
}
impl fmt::Display for CallableError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            out,
            "{}:{}: callable resolution: {:?}",
            self.span.line, self.span.column, self.kind
        )
    }
}
impl std::error::Error for CallableError {}
#[derive(Clone, Copy, Debug, Default)]
pub struct CallableResolver;
impl CallableResolver {
    pub fn new() -> Self {
        Self
    }
    pub fn resolve(&self, program: &mut Program) -> Result<(), Vec<CallableError>> {
        let error = |node, kind| CallableError {
            node_id: node,
            span: program.node(node).unwrap().span(),
            kind,
        };
        if !program.has_member_types() {
            return Err(vec![error(
                program.root_node(),
                CallableErrorKind::MemberTypesRequired,
            )]);
        }
        let baseline = program
            .callable_types()
            .baseline
            .as_deref()
            .or(program.member_types().inference.as_deref())
            .cloned();
        let Some(baseline) = baseline else {
            return Err(vec![error(
                program.root_node(),
                CallableErrorKind::InferenceRequired,
            )]);
        };
        let original = program.expression_types().inference.clone();
        let mut session = Session::resume(program, baseline.clone());
        let mut output = CallableTable {
            baseline: Some(Box::new(baseline)),
            ..CallableTable::default()
        };
        let mut nodes: Vec<_> = session.inputs.keys().copied().collect();
        nodes.sort();
        for node in nodes {
            let component = program.node(node).unwrap().as_any();
            if component.is::<ast::ClosureExpression>() {
                output.deferred.insert(node, PendingCallable::Closure(node));
                continue;
            }
            let InputKind::Name {
                symbol,
                blocked: Some(types::PendingExpression::CallableType(_)),
            } = session.inputs[&node].kind.clone()
            else {
                continue;
            };
            let data = program.symbols().symbol(symbol).unwrap();
            let mut receiver = None;
            let mut owner_substitution = Substitution::default();
            let mut arguments = vec![];
            let result = if data.kind == SymbolKind::Variant {
                let signature = program
                    .signatures()
                    .variant(symbol)
                    .ok_or(CallableErrorKind::MissingSignature(symbol));
                signature.and_then(|signature| {
                    let mut enum_type = signature.enum_type;
                    let mut payload = signature.payload.clone();
                    let mut generic_parameters = vec![];
                    if let Some(name) = component.downcast_ref::<ast::NameExpression>() {
                        if name.path.segments.len() > 1 {
                            let owner = &name.path.segments[name.path.segments.len() - 2];
                            if let Some(application) = program.generics().application(id(owner)) {
                                if let Some(specialized) = program
                                    .generics()
                                    .specialization(application.ty)
                                    .and_then(|s| s.variant(symbol))
                                {
                                    enum_type = specialized.enum_type;
                                    payload = specialized.payload.clone();
                                }
                            }
                            if let Some(owner_symbol) = program.symbol_of(id(owner)) {
                                let formals = &program
                                    .symbols()
                                    .symbol(owner_symbol)
                                    .unwrap()
                                    .generic_parameters;
                                if owner.type_arguments.is_empty() {
                                    generic_parameters = formals.clone();
                                } else if let Some(Type::Enum { arguments, .. }) =
                                    session.types.get(enum_type)
                                {
                                    for (&formal, &actual) in formals.iter().zip(arguments) {
                                        owner_substitution.insert(formal, actual);
                                    }
                                }
                            }
                        }
                    }
                    Ok((
                        CallableType {
                            arguments: vec![],
                            partial_parameters: vec![],
                            declaration: signature.declaration,
                            parameters: payload.clone(),
                            contracts: vec![
                                ParameterContract {
                                    send: false,
                                    retain: false,
                                    read: false
                                };
                                payload.len()
                            ],
                            return_type: enum_type,
                            generic_parameters,
                            is_async: false,
                            return_contract: None,
                        },
                        Substitution::default(),
                    ))
                })
            } else {
                let signature = if let Some(member) = program.member_types().get(node) {
                    receiver = Some(member.receiver);
                    arguments = member.type_arguments.clone();
                    member.signature.clone()
                } else {
                    program.signature(symbol).cloned()
                };
                let Some(mut signature) = signature else {
                    return Err(vec![error(
                        node,
                        CallableErrorKind::MissingSignature(symbol),
                    )]);
                };
                if let Some(name) = component.downcast_ref::<ast::NameExpression>() {
                    for owner in name.path.segments.iter().rev().skip(1) {
                        let Some(owner_symbol) = program.symbol_of(id(owner)) else {
                            continue;
                        };
                        let owner_data = program.symbols().symbol(owner_symbol).unwrap();
                        if owner_data.member_scope != Some(data.scope_id) {
                            continue;
                        }
                        if !matches!(owner_data.kind, SymbolKind::Struct | SymbolKind::Enum) {
                            continue;
                        }
                        if owner.type_arguments.is_empty() && owner.name.text != "Self" {
                            let mut inherited = owner_data
                                .generic_parameters
                                .iter()
                                .map(|&s| program.type_of_symbol(s).unwrap())
                                .collect::<Vec<_>>();
                            inherited.append(&mut signature.generic_parameters);
                            signature.generic_parameters = inherited;
                        } else {
                            let application = program.generics().application(id(owner));
                            if owner.name.text == "Self" {
                                for &formal in &owner_data.generic_parameters {
                                    owner_substitution
                                        .insert(formal, program.type_of_symbol(formal).unwrap());
                                }
                            }
                            if let Some(application) = application {
                                if let Some(
                                    Type::Struct { arguments, .. } | Type::Enum { arguments, .. },
                                ) = session.types.get(application.ty)
                                {
                                    for (&formal, &actual) in
                                        owner_data.generic_parameters.iter().zip(arguments)
                                    {
                                        owner_substitution.insert(formal, actual);
                                    }
                                }
                            }
                            for p in signature
                                .receiver
                                .iter_mut()
                                .chain(&mut signature.parameters)
                            {
                                types::substitute_signature_type(
                                    &owner_substitution,
                                    &mut session.types,
                                    &mut p.ty,
                                    &mut HashMap::new(),
                                )
                                .map_err(|e| {
                                    vec![error(node, CallableErrorKind::TypeData(e.to_string()))]
                                })?;
                            }
                            if let Some(ty) = signature.return_type {
                                signature.return_type = Some(
                                    owner_substitution
                                        .apply_inner(&mut session.types, ty, &mut HashMap::new())
                                        .map_err(|e| {
                                            vec![error(
                                                node,
                                                CallableErrorKind::TypeData(e.to_string()),
                                            )]
                                        })?,
                                );
                            }
                        }
                        break;
                    }
                    arguments = name
                        .path
                        .segments
                        .last()
                        .unwrap()
                        .type_arguments
                        .iter()
                        .map(|t| {
                            program.type_of(id(t)).ok_or_else(|| {
                                vec![error(id(t), CallableErrorKind::MissingType(id(t)))]
                            })
                        })
                        .collect::<Result<_, _>>()?;
                }
                let forwarded = program
                    .member_types()
                    .dereferences(node)
                    .last()
                    .map(|call| call.return_type);
                interface_on(&mut session, &signature, receiver, &arguments, forwarded)
            };
            match result {
                Ok((mut interface, mut substitution)) => {
                    for (symbol, ty) in owner_substitution.iter() {
                        substitution.insert(symbol, ty);
                    }

                    if let Some(member) = program.member_types().get(node) {
                        let base = match session.types.get(member.owner) {
                            Some(Type::Partial { base, .. }) => *base,
                            _ => member.owner,
                        };
                        if let Some(
                            Type::Struct { symbol, arguments } | Type::Enum { symbol, arguments },
                        ) = session.types.get(base)
                        {
                            let owner = program.symbols().symbol(*symbol).unwrap();
                            for (&formal, &actual) in owner.generic_parameters.iter().zip(arguments)
                            {
                                substitution.insert(formal, actual);
                            }
                        }
                    }
                    substitution =
                        types::callables_capture::capture(program, &interface, &substitution);
                    interface.arguments = substitution.iter().collect();
                    interface.arguments.sort_by_key(|&(s, _)| s);
                    let declaration = interface.declaration;
                    let ty = session
                        .types
                        .intern(Type::Callable(interface))
                        .map_err(|e| {
                            vec![error(node, CallableErrorKind::TypeData(e.to_string()))]
                        })?;
                    types::feature_ops::arguments(
                        program,
                        &mut session.types,
                        &mut output.features,
                        node,
                        ty,
                        &substitution,
                    )
                    .map_err(|errors| {
                        errors
                            .into_iter()
                            .map(|e| error(e.node_id, CallableErrorKind::TypeData(e.to_string())))
                            .collect::<Vec<_>>()
                    })?;
                    let known = session.graph.known(ty);
                    session.unify(known, session.inputs[&node].slot, node);
                    session.inputs.get_mut(&node).unwrap().kind =
                        InputKind::Linked(receiver.into_iter().collect());
                    output.resolved.insert(
                        node,
                        CallableValue {
                            node_id: node,
                            declaration,
                            symbol: Some(symbol),
                            receiver,
                            ty,
                            substitution,
                        },
                    );
                }
                Err(CallableErrorKind::MissingType(partial)) => {
                    output
                        .deferred
                        .insert(node, PendingCallable::PartialContract(partial));
                }
                Err(kind) => return Err(vec![error(node, kind)]),
            }
        }
        if !session.errors.is_empty() {
            return Err(session
                .errors
                .iter()
                .map(|e| error(e.node_id, CallableErrorKind::TypeData(e.to_string())))
                .collect());
        }
        let operators = types::operations::refine(&mut session).map_err(|errors| {
            errors
                .into_iter()
                .map(|e| error(e.node_id, CallableErrorKind::Operator(e.to_string())))
                .collect::<Vec<_>>()
        })?;
        output.inference = operators.inference.clone();
        session.publish();
        session.output.inference = original;
        let Session {
            types,
            output: expressions,
            ..
        } = session;
        program.install_callable_types(
            types,
            expressions,
            operators,
            program.member_types().clone(),
            output,
        );
        Ok(())
    }
}
pub(crate) fn interface(
    session: &mut Session<'_>,
    signature: &FunctionSignature,
    receiver: Option<NodeId>,
    arguments: &[TypeId],
) -> Result<(CallableType, Substitution), CallableErrorKind> {
    interface_on(session, signature, receiver, arguments, None)
}

pub(crate) fn interface_on(
    session: &mut Session<'_>,
    signature: &FunctionSignature,
    receiver: Option<NodeId>,
    arguments: &[TypeId],
    forwarded: Option<TypeId>,
) -> Result<(CallableType, Substitution), CallableErrorKind> {
    let mut substitution = session.environment.clone();
    let mut generics: Vec<_> = signature
        .generic_parameters
        .iter()
        .map(|&ty| {
            session
                .types
                .get(ty)
                .and_then(Type::symbol)
                .expect("saved generic parameter")
        })
        .collect();
    for &symbol in &generics {
        substitution.remove(symbol);
    }
    if !arguments.is_empty() {
        if arguments.len() != generics.len() {
            return Err(CallableErrorKind::GenericArity {
                expected: generics.len(),
                actual: arguments.len(),
            });
        }
        for (&formal, &actual) in generics.iter().zip(arguments) {
            let expected = session.program.generics().kind(formal).unwrap();
            let actual_kind = natural_kind(session, actual);
            if *expected != actual_kind {
                return Err(CallableErrorKind::GenericKind);
            }
            substitution.insert(formal, actual);
        }
        generics.clear();
    }
    let mut partial_parameters = vec![];
    let mut parameters = vec![];
    let mut contracts = vec![];
    for parameter in signature.receiver.iter().chain(&signature.parameters) {
        let mut ty = parameter.ty.clone();
        types::substitute_signature_type(
            &substitution,
            &mut session.types,
            &mut ty,
            &mut HashMap::new(),
        )
        .map_err(|e| CallableErrorKind::TypeData(e.to_string()))?;
        let (ty, partial) = match ty {
            SignatureType::Resolved(ty) => (ty, None),
            SignatureType::Partial(partial) => (partial.base, Some(partial)),
        };
        if signature
            .receiver
            .as_ref()
            .is_some_and(|p| p.symbol == parameter.symbol)
            && receiver.is_some()
        {
            let actual = forwarded
                .or_else(|| {
                    session
                        .graph
                        .resolve(session.inputs[&receiver.unwrap()].slot, &mut session.types)
                })
                .ok_or(CallableErrorKind::MissingType(parameter.declaration))?;
            if !types::compatibility::accepts(&session.types, ty, actual) {
                return Err(CallableErrorKind::ReceiverType);
            }
        } else {
            if let Some(partial) = partial {
                partial_parameters.push((parameters.len(), partial));
            }
            parameters.push(ty);
            contracts.push(parameter.contract);
        }
    }
    let result = signature
        .return_type
        .unwrap_or_else(|| session.types.intern(Type::Unit).unwrap());
    let result = substitution
        .apply_inner(&mut session.types, result, &mut HashMap::new())
        .map_err(|e| CallableErrorKind::TypeData(e.to_string()))?;
    Ok((
        CallableType {
            arguments: {
                let mut args: Vec<_> = substitution.iter().collect();
                args.sort_by_key(|&(s, _)| s);
                args
            },
            partial_parameters,
            declaration: signature.declaration,
            parameters,
            contracts,
            return_type: result,
            generic_parameters: generics,
            is_async: signature.is_async,
            return_contract: Some(signature.return_contract.clone()),
        },
        substitution,
    ))
}
pub(crate) fn natural_kind(session: &Session<'_>, ty: TypeId) -> TypeKind {
    match session.types.get(ty).unwrap() {
        Type::Struct { symbol, arguments }
        | Type::Enum { symbol, arguments }
        | Type::Parameter { symbol, arguments }
            if arguments.is_empty() =>
        {
            session
                .program
                .generics()
                .kind(*symbol)
                .cloned()
                .unwrap_or(TypeKind::Type)
        }
        _ => TypeKind::Type,
    }
}
fn id<T: Identified + ?Sized>(v: &T) -> NodeId {
    v.node_id().unwrap()
}
#[cfg(test)]
mod tests;
