//! Feature satisfaction is a pass within type resolution. It consumes saved
//! symbols/types/signatures and never invokes an earlier compiler pass.
use crate::{
    ast::{self, NodeId, ScopeId, Span},
    program::Program,
    symbol::{SymbolId, SymbolKind},
    types::{
        self, FeatureCheck, FeatureEvidence, FeatureKey, FeatureMemberWitness, FeatureStatus,
        FeatureTable, FunctionSignature, ParameterSignature, PendingFeature, SignatureType,
        Substitution, Type, TypeId, TypeTable,
    },
};
use std::{
    collections::{HashMap, HashSet},
    fmt,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemberMismatch {
    MissingMember,
    NotCallable,
    PrivateMember,
    MissingSignature,
    Async,
    Receiver,
    ParameterCount,
    GenericParameters,
    GenericBounds,
    Contract,
    ParameterType,
    ReturnType,
    PartialSelection { node_id: NodeId, message: String },
    TypeData(String),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureMemberFailure {
    pub requirement: SymbolId,
    pub implementation: Option<SymbolId>,
    pub reason: MemberMismatch,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureAlternativeFailure {
    pub required_block: ScopeId,
    pub provided_block: Option<ScopeId>,
    pub members: Vec<FeatureMemberFailure>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeatureErrorKind {
    PartialTypesRequired,
    Unsatisfied {
        parameter: SymbolId,
        alternatives: Vec<FeatureAlternativeFailure>,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureError {
    pub node_id: NodeId,
    pub span: Span,
    pub kind: FeatureErrorKind,
}
impl fmt::Display for FeatureError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}:{}: ", self.span.line, self.span.column)?;
        match &self.kind {
            FeatureErrorKind::PartialTypesRequired => write!(
                out,
                "feature checking requires completed partial type resolution"
            ),
            FeatureErrorKind::Unsatisfied {
                parameter,
                alternatives,
            } => {
                write!(
                    out,
                    "feature requirements for parameter {} are not satisfied",
                    parameter.index()
                )?;
                for alternative in alternatives {
                    for member in &alternative.members {
                        write!(
                            out,
                            "; requirement {}: {:?}",
                            member.requirement.index(),
                            member.reason
                        )?;
                    }
                }
                Ok(())
            }
        }
    }
}
impl std::error::Error for FeatureError {}

#[derive(Clone, Copy, Debug, Default)]
pub struct FeatureChecker;
impl FeatureChecker {
    pub fn new() -> Self {
        Self
    }
    pub fn check(&self, program: &mut Program) -> Result<(), Vec<FeatureError>> {
        if !program.has_partial_types() {
            return Err(vec![FeatureError {
                node_id: program.root_node(),
                span: program.ast().span,
                kind: FeatureErrorKind::PartialTypesRequired,
            }]);
        }
        let mut pass = Pass {
            program,
            types: program.types().clone(),
            output: FeatureTable {
                selections: program.field_resolutions().clone(),
                ..FeatureTable::default()
            },
            active: HashSet::new(),
            universal: HashSet::new(),
            errors: vec![],
        };
        pass.run();
        if !pass.errors.is_empty() {
            return Err(pass.errors);
        }
        let Pass { types, output, .. } = pass;
        program.install_features(types, output);
        Ok(())
    }
}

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
}
enum MemberDecision {
    Yes,
    Pending(Vec<PendingFeature>),
    No(MemberMismatch),
}
struct Pass<'a> {
    program: &'a Program,
    types: TypeTable,
    output: FeatureTable,
    active: HashSet<(SymbolId, TypeId)>,
    universal: HashSet<SymbolId>,
    errors: Vec<FeatureError>,
}
impl Pass<'_> {
    fn run(&mut self) {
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
                if formal.constraint_scopes.is_empty()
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
        if !formal.constraint_scopes.is_empty() {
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
            if !parameter.constraint_scopes.is_empty() {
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
        let blocks = self
            .program
            .symbols()
            .symbol(parameter)
            .unwrap()
            .constraint_scopes
            .clone();
        if self.constructor_obligation(parameter, actual) {
            return Decision::Pending(vec![PendingFeature::ConstructorConstraint(parameter)]);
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
                Decision::No(_) => return MemberDecision::No(MemberMismatch::GenericBounds),
            }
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
        match (required.return_type, provided.return_type) {
            (Some(r), Some(p)) => {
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
            }
            _ => {
                if required.return_type.is_none() {
                    pending.push(PendingFeature::MissingReturnAnnotation(required.symbol));
                }
                if provided.return_type.is_none() {
                    pending.push(PendingFeature::MissingReturnAnnotation(provided.symbol));
                }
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

#[cfg(test)]
mod tests;
