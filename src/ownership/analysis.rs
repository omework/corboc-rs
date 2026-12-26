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
mod mutations;
mod selection;
mod interfaces;
mod state;
pub use state::StateOwnershipValidation;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnershipError {
    pub declaration: Option<NodeId>,
    pub node: Option<NodeId>,
    pub span: Option<Span>,
    pub error: ValidationError,
    pub detail: Option<String>,
}
impl fmt::Display for OwnershipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(s) = self.span {
            write!(f, "{}:{}: ", s.line, s.column)?;
        }
        if let Some(detail) = &self.detail {
            write!(f, "ownership validation: {detail}")
        } else {
            write!(f, "ownership validation: {:?}", self.error)
        }
    }
}
impl std::error::Error for OwnershipError {}

/// Format errors from saved semantic identities. All ownership entry points
/// use this diagnostic; formatting never runs a compiler pass.
fn ownership_error(
    program: &Program,
    declaration: Option<NodeId>,
    node: Option<NodeId>,
    error: ValidationError,
) -> OwnershipError {
    let detail = if let ValidationError::ReturnRelationship {
        declaration,
        expected,
        possible_inputs,
    } = &error
    {
        program.signature_of(*declaration).map(|signature| {
                    let names: Vec<_> = signature.receiver.iter().chain(&signature.parameters)
                        .map(|parameter| program.symbols().symbol(parameter.symbol).unwrap().name.as_str()).collect();
                    let input_name = |position: usize| names.get(position).copied().unwrap_or("<capture>").to_string();
                    let origins = possible_inputs.iter().map(|origin| {
                        let mut path = input_name(origin.parameter);
                        for component in &origin.path {
                            match component {
                                Component::Field(field) => {
                                    path.push('.');
                                    path.push_str(&program.symbols().symbol(*field).unwrap().name);
                                },
                                Component::Alternative(variant, payload) => {
                                    path.push_str(&format!("::{}.{payload}", program.symbols().symbol(*variant).unwrap().name));
                                },
                                Component::Index(index) => path.push_str(&format!("[{index}]")),
                                Component::Interval(bounds, _) => path.push_str(&format!("[{}..{}]", bounds.start, bounds.end)),
                                other => path.push_str(&format!(".{other:?}")),
                            }
                        }
                        path
                    }).collect::<Vec<_>>().join(", ");
                    let name = &program.symbols().symbol(signature.symbol).unwrap().name;
                    if expected.is_empty() {
                        format!("{name} returns or contains input storage from [{origins}], but its header declares an independent result; add a return annotation before the body")
                    } else {
                        let declared = expected.iter().map(|group| {
                            let sources = group.iter().map(|source| {
                                let mut path = input_name(source.parameter);
                                if source.partial { path.insert_str(0, "partial "); }
                                for field in &source.fields { path.push('.'); path.push_str(&program.symbols().symbol(*field).unwrap().name); }
                                path
                            }).collect::<Vec<_>>().join(", ");
                            if group.len() == 1 { sources } else { format!("({sources})") }
                        }).collect::<Vec<_>>().join(" | ");
                        format!("{name} does not satisfy #(return: {declared}); possible input origins: [{origins}]")
                    }
                })
    } else if let ValidationError::InvalidUniqueSelection(reason) = &error {
        Some(format!("cannot verify unique selection: {reason}"))
    } else if let ValidationError::UnprovenDisjointness = &error {
        Some("cannot prove this selection is disjoint from a live acquisition".into())
    } else if let ValidationError::UnsettledInput(input) = &error {
        Some(format!(
            "a value inside retained argument {} still owes restitution at exit and is not carried by the result",
            input.parameter + 1
        ))
    } else if let ValidationError::FieldRestitution(field) = &error {
        program.symbols().symbol(*field).map(|symbol| format!(
            "struct field '{}' must be definitively owned and cannot carry a restitution obligation (CORE-07)",
            symbol.name
        ))
    } else {
        None
    };
    OwnershipError {
        declaration,
        node,
        span: node.and_then(|n| program.node(n)).map(|n| n.span()),
        error,
        detail,
    }
}

#[derive(Default)]
pub struct OwnershipAnalyzer;
impl OwnershipAnalyzer {
    pub fn new() -> Self {
        Self
    }
    /// Historical equation-producer oracle. The production driver cannot call
    /// this path; source validation now uses the local mutation scheduler.
    #[cfg(test)]
    pub(super) fn resolve_equations(
        &self,
        program: &mut Program,
    ) -> Result<(), Vec<OwnershipError>> {
        let report = |declaration, node, error| ownership_error(program, declaration, node, error);
        let PreparedOwnership {
            mut types,
            mut shapes,
            mut effects,
            keys,
            ..
        } = prepare(program, &report)?;
        let mut errors = vec![];
        let setup_timing = crate::timing::Span::new("ownership.contract_setup");
        let mut identities = OwnershipIdentities::new();
        let mut bodies = HashMap::new();
        let recursive = super::recursive::recursive_keys(&effects);
        for key in &keys {
            effects.contracts.insert(
                key.clone(),
                EffectContract {
                    recursive: recursive.contains(key),
                    candidate: SimpleStateFunction::candidate(&effects.entries[key]),
                    ..EffectContract::default()
                },
            );
        }
        effects.generate_finalizers(&shapes);
        let mut models = Arc::new(ContractModels::new());
        let mut equations = super::recursive_interface::ContractEquations::default();
        let mut relations = HashMap::new();
        let groups = super::contract_schedule::dependency_groups(&effects, &keys);
        drop(setup_timing);
        let contracts_timing = crate::timing::Span::new("ownership.contracts");
        // Validate components sequentially after their dependencies. Cyclic
        // components keep the same fixed-point solver and proof requirements.
        let mut generation = 0usize;
        for group in groups {
            let mut round = 0usize;
            loop {
                let _round_timing =
                    crate::timing::Span::new(&format!("ownership.round.{}", generation + 1));
                let assumptions = effects.clone();
                generation += 1;
                round += 1;
                if round > 4096 {
                    return Err(vec![report(
                        None,
                        None,
                        lowering::gap(
                            "recursive contract convergence limit exceeded; no proof published",
                        ),
                    )]);
                }
                let mut next_models = models.as_ref().clone();
                let mut changed = false;
                for key in &group {
                    let name = program
                        .declared_symbols(key.declaration)
                        .and_then(|ids| ids.first())
                        .and_then(|&id| program.symbols().symbol(id))
                        .map(|symbol| symbol.name.as_str())
                        .unwrap_or("callable");
                    let _body_timing = crate::timing::Span::new(&format!(
                        "ownership.body.{}.{}.{:?}",
                        key.declaration.index(),
                        name,
                        key.arguments
                    ));
                    let code = assumptions.entries[key].clone();
                    let proof = crate::timing::measure("ownership.evaluate", || {
                        evaluate_equation(
                            program,
                            &mut types,
                            &mut shapes,
                            &mut identities,
                            &assumptions,
                            &code,
                            models.clone(),
                            recursive.contains(key),
                        )
                    })
                    .map_err(|error| {
                        vec![report(Some(key.declaration), Some(key.declaration), error)]
                    })?;
                    effects.contracts.get_mut(key).unwrap().body_validations += 1;
                    if recursive.contains(key) {
                        let _interface_timing =
                            crate::timing::Span::new("ownership.recursive_interface");
                        let relation =
                            equations.relation(&proof, &identities).map_err(|error| {
                                vec![report(Some(key.declaration), Some(key.declaration), error)]
                            })?;
                        let closure = match relations.get(key) {
                            Some(previous) => equations
                                .closure(previous, &relation, generation)
                                .map_err(|error| {
                                    vec![report(
                                        Some(key.declaration),
                                        Some(key.declaration),
                                        error,
                                    )]
                                })?,
                            None => None,
                        };
                        changed |= closure.is_none();
                        effects.contracts.get_mut(key).unwrap().fixed_point = closure.map(Arc::new);
                        relations.insert(key.clone(), relation);
                        let model = Arc::new(GuardedContractModel {
                            generation,
                            proof: proof.clone(),
                            program: code.clone(),
                            hypotheses: models.clone(),
                        });
                        effects.contracts.get_mut(key).unwrap().equation_model =
                            Some(model.clone());
                        next_models.insert(key.clone(), model);
                    }
                    changed |= crate::timing::measure("ownership.contract_effects", || {
                        effects.contracts.get_mut(key).unwrap().absorb(
                            &proof,
                            &identities,
                            &code,
                            &types,
                            &assumptions,
                        )
                    })
                    .map_err(|error| {
                        vec![report(Some(key.declaration), Some(key.declaration), error)]
                    })?;
                }
                models = Arc::new(next_models);
                changed |= effects.generate_finalizers(&shapes);
                let acyclic = group.len() == 1
                    && !recursive.contains(&group[0])
                    && !effects.cleanups.values().any(|key| key == &group[0]);
                if acyclic || !changed {
                    break;
                }
            }
        }
        drop(contracts_timing);
        let return_timing = crate::timing::Span::new("ownership.return_contracts");
        // A declared interface is proved against the exact converged body,
        // never silently enriched from that body's discovered relationships.
        for key in &keys {
            let code = &effects.entries[key];
            let proof = effects.contracts[key].guarded_model.as_ref().unwrap();
            let certificate =
                super::return_contract::verify(proof, code, &identities).map_err(|error| {
                    vec![report(Some(key.declaration), Some(key.declaration), error)]
                })?;
            effects.contracts.get_mut(key).unwrap().return_proof = certificate.map(Arc::new);
        }
        drop(return_timing);
        let finalizers_timing = crate::timing::Span::new("ownership.finalizers");
        for contract in effects.contracts.values_mut() {
            if contract.recursive
                && !contract
                    .fixed_point
                    .as_ref()
                    .is_some_and(|fixed| fixed.is_closed())
            {
                return Err(vec![report(
                    None,
                    None,
                    lowering::gap("recursive contract lacks its discharged interface certificate"),
                )]);
            }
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
            verify_finalizer_evolving(program, &mut types, &mut identities, &effects, shape)
                .map_err(|error| vec![report(None, None, error)])?;
        }
        for finalizer in effects.finalizers.values_mut() {
            finalizer.proved = true;
        }
        drop(finalizers_timing);
        let _publication_timing = crate::timing::Span::new("ownership.publication");
        for key in keys {
            let code = effects.entries[&key].clone();
            // The converged round already checked the complete primitive graph
            // against unchanged hypotheses. Publish that exact successful proof,
            // including its construction/lifetime identities, rather than
            // executing the same ownership program once more for publication.
            let Some(proof) = effects.contracts[&key].guarded_model.clone() else {
                errors.push(report(
                    Some(key.declaration),
                    Some(key.declaration),
                    lowering::gap("converged callable has no saved ownership proof"),
                ));
                continue;
            };
            bodies.insert(
                key,
                BodyOwnership {
                    effects: code,
                    proof,
                },
            );
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        program.install_ownership(
            types,
            OwnershipInfo {
                type_generation: Arc::new(()),
                identities: Arc::new(identities),
                shapes,
                effects,
                bodies,
                complete: true,
                declared_calls: None,
            },
            None,
        );
        Ok(())
    }
}

/// Frozen concrete schemas and saved primitive graphs shared by ownership
/// consumers. Preparation reads successful type resources once, without checking
/// a callee body or publishing ownership/physical evidence.
pub(super) struct PreparedOwnership {
    pub types: TypeTable,
    pub shapes: ShapeTable,
    pub effects: EffectTable,
    pub keys: Vec<BodyKey>,
    pub flow: HashMap<BodyKey, execution::BodyFlow>,
}

pub(super) fn prepare(
    program: &Program,
    report: &dyn Fn(Option<NodeId>, Option<NodeId>, ValidationError) -> OwnershipError,
) -> Result<PreparedOwnership, Vec<OwnershipError>> {
    let inputs_timing = crate::timing::Span::new("ownership.inputs");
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
        .filter(|c| !program.call_types().is_primitive(c.node_id))
        .chain(program.body_types().contexts().flat_map(|c| {
            c.calls
                .resolved()
                .filter(|call| !c.calls.is_primitive(call.node_id))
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
    drop(inputs_timing);
    let shapes_timing = crate::timing::Span::new("ownership.shapes");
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
    drop(shapes_timing);
    let lowering_timing = crate::timing::Span::new("ownership.lowering");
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
        match lowering::Lowerer::compile_with_mutations(
            program,
            &mut types,
            &mut shapes,
            key.clone(),
        ) {
            Ok((mut code, mutations, places)) => {
                effects.places.insert(key.clone(), std::sync::Arc::new(places));
                if code.return_contract.is_none() && interfaces::independent_scalar_closure(&code, &types) {
                    code.return_contract = Some(crate::types::ReturnContract::default());
                }
                effects.rhs_mutations.insert(key.clone(), mutations);
                let declaration = program.node(key.declaration).map(|node| node.as_any());
                let constructor = declaration
                    .and_then(|node| node.downcast_ref::<crate::ast::ConstructorDefinition>());
                if constructor.is_some() {
                    effects.constructed_returns.insert(key.clone());
                    let bindings =
                        interfaces::address_bindings(&code).map_err(|(node, error)| {
                            vec![report(Some(key.declaration), Some(node), error)]
                        })?;
                    if !bindings.is_empty() {
                        effects.address_inputs.insert(key.clone(), bindings);
                    }
                }
                if let Some(field) = program.signatures().dereference_field(key.declaration) {
                    effects
                        .address_results
                        .insert(key.clone(), Component::Field(field));
                }
                // With no user instructions the compiler's BeginInitialization
                // is the complete initializer. Its direct sequences start at
                // zero regardless of the configured backing capacity. A user
                // body can populate them, so its result stays opaque here.
                let default_sequences = constructor.is_some_and(|c| {
                    c.parameters.is_empty()
                        && c.return_annotation.is_none()
                        && c.body.statements.is_empty()
                        && c.body.tail.is_none()
                        && shapes.get(code.return_type).is_some_and(|shape| {
                            shape
                                .children
                                .values()
                                .any(|field| shapes.sequence_element(field.ty).is_some())
                        })
                });
                // Retaining a descriptor in a field preserves its exact
                // attachment. Reuse the finite construction recipe for that
                // mapping, including nested holders. Body checks still run.
                let stores_binding = constructor.is_some()
                    && code.parameters.iter().any(|p| {
                        p.contract.retain
                            && shapes.get(p.ty).is_some_and(|s| s.contains_address(&types))
                    });
                if (default_sequences
                    || stores_binding
                    || declaration.is_some_and(|node| node.is::<crate::ast::EnumVariant>()))
                    && let Some(mapping) = SimpleStateFunction::candidate(&code)
                {
                    effects.intrinsic_constructions.insert(key.clone(), mapping);
                }
                for block in &code.graph.blocks {
                    for instruction in &block.instructions {
                        if let FlowInstruction::Invoke { callee, .. } = &instruction.instruction {
                            if queued.insert(callee.clone()) {
                                keys.push(callee.clone());
                            }
                        }
                    }
                }
                if effects
                    .entries
                    .insert(key.clone(), Arc::new(code))
                    .is_none()
                {
                    effects
                        .by_declaration
                        .entry(key.declaration)
                        .or_default()
                        .push(key.clone());
                }
            }
            Err(error) => errors.push(report(Some(key.declaration), Some(key.declaration), error)),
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
    if let Err((node, error)) = selection::prepare(program, &types, &shapes, &mut effects) {
        return Err(vec![report(Some(node), Some(node), error)]);
    }
    drop(lowering_timing);
    for (key, code) in &effects.entries {
        let mut positions = code
            .graph
            .blocks
            .iter()
            .flat_map(|block| &block.instructions)
            .filter_map(|located| match &located.instruction {
                FlowInstruction::Assign {
                    target,
                    acquired: true,
                    ..
                } if target.path.is_empty() => Some(target.slot),
                FlowInstruction::Assign {
                    source,
                    effect: AssignmentEffect::Temporary,
                    ..
                }
                | FlowInstruction::CheckTemporarySource(source)
                    if source.path.is_empty() =>
                {
                    Some(source.slot)
                }
                _ => None,
            })
            .collect::<HashSet<_>>();
        interfaces::propagate_positions(code, &effects, &mut positions);
        for (block, code) in code.graph.blocks.iter().enumerate() {
            for (instruction, located) in code.instructions.iter().enumerate() {
                if matches!(&located.instruction, FlowInstruction::Invoke { output, .. } if positions.contains(output))
                {
                    effects
                        .position_results
                        .insert((key.clone(), BlockId(block), instruction));
                }
            }
        }
    }
    Ok(PreparedOwnership {
        types,
        shapes,
        effects,
        keys,
        flow: HashMap::new(),
    })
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

pub(super) fn evaluate_equation(
    program: &Program,
    types: &mut TypeTable,
    shapes: &mut ShapeTable,
    identities: &mut OwnershipIdentities,
    effects: &EffectTable,
    code: &CallableEffects,
    models: Arc<ContractModels>,
    parametric: bool,
) -> Result<Arc<GuardedBodyProof>, ValidationError> {
    let (mut engine, entry) =
        prepare_body_entry(program, types, shapes, identities, code, parametric)?;
    GuardedBodyProof::run_equation(&mut engine, effects, code, entry, models)
        .map(Arc::new)
        .map_err(|error| error.error)
}

pub(super) fn evaluate_frontier(
    program: &Program,
    types: &mut TypeTable,
    shapes: &mut ShapeTable,
    identities: &mut OwnershipIdentities,
    effects: &EffectTable,
    code: &CallableEffects,
) -> Result<Arc<GuardedBodyProof>, ValidationError> {
    let (mut engine, entry) = prepare_body_entry(program, types, shapes, identities, code, true)?;
    GuardedBodyProof::run_contract_frontier(&mut engine, effects, code, entry)
        .map(Arc::new)
        .map_err(|error| error.error)
}

pub(super) fn prepare_body_schemas(
    program: &Program,
    types: &mut TypeTable,
    shapes: &mut ShapeTable,
    code: &CallableEffects,
) -> Result<(), ValidationError> {
    let mut shape_builder = ShapeBuilder::with_table(program, types, std::mem::take(shapes));
    let schemas = code
        .parameters
        .iter()
        .map(|parameter| shape_builder.shape(parameter.ty))
        .collect::<Result<Vec<_>, _>>();
    *shapes = shape_builder.into_table();
    schemas.map(|_| ())
}

fn prepare_body_entry<'a>(
    program: &'a Program,
    types: &'a mut TypeTable,
    shapes: &mut ShapeTable,
    identities: &'a mut OwnershipIdentities,
    code: &CallableEffects,
    parametric: bool,
) -> Result<(Engine<'a>, EvolvingBodyEntry), ValidationError> {
    prepare_body_schemas(program, types, shapes, code)?;
    let mut engine = Engine::new(identities, program.symbols(), types);
    let entry = if parametric {
        engine.body_entry_parametric_evolving(code, shapes)?
    } else {
        engine.body_entry_evolving(code, shapes)?
    };
    Ok((engine, entry))
}

fn verify_finalizer_evolving(
    program: &Program,
    types: &mut TypeTable,
    identities: &mut OwnershipIdentities,
    effects: &EffectTable,
    shape: ValueShape,
) -> Result<(), ValidationError> {
    let unit = types
        .intern(Type::Unit)
        .map_err(|_| lowering::gap("missing unit finalizer result"))?;
    let node = NodeId::new(0);
    let code = CallableEffects {
        key: BodyKey {
            declaration: node,
            arguments: vec![],
        },
        parameter_scope: program.root_scope(),
        parameters: vec![],
        return_type: unit,
        graph: FlowGraph {
            entry: BlockId(0),
            blocks: vec![FlowBlock {
                instructions: vec![
                    LocatedInstruction {
                        node,
                        instruction: FlowInstruction::Bind {
                            slot: SlotId(0),
                            origin: LabelOrigin::Temporary(node),
                            value: ValueInit::Fresh(shape),
                        },
                    },
                    LocatedInstruction {
                        node,
                        instruction: FlowInstruction::Finalize(Place::whole(SlotId(0))),
                    },
                ],
                terminator: Terminator::Exit {
                    unwind: 1,
                    value: None,
                },
            }],
        },
        origins: HashMap::new(),
        captures: vec![],
        is_async: false,
        return_contract: None,
    };
    let mut engine = Engine::new(identities, program.symbols(), types);
    let entry = engine.body_entry_evolving(&code, &ShapeTable::default())?;
    GuardedBodyProof::run(&mut engine, effects, &code, entry)
        .map(|_| ())
        .map_err(|error| error.error)
}
