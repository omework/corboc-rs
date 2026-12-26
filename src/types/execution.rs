//! Shared constraint worklist over existing AST IDs and saved semantic data.
use crate::{
    ast::{self, Identified, NodeId},
    call_typer::{CallError, CallErrorKind},
    program::Program,
    symbol::SymbolId,
    types::{
        self, CallTable, CallTyping, CallableType, CallableValue, ParameterContract, PendingCall,
        Substitution, Type,
        inference::{InputKind, Session, Slot},
    },
};
use std::collections::HashMap;
struct Invocation {
    declaration: NodeId,
    parameters: Vec<Slot>,
    result: Slot,
    variables: HashMap<SymbolId, Slot>,
    partials: Vec<(usize, types::PartialTypeSignature)>,
    explicit: Substitution,
    contracts: Vec<ParameterContract>,
    return_contract: Option<types::ReturnContract>,
}

pub(crate) struct Draft {
    pub types: types::TypeTable,
    pub expressions: types::ExpressionTypeTable,
    pub operators: types::OperatorTypeTable,
    pub members: types::MemberTable,
    pub callables: types::CallableTable,
    pub calls: CallTable,
    pub values: types::ValueTable,
    pub nodes: HashMap<NodeId, types::TypeId>,
    pub symbols: HashMap<SymbolId, types::TypeId>,
    pub equalities: Vec<NodeId>,
}
pub(crate) fn analyze(
    program: &Program,
    baseline: super::inference::InferencePlan,
    complete: bool,
) -> Result<Draft, Vec<CallError>> {
    analyze_context(program, baseline, complete, None)
}
pub(crate) struct Context {
    pub root: NodeId,
    pub substitution: Substitution,
    pub types: types::TypeTable,
}
pub(crate) fn analyze_context(
    program: &Program,
    baseline: super::inference::InferencePlan,
    complete: bool,
    context: Option<Context>,
) -> Result<Draft, Vec<CallError>> {
    let error = |node, kind| CallError {
        node_id: node,
        span: program.node(node).unwrap().span(),
        kind,
    };
    let original = program.expression_types().inference.clone();
    let mut s = Session::resume(program, baseline.clone());
    if let Some(context) = context {
        s.types = context.types;
        s.specialize(context.root, context.substitution)
            .map_err(|e| vec![error(context.root, CallErrorKind::Constraint(e))])?;
    }
    let mut values = types::ValueTable::default();
    let mut output = CallTable {
        baseline: Some(Box::new(baseline)),
        ..CallTable::default()
    };
    let mut members = program.member_types().clone();
    let mut callables = program.callable_types().clone();
    // Primitive interfaces own inference slots in this session. Rebuild them
    // from saved member identities rather than reusing another graph's slots.
    members.byte_ranges.retain(|&n, _| !s.includes(n));
    members.sequence_pushes.retain(|&n, _| !s.includes(n));
    members.sequence_queries.retain(|&n, _| !s.includes(n));
    if s.context_root.is_some() {
        members.resolved.retain(|&n, _| !s.includes(n));
        members.deferred.retain(|&n, _| !s.includes(n));
        callables.resolved.retain(|&n, _| !s.includes(n));
        callables.deferred.retain(|&n, _| !s.includes(n));
    }
    let mut ids: Vec<_> = s
        .inputs
        .keys()
        .copied()
        .filter(|&n| s.includes(n))
        .collect();
    ids.sort();
    if s.context_root.is_some() {
        for &node in &ids {
            let Some(name) = program
                .node(node)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::NameExpression>()
            else {
                continue;
            };
            if let Some(item) = types::static_ops::resolve(&mut s, node, name)
                .map_err(|e| vec![error(node, CallErrorKind::Constraint(e))])?
            {
                let known = s.graph.known(item.ty);
                s.unify(known, s.inputs[&node].slot, node);
                s.inputs.get_mut(&node).unwrap().kind = InputKind::Linked(vec![]);
                callables.statics.insert(
                    node,
                    types::StaticResolution {
                        node_id: node,
                        symbol: item.symbol,
                        owner: item.owner,
                        ty: item.ty,
                    },
                );
                if item.callable {
                    let Type::Callable(c) = s.types.get(item.ty).unwrap() else {
                        unreachable!()
                    };
                    callables.resolved.insert(
                        node,
                        CallableValue {
                            node_id: node,
                            declaration: c.declaration,
                            symbol: Some(item.symbol),
                            receiver: None,
                            ty: item.ty,
                            substitution: item.substitution,
                        },
                    );
                }
                continue;
            }
            if matches!(
                s.inputs[&node].kind,
                InputKind::Name {
                    blocked: Some(types::PendingExpression::CallableType(_)),
                    ..
                }
            ) {
                if let Some(value) = program.callable_types().get(node) {
                    let ty = s.contextual_callable_type(value.ty);
                    let known = s.graph.known(ty);
                    s.unify(known, s.inputs[&node].slot, node);
                    s.inputs.get_mut(&node).unwrap().kind = InputKind::Linked(vec![]);
                }
            }
        }
        types::operations::constrain_all(&mut s);
    }
    // Closure interfaces are structural until every parameter/result slot is
    // known. Calls and uses in the body constrain the same saved slots.
    for &node in &ids {
        let Some(c) = program
            .node(node)
            .unwrap()
            .as_any()
            .downcast_ref::<ast::ClosureExpression>()
        else {
            continue;
        };
        let unit = s.types.intern(Type::Unit).unwrap();
        let mut params = vec![];
        let mut contracts = vec![];
        for parameter in &c.parameters {
            let symbol = program.declared_symbols(id(parameter)).unwrap()[0];
            let data = program.symbols().symbol(symbol).unwrap();
            let slot = *s.symbols.entry(symbol).or_insert_with(|| s.graph.unknown());
            let contract = match parameter {
                ast::ClosureParameter::Inferred(p) => {
                    s.provided.insert(symbol, (id(&p.name), slot));
                    &p.contract
                }
                ast::ClosureParameter::Typed(p) => {
                    if let Some(ty) = program.type_of_symbol(symbol) {
                        let ty = s.contextual_type(ty);
                        let known = s.graph.known(ty);
                        s.unify(known, slot, node);
                    }
                    match p {
                        ast::Parameter::Whole(p) => &p.contract,
                        ast::Parameter::Partial(p) => {
                            contracts.push(ParameterContract {
                                send: p.contract.send,
                                retain: false,
                                read: p.contract.read,
                            });
                            params.push(slot);
                            s.provided.insert(symbol, (data.declaration, slot));
                            continue;
                        }
                    }
                }
            };
            s.provided.insert(symbol, (data.declaration, slot));
            params.push(slot);
            contracts.push(ParameterContract {
                send: contract.send,
                retain: contract.retain,
                read: contract.read,
            });
        }
        let result = s.graph.unknown();
        let mut dependencies = vec![];
        let mut returns = false;
        if let Some(tail) = &c.body.tail {
            let n = id(&**tail);
            s.unify(result, s.inputs[&n].slot, n);
            dependencies.push(n);
            returns = true;
        }
        // Return instructions are not expression inputs; inspect their
        // existing AST IDs rather than collecting syntax a second time.
        for n in program.node_ids() {
            let Some(ret) = program
                .node(n)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::ReturnInstruction>()
            else {
                continue;
            };
            if enclosing_closure(program, n) != Some(node) {
                continue;
            }
            returns = true;
            if let Some(v) = &ret.value {
                let v = id(v);
                s.unify(result, s.inputs[&v].slot, n);
                dependencies.push(v);
            } else {
                let u = s.graph.known(unit);
                s.unify(result, u, n);
            }
        }
        for n in program.node_ids() {
            let Some(question) = program
                .node(n)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::QuestionExpression>()
            else {
                continue;
            };
            if enclosing_closure(program, n) != Some(node) {
                continue;
            }
            if let ast::QuestionAction::Return { value } = &question.suffix.action {
                returns = true;
                if let Some(value) = value {
                    let value = id(&**value);
                    s.unify(result, s.inputs[&value].slot, n);
                    dependencies.push(value);
                } else {
                    let u = s.graph.known(unit);
                    s.unify(result, u, n);
                }
            }
        }
        if !returns {
            let u = s.graph.known(unit);
            s.unify(result, u, node);
        }
        let mut captured = s.environment.clone();
        let mut ancestor = node;
        while let Some(parent) = program.parent(ancestor) {
            ancestor = parent;
            if let Some(signature) = program.signatures().function_at(parent) {
                for &ty in &signature.generic_parameters {
                    let symbol = s.types.get(ty).unwrap().symbol().unwrap();
                    captured.insert(symbol, s.contextual_type(ty));
                }
            }
            if program
                .node(parent)
                .unwrap()
                .as_any()
                .is::<ast::StructDefinition>()
            {
                if let Some(symbol) = program.declared_symbols(parent).and_then(|v| v.first()) {
                    for &formal in &program
                        .symbols()
                        .symbol(*symbol)
                        .unwrap()
                        .generic_parameters
                    {
                        captured.insert(
                            formal,
                            s.contextual_type(program.type_of_symbol(formal).unwrap()),
                        );
                    }
                }
            }
        }
        let mut captured: Vec<_> = captured.iter().collect();
        captured.sort_by_key(|&(s, _)| s);
        let captures: Vec<_> = captured.iter().map(|&(_, ty)| s.graph.known(ty)).collect();
        let prototype = s
            .types
            .intern(Type::Callable(CallableType {
                arguments: captured,
                partial_parameters: vec![],
                declaration: node,
                parameters: vec![unit; params.len()],
                contracts,
                return_type: unit,
                generic_parameters: vec![],
                is_async: false,
                return_contract: None,
            }))
            .unwrap();
        params.push(result);
        params.extend(captures);
        let shape = s.graph.construct(prototype, params);
        s.unify(shape, s.inputs[&node].slot, node);
        s.inputs.get_mut(&node).unwrap().kind = InputKind::Linked(dependencies);
    }
    let mut invocations: HashMap<NodeId, Invocation> = HashMap::new();
    let mut defaulted = false;
    loop {
        let mut changed = false;
        if complete {
            changed |= types::values::constrain(&mut s, &mut members, &mut values)
                .map_err(|(node, message)| vec![error(node, CallErrorKind::Value(message))])?;
        }
        for &node in &ids {
            if let Some(field) = program
                .node(node)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::FieldAccessExpression>()
            {
                if members.is_primitive(node) {
                    continue;
                }
                if members.get(node).is_some()
                    && !matches!(
                        s.inputs[&node].kind,
                        InputKind::Unsupported(types::ExpressionForm::FieldAccess)
                    )
                {
                    continue;
                }
                let receiver = id(&*field.receiver);
                let resolved_owner = s.graph.resolve(s.inputs[&receiver].slot, &mut s.types);
                let mut owner_variables = HashMap::new();
                let owner = if let Some(owner) = resolved_owner {
                    owner
                } else {
                    let Some((prototype, args)) =
                        s.graph.nominal_parts(s.inputs[&receiver].slot, &s.types)
                    else {
                        continue;
                    };
                    let symbol = s.types.get(prototype).unwrap().symbol().unwrap();
                    let data = program.symbols().symbol(symbol).unwrap();
                    for (&formal, actual) in data.generic_parameters.iter().zip(args) {
                        owner_variables.insert(formal, actual);
                    }
                    program.type_of_symbol(symbol).unwrap()
                };
                if let Some(member) = types::member_ops::select(&mut s, &mut members, field, owner)
                    .map_err(|e| vec![error(node, CallErrorKind::Member(format!("{e:?}")))])?
                {
                    if let Some(ty) = member.ty {
                        let known = s.graph.instantiate(ty, &owner_variables, &s.types);
                        s.unify(known, s.inputs[&node].slot, node);
                        s.inputs.get_mut(&node).unwrap().kind = InputKind::Linked(vec![receiver]);
                        s.add_node(id(&field.field), ty);
                    } else if let Some(signature) = &member.signature {
                        let mut signature = signature.clone();
                        if resolved_owner.is_none() {
                            signature.receiver = None;
                        }
                        let (interface, mut substitution) = crate::callable_resolver::interface_on(
                            &mut s,
                            &signature,
                            resolved_owner.map(|_| receiver),
                            &member.type_arguments,
                            members
                                .dereferences(node)
                                .last()
                                .map(|call| call.return_type),
                        )
                        .map_err(|e| {
                            vec![error(node, CallErrorKind::Callable(format!("{e:?}")))]
                        })?;
                        let mut interface = interface;
                        let base = match s.types.get(member.owner) {
                            Some(Type::Partial { base, .. }) => *base,
                            _ => member.owner,
                        };
                        if let Some(
                            Type::Struct { symbol, arguments } | Type::Enum { symbol, arguments },
                        ) = s.types.get(base)
                        {
                            let data = program.symbols().symbol(*symbol).unwrap();
                            for (&formal, &actual) in data.generic_parameters.iter().zip(arguments)
                            {
                                substitution.insert(formal, actual);
                            }
                            interface.arguments.sort_by_key(|&(s, _)| s);
                        }
                        let substitution =
                            types::callables_capture::capture(program, &interface, &substitution);
                        interface.arguments = substitution.iter().collect();
                        interface.arguments.sort_by_key(|&(s, _)| s);
                        let declaration = interface.declaration;
                        let ty = s.types.intern(Type::Callable(interface)).unwrap();
                        let known = s.graph.instantiate(ty, &owner_variables, &s.types);
                        s.unify(known, s.inputs[&node].slot, node);
                        s.inputs.get_mut(&node).unwrap().kind = InputKind::Linked(vec![receiver]);
                        callables.resolved.insert(
                            node,
                            CallableValue {
                                node_id: node,
                                declaration,
                                symbol: Some(member.symbol),
                                receiver: Some(receiver),
                                ty,
                                substitution,
                            },
                        );
                    }
                    members.deferred.remove(&node);
                    members.resolved.insert(node, member);
                    changed = true;
                } else if members.is_primitive(node) {
                    changed = true;
                }
            }
            let Some(call) = program
                .node(node)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::CallExpression>()
            else {
                continue;
            };
            if invocations.contains_key(&node) {
                continue;
            }
            let callee = id(&*call.callee);
            let Some((c, mut params, mut result)) =
                s.graph.callable_parts(s.inputs[&callee].slot, &s.types)
            else {
                if let Some(ty) = s.graph.resolve(s.inputs[&callee].slot, &mut s.types) {
                    if !matches!(s.types.get(ty), Some(Type::Parameter { .. })) {
                        return Err(vec![error(
                            callee,
                            CallErrorKind::NotCallable(s.type_name(ty)),
                        )]);
                    }
                }
                continue;
            };
            if c.parameters.len() != call.arguments.len() {
                return Err(vec![error(
                    node,
                    CallErrorKind::Arity {
                        expected: c.parameters.len(),
                        actual: call.arguments.len(),
                    },
                )]);
            }
            let mut variables = HashMap::new();
            if !c.generic_parameters.is_empty() {
                for &symbol in &c.generic_parameters {
                    variables.insert(symbol, s.graph.unknown());
                }
                params = params
                    .into_iter()
                    .map(|slot| s.graph.freshen(slot, &variables, &s.types))
                    .collect();
                result = s.graph.freshen(result, &variables, &s.types);
            }
            for (index, (&param, arg)) in params.iter().zip(&call.arguments).enumerate() {
                let value = id(&arg.value);
                let mut actual = s.inputs[&value].slot;
                if c.partial_parameters.iter().any(|(i, _)| *i == index) {
                    if let Some(ty) = s.graph.resolve(actual, &mut s.types) {
                        if let Some(Type::Partial { base, .. }) = s.types.get(ty) {
                            actual = s.graph.known(*base);
                        }
                    }
                }
                let partial_base = s.graph.partial_base(param, &s.types);
                let param = if let Some(base) = partial_base {
                    if let Some(base) = s.graph.partial_base(actual, &s.types) {
                        actual = base;
                    }
                    base
                } else {
                    param
                };
                let expected = s.graph.resolve(param, &mut s.types);
                let actual_ty = s.graph.resolve(actual, &mut s.types);
                if !matches!((expected,actual_ty),(Some(e),Some(a)) if types::compatibility::accepts(&s.types,e,a))
                {
                    s.unify(param, actual, id(arg));
                }
            }
            if c.is_async {
                let mut future = c.clone();
                // The generated state captures the receiver as well as arguments.
                let mut capture_slots = params.clone();
                if let Some(receiver) = program
                    .signature_of(c.declaration)
                    .and_then(|s| s.receiver.as_ref())
                {
                    if let Some(receiver_ty) = receiver.ty.type_id() {
                        let mut env = Substitution::default();
                        for &(formal, actual) in &c.arguments {
                            env.insert(formal, actual);
                        }
                        let receiver_ty = env.apply(&mut s.types, receiver_ty).map_err(|e| {
                            vec![error(node, CallErrorKind::Constraint(e.to_string()))]
                        })?;
                        future.parameters.insert(0, receiver_ty);
                        future.contracts.insert(0, receiver.contract);
                        for (index, _) in &mut future.partial_parameters {
                            *index += 1;
                        }
                        capture_slots
                            .insert(0, s.graph.instantiate(receiver_ty, &variables, &s.types));
                    }
                }
                for &formal in &c.generic_parameters {
                    if !future.arguments.iter().any(|(s, _)| *s == formal) {
                        future
                            .arguments
                            .push((formal, program.type_of_symbol(formal).unwrap()));
                    }
                }
                future.arguments.sort_by_key(|(s, _)| *s);
                let mut children: Vec<_> = capture_slots
                    .into_iter()
                    .map(|slot| s.graph.partial_base(slot, &s.types).unwrap_or(slot))
                    .collect();
                children.push(result);
                for &(_, ty) in &future.arguments {
                    children.push(s.graph.instantiate(ty, &variables, &s.types));
                }
                future.generic_parameters.clear();
                let prototype = s.types.intern(Type::Future(future)).unwrap();
                result = s.graph.construct(prototype, children);
            }
            s.unify(result, s.inputs[&node].slot, node);
            if variables
                .values()
                .any(|&slot| s.graph.resolve(slot, &mut s.types).is_none())
            {
                types::demands::callbacks(&mut s, c.declaration, &variables).map_err(
                    |(node, message)| vec![error(node, CallErrorKind::Constraint(message))],
                )?;
            }
            s.inputs.get_mut(&node).unwrap().kind = InputKind::Linked(
                std::iter::once(callee)
                    .chain(call.arguments.iter().map(|a| id(&a.value)))
                    .collect(),
            );
            invocations.insert(
                node,
                Invocation {
                    declaration: c.declaration,
                    parameters: params,
                    result,
                    variables,
                    partials: c.partial_parameters.clone(),
                    contracts: c.contracts.clone(),
                    return_contract: c.return_contract.clone(),
                    explicit: {
                        let mut sub = Substitution::default();
                        for &(symbol, ty) in &c.arguments {
                            sub.insert(symbol, ty);
                        }
                        sub
                    },
                },
            );
            changed = true;
        }
        if !s.errors.is_empty() {
            return Err(s
                .errors
                .iter()
                .map(|e| error(e.node_id, CallErrorKind::Constraint(e.to_string())))
                .collect());
        }
        if !changed {
            if defaulted {
                break;
            }
            // Save the non-defaulted graph so future passes can provide
            // additional context. The fallback graph is only a work copy.
            output.inference = Some(Box::new(s.snapshot()));
            s.finish_numeric();
            defaulted = true;
        }
    }
    let inference = output.inference.clone();
    if complete {
        types::values::validate(&mut s, &mut values)
            .map_err(|(node, message)| vec![error(node, CallErrorKind::Value(message))])?;
    }
    let operators = types::operations::refine(&mut s).map_err(|errors| {
        errors
            .into_iter()
            .map(|e| error(e.node_id, CallErrorKind::Operator(e.to_string())))
            .collect::<Vec<_>>()
    })?;
    s.readiness.borrow_mut().clear();
    for &node in &ids {
        if program
            .node(node)
            .unwrap()
            .as_any()
            .is::<ast::ClosureExpression>()
        {
            if let Some(ty) = s.graph.resolve(s.inputs[&node].slot, &mut s.types) {
                callables.resolved.insert(
                    node,
                    CallableValue {
                        node_id: node,
                        declaration: node,
                        symbol: None,
                        receiver: None,
                        ty,
                        substitution: Substitution::default(),
                    },
                );
                callables.deferred.remove(&node);
            }
        }
        let Some(call) = program
            .node(node)
            .unwrap()
            .as_any()
            .downcast_ref::<ast::CallExpression>()
        else {
            continue;
        };
        let Some(invocation) = invocations.get(&node) else {
            output
                .deferred
                .insert(node, PendingCall::Callee(id(&*call.callee)));
            continue;
        };
        let mut substitution = s.environment.clone();
        for (symbol, ty) in invocation.explicit.iter() {
            substitution.insert(symbol, ty);
        }
        let mut missing = vec![];
        for (&symbol, &slot) in &invocation.variables {
            if let Some(ty) = s.graph.resolve(slot, &mut s.types) {
                substitution.insert(symbol, ty);
            } else {
                missing.push(symbol);
            }
        }
        if !missing.is_empty() {
            missing.sort();
            return Err(vec![error(node, CallErrorKind::CannotInfer(missing))]);
        }
        let Some(callee_type) = s
            .graph
            .resolve(s.inputs[&id(&*call.callee)].slot, &mut s.types)
        else {
            output.deferred.insert(node, PendingCall::Inference);
            continue;
        };
        if let Some(Type::Callable(c)) = s.types.get(callee_type) {
            for &(formal, actual) in &c.arguments {
                substitution.insert(formal, actual);
            }
        }
        for (symbol, actual) in substitution.iter() {
            if let Some(expected) = program.generics().kind(symbol) {
                if *expected != crate::callable_resolver::natural_kind(&s, actual) {
                    return Err(vec![error(
                        node,
                        CallErrorKind::Constraint(
                            "inferred generic argument has an incompatible kind".into(),
                        ),
                    )]);
                }
            }
        }
        // The application identity is source-stable and all evidence remains
        // associated with this invocation, rather than rewriting the item.
        let application = substitution
            .apply_inner(&mut s.types, callee_type, &mut HashMap::new())
            .map_err(|e| vec![error(node, CallErrorKind::Constraint(e.to_string()))])?;
        types::feature_ops::arguments(
            program,
            &mut s.types,
            &mut output.features,
            node,
            application,
            &substitution,
        )
        .map_err(|errors| {
            errors
                .into_iter()
                .map(|e| error(e.node_id, CallErrorKind::Constraint(e.to_string())))
                .collect::<Vec<_>>()
        })?;
        let mut parameters = invocation
            .parameters
            .iter()
            .map(|&p| s.graph.resolve(p, &mut s.types))
            .collect::<Option<Vec<_>>>();
        let result = s.graph.resolve(invocation.result, &mut s.types);
        if let (Some(parameters), Some(return_type)) = (&mut parameters, result) {
            for (index, partial) in &invocation.partials {
                let mut partial = partial.clone();
                partial.base = substitution
                    .apply_inner(&mut s.types, partial.base, &mut HashMap::new())
                    .map_err(|e| vec![error(node, CallErrorKind::Constraint(e.to_string()))])?;
                let ty = types::selection::resolve_selection(
                    program,
                    &mut s.types,
                    &mut members.selections,
                    partial,
                )
                .map_err(|e| {
                    e.into_iter()
                        .map(|e| error(node, CallErrorKind::Constraint(e.to_string())))
                        .collect::<Vec<_>>()
                })?;
                if let Some(expected) = ty {
                    parameters[*index] = expected;
                    if let Some(actual) = s.graph.resolve(
                        s.inputs[&id(&call.arguments[*index].value)].slot,
                        &mut s.types,
                    ) {
                        if !types::compatibility::accepts(&s.types, expected, actual) {
                            return Err(vec![error(
                                node,
                                CallErrorKind::Constraint(
                                    "argument does not provide the selected partial fields".into(),
                                ),
                            )]);
                        }
                    }
                } else {
                    output.deferred.insert(node, PendingCall::Inference);
                }
            }
            for (index, (&ty, contract)) in parameters.iter().zip(&invocation.contracts).enumerate()
            {
                if contract.retain && matches!(s.types.get(ty), Some(Type::Partial { .. })) {
                    return Err(vec![error(
                        id(&call.arguments[index]),
                        CallErrorKind::Constraint("retain is forbidden on a partial type".into()),
                    )]);
                }
            }
            for (arg, &ty) in call.arguments.iter().zip(parameters.iter()) {
                s.add_node(id(arg), ty);
            }
            if let Some(primitive) = members.byte_range(id(&*call.callee)) {
                output.byte_ranges.insert(node, primitive.clone());
            }
            if let Some(primitive) = members.sequence_push(id(&*call.callee)) {
                output.sequence_pushes.insert(node, primitive.clone());
            }
            if let Some(primitive) = members.sequence_query(id(&*call.callee)) {
                output.sequence_queries.insert(node, primitive.clone());
            }
            output.resolved.insert(
                node,
                CallTyping {
                    node_id: node,
                    callee: id(&*call.callee),
                    declaration: invocation.declaration,
                    parameters: parameters.clone(),
                    contracts: invocation.contracts.clone(),
                    return_contract: invocation.return_contract.clone(),
                    return_type,
                    substitution,
                },
            );
        } else {
            output.deferred.insert(node, PendingCall::Inference);
        }
    }
    for &node in &ids {
        if let Some(field) = program
            .node(node)
            .unwrap()
            .as_any()
            .downcast_ref::<ast::FieldAccessExpression>()
        {
            let receiver = id(&*field.receiver);
            if let Some(owner) = s.graph.resolve(s.inputs[&receiver].slot, &mut s.types) {
                if members.get(node).is_some_and(|m| m.owner != owner) {
                    if let Some(member) =
                        types::member_ops::select(&mut s, &mut members, field, owner).map_err(
                            |e| vec![error(node, CallErrorKind::Member(format!("{e:?}")))],
                        )?
                    {
                        if member.signature.is_some() {
                            let ty = s.graph.resolve(s.inputs[&node].slot, &mut s.types);
                            if let Some(ty) = ty {
                                if let Some(c) = callables.resolved.get_mut(&node) {
                                    c.ty = ty;
                                }
                            }
                        }
                        members.resolved.insert(node, member);
                    }
                }
            }
        }
    }
    if complete {
        types::values::range_calls(&s, &output, &mut values)
            .map_err(|(node, message)| vec![error(node, CallErrorKind::Value(message))])?;
    }
    s.publish();
    for (&node, &ty) in &s.output.resolved {
        if !matches!(s.types.get(ty), Some(Type::Address(_))) || !s.includes(node) {
            continue;
        }
        let mut current = Some(node);
        let mut unchecked = false;
        while let Some(n) = current {
            if program
                .node(n)
                .is_some_and(|n| n.as_any().is::<ast::UncheckedInstruction>())
            {
                unchecked = true;
                break;
            }
            current = program.parent(n);
        }
        if !unchecked {
            return Err(vec![error(
                node,
                CallErrorKind::Value(
                    "native address values are only usable inside unchecked".into(),
                ),
            )]);
        }
    }
    let roots: Vec<_> = s.output.resolved.iter().map(|(&n, &t)| (n, t)).collect();
    types::feature_ops::materialized(program, &mut s.types, &mut output.features, &roots).map_err(
        |errors| {
            errors
                .into_iter()
                .map(|e| error(e.node_id, CallErrorKind::Constraint(e.to_string())))
                .collect::<Vec<_>>()
        },
    )?;
    s.output.inference = original;
    if s.context_root.is_some() {
        members.dereferences.retain(|&n, _| s.includes(n));
        members.resolved.retain(|&n, _| s.includes(n));
        members.byte_ranges.retain(|&n, _| s.includes(n));
        members.sequence_pushes.retain(|&n, _| s.includes(n));
        members.sequence_queries.retain(|&n, _| s.includes(n));
        members.deferred.retain(|&n, _| s.includes(n));
        callables.resolved.retain(|&n, _| s.includes(n));
        callables.deferred.retain(|&n, _| s.includes(n));
        callables.statics.retain(|&n, _| s.includes(n));
        callables
            .features
            .checks
            .retain(|key, _| s.includes(key.node_id));
    }
    members.inference = inference.clone();
    callables.inference = inference.clone();
    output.inference = inference;
    let mut nodes = s.base_nodes.clone();
    nodes.extend(&s.output.added_nodes);
    nodes.retain(|&n, _| s.includes(n));
    let mut symbols = s.base_symbols.clone();
    symbols.extend(&s.output.inferred_symbols);
    let equalities = s
        .deferred_equalities
        .iter()
        .filter_map(|&(_, _, n)| s.includes(n).then_some(n))
        .collect();
    let Session {
        types,
        output: expressions,
        ..
    } = s;
    Ok(Draft {
        types,
        expressions,
        operators,
        members,
        callables,
        calls: output,
        values,
        nodes,
        symbols,
        equalities,
    })
}

fn enclosing_closure(program: &Program, mut node: NodeId) -> Option<NodeId> {
    while let Some(p) = program.parent(node) {
        node = p;
        let any = program.node(node)?.as_any();
        if any.is::<ast::ClosureExpression>() {
            return Some(node);
        }
        if any.is::<ast::FunctionDefinition>()
            || any.is::<ast::MethodDefinition>()
            || any.is::<ast::ConstructorDefinition>()
        {
            return None;
        }
    }
    None
}
fn id<T: Identified + ?Sized>(v: &T) -> NodeId {
    v.node_id().unwrap()
}
