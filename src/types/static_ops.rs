//! Resolves dependent value paths against a concrete saved namespace.
use crate::{
    ast::{self, Identified, NodeId},
    symbol::SymbolKind,
    types::{
        self, CallableType, ParameterContract, Substitution, Type, TypeId, inference::Session,
    },
};
use std::collections::HashMap;
pub(crate) struct Item {
    pub symbol: crate::symbol::SymbolId,
    pub owner: TypeId,
    pub ty: TypeId,
    pub callable: bool,
    pub substitution: Substitution,
}
pub(crate) fn resolve(
    s: &mut Session<'_>,
    node: NodeId,
    name: &ast::NameExpression,
) -> Result<Option<Item>, String> {
    let program = s.program;
    let Some(path) = program.resolutions().dependent_path(node) else {
        // Save concrete owner identity for ordinary associated constants too.
        // The later constant evaluator consumes this substitution, not syntax lookup.
        let Some(symbol) = program.symbol_of(node) else {
            return Ok(None);
        };
        if program.symbols().symbol(symbol).unwrap().kind != SymbolKind::Constant {
            return Ok(None);
        }
        let Some(segment) = name.path.segments.iter().rev().nth(1) else {
            return Ok(None);
        };
        let Some(owner_symbol) = program.symbol_of(segment.node_id().unwrap()) else {
            return Ok(None);
        };
        if !matches!(
            program.symbols().symbol(owner_symbol).unwrap().kind,
            SymbolKind::Struct | SymbolKind::Enum | SymbolKind::TypeParameter
        ) {
            return Ok(None);
        }
        let Some(owner) = program
            .generics()
            .application(segment.node_id().unwrap())
            .map(|a| a.ty)
            .or_else(|| program.type_of_symbol(owner_symbol))
        else {
            return Ok(None);
        };
        let owner = s.contextual_type(owner);
        let ty = s.contextual_type(
            program
                .type_of_symbol(symbol)
                .ok_or("missing saved constant type")?,
        );
        return Ok(Some(Item {
            symbol,
            owner,
            ty,
            callable: false,
            substitution: s.environment.clone(),
        }));
    };
    let Some(mut owner) = s.environment.get(path.owner) else {
        return Ok(None);
    };
    let source = program.symbols().symbol(path.owner).unwrap();
    let arguments = if !name.path.segments[0].type_arguments.is_empty() {
        name.path.segments[0]
            .type_arguments
            .iter()
            .map(|t| {
                program
                    .type_of(t.node_id().unwrap())
                    .map(|t| s.contextual_type(t))
                    .ok_or_else(|| "missing saved path type argument".into())
            })
            .collect::<Result<Vec<_>, String>>()?
    } else {
        source
            .generic_parameters
            .iter()
            .map(|&p| s.contextual_type(program.type_of_symbol(p).unwrap()))
            .collect()
    };
    if !arguments.is_empty() {
        owner = apply(s, owner, arguments)?;
    }
    let mut substitution = s.environment.clone();
    for (index, segment) in name.path.segments.iter().enumerate().skip(1) {
        let (symbol, arguments) = match s.types.get(owner).unwrap() {
            Type::Struct { symbol, arguments } | Type::Enum { symbol, arguments } => {
                (*symbol, arguments.clone())
            }
            _ => return Err("dependent path owner has no nominal namespace".into()),
        };
        let data = program.symbols().symbol(symbol).unwrap();
        if data.generic_parameters.len() != arguments.len() {
            return Err("dependent owner constructor is not fully applied".into());
        }
        for (&formal, actual) in data.generic_parameters.iter().zip(arguments) {
            substitution.insert(formal, actual);
        }
        let member = program
            .symbols()
            .lookup_local(
                data.member_scope.ok_or("missing namespace")?,
                &segment.name.text,
            )
            .ok_or_else(|| format!("unknown member {} in {}", segment.name.text, data.name))?;
        let data = program.symbols().symbol(member).unwrap();
        if data.visibility != ast::Visibility::Public
            && Some(data.module) != program.module_of(node)
        {
            return Err(format!("private member {}", data.name));
        }
        if index + 1 != name.path.segments.len() {
            return Err("value member cannot be used as a namespace".into());
        }
        let ty = match data.kind {
            SymbolKind::Method | SymbolKind::Function | SymbolKind::Constructor => {
                let mut signature = program
                    .signature(member)
                    .ok_or("missing saved static signature")?
                    .clone();
                let mut signature_env = substitution.clone();
                for &ty in &signature.generic_parameters {
                    if let Some(symbol) = s.types.get(ty).and_then(Type::symbol) {
                        signature_env.remove(symbol);
                    }
                }

                for p in signature
                    .receiver
                    .iter_mut()
                    .chain(&mut signature.parameters)
                {
                    types::substitute_signature_type(
                        &signature_env,
                        &mut s.types,
                        &mut p.ty,
                        &mut HashMap::new(),
                    )
                    .map_err(|e| e.to_string())?;
                }
                if let Some(ty) = signature.return_type {
                    signature.return_type = Some(
                        signature_env
                            .apply_inner(&mut s.types, ty, &mut HashMap::new())
                            .map_err(|e| e.to_string())?,
                    );
                }
                let arguments = segment
                    .type_arguments
                    .iter()
                    .map(|t| {
                        program
                            .type_of(t.node_id().unwrap())
                            .map(|t| s.contextual_type(t))
                            .ok_or("missing method argument".to_owned())
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let (mut c, own) =
                    crate::callable_resolver::interface(s, &signature, None, &arguments)
                        .map_err(|e| format!("{e:?}"))?;
                let formals: Vec<_> = signature
                    .generic_parameters
                    .iter()
                    .filter_map(|&t| s.types.get(t).and_then(Type::symbol))
                    .collect();
                for (symbol, ty) in own.iter() {
                    if formals.contains(&symbol) {
                        substitution.insert(symbol, ty);
                    }
                }

                substitution = types::callables_capture::capture(program, &c, &substitution);
                c.arguments = substitution.iter().collect();
                c.arguments.sort_by_key(|&(s, _)| s);
                s.types
                    .intern(Type::Callable(c))
                    .map_err(|e| e.to_string())?
            }
            SymbolKind::Constant => substitution
                .apply_inner(
                    &mut s.types,
                    program
                        .type_of_symbol(member)
                        .ok_or("missing constant type")?,
                    &mut HashMap::new(),
                )
                .map_err(|e| e.to_string())?,
            SymbolKind::Variant => {
                let variant = program
                    .signatures()
                    .variant(member)
                    .ok_or("missing variant signature")?;
                if variant.payload.is_empty() {
                    owner
                } else {
                    let parameters = variant
                        .payload
                        .iter()
                        .map(|&t| {
                            substitution
                                .apply_inner(&mut s.types, t, &mut HashMap::new())
                                .map_err(|e| e.to_string())
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    let mut args: Vec<_> = substitution.iter().collect();
                    args.sort_by_key(|&(s, _)| s);
                    let count = parameters.len();
                    s.types
                        .intern(Type::Callable(CallableType {
                            declaration: variant.declaration,
                            parameters,
                            partial_parameters: vec![],
                            contracts: vec![
                                ParameterContract {
                                    send: false,
                                    retain: false,
                                    read: false
                                };
                                count
                            ],
                            return_type: owner,
                            generic_parameters: vec![],
                            arguments: args,
                            is_async: false,
                            return_contract: None,
                        }))
                        .map_err(|e| e.to_string())?
                }
            }
            _ => return Err("dependent path does not name a value".into()),
        };
        let callable = matches!(s.types.get(ty), Some(Type::Callable(_)));
        return Ok(Some(Item {
            symbol: member,
            owner,
            ty,
            callable,
            substitution,
        }));
    }
    Ok(None)
}
fn apply(s: &mut Session<'_>, owner: TypeId, arguments: Vec<TypeId>) -> Result<TypeId, String> {
    let ty = match s.types.get(owner).unwrap() {
        Type::Struct { symbol, .. } => Type::Struct {
            symbol: *symbol,
            arguments,
        },
        Type::Enum { symbol, .. } => Type::Enum {
            symbol: *symbol,
            arguments,
        },
        _ => return Err("dependent path is not a constructor".into()),
    };
    s.types.intern(ty).map_err(|e| e.to_string())
}
