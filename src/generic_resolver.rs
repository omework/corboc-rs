//! Validates known generic applications and specializes existing type data.
//! Requires declaration typing; no earlier stage is invoked by this pass.
use crate::{
    ast::{self, Identified, NodeId, Span},
    program::Program,
    symbol::{SymbolId, SymbolKind},
    types::{
        self, DeferredGenericApplication, FunctionSignature, GenericApplication, GenericTable,
        Substitution, SubstitutionError, Type, TypeId, TypeKind, TypeSpecialization, TypeTable,
        TypeTableError,
    },
};
use std::collections::{HashMap, HashSet};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GenericErrorKind {
    DeclarationTypesRequired,
    MissingTypeBinding,
    MissingSignature(SymbolId),
    UnknownSymbol(SymbolId),
    CyclicKind(SymbolId),
    Arity {
        symbol: SymbolId,
        expected: usize,
        actual: usize,
    },
    Kind {
        expected: TypeKind,
        actual: TypeKind,
    },
    Substitution(SubstitutionError),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenericError {
    pub node_id: NodeId,
    pub span: Span,
    pub kind: GenericErrorKind,
}
impl fmt::Display for GenericError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}:{}: ", self.span.line, self.span.column)?;
        match &self.kind {
            GenericErrorKind::DeclarationTypesRequired => write!(
                out,
                "generic resolution requires completed declaration typing"
            ),
            GenericErrorKind::MissingTypeBinding => write!(out, "missing saved semantic type"),
            GenericErrorKind::MissingSignature(symbol) => {
                write!(out, "missing signature for symbol {}", symbol.index())
            }
            GenericErrorKind::UnknownSymbol(symbol) => {
                write!(out, "unknown generic declaration {}", symbol.index())
            }
            GenericErrorKind::CyclicKind(symbol) => {
                write!(out, "cyclic kind for symbol {}", symbol.index())
            }
            GenericErrorKind::Arity {
                symbol,
                expected,
                actual,
            } => write!(
                out,
                "symbol {} expects {expected} type arguments, got {actual}",
                symbol.index()
            ),
            GenericErrorKind::Kind { expected, actual } => {
                write!(out, "expected kind {expected:?}, found {actual:?}")
            }
            GenericErrorKind::Substitution(error) => error.fmt(out),
        }
    }
}
impl std::error::Error for GenericError {}

#[derive(Clone, Copy, Debug, Default)]
pub struct GenericResolver;
impl GenericResolver {
    pub fn new() -> Self {
        Self
    }
    pub fn resolve(&self, program: &mut Program) -> Result<(), Vec<GenericError>> {
        if !program.has_declaration_types() {
            return Err(vec![GenericError {
                node_id: program.root_node(),
                span: program.ast().span,
                kind: GenericErrorKind::DeclarationTypesRequired,
            }]);
        }
        let mut pass = Pass {
            program,
            types: program.types().clone(),
            output: GenericTable::default(),
            visiting: HashSet::new(),
            checked: HashMap::new(),
            errors: vec![],
        };
        pass.run();
        if !pass.errors.is_empty() {
            return Err(pass.errors);
        }
        let Pass { types, output, .. } = pass;
        program.install_generic_types(types, output);
        Ok(())
    }
}

struct Pass<'a> {
    program: &'a Program,
    types: TypeTable,
    output: GenericTable,
    visiting: HashSet<SymbolId>,
    checked: HashMap<(TypeId, TypeKind, NodeId), bool>,
    errors: Vec<GenericError>,
}
impl Pass<'_> {
    fn error(&mut self, node: NodeId, kind: GenericErrorKind) {
        self.errors.push(GenericError {
            node_id: node,
            span: self.program.node(node).unwrap().span(),
            kind,
        });
    }
    fn kind(&mut self, symbol: SymbolId, node: NodeId) -> Option<TypeKind> {
        if let Some(kind) = self.output.kinds.get(&symbol) {
            return Some(kind.clone());
        }
        let Some(declaration) = self.program.symbols().symbol(symbol) else {
            self.error(node, GenericErrorKind::UnknownSymbol(symbol));
            return None;
        };
        if !self.visiting.insert(symbol) {
            self.error(node, GenericErrorKind::CyclicKind(symbol));
            return None;
        }
        let parameters = declaration
            .generic_parameters
            .iter()
            .map(|&s| self.kind(s, node))
            .collect::<Option<Vec<_>>>();
        self.visiting.remove(&symbol);
        let parameters = parameters?;
        let kind = if parameters.is_empty() {
            TypeKind::Type
        } else {
            TypeKind::Constructor(parameters)
        };
        self.output.kinds.insert(symbol, kind.clone());
        Some(kind)
    }
    fn natural_kind(&mut self, ty: TypeId, node: NodeId) -> Option<TypeKind> {
        match self.types.get(ty).cloned() {
            Some(
                Type::Struct { symbol, arguments }
                | Type::Enum { symbol, arguments }
                | Type::Parameter { symbol, arguments },
            ) if arguments.is_empty() => self.kind(symbol, node),
            Some(_) => Some(TypeKind::Type),
            None => {
                self.error(
                    node,
                    GenericErrorKind::Substitution(TypeTableError::InvalidType(ty).into()),
                );
                None
            }
        }
    }
    fn validate(&mut self, ty: TypeId, expected: TypeKind, node: NodeId) -> bool {
        let key = (ty, expected.clone(), node);
        if let Some(&valid) = self.checked.get(&key) {
            return valid;
        }
        let mut valid = true;
        let actual = match self.types.get(ty).cloned() {
            Some(
                Type::Struct { symbol, arguments }
                | Type::Enum { symbol, arguments }
                | Type::Parameter { symbol, arguments },
            ) => {
                let Some(head) = self.kind(symbol, node) else {
                    return false;
                };
                let parameters = match &head {
                    TypeKind::Type => vec![],
                    TypeKind::Constructor(parameters) => parameters.clone(),
                };
                if arguments.is_empty() && !parameters.is_empty() {
                    if expected == TypeKind::Type {
                        self.error(
                            node,
                            GenericErrorKind::Arity {
                                symbol,
                                expected: parameters.len(),
                                actual: 0,
                            },
                        );
                        valid = false;
                    }
                    head
                } else if arguments.len() != parameters.len() {
                    self.error(
                        node,
                        GenericErrorKind::Arity {
                            symbol,
                            expected: parameters.len(),
                            actual: arguments.len(),
                        },
                    );
                    valid = false;
                    TypeKind::Type
                } else {
                    for (argument, kind) in arguments.into_iter().zip(parameters) {
                        valid &= self.validate(argument, kind, node);
                    }
                    TypeKind::Type
                }
            }
            Some(Type::Address(element) | Type::Sequence(element)) => {
                valid &= self.validate(element, TypeKind::Type, node);
                TypeKind::Type
            }
            Some(Type::Tuple(elements)) => {
                for ty in elements {
                    valid &= self.validate(ty, TypeKind::Type, node);
                }
                TypeKind::Type
            }
            Some(Type::Partial { base, .. }) => {
                valid &= self.validate(base, TypeKind::Type, node);
                TypeKind::Type
            }
            Some(Type::Callable(callable) | Type::Future(callable)) => {
                for parameter in callable
                    .parameters
                    .into_iter()
                    .chain(std::iter::once(callable.return_type))
                {
                    valid &= self.validate(parameter, TypeKind::Type, node);
                }
                TypeKind::Type
            }
            Some(Type::Unit | Type::Builtin(_)) => TypeKind::Type,
            None => {
                self.error(
                    node,
                    GenericErrorKind::Substitution(TypeTableError::InvalidType(ty).into()),
                );
                valid = false;
                TypeKind::Type
            }
        };
        if valid && actual != expected {
            self.error(node, GenericErrorKind::Kind { expected, actual });
            valid = false;
        }
        self.checked.insert(key, valid);
        valid
    }
    fn arguments(&mut self, arguments: &[ast::Type]) -> Option<Vec<TypeId>> {
        arguments
            .iter()
            .map(|argument| {
                let node = id(argument);
                let ty = self.program.type_of(node);
                if ty.is_none() {
                    self.error(node, GenericErrorKind::MissingTypeBinding);
                }
                ty
            })
            .collect()
    }
    fn run(&mut self) {
        let program = self.program;
        for symbol in program.symbols().symbols() {
            if matches!(
                symbol.kind,
                SymbolKind::Struct | SymbolKind::Enum | SymbolKind::TypeParameter
            ) {
                self.kind(symbol.id, symbol.declaration);
            }
        }
        for node in program.node_ids() {
            if program.is_active(node) != Some(true) {
                continue;
            }
            let component = program.node(node).unwrap();
            let value = component.as_any();
            if value.is::<ast::BuiltinType>()
                || value.is::<ast::NamedType>()
                || value.is::<ast::TupleType>()
                || value.is::<ast::SequenceType>()
                || value.is::<ast::SelfType>()
            {
                let nested = program.parent(node).is_some_and(|parent| {
                    let parent = program.node(parent).unwrap().as_any();
                    parent.is::<ast::TupleType>()
                        || parent.is::<ast::SequenceType>()
                        || parent.is::<ast::PathSegment>()
                        || parent.is::<ast::FieldAccessExpression>()
                });
                if !nested {
                    if let Some(ty) = program.type_of(node) {
                        if self.validate(ty, TypeKind::Type, node) {
                            self.output
                                .applications
                                .insert(node, GenericApplication { node_id: node, ty });
                        }
                    } else {
                        self.error(node, GenericErrorKind::MissingTypeBinding);
                    }
                }
            } else if let Some(segment) = value.downcast_ref::<ast::PathSegment>() {
                if segment.type_arguments.is_empty() {
                    continue;
                }
                let type_path = program
                    .parent(node)
                    .and_then(|path| program.parent(path))
                    .is_some_and(|parent| {
                        program
                            .node(parent)
                            .unwrap()
                            .as_any()
                            .is::<ast::NamedType>()
                    });
                if type_path {
                    continue;
                }
                let Some(symbol) = program.symbol_of(node) else {
                    self.error(node, GenericErrorKind::MissingTypeBinding);
                    continue;
                };
                let Some(arguments) = self.arguments(&segment.type_arguments) else {
                    continue;
                };
                let ty = match program.symbols().symbol(symbol).unwrap().kind {
                    SymbolKind::Struct => Type::Struct { symbol, arguments },
                    SymbolKind::Enum => Type::Enum { symbol, arguments },
                    SymbolKind::TypeParameter => Type::Parameter { symbol, arguments },
                    _ => continue,
                };
                match self.types.intern(ty) {
                    Ok(ty) => {
                        if self.validate(ty, TypeKind::Type, node) {
                            self.output
                                .applications
                                .insert(node, GenericApplication { node_id: node, ty });
                        }
                    }
                    Err(error) => self.error(node, GenericErrorKind::Substitution(error.into())),
                }
            } else if let Some(field) = value.downcast_ref::<ast::FieldAccessExpression>() {
                if field.type_arguments.is_empty() {
                    continue;
                }
                if let Some(arguments) = self.arguments(&field.type_arguments) {
                    for &ty in &arguments {
                        if let Some(kind) = self.natural_kind(ty, node) {
                            self.validate(ty, kind, node);
                        }
                    }
                    self.output.deferred.insert(
                        node,
                        DeferredGenericApplication {
                            node_id: node,
                            arguments,
                        },
                    );
                }
            }
        }
        if !self.errors.is_empty() {
            return;
        }
        for (_, reference) in program.resolutions().layout_references() {
            if let Some(ty) = program.type_of(reference.target) {
                if self.validate(ty, TypeKind::Type, reference.target) {
                    self.output.applications.insert(
                        reference.target,
                        GenericApplication {
                            node_id: reference.target,
                            ty,
                        },
                    );
                }
            }
        }
        // Freeze the input applications. Do not recursively expand newly generated
        // member types: recursive generic fields can grow without a finite closure.
        let mut inputs: HashSet<_> = program
            .node_types()
            .values()
            .chain(program.symbol_types().values())
            .copied()
            .collect();
        inputs.extend(
            self.output
                .applications
                .values()
                .map(|application| application.ty),
        );
        let mut pending: Vec<_> = inputs.iter().copied().collect();
        while let Some(ty) = pending.pop() {
            let children: Vec<_> = match self.types.get(ty).unwrap() {
                Type::Struct { arguments, .. }
                | Type::Enum { arguments, .. }
                | Type::Parameter { arguments, .. }
                | Type::Tuple(arguments) => arguments.clone(),
                Type::Partial { base, .. } => vec![*base],
                Type::Address(element) | Type::Sequence(element) => vec![*element],
                Type::Callable(callable) => callable
                    .parameters
                    .iter()
                    .copied()
                    .chain(std::iter::once(callable.return_type))
                    .collect(),
                _ => vec![],
            };
            for child in children {
                if inputs.insert(child) {
                    pending.push(child);
                }
            }
        }
        let mut inputs: Vec<_> = inputs.into_iter().collect();
        inputs.sort();
        let targets: Vec<_> = inputs
            .into_iter()
            .filter_map(|id| match self.types.get(id).unwrap() {
                Type::Struct { symbol, arguments } | Type::Enum { symbol, arguments } => {
                    Some((id, *symbol, arguments.clone()))
                }
                _ => None,
            })
            .collect();
        for (ty, symbol, arguments) in targets {
            let declaration = program.symbols().symbol(symbol).unwrap();
            let arity = declaration.generic_parameters.len();
            if (!arguments.is_empty() || arity == 0)
                && !self.validate(ty, TypeKind::Type, declaration.declaration)
            {
                continue;
            }
            if arguments.len() != arity {
                continue;
            } // Unapplied constructor argument.
            let mut substitution = Substitution::default();
            for (&parameter, argument) in declaration.generic_parameters.iter().zip(arguments) {
                substitution.insert(parameter, argument);
            }
            let mut specialization = TypeSpecialization {
                ty,
                substitution,
                members: HashMap::new(),
                methods: HashMap::new(),
                variants: HashMap::new(),
            };
            let mut memo = HashMap::new();
            if let Some(scope) = declaration.member_scope {
                for &member in program.symbols().scope(scope).unwrap().symbols() {
                    let member_data = program.symbols().symbol(member).unwrap();
                    let result = match member_data.kind {
                        SymbolKind::Field | SymbolKind::Constant => {
                            if let Some(source) = program.type_of_symbol(member) {
                                specialization
                                    .substitution
                                    .apply_inner(&mut self.types, source, &mut memo)
                                    .map(|result| {
                                        specialization.members.insert(member, result);
                                    })
                            } else {
                                self.error(
                                    member_data.declaration,
                                    GenericErrorKind::MissingTypeBinding,
                                );
                                continue;
                            }
                        }
                        SymbolKind::Method | SymbolKind::Constructor => {
                            if let Some(signature) = program.signature(member) {
                                self.specialize_method(
                                    &specialization.substitution,
                                    signature,
                                    &mut memo,
                                )
                                .map(|signature| {
                                    specialization.methods.insert(member, signature);
                                })
                            } else {
                                self.error(
                                    member_data.declaration,
                                    GenericErrorKind::MissingSignature(member),
                                );
                                continue;
                            }
                        }
                        SymbolKind::Variant => {
                            if let Some(signature) = program.signatures().variant(member) {
                                let mut signature = signature.clone();
                                let result = signature.payload.iter_mut().try_for_each(|t| {
                                    specialization
                                        .substitution
                                        .apply_inner(&mut self.types, *t, &mut memo)
                                        .map(|result| *t = result)
                                });
                                signature.enum_type = ty;
                                result.map(|_| {
                                    specialization.variants.insert(member, signature);
                                })
                            } else {
                                self.error(
                                    member_data.declaration,
                                    GenericErrorKind::MissingSignature(member),
                                );
                                continue;
                            }
                        }
                        _ => Ok(()),
                    };
                    if let Err(error) = result {
                        self.error(
                            member_data.declaration,
                            GenericErrorKind::Substitution(error),
                        );
                    }
                }
            }
            self.output.specializations.insert(ty, specialization);
        }
    }
    fn specialize_method(
        &mut self,
        substitution: &Substitution,
        signature: &FunctionSignature,
        memo: &mut HashMap<TypeId, TypeId>,
    ) -> Result<FunctionSignature, SubstitutionError> {
        let mut signature = signature.clone();
        for parameter in &mut signature.generic_parameters {
            *parameter = substitution.apply_inner(&mut self.types, *parameter, memo)?;
        }
        for parameter in signature
            .receiver
            .iter_mut()
            .chain(signature.parameters.iter_mut())
        {
            types::substitute_signature_type(
                substitution,
                &mut self.types,
                &mut parameter.ty,
                memo,
            )?;
        }
        if let Some(result) = &mut signature.return_type {
            *result = substitution.apply_inner(&mut self.types, *result, memo)?;
        }
        Ok(signature)
    }
}
fn id<T: Identified + ?Sized>(node: &T) -> NodeId {
    node.node_id().expect("Program indexes the AST")
}

#[cfg(test)]
mod tests;
