//! Transactional publication of ownership proofs from completed semantic data.
use super::*;
use crate::{
    Program,
    ast::{NodeId, Span},
    body_typer::BodyKey,
    types::{Type, TypeTable},
};
use std::{
    collections::{HashMap, HashSet},
    fmt,
    sync::Arc,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnershipError {
    pub declaration: Option<NodeId>,
    pub node: Option<NodeId>,
    pub span: Option<Span>,
    pub error: ValidationError,
}
impl fmt::Display for OwnershipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(s) = self.span {
            write!(f, "{}:{}: ", s.line, s.column)?;
        }
        write!(f, "ownership validation: {:?}", self.error)
    }
}
impl std::error::Error for OwnershipError {}

#[derive(Default)]
pub struct OwnershipAnalyzer;
impl OwnershipAnalyzer {
    pub fn new() -> Self {
        Self
    }
    /// Reads existing semantic data only. Failure leaves Program unchanged and
    /// cannot expose a partial proof or invalidate a prior successful result.
    pub fn resolve(&self, program: &mut Program) -> Result<(), Vec<OwnershipError>> {
        let report = |declaration, node, error| OwnershipError {
            declaration,
            node,
            span: node.and_then(|n| program.node(n)).map(|n| n.span()),
            error,
        };
        if !program.has_type_resolution() {
            return Err(vec![report(
                None,
                None,
                lowering::gap("completed type resolution is required"),
            )]);
        }
        // Unsupported runtime effects must not disappear during body selection
        // or shape construction. Check their existing AST components once,
        // including declaration annotations on unused generic templates.
        let mut unsupported = vec![];
        for node in program.node_ids() {
            if program.is_active(node) == Some(false) {
                continue;
            }
            let component = program.node(node).unwrap();
            if component.as_any().is::<crate::ast::LockAnnotation>()
                || component.as_any().is::<crate::ast::LockOnAnnotation>()
            {
                let mut declaration = program.parent(node);
                while let Some(parent) = declaration {
                    let any = program.node(parent).unwrap().as_any();
                    if any.is::<crate::ast::FunctionDefinition>()
                        || any.is::<crate::ast::MethodDefinition>()
                        || any.is::<crate::ast::ConstructorDefinition>()
                        || any.is::<crate::ast::StructDefinition>()
                        || any.is::<crate::ast::ClosureExpression>()
                    {
                        break;
                    }
                    declaration = program.parent(parent);
                }
                unsupported.push(report(
                    declaration,
                    Some(node),
                    lowering::gap(
                        "runtime synchronization annotation requires a validated intrinsic effect contract",
                    ),
                ));
            }
        }
        if !unsupported.is_empty() {
            return Err(unsupported);
        }
        let mut types = program.types().clone();
        let mut shapes = ShapeTable::default();
        let mut keys = HashSet::new();
        for signature in program.signatures().functions() {
            if program.is_active(signature.declaration) == Some(false) {
                continue;
            }
            if signature.generic_parameters.is_empty()
                && signature
                    .receiver
                    .iter()
                    .chain(&signature.parameters)
                    .all(|p| p.ty.type_id().is_some_and(|t| !dependent(&types, t)))
                && !dependent(
                    &types,
                    program.function_return_type(signature.symbol).unwrap(),
                )
            {
                keys.insert(BodyKey {
                    declaration: signature.declaration,
                    arguments: vec![],
                });
            }
        }
        for c in program.body_types().contexts() {
            // Body typing also saves data-declaration contexts for associated
            // constant initializers. Only callable interfaces have runtime effects.
            if program.signature_of(c.key.declaration).is_some() {
                keys.insert(c.key.clone());
            }
        }
        for signature in program.signatures().variants() {
            if !dependent(&types, signature.enum_type) {
                keys.insert(BodyKey {
                    declaration: signature.declaration,
                    arguments: vec![],
                });
            }
        }
        for call in program
            .call_types()
            .resolved()
            .filter(|c| program.call_types().byte_range(c.node_id).is_none())
            .chain(program.body_types().contexts().flat_map(|c| {
                c.calls
                    .resolved()
                    .filter(|call| c.calls.byte_range(call.node_id).is_none())
            }))
        {
            if !call
                .parameters
                .iter()
                .chain(std::iter::once(&call.return_type))
                .any(|&t| dependent(&types, t))
            {
                let mut arguments: Vec<_> = call.substitution.iter().collect();
                arguments.sort_by_key(|x| x.0);
                keys.insert(super::effects::callable_key(
                    program,
                    call.declaration,
                    arguments,
                ));
            }
        }
        for (_, t) in program.types().iter() {
            if let Type::Callable(c) = t {
                if c.generic_parameters.is_empty()
                    && c.parameters
                        .iter()
                        .chain(std::iter::once(&c.return_type))
                        .all(|&t| !dependent(&types, t))
                    && program
                        .node(c.declaration)
                        .is_some_and(|n| n.as_any().is::<crate::ast::ClosureExpression>())
                {
                    let mut arguments = c.arguments.clone();
                    arguments.sort_by_key(|x| x.0);
                    keys.insert(BodyKey {
                        declaration: c.declaration,
                        arguments,
                    });
                }
            }
        }
        let mut keys: Vec<_> = keys
            .into_iter()
            .filter(|key| {
                super::effects::callable_parameters(program, key.declaration)
                    .iter()
                    .all(|symbol| {
                        key.arguments
                            .iter()
                            .find(|(s, _)| s == symbol)
                            .is_some_and(|(_, ty)| !dependent(&types, *ty))
                    })
            })
            .collect();
        keys.sort_by(|a, b| {
            a.declaration
                .cmp(&b.declaration)
                .then(a.arguments.cmp(&b.arguments))
        });
        // Generate the finite schema equations before validating any body.
        // In particular an empty retained-parameter body still needs its
        // complete recursive finalization contract.
        loop {
            let pending: Vec<_> = types
                .iter()
                .filter_map(|(ty, _)| {
                    (!dependent(&types, ty) && shapes.get(ty).is_none()).then_some(ty)
                })
                .collect();
            if pending.is_empty() {
                break;
            }
            if shapes.iter().len() + pending.len() > 4096 {
                return Err(vec![report(
                    None,
                    None,
                    lowering::gap("ownership schema convergence limit exceeded"),
                )]);
            }
            let mut builder =
                ShapeBuilder::with_table(program, &mut types, std::mem::take(&mut shapes));
            for ty in pending {
                builder
                    .shape(ty)
                    .map_err(|error| vec![report(None, None, error)])?;
            }
            shapes = builder.into_table();
        }
        let mut effects = EffectTable::default();
        let mut errors = vec![];
        let mut queued: HashSet<_> = keys.iter().cloned().collect();
        let mut cursor = 0;
        for key in cleanup_keys(program, &types) {
            if queued.insert(key.clone()) {
                keys.push(key);
            }
        }
        while cursor < keys.len() {
            let key = keys[cursor].clone();
            cursor += 1;
            if cursor > 4096 {
                return Err(vec![report(
                    Some(key.declaration),
                    Some(key.declaration),
                    lowering::gap("ownership effect compilation limit exceeded"),
                )]);
            }
            match lowering::Lowerer::compile(program, &mut types, &mut shapes, key.clone()) {
                Ok(code) => {
                    for block in &code.graph.blocks {
                        for instruction in &block.instructions {
                            if let FlowInstruction::Invoke { callee, .. } = &instruction.instruction
                            {
                                if queued.insert(callee.clone()) {
                                    keys.push(callee.clone());
                                }
                            }
                        }
                    }
                    effects.entries.insert(key.clone(), Arc::new(code));
                }
                Err(error) => {
                    errors.push(report(Some(key.declaration), Some(key.declaration), error))
                }
            }
            for key in cleanup_keys(program, &types) {
                if queued.insert(key.clone()) {
                    keys.push(key);
                }
            }
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        for (key, code) in &effects.entries {
            if let Some(signature) = program.signature_of(key.declaration) {
                if signature.receiver.is_some()
                    && program.symbols().symbol(signature.symbol).unwrap().name == "clean"
                {
                    if code.parameters.len() != 1
                        || code.parameters[0].contract.retain
                        || !matches!(types.get(code.return_type), Some(Type::Unit))
                    {
                        errors.push(report(Some(key.declaration),Some(key.declaration),lowering::gap("clean must temporarily acquire self, accept no arguments and return unit")));
                    } else {
                        effects.cleanups.insert(code.parameters[0].ty, key.clone());
                    }
                }
            }
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        let mut identities = OwnershipIdentities::new();
        let mut bodies = HashMap::new();
        let recursive = super::recursive::recursive_keys(&effects);
        for key in &keys {
            effects.contracts.insert(
                key.clone(),
                EffectContract {
                    recursive: recursive.contains(key),
                    ..EffectContract::default()
                },
            );
        }
        effects.generate_finalizers(&shapes);
        // These are equations over the saved primitive graphs. Lowering/AST
        // analysis has already finished; each round propagates contract facts.
        loop {
            let assumptions = effects.clone();
            let mut changed = false;
            for key in &keys {
                let code = assumptions.entries[key].clone();
                let proof = evaluate_equation(
                    program,
                    &mut types,
                    &mut shapes,
                    &mut identities,
                    &assumptions,
                    &code,
                )
                .map_err(|error| {
                    vec![report(Some(key.declaration), Some(key.declaration), error)]
                })?;
                changed |= effects
                    .contracts
                    .get_mut(key)
                    .unwrap()
                    .absorb(&proof, &identities)
                    .map_err(|error| {
                        vec![report(Some(key.declaration), Some(key.declaration), error)]
                    })?;
            }
            changed |= effects.generate_finalizers(&shapes);
            if !changed {
                break;
            }
        }
        for contract in effects.contracts.values_mut() {
            contract.proved = true;
        }
        // Discharge every generated finalizer hypothesis using the same engine,
        // including clean callbacks, exact child loans, and recursive references.
        for (&ty, finalizer) in &effects.finalizers {
            if finalizer
                .children
                .values()
                .copied()
                .chain(finalizer.element)
                .any(|ty| !effects.finalizers.contains_key(&ty))
                || finalizer
                    .cleanup
                    .as_ref()
                    .is_some_and(|key| !effects.contracts.get(key).is_some_and(|c| c.proved))
            {
                return Err(vec![report(
                    None,
                    None,
                    lowering::gap("unresolved finalization contract dependency"),
                )]);
            }
            let shape = shapes.get(ty).unwrap().clone();
            let mut runner =
                FlowRunner::new(Engine::new(&mut identities, program.symbols(), &types))
                    .with_effects(&effects);
            let state = FlowState::new(PathState::new(program.symbols()));
            runner
                .explore(&state, |runner, state| {
                    let label = runner
                        .engine
                        .ids
                        .fresh_label(LabelOrigin::Temporary(NodeId::new(0)));
                    runner.engine.apply(
                        &mut state.path,
                        &Operation::Create {
                            destination: label,
                            shape: shape.clone(),
                        },
                    )?;
                    runner.engine.apply(
                        &mut state.path,
                        &Operation::Finalize {
                            source: Region::whole(label),
                        },
                    )
                })
                .map_err(|error| vec![report(None, None, error)])?;
        }
        for finalizer in effects.finalizers.values_mut() {
            finalizer.proved = true;
        }
        for key in keys {
            let code = effects.entries[&key].clone();
            let fault = key.declaration;
            let proof = evaluate_equation(
                program,
                &mut types,
                &mut shapes,
                &mut identities,
                &effects,
                &code,
            );
            match proof {
                Ok(proof) => {
                    if proof.exits.iter().any(|e| match e.value {
                        None => !matches!(types.get(code.return_type), Some(Type::Unit)),
                        Some(slot) if e.state.constants.contains_key(&slot) => {
                            e.state.constants[&slot].0.ty != code.return_type
                        }
                        Some(slot) => e
                            .state
                            .bindings
                            .get(&slot)
                            .and_then(|label| e.state.path.lookup(*label))
                            .and_then(|v| v.owners)
                            .and_then(|v| v.stack.active())
                            .and_then(|o| identities.address(o.tree().address()))
                            .is_none_or(|a| a.ty != code.return_type),
                    }) {
                        errors.push(report(
                            Some(key.declaration),
                            Some(key.declaration),
                            lowering::gap("reachable exit lacks the declared return value"),
                        ));
                    } else {
                        bodies.insert(
                            key,
                            BodyOwnership {
                                effects: code,
                                proof,
                            },
                        );
                    }
                }
                Err(error) => errors.push(report(Some(key.declaration), Some(fault), error)),
            }
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        program.install_ownership(
            types,
            OwnershipInfo {
                type_generation: Arc::new(()),
                identities,
                shapes,
                effects,
                bodies,
                complete: true,
            },
        );
        Ok(())
    }
}

fn cleanup_keys(program: &Program, types: &TypeTable) -> Vec<BodyKey> {
    let mut keys = vec![];
    for (ty, description) in types.iter() {
        if dependent(types, ty) {
            continue;
        }
        if let Type::Struct { symbol, arguments } = description {
            let data = program.symbols().symbol(*symbol).unwrap();
            if let Some(clean) = data
                .member_scope
                .and_then(|scope| program.symbols().lookup_local(scope, "clean"))
                .and_then(|s| program.signature(s))
            {
                keys.push(super::effects::callable_key(
                    program,
                    clean.declaration,
                    data.generic_parameters
                        .iter()
                        .copied()
                        .zip(arguments.iter().copied()),
                ));
            }
        }
    }
    keys
}

fn dependent(types: &TypeTable, t: crate::types::TypeId) -> bool {
    match types.get(t) {
        Some(Type::Parameter { .. }) => true,
        Some(
            Type::Struct { arguments, .. } | Type::Enum { arguments, .. } | Type::Tuple(arguments),
        ) => arguments.iter().any(|&t| dependent(types, t)),
        Some(Type::Partial { base, .. }) => dependent(types, *base),
        Some(Type::Sequence(element)) => dependent(types, *element),
        Some(Type::Callable(c) | Type::Future(c)) => {
            !c.generic_parameters.is_empty()
                || c.parameters
                    .iter()
                    .chain(std::iter::once(&c.return_type))
                    .any(|&t| dependent(types, t))
        }
        _ => false,
    }
}

fn evaluate_equation(
    program: &Program,
    types: &mut TypeTable,
    shapes: &mut ShapeTable,
    identities: &mut OwnershipIdentities,
    effects: &EffectTable,
    code: &CallableEffects,
) -> Result<FlowResult, ValidationError> {
    let mut shape_builder = ShapeBuilder::with_table(program, types, std::mem::take(shapes));
    let schemas = code
        .parameters
        .iter()
        .map(|p| shape_builder.shape(p.ty))
        .collect::<Result<Vec<_>, _>>();
    *shapes = shape_builder.into_table();
    let schemas = schemas?;
    let mut state = FlowState::new(PathState::new(program.symbols()));
    let mut engine = Engine::new(identities, program.symbols(), types);
    let mut sources = vec![];
    for (p, shape) in code.parameters.iter().zip(schemas) {
        let label = engine.ids.fresh_label(p.origin);
        let pos = engine
            .apply(
                &mut state.path,
                &Operation::Create {
                    destination: label,
                    shape,
                },
            )?
            .value
            .unwrap();
        state.inputs.push(pos.address);
        sources.push(label);
    }
    engine.apply(
        &mut state.path,
        &Operation::EnterEffectScope(code.parameter_scope),
    )?;
    for (p, label) in code.parameters.iter().zip(sources) {
        let destination = engine.ids.fresh_label(p.origin);
        engine.apply(
            &mut state.path,
            &Operation::Transfer {
                source: Region::whole(label),
                destination,
                contract: p.contract,
            },
        )?;
        state.bindings.insert(p.slot, destination);
    }
    let mut runner = FlowRunner::new(engine).with_effects(effects);
    runner.call_stack.push(code.key.clone());
    if code.is_async {
        runner.suspension_base = Some(1);
    }
    runner.run(&code.graph, state).map_err(|e| e.error)
}
