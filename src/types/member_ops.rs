//! Receiver selection over stored symbols, signatures and draft semantic types.
use crate::{
    ast::{self, Identified, NodeId},
    member_resolver::MemberErrorKind,
    symbol::SymbolKind,
    types::{
        self, MemberKind, MemberTable, PartialFieldPath, ResolvedMember, SignatureType,
        Substitution, Type, TypeId, inference::Session,
    },
};
use std::collections::HashMap;
pub(crate) fn select(
    session: &mut Session<'_>,
    output: &mut MemberTable,
    field: &ast::FieldAccessExpression,
    owner: TypeId,
) -> Result<Option<ResolvedMember>, MemberErrorKind> {
    let mut current = owner;
    let mut seen = std::collections::HashSet::new();
    let mut chain = vec![];
    let node = id(field);
    output.dereferences.remove(&node);
    loop {
        if !seen.insert(current) {
            return Err(MemberErrorKind::TypeData("cyclic dereference".into()));
        }
        if super::byte_ops::select(session, output, field, current)?
            || super::sequence_ops::select(session, output, field, current)?
        {
            if !chain.is_empty() {
                output.dereferences.insert(node, chain);
            }
            return Ok(None);
        }
        let selected = select_named(
            session,
            output,
            node,
            id(&field.field),
            id(&*field.receiver),
            &field.field.text,
            &field.type_arguments,
            current,
        );
        match selected {
            Err(missing @ MemberErrorKind::UnknownMember { .. }) if field.field.text != "deref" => {
                let step = match select_named(
                    session,
                    output,
                    node,
                    id(&field.field),
                    id(&*field.receiver),
                    "deref",
                    &[],
                    current,
                ) {
                    Ok(Some(step)) => step,
                    Err(MemberErrorKind::UnknownMember { .. }) | Ok(None) => return Err(missing),
                    Err(other) => return Err(other),
                };
                let call = deref_call(session, &step)?;
                current = call.return_type;
                chain.push(call);
            }
            Ok(Some(member)) => {
                if field.syntax.production_name() == "deref_expression" {
                    deref_call(session, &member)?;
                }
                if !chain.is_empty() {
                    if member.kind != MemberKind::Method {
                        return Err(MemberErrorKind::TypeData(
                            "implicit dereference requires a method".into(),
                        ));
                    }
                    output.dereferences.insert(node, chain);
                }
                return Ok(Some(member));
            }
            other => return other,
        }
    }
}

/// A protocol call carries the normal generic substitution and the whole
/// receiver contract. Its body still has to establish the origin.
fn deref_call(
    session: &Session<'_>,
    member: &ResolvedMember,
) -> Result<types::CallTyping, MemberErrorKind> {
    let error = || MemberErrorKind::TypeData("expected deref(self) T #(return: self)".into());
    let sig = member.signature.as_ref().ok_or_else(error)?;
    session
        .program
        .signatures()
        .dereference_field(sig.declaration)
        .ok_or_else(error)?;
    let mut substitution = Substitution::default();
    if let Some(Type::Struct { symbol, arguments } | Type::Enum { symbol, arguments }) =
        session.types.get(member.owner)
    {
        let data = session.program.symbols().symbol(*symbol).unwrap();
        for (&formal, &argument) in data.generic_parameters.iter().zip(arguments) {
            substitution.insert(formal, argument);
        }
    }
    Ok(types::CallTyping {
        node_id: member.node_id,
        callee: member.node_id,
        declaration: sig.declaration,
        parameters: vec![],
        contracts: vec![],
        return_type: sig.return_type.ok_or_else(error)?,
        return_contract: Some(sig.return_contract.clone()),
        substitution,
    })
}
pub(crate) fn select_named(
    session: &mut Session<'_>,
    output: &mut MemberTable,
    node: NodeId,
    name_node: NodeId,
    receiver: NodeId,
    name: &str,
    type_arguments: &[ast::Type],
    owner: TypeId,
) -> Result<Option<ResolvedMember>, MemberErrorKind> {
    let (base, selection) = match session.types.get(owner).unwrap().clone() {
        Type::Partial { base, fields } => (base, Some(fields)),
        _ => (owner, None),
    };
    let (symbol, arguments) = match session.types.get(base).unwrap().clone() {
        Type::Struct { symbol, arguments } | Type::Enum { symbol, arguments } => {
            (symbol, arguments)
        }
        Type::Parameter { symbol, arguments } => {
            return generic_member(
                session,
                node,
                name_node,
                receiver,
                name,
                type_arguments,
                owner,
                symbol,
                &arguments,
            );
        }
        _ => {
            return if session.program.type_of(receiver).is_some() {
                Err(MemberErrorKind::NotNamespace(session.type_name(base)))
            } else {
                Ok(None)
            };
        }
    };
    let program = session.program;
    let declaration = program.symbols().symbol(symbol).unwrap();
    let namespace = declaration
        .member_scope
        .ok_or_else(|| MemberErrorKind::NotNamespace(declaration.name.clone()))?;
    let member = program
        .symbols()
        .lookup_local(namespace, name)
        .ok_or_else(|| MemberErrorKind::UnknownMember {
            owner: symbol,
            name: name.to_owned(),
        })?;
    let data = program.symbols().symbol(member).unwrap();
    if data.visibility != ast::Visibility::Public && Some(data.module) != program.module_of(node) {
        return Err(MemberErrorKind::PrivateMember(member));
    }
    if declaration.generic_parameters.len() != arguments.len() {
        return Err(MemberErrorKind::InvalidGenericArguments(symbol));
    }
    let mut substitution = session.environment.clone();
    for (&formal, argument) in declaration.generic_parameters.iter().zip(arguments) {
        substitution.insert(formal, argument);
    }
    let mut record = ResolvedMember {
        node_id: node,
        name: name_node,
        receiver: receiver,
        owner,
        symbol: member,
        alternatives: vec![member],
        kind: MemberKind::Field,
        ty: None,
        signature: None,
        type_arguments: vec![],
    };
    match data.kind {
        SymbolKind::Field => {
            if !type_arguments.is_empty() {
                return Err(MemberErrorKind::FieldTypeArguments);
            }
            let ty = if let Some(ty) = program
                .generics()
                .specialization(base)
                .and_then(|s| s.member_type(member))
            {
                ty
            } else {
                let source = program
                    .type_of_symbol(member)
                    .ok_or(MemberErrorKind::MissingType(member))?;
                substitution
                    .apply_inner(&mut session.types, source, &mut HashMap::new())
                    .map_err(|e| MemberErrorKind::TypeData(e.to_string()))?
            };
            let ty = if let Some(paths) = selection {
                let selected: Vec<_> = paths
                    .into_iter()
                    .filter(|p| p.fields[0] == member)
                    .collect();
                if selected.is_empty() {
                    return Err(MemberErrorKind::UnselectedField(member));
                }
                if selected.iter().any(|p| p.fields.len() == 1) {
                    ty
                } else {
                    session
                        .types
                        .intern(Type::Partial {
                            base: ty,
                            fields: selected
                                .into_iter()
                                .map(|p| PartialFieldPath {
                                    fields: p.fields[1..].to_vec(),
                                })
                                .collect(),
                        })
                        .map_err(|e| MemberErrorKind::TypeData(e.to_string()))?
                }
            } else {
                ty
            };
            record.ty = Some(ty);
        }
        SymbolKind::Method => {
            record.kind = MemberKind::Method;
            let mut signature = if let Some(signature) = program
                .generics()
                .specialization(base)
                .and_then(|s| s.method(member))
            {
                signature.clone()
            } else {
                let mut signature = program
                    .signature(member)
                    .ok_or(MemberErrorKind::MissingSignature(member))?
                    .clone();
                for &ty in &signature.generic_parameters {
                    if let Some(symbol) = session.types.get(ty).and_then(Type::symbol) {
                        substitution.remove(symbol);
                    }
                }

                for p in signature
                    .receiver
                    .iter_mut()
                    .chain(&mut signature.parameters)
                {
                    types::substitute_signature_type(
                        &substitution,
                        &mut session.types,
                        &mut p.ty,
                        &mut HashMap::new(),
                    )
                    .map_err(|e| MemberErrorKind::TypeData(e.to_string()))?;
                }
                if let Some(ty) = signature.return_type {
                    signature.return_type = Some(
                        substitution
                            .apply_inner(&mut session.types, ty, &mut HashMap::new())
                            .map_err(|e| MemberErrorKind::TypeData(e.to_string()))?,
                    );
                }
                signature
            };
            if signature.receiver.is_none() {
                return Err(MemberErrorKind::NotInstanceMember(member));
            }
            for parameter in signature
                .receiver
                .iter_mut()
                .chain(&mut signature.parameters)
            {
                if let SignatureType::Partial(partial) = &parameter.ty {
                    if let Some(ty) = types::selection::resolve_selection(
                        program,
                        &mut session.types,
                        &mut output.selections,
                        partial.clone(),
                    )
                    .map_err(|e| MemberErrorKind::TypeData(e[0].to_string()))?
                    {
                        parameter.ty = SignatureType::Resolved(ty);
                    }
                }
            }
            record.type_arguments = type_arguments
                .iter()
                .map(|t| {
                    program
                        .type_of(id(t))
                        .ok_or(MemberErrorKind::MissingType(member))
                })
                .collect::<Result<_, _>>()?;
            record.signature = Some(signature);
        }
        _ => return Err(MemberErrorKind::NotInstanceMember(member)),
    }
    Ok(Some(record))
}
fn id<T: Identified + ?Sized>(v: &T) -> NodeId {
    v.node_id().unwrap()
}

fn generic_member(
    session: &mut Session<'_>,
    node: NodeId,
    name_node: NodeId,
    receiver: NodeId,
    name: &str,
    args: &[ast::Type],
    owner: TypeId,
    parameter: crate::symbol::SymbolId,
    arguments: &[TypeId],
) -> Result<Option<ResolvedMember>, MemberErrorKind> {
    let program = session.program;
    let data = program.symbols().symbol(parameter).unwrap();
    if data.constraint_scopes.is_empty() || !arguments.is_empty() {
        return Ok(None);
    }
    let mut members = vec![];
    let mut signatures = vec![];
    for &scope in &data.constraint_scopes {
        let Some(symbol) = program.symbols().lookup_local(scope, name) else {
            return Ok(None);
        };
        let Some(signature) = program.signature(symbol).cloned() else {
            return Err(MemberErrorKind::MissingSignature(symbol));
        };
        if signature.receiver.is_none() {
            return Err(MemberErrorKind::NotInstanceMember(symbol));
        }
        members.push(symbol);
        signatures.push(signature);
    }
    let first = signatures[0].clone();
    for mut other in signatures.into_iter().skip(1) {
        if first.generic_parameters.len() != other.generic_parameters.len()
            || first.is_async != other.is_async
            || first.parameters.len() != other.parameters.len()
        {
            return Ok(None);
        }
        let mut alpha = Substitution::default();
        for (&a, &b) in first
            .generic_parameters
            .iter()
            .zip(&other.generic_parameters)
        {
            alpha.insert(session.types.get(b).unwrap().symbol().unwrap(), a);
        }
        for p in other.receiver.iter_mut().chain(&mut other.parameters) {
            types::substitute_signature_type(
                &alpha,
                &mut session.types,
                &mut p.ty,
                &mut HashMap::new(),
            )
            .map_err(|e| MemberErrorKind::TypeData(e.to_string()))?;
        }
        let unit = session.types.intern(Type::Unit).unwrap();
        let ret = alpha
            .apply_inner(
                &mut session.types,
                other.return_type.unwrap_or(unit),
                &mut HashMap::new(),
            )
            .map_err(|e| MemberErrorKind::TypeData(e.to_string()))?;
        if first.return_contract != other.return_contract
            || first.return_type.unwrap_or(unit) != ret
            || first
                .receiver
                .iter()
                .chain(&first.parameters)
                .zip(other.receiver.iter().chain(&other.parameters))
                .any(|(a, b)| a.ty != b.ty || a.contract != b.contract)
        {
            return Ok(None);
        }
    }
    Ok(Some(ResolvedMember {
        node_id: node,
        name: name_node,
        receiver,
        owner,
        symbol: members[0],
        alternatives: members,
        kind: MemberKind::Method,
        ty: None,
        signature: Some(first),
        type_arguments: args
            .iter()
            .map(|t| {
                program
                    .type_of(id(t))
                    .ok_or(MemberErrorKind::MissingType(parameter))
            })
            .collect::<Result<_, _>>()?,
    }))
}
