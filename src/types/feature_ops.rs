use crate::{
    ast::{self, NodeId, ScopeId},
    feature_checker::{
        FeatureAlternativeFailure, FeatureError, FeatureErrorKind, FeatureMemberFailure,
        MemberMismatch,
    },
    program::Program,
    symbol::{SymbolId, SymbolKind},
    types::{
        self, FeatureCheck, FeatureEvidence, FeatureKey, FeatureMemberWitness, FeatureStatus,
        FeatureTable, FunctionSignature, ParameterSignature, PendingFeature, SignatureType,
        Substitution, Type, TypeId, TypeTable,
    },
};
use std::collections::{HashMap, HashSet};

// A dependent failure is an obligation, whereas a universally quantified method
// binder must be justified by the bounds its caller is actually promised.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Dependent,
    Universal,
}
enum Decision {
    Yes(Vec<FeatureEvidence>),
    Pending(Vec<PendingFeature>),
    No(Vec<FeatureAlternativeFailure>),
    Excluded {
        parameter: SymbolId,
        restriction: NodeId,
    },
}
enum MemberDecision {
    Yes,
    Pending(Vec<PendingFeature>),
    No(MemberMismatch),
}
pub(crate) struct Pass<'a> {
    pub program: &'a Program,
    pub types: TypeTable,
    pub output: FeatureTable,
    pub active: HashSet<(SymbolId, TypeId)>,
    pub universal: HashSet<SymbolId>,
    pub errors: Vec<FeatureError>,
}
impl Pass<'_> {
    pub fn run(&mut self) {
        // Freeze finite inputs. Generated signatures are visited structurally;
        // checking does not expand a transitive closure of nominal namespaces.
        let mut inputs = HashSet::new();
        for application in self.program.generics().applications.values() {
            inputs.insert((application.node_id, application.ty));
        }
        let source_types: HashSet<_> = inputs.iter().map(|&(_, ty)| ty).collect();
        for specialization in self.program.generics().specializations() {
            let symbol = self.types.get(specialization.ty).unwrap().symbol().unwrap();
            let declaration = self.program.symbols().symbol(symbol).unwrap().declaration;
            // Avoid redundant prototype-location checks when a source occurrence exists.
            if !source_types.contains(&specialization.ty) {
                inputs.insert((declaration, specialization.ty));
            }
            for (&member, &ty) in &specialization.members {
                inputs.insert((
                    self.program.symbols().symbol(member).unwrap().declaration,
                    ty,
                ));
            }
            for method in specialization.methods.values() {
                Self::signature_inputs(&mut inputs, method);
            }
            for variant in specialization.variants.values() {
                inputs.extend(variant.payload.iter().map(|&ty| (variant.declaration, ty)));
            }
        }
        for function in self.program.signatures().functions() {
            Self::signature_inputs(&mut inputs, function);
        }
        let mut pending: Vec<_> = inputs.iter().copied().collect();
        while let Some((node, ty)) = pending.pop() {
            let children = match self.types.get(ty).unwrap() {
                Type::Struct { arguments, .. }
                | Type::Enum { arguments, .. }
                | Type::Parameter { arguments, .. }
                | Type::Tuple(arguments) => arguments.as_slice(),
                Type::Partial { base, .. } => std::slice::from_ref(base),
                Type::Sequence(element) => std::slice::from_ref(element),
                _ => &[],
            };
            for &child in children {
                if inputs.insert((node, child)) {
                    pending.push((node, child));
                }
            }
        }
        let mut inputs: Vec<_> = inputs.into_iter().collect();
        inputs.sort();
        for (node, application) in inputs {
            let (symbol, arguments) = match self.types.get(application).unwrap().clone() {
                Type::Struct { symbol, arguments }
                | Type::Enum { symbol, arguments }
                | Type::Parameter { symbol, arguments } => (symbol, arguments),
                _ => continue,
            };
            let parameters = &self
                .program
                .symbols()
                .symbol(symbol)
                .unwrap()
                .generic_parameters;
            if arguments.is_empty() || parameters.len() != arguments.len() {
                continue;
            }
            let mut environment = Substitution::default();
            for (&formal, &actual) in parameters.iter().zip(&arguments) {
                environment.insert(formal, actual);
            }
            for (&parameter, actual) in parameters.iter().zip(arguments) {
                let formal = self.program.symbols().symbol(parameter).unwrap();
                if formal.type_restriction.is_none()
                    && formal.constraint_scopes.is_empty()
                    && !self.constructor_obligation(parameter, actual)
                {
                    continue;
                }
                let key = FeatureKey {
                    node_id: node,
                    application,
                    parameter,
                };
                let decision = self.prove(
                    parameter,
                    actual,
                    &environment,
                    &Substitution::default(),
                    Mode::Dependent,
                );
                let status = match decision {
                    Decision::Yes(evidence) => FeatureStatus::Satisfied { evidence },
                    Decision::Pending(reasons) => FeatureStatus::Deferred { reasons },
                    Decision::Excluded {
                        parameter,
                        restriction,
                    } => {
                        self.errors.push(FeatureError {
                            node_id: node,
                            span: self.program.node(node).unwrap().span(),
                            kind: FeatureErrorKind::TypeRestriction {
                                parameter,
                                restriction,
                            },
                        });
                        continue;
                    }
                    Decision::No(alternatives) => {
                        self.errors.push(FeatureError {
                            node_id: node,
                            span: self.program.node(node).unwrap().span(),
                            kind: FeatureErrorKind::Unsatisfied {
                                parameter,
                                alternatives,
                            },
                        });
                        continue;
                    }
                };
                self.output.checks.insert(
                    key,
                    FeatureCheck {
                        key,
                        actual,
                        substitution: environment.clone(),
                        status,
                    },
                );
            }
        }
    }
    fn signature_inputs(inputs: &mut HashSet<(NodeId, TypeId)>, function: &FunctionSignature) {
        for parameter in function.receiver.iter().chain(&function.parameters) {
            let ty = match &parameter.ty {
                SignatureType::Resolved(ty) => *ty,
                SignatureType::Partial(p) => p.base,
            };
            inputs.insert((parameter.declaration, ty));
        }
        if let Some(ty) = function.return_type {
            inputs.insert((function.header, ty));
        }
    }
    fn constructor_obligation(&self, parameter: SymbolId, actual: TypeId) -> bool {
        let formal = self.program.symbols().symbol(parameter).unwrap();
        if formal.generic_parameters.is_empty() {
            return false;
        }
        if formal.type_restriction.is_some() || !formal.constraint_scopes.is_empty() {
            return true;
        }
        let mut pending = formal.generic_parameters.clone();
        if let Some(actual) = self.types.get(actual).and_then(Type::symbol) {
            pending.extend(
                &self
                    .program
                    .symbols()
                    .symbol(actual)
                    .unwrap()
                    .generic_parameters,
            );
        }
        let mut seen = HashSet::new();
        while let Some(parameter) = pending.pop() {
            if !seen.insert(parameter) {
                continue;
            }
            let parameter = self.program.symbols().symbol(parameter).unwrap();
            if parameter.type_restriction.is_some() || !parameter.constraint_scopes.is_empty() {
                return true;
            }
            pending.extend(&parameter.generic_parameters);
        }
        false
    }
    fn prove(
        &mut self,
        parameter: SymbolId,
        actual: TypeId,
        required_env: &Substitution,
        provided_env: &Substitution,
        mode: Mode,
    ) -> Decision {
        let membership = if self
            .program
            .symbols()
            .symbol(parameter)
            .unwrap()
            .generic_parameters
            .is_empty()
        {
            self.membership(parameter, actual, required_env, provided_env, mode)
        } else {
            Decision::Yes(vec![])
        };
        if matches!(membership, Decision::Excluded { .. }) {
            return membership;
        }
        let methods = self.prove_methods(parameter, actual, required_env, provided_env, mode);
        match (membership, methods) {
            (_, failure @ (Decision::No(_) | Decision::Excluded { .. })) => failure,
            (Decision::Pending(mut reasons), Decision::Pending(mut other)) => {
                reasons.append(&mut other);
                Decision::Pending(reasons)
            }
            (pending @ Decision::Pending(_), _) | (_, pending @ Decision::Pending(_)) => pending,
            (_, success) => success,
        }
    }

    fn membership(
        &mut self,
        parameter: SymbolId,
        actual: TypeId,
        required_env: &Substitution,
        provided_env: &Substitution,
        mode: Mode,
    ) -> Decision {
        let Some(restriction) = self.program.signatures().restriction(parameter) else {
            return Decision::Yes(vec![]);
        };
        let source = restriction.declaration;
        let allowed: Result<Vec<_>, _> = restriction
            .alternatives
            .iter()
            .map(|&ty| required_env.apply_inner(&mut self.types, ty, &mut HashMap::new()))
            .collect();
        let Ok(allowed) = allowed else {
            return Decision::Pending(vec![PendingFeature::TypeRestriction(parameter)]);
        };
        // A direct equality is sufficient even for a dependent argument. Otherwise
        // a parameter represents all of its declared possibilities, never a union value.
        if allowed.contains(&actual) {
            return Decision::Yes(vec![]);
        }
        let domain = match self.types.get(actual) {
            Some(Type::Parameter { symbol, arguments }) => {
                let declaration = self.program.symbols().symbol(*symbol).unwrap();
                if arguments.len() != declaration.generic_parameters.len() {
                    return Decision::Pending(vec![PendingFeature::ConstructorConstraint(*symbol)]);
                }
                let mut domain_env = provided_env.clone();
                for (&formal, &argument) in declaration.generic_parameters.iter().zip(arguments) {
                    domain_env.insert(formal, argument);
                }
                let Some(provided) = self.program.signatures().restriction(*symbol) else {
                    return if mode == Mode::Universal {
                        Decision::Excluded {
                            parameter,
                            restriction: source,
                        }
                    } else {
                        Decision::Pending(vec![PendingFeature::TypeRestriction(parameter)])
                    };
                };
                let domain: Result<Vec<_>, _> = provided
                    .alternatives
                    .iter()
                    .map(|&ty| domain_env.apply_inner(&mut self.types, ty, &mut HashMap::new()))
                    .collect();
                let Ok(domain) = domain else {
                    return Decision::Pending(vec![PendingFeature::TypeRestriction(parameter)]);
                };
                domain
            }
            _ => vec![actual],
        };
        // Method/constructor input binders quantify over their whole signature.
        // Sibling binders are rigid too (e.g. B is A cannot be narrowed to u8).
        // Enclosing generic parameters remain dependent until specialization.
        let mut rigid = self.universal.clone();
        if mode == Mode::Universal {
            if let Some(Type::Parameter { symbol, .. }) = self.types.get(actual) {
                let scope = self.program.symbols().symbol(*symbol).unwrap().scope_id;
                rigid.extend(
                    self.program
                        .symbols()
                        .scope(scope)
                        .unwrap()
                        .symbols()
                        .iter()
                        .copied()
                        .filter(|&s| {
                            self.program.symbols().symbol(s).unwrap().kind
                                == SymbolKind::TypeParameter
                        }),
                );
            }
        }
        let mut accepted = 0;
        let mut unknown = 0;
        for ty in &domain {
            let comparisons: Vec<_> = allowed
                .iter()
                .map(|&a| self.equal_types(a, *ty, &rigid))
                .collect();
            if comparisons.contains(&Some(true)) {
                accepted += 1;
            } else if comparisons.contains(&None) {
                unknown += 1;
            }
        }
        if accepted == domain.len() {
            return Decision::Yes(vec![]);
        }
        if unknown == 0 && (accepted == 0 || mode == Mode::Universal) {
            Decision::Excluded {
                parameter,
                restriction: source,
            }
        } else {
            Decision::Pending(vec![PendingFeature::TypeRestriction(parameter)])
        }
    }

    fn prove_methods(
        &mut self,
        parameter: SymbolId,
        actual: TypeId,
        required_env: &Substitution,
        provided_env: &Substitution,
        mode: Mode,
    ) -> Decision {
        let blocks = self
            .program
            .symbols()
            .symbol(parameter)
            .unwrap()
            .constraint_scopes
            .clone();
        if !self
            .program
            .symbols()
            .symbol(parameter)
            .unwrap()
            .generic_parameters
            .is_empty()
        {
            if self.active.len() >= 64 || !self.active.insert((parameter, actual)) {
                return Decision::Pending(vec![PendingFeature::RecursiveConstraint(parameter)]);
            }
            let result = self.constructor(parameter, actual, required_env, provided_env, mode);
            self.active.remove(&(parameter, actual));
            return result;
        }
        if blocks.is_empty() {
            return Decision::Yes(vec![]);
        }
        if self.active.len() >= 64 || !self.active.insert((parameter, actual)) {
            return Decision::Pending(vec![PendingFeature::RecursiveConstraint(parameter)]);
        }
        // Nested feature members must preserve the rigidity of a universally
        // quantified method binder, rather than deferring U == u8 indefinitely.
        let rigid = if mode == Mode::Universal {
            match self.types.get(actual) {
                Some(Type::Parameter { symbol, .. }) if self.universal.insert(*symbol) => {
                    Some(*symbol)
                }
                _ => None,
            }
        } else {
            None
        };
        let result = self.prove_inner(parameter, actual, &blocks, required_env, provided_env, mode);
        self.active.remove(&(parameter, actual));
        if let Some(symbol) = rigid {
            self.universal.remove(&symbol);
        }
        result
    }
    fn constructor(
        &mut self,
        parameter: SymbolId,
        actual: TypeId,
        required_env: &Substitution,
        provided_env: &Substitution,
        mode: Mode,
    ) -> Decision {
        let formal = self.program.symbols().symbol(parameter).unwrap();
        let Some(symbol) = self.types.get(actual).and_then(Type::symbol) else {
            return Decision::No(vec![]);
        };
        let provided = self.program.symbols().symbol(symbol).unwrap();
        if formal.generic_parameters.len() != provided.generic_parameters.len() {
            return Decision::No(vec![]);
        }
        let mut env = provided_env.clone();
        let mut inputs = vec![];
        for (&formal, &provided) in formal
            .generic_parameters
            .iter()
            .zip(&provided.generic_parameters)
        {
            let source = self.program.type_of_symbol(formal).unwrap();
            let input = match required_env.apply_inner(&mut self.types, source, &mut HashMap::new())
            {
                Ok(t) => t,
                Err(_) => return Decision::No(vec![]),
            };
            env.insert(provided, input);
            inputs.push((provided, input));
        }
        let mut evidence = vec![];
        let mut reasons = vec![];
        for (provided, input) in &inputs {
            match self.prove(*provided, *input, &env, required_env, Mode::Universal) {
                Decision::Yes(mut proof) => evidence.append(&mut proof),
                Decision::Pending(mut why) => reasons.append(&mut why),
                failure @ (Decision::No(_) | Decision::Excluded { .. }) => return failure,
            }
        }
        if formal.type_restriction.is_some() || !formal.constraint_scopes.is_empty() {
            let value = self.types.get(actual).unwrap().clone();
            let arguments = inputs.iter().map(|&(_, t)| t).collect();
            let applied = match value {
                Type::Struct { symbol, .. } => Type::Struct { symbol, arguments },
                Type::Enum { symbol, .. } => Type::Enum { symbol, arguments },
                Type::Parameter { symbol, .. } => Type::Parameter { symbol, arguments },
                _ => return Decision::No(vec![]),
            };
            let applied = self.types.intern(applied).unwrap();
            match self.membership(parameter, applied, required_env, &env, mode) {
                Decision::Yes(_) => (),
                Decision::Pending(mut why) => reasons.append(&mut why),
                failure @ (Decision::No(_) | Decision::Excluded { .. }) => return failure,
            }
            // No method block is required when the constructor is only restricted
            // to explicit applications of selected type constructors.
            if formal.constraint_scopes.is_empty() {
                return if reasons.is_empty() {
                    Decision::Yes(evidence)
                } else {
                    Decision::Pending(reasons)
                };
            }
            match self.prove_inner(
                parameter,
                applied,
                &formal.constraint_scopes.clone(),
                required_env,
                &env,
                mode,
            ) {
                Decision::Yes(mut proof) => evidence.append(&mut proof),
                Decision::Pending(mut why) => reasons.append(&mut why),
                failure @ (Decision::No(_) | Decision::Excluded { .. }) => return failure,
            }
        }
        if reasons.is_empty() {
            Decision::Yes(evidence)
        } else {
            Decision::Pending(reasons)
        }
    }
    fn prove_inner(
        &mut self,
        parameter: SymbolId,
        actual: TypeId,
        blocks: &[ScopeId],
        required_env: &Substitution,
        provided_env: &Substitution,
        mode: Mode,
    ) -> Decision {
        let mut required_env = required_env.clone();
        required_env.insert(parameter, actual);
        let value = self.types.get(actual).unwrap().clone();
        let mut env = provided_env.clone();
        let provided: Vec<Option<ScopeId>> = match value {
            Type::Struct { symbol, arguments } | Type::Enum { symbol, arguments } => {
                let declaration = self.program.symbols().symbol(symbol).unwrap();
                if arguments.len() != declaration.generic_parameters.len() {
                    return Decision::Pending(vec![PendingFeature::ConstructorConstraint(
                        parameter,
                    )]);
                }
                for (&formal, argument) in declaration.generic_parameters.iter().zip(arguments) {
                    env.insert(formal, argument);
                }
                vec![declaration.member_scope]
            }
            Type::Parameter { symbol, arguments } => {
                let declaration = self.program.symbols().symbol(symbol).unwrap();
                if !arguments.is_empty() || !declaration.generic_parameters.is_empty() {
                    return Decision::Pending(vec![PendingFeature::ConstructorConstraint(symbol)]);
                }
                if declaration.constraint_scopes.is_empty() {
                    // A finite allowed domain may itself prove a method contract.
                    // Check every possibility; never pick a convenient member.
                    if let Some(restriction) = self.program.signatures().restriction(symbol) {
                        let alternatives = restriction.alternatives.clone();
                        let mut evidence = vec![];
                        let mut pending = vec![];
                        for alternative in alternatives {
                            let Ok(ty) = provided_env.apply_inner(
                                &mut self.types,
                                alternative,
                                &mut HashMap::new(),
                            ) else {
                                return Decision::Pending(vec![PendingFeature::TypeRestriction(
                                    symbol,
                                )]);
                            };
                            match self.prove_methods(
                                parameter,
                                ty,
                                &required_env,
                                provided_env,
                                mode,
                            ) {
                                Decision::Yes(mut proof) => evidence.append(&mut proof),
                                Decision::Pending(mut why) => pending.append(&mut why),
                                failure @ (Decision::No(_) | Decision::Excluded { .. }) => {
                                    return if mode == Mode::Universal {
                                        failure
                                    } else {
                                        Decision::Pending(vec![PendingFeature::UnprovenParameter(
                                            symbol,
                                        )])
                                    };
                                }
                            }
                        }
                        return if pending.is_empty() {
                            Decision::Yes(evidence)
                        } else {
                            Decision::Pending(pending)
                        };
                    }
                    return if mode == Mode::Dependent {
                        Decision::Pending(vec![PendingFeature::UnprovenParameter(symbol)])
                    } else {
                        Decision::No(vec![])
                    };
                }
                declaration
                    .constraint_scopes
                    .iter()
                    .copied()
                    .map(Some)
                    .collect()
            }
            Type::Builtin(_) => {
                return Decision::Pending(vec![PendingFeature::IntrinsicMembers(actual)]);
            }
            _ => vec![None],
        };
        let abstract_argument = matches!(self.types.get(actual), Some(Type::Parameter { .. }));
        let mut evidence = vec![];
        let mut reasons = vec![];
        for scope in provided {
            let mut failures = vec![];
            let mut pending = vec![];
            let mut chosen = None;
            for &block in blocks {
                match self.block(block, scope, abstract_argument, &required_env, &env) {
                    Decision::Yes(mut proof) => {
                        chosen = proof.pop();
                        break;
                    }
                    Decision::Pending(mut why) => pending.append(&mut why),
                    Decision::No(mut errors) => failures.append(&mut errors),
                    failure @ Decision::Excluded { .. } => return failure,
                }
            }
            if let Some(chosen) = chosen {
                evidence.push(chosen);
            } else if !pending.is_empty() {
                reasons.extend(pending);
            } else if abstract_argument && mode == Mode::Dependent {
                return Decision::Pending(vec![PendingFeature::UnprovenParameter(value_symbol(
                    &self.types,
                    actual,
                ))]);
            } else {
                return Decision::No(failures);
            }
        }
        if reasons.is_empty() {
            Decision::Yes(evidence)
        } else {
            Decision::Pending(reasons)
        }
    }
    fn block(
        &mut self,
        required: ScopeId,
        provided: Option<ScopeId>,
        abstract_argument: bool,
        required_env: &Substitution,
        provided_env: &Substitution,
    ) -> Decision {
        let members = self
            .program
            .symbols()
            .scope(required)
            .unwrap()
            .symbols()
            .to_vec();
        let mut witnesses = vec![];
        let mut failures = vec![];
        let mut pending = vec![];
        for requirement in members {
            let declaration = self.program.symbols().symbol(requirement).unwrap();
            let implementation = provided.and_then(|scope| {
                self.program
                    .symbols()
                    .lookup_local(scope, &declaration.name)
            });
            let decision = match implementation {
                None => MemberDecision::No(MemberMismatch::MissingMember),
                Some(implementation) => {
                    let member = self.program.symbols().symbol(implementation).unwrap();
                    if !matches!(member.kind, SymbolKind::Method | SymbolKind::Function) {
                        MemberDecision::No(MemberMismatch::NotCallable)
                    } else if !abstract_argument
                        && member.visibility != ast::Visibility::Public
                        && member.module != declaration.module
                    {
                        MemberDecision::No(MemberMismatch::PrivateMember)
                    } else {
                        match (
                            self.program.signature(requirement),
                            self.program.signature(implementation),
                        ) {
                            (Some(required), Some(provided)) => {
                                self.compare(required, provided, required_env, provided_env)
                            }
                            _ => MemberDecision::No(MemberMismatch::MissingSignature),
                        }
                    }
                }
            };
            match decision {
                MemberDecision::Yes => witnesses.push(FeatureMemberWitness {
                    requirement,
                    implementation: implementation.unwrap(),
                }),
                MemberDecision::Pending(mut reasons) => pending.append(&mut reasons),
                MemberDecision::No(reason) => failures.push(FeatureMemberFailure {
                    requirement,
                    implementation,
                    reason,
                }),
            }
        }
        if !failures.is_empty() {
            Decision::No(vec![FeatureAlternativeFailure {
                required_block: required,
                provided_block: abstract_argument.then_some(provided).flatten(),
                members: failures,
            }])
        } else if !pending.is_empty() {
            Decision::Pending(pending)
        } else {
            Decision::Yes(vec![FeatureEvidence {
                required_block: required,
                provided_block: abstract_argument.then_some(provided).flatten(),
                members: witnesses,
            }])
        }
    }
    fn compare(
        &mut self,
        required: &FunctionSignature,
        provided: &FunctionSignature,
        required_env: &Substitution,
        provided_env: &Substitution,
    ) -> MemberDecision {
        if required.is_async != provided.is_async {
            return MemberDecision::No(MemberMismatch::Async);
        }
        if required.receiver.is_some() != provided.receiver.is_some() {
            return MemberDecision::No(MemberMismatch::Receiver);
        }
        if required.parameters.len() != provided.parameters.len() {
            return MemberDecision::No(MemberMismatch::ParameterCount);
        }
        if required.generic_parameters.len() != provided.generic_parameters.len() {
            return MemberDecision::No(MemberMismatch::GenericParameters);
        }
        let mut provided_env = provided_env.clone();
        let mut rigid = self.universal.clone();
        for (&required, &provided) in required
            .generic_parameters
            .iter()
            .zip(&provided.generic_parameters)
        {
            let r = value_symbol(&self.types, required);
            let p = value_symbol(&self.types, provided);
            if !matches!((self.program.generics().kind(r), self.program.generics().kind(p)),
                (Some(r), Some(p)) if r == p)
            {
                return MemberDecision::No(MemberMismatch::GenericParameters);
            }
            rigid.insert(r);
            provided_env.insert(p, required);
        }
        let mut pending = vec![];
        for (&required, &provided) in required
            .generic_parameters
            .iter()
            .zip(&provided.generic_parameters)
        {
            let p = value_symbol(&self.types, provided);
            match self.prove(p, required, &provided_env, required_env, Mode::Universal) {
                Decision::Yes(_) => (),
                Decision::Pending(mut reasons) => pending.append(&mut reasons),
                Decision::No(_) | Decision::Excluded { .. } => {
                    return MemberDecision::No(MemberMismatch::GenericBounds);
                }
            }
        }
        if required.return_contract != provided.return_contract {
            return MemberDecision::No(MemberMismatch::Contract);
        }
        for (r, p) in required
            .receiver
            .iter()
            .chain(&required.parameters)
            .zip(provided.receiver.iter().chain(&provided.parameters))
        {
            if r.contract != p.contract {
                return MemberDecision::No(MemberMismatch::Contract);
            }
            let rty = self.parameter_type(r, required_env);
            let pty = self.parameter_type(p, &provided_env);
            match (rty, pty) {
                (Ok(Some(r)), Ok(Some(p))) => match self.equal_types(r, p, &rigid) {
                    Some(true) => (),
                    Some(false) => return MemberDecision::No(MemberMismatch::ParameterType),
                    None => pending.push(PendingFeature::DependentSignature {
                        requirement: required.symbol,
                        implementation: provided.symbol,
                    }),
                },
                (Err(reason), _) | (_, Err(reason)) => return MemberDecision::No(reason),
                _ => {
                    for (signature, env) in [(r, required_env), (p, &provided_env)] {
                        if let SignatureType::Partial(partial) = &signature.ty {
                            let base = match env.apply_inner(
                                &mut self.types,
                                partial.base,
                                &mut HashMap::new(),
                            ) {
                                Ok(base) => base,
                                Err(e) => {
                                    return MemberDecision::No(MemberMismatch::TypeData(
                                        e.to_string(),
                                    ));
                                }
                            };
                            pending.push(PendingFeature::DependentSelection {
                                node_id: partial.node_id,
                                base,
                            });
                        }
                    }
                }
            }
        }
        let unit = if required.return_type.is_none() || provided.return_type.is_none() {
            Some(
                self.types
                    .intern(Type::Unit)
                    .expect("unit has no child references"),
            )
        } else {
            None
        };
        let r = required.return_type.or(unit).unwrap();
        let p = provided.return_type.or(unit).unwrap();
        let r = required_env.apply_inner(&mut self.types, r, &mut HashMap::new());
        let p = provided_env.apply_inner(&mut self.types, p, &mut HashMap::new());
        match (r, p) {
            (Ok(r), Ok(p)) => match self.equal_types(r, p, &rigid) {
                Some(true) => (),
                Some(false) => return MemberDecision::No(MemberMismatch::ReturnType),
                None => pending.push(PendingFeature::DependentSignature {
                    requirement: required.symbol,
                    implementation: provided.symbol,
                }),
            },
            (Err(e), _) | (_, Err(e)) => {
                return MemberDecision::No(MemberMismatch::TypeData(e.to_string()));
            }
        }
        if pending.is_empty() {
            MemberDecision::Yes
        } else {
            MemberDecision::Pending(pending)
        }
    }
    fn parameter_type(
        &mut self,
        parameter: &ParameterSignature,
        env: &Substitution,
    ) -> Result<Option<TypeId>, MemberMismatch> {
        let mut ty = parameter.ty.clone();
        types::substitute_signature_type(env, &mut self.types, &mut ty, &mut HashMap::new())
            .map_err(|e| MemberMismatch::TypeData(e.to_string()))?;
        match ty {
            SignatureType::Resolved(ty) => Ok(Some(ty)),
            SignatureType::Partial(partial) => {
                // A failed alternative must not publish the prefix of an invalid
                // selection when another alternative subsequently succeeds.
                let mut selections = self.output.selections.clone();
                let result = types::selection::resolve_selection(
                    self.program,
                    &mut self.types,
                    &mut selections,
                    partial,
                )
                .map_err(|errors| MemberMismatch::PartialSelection {
                    node_id: errors[0].node_id,
                    message: errors[0].to_string(),
                })?;
                self.output.selections = selections;
                Ok(result)
            }
        }
    }
    /// None means type equality depends on an unresolved outer parameter. Method
    /// binders are rigid: alpha-renamed U never equals a fixed concrete type.
    fn equal_types(&self, r: TypeId, p: TypeId, rigid: &HashSet<SymbolId>) -> Option<bool> {
        if r == p {
            return Some(true);
        }
        let r = self.types.get(r).unwrap();
        let p = self.types.get(p).unwrap();
        if let Type::Parameter { symbol, .. } = r {
            if !rigid.contains(symbol) {
                return None;
            }
        }
        if let Type::Parameter { symbol, .. } = p {
            if !rigid.contains(symbol) {
                return None;
            }
        }
        let pairs = match (r, p) {
            (
                Type::Struct {
                    symbol: r,
                    arguments: ra,
                },
                Type::Struct {
                    symbol: p,
                    arguments: pa,
                },
            )
            | (
                Type::Enum {
                    symbol: r,
                    arguments: ra,
                },
                Type::Enum {
                    symbol: p,
                    arguments: pa,
                },
            )
            | (
                Type::Parameter {
                    symbol: r,
                    arguments: ra,
                },
                Type::Parameter {
                    symbol: p,
                    arguments: pa,
                },
            ) if r == p => Some((ra, pa)),
            (Type::Tuple(r), Type::Tuple(p)) => Some((r, p)),
            (Type::Sequence(r), Type::Sequence(p)) => {
                return self.equal_types(*r, *p, rigid);
            }
            (
                Type::Partial {
                    base: r,
                    fields: rf,
                },
                Type::Partial {
                    base: p,
                    fields: pf,
                },
            ) => {
                return if rf == pf {
                    self.equal_types(*r, *p, rigid)
                } else {
                    Some(false)
                };
            }
            _ => None,
        };
        let Some((r, p)) = pairs else {
            return Some(false);
        };
        if r.len() != p.len() {
            return Some(false);
        }
        let mut known = true;
        for (&r, &p) in r.iter().zip(p) {
            match self.equal_types(r, p, rigid) {
                Some(false) => return Some(false),
                None => known = false,
                _ => (),
            }
        }
        known.then_some(true)
    }
}
fn value_symbol(types: &TypeTable, ty: TypeId) -> SymbolId {
    types
        .get(ty)
        .unwrap()
        .symbol()
        .expect("generic binder or argument symbol")
}

/// Check a newly inferred invocation using saved declarations/signatures. This
/// operates on draft resources and never executes the feature-checking pass.
pub(crate) fn arguments(
    program: &Program,
    types: &mut TypeTable,
    output: &mut FeatureTable,
    node: NodeId,
    application: TypeId,
    environment: &Substitution,
) -> Result<(), Vec<FeatureError>> {
    let mut pass = Pass {
        program,
        types: types.clone(),
        output: output.clone(),
        active: HashSet::new(),
        universal: HashSet::new(),
        errors: vec![],
    };
    let mut bindings: Vec<_> = environment.iter().collect();
    bindings.sort_by_key(|&(s, _)| s);
    for (parameter, actual) in bindings {
        let formal = program.symbols().symbol(parameter).unwrap();
        if formal.type_restriction.is_none()
            && formal.constraint_scopes.is_empty()
            && !pass.constructor_obligation(parameter, actual)
        {
            continue;
        }
        let decision = pass.prove(parameter, actual, environment, environment, Mode::Dependent);
        let status = match decision {
            Decision::Yes(evidence) => FeatureStatus::Satisfied { evidence },
            Decision::Pending(reasons) => FeatureStatus::Deferred { reasons },
            Decision::Excluded {
                parameter,
                restriction,
            } => {
                pass.errors.push(FeatureError {
                    node_id: node,
                    span: program.node(node).unwrap().span(),
                    kind: FeatureErrorKind::TypeRestriction {
                        parameter,
                        restriction,
                    },
                });
                continue;
            }
            Decision::No(alternatives) => {
                pass.errors.push(FeatureError {
                    node_id: node,
                    span: program.node(node).unwrap().span(),
                    kind: FeatureErrorKind::Unsatisfied {
                        parameter,
                        alternatives,
                    },
                });
                continue;
            }
        };
        let key = FeatureKey {
            node_id: node,
            application,
            parameter,
        };
        pass.output.checks.insert(
            key,
            FeatureCheck {
                key,
                actual,
                substitution: environment.clone(),
                status,
            },
        );
    }
    if !pass.errors.is_empty() {
        return Err(pass.errors);
    }
    *types = pass.types;
    *output = pass.output;
    Ok(())
}

/// Validates a finite set of newly materialized value types and their immediate
/// saved member/signature types. It never expands namespaces transitively.
pub(crate) fn materialized(
    program: &Program,
    types: &mut TypeTable,
    output: &mut FeatureTable,
    roots: &[(NodeId, TypeId)],
) -> Result<(), Vec<FeatureError>> {
    let mut inputs = HashSet::new();
    for &(node, ty) in roots {
        inputs.insert((node, ty));
        let (symbol, arguments) = match types.get(ty).unwrap().clone() {
            Type::Struct { symbol, arguments } | Type::Enum { symbol, arguments } => {
                (symbol, arguments)
            }
            _ => continue,
        };
        let data = program.symbols().symbol(symbol).unwrap();
        if data.generic_parameters.len() != arguments.len() {
            continue;
        }
        let mut env = Substitution::default();
        for (&formal, actual) in data.generic_parameters.iter().zip(arguments) {
            env.insert(formal, actual);
        }
        if let Some(scope) = data.member_scope {
            for &member in program.symbols().scope(scope).unwrap().symbols() {
                if let Some(ty) = program.type_of_symbol(member) {
                    if let Ok(ty) = env.apply_inner(types, ty, &mut HashMap::new()) {
                        inputs.insert((node, ty));
                    }
                }
                if let Some(signature) = program.signature(member) {
                    for parameter in signature.receiver.iter().chain(&signature.parameters) {
                        let ty = match &parameter.ty {
                            SignatureType::Resolved(t) => *t,
                            SignatureType::Partial(p) => p.base,
                        };
                        if let Ok(ty) = env.apply_inner(types, ty, &mut HashMap::new()) {
                            inputs.insert((node, ty));
                        }
                    }
                    if let Some(ty) = signature.return_type {
                        if let Ok(ty) = env.apply_inner(types, ty, &mut HashMap::new()) {
                            inputs.insert((node, ty));
                        }
                    }
                }
            }
        }
    }
    let mut pending: Vec<_> = inputs.iter().copied().collect();
    while let Some((node, ty)) = pending.pop() {
        let children = match types.get(ty).unwrap() {
            Type::Struct { arguments, .. }
            | Type::Enum { arguments, .. }
            | Type::Parameter { arguments, .. }
            | Type::Tuple(arguments) => arguments.clone(),
            Type::Partial { base, .. } => vec![*base],
            Type::Sequence(element) => vec![*element],
            Type::Callable(c) => c
                .parameters
                .iter()
                .copied()
                .chain([c.return_type])
                .collect(),
            _ => vec![],
        };
        for child in children {
            if inputs.insert((node, child)) {
                pending.push((node, child));
            }
        }
    }
    let mut inputs: Vec<_> = inputs.into_iter().collect();
    inputs.sort();
    for (node, ty) in inputs {
        let (symbol, args) = match types.get(ty).unwrap().clone() {
            Type::Struct { symbol, arguments }
            | Type::Enum { symbol, arguments }
            | Type::Parameter { symbol, arguments } => (symbol, arguments),
            _ => continue,
        };
        let data = program.symbols().symbol(symbol).unwrap();
        if data.generic_parameters.len() != args.len() {
            continue;
        }
        let mut env = Substitution::default();
        for (&formal, actual) in data.generic_parameters.iter().zip(args) {
            env.insert(formal, actual);
        }
        arguments(program, types, output, node, ty, &env)?;
    }
    Ok(())
}
