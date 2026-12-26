//! Builds declaration types/signatures from completed name-resolution resources.
//! This pass never invokes an earlier compiler stage or repeats lexical lookup.

use crate::ast::{self, Component, Identified, NodeId, Span};
use crate::program::Program;
use crate::symbol::{SymbolId, SymbolKind};
use crate::types::{
    FunctionSignature, ParameterContract, ParameterSignature, PartialTypeSignature, SignatureTable,
    SignatureType, Type, TypeId, TypeTable, TypeTableError, VariantSignature,
};
use std::collections::{HashMap, HashSet};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TypeResolutionErrorKind {
    NameResolutionRequired,
    MissingNameBinding,
    InvalidReturnRelationship,
    ReturnField(crate::types::selection::PartialFieldErrorKind),
    MissingDeclaration,
    NotTypeSymbol(SymbolId),
    MissingSelfOwner,
    RecursiveGenericDeclaration(SymbolId),
    ExpectedTupleType,
    AddressArity(usize),
    FutureArity { expected: usize, actual: usize },
    TupleBindingArity { bindings: usize, types: usize },
    InvalidType(TypeTableError),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeResolutionError {
    pub node_id: NodeId,
    pub span: Span,
    pub kind: TypeResolutionErrorKind,
}
impl fmt::Display for TypeResolutionError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}:{}: ", self.span.line, self.span.column)?;
        match &self.kind {
            TypeResolutionErrorKind::NameResolutionRequired => {
                write!(out, "declaration types require completed name resolution")
            }
            TypeResolutionErrorKind::InvalidReturnRelationship => write!(
                out,
                "return relationship must name distinct formal input paths compatible with the result"
            ),
            TypeResolutionErrorKind::ReturnField(error) => {
                write!(out, "invalid return field: {error:?}")
            }
            TypeResolutionErrorKind::MissingNameBinding => {
                write!(out, "missing saved type-name binding")
            }
            TypeResolutionErrorKind::MissingDeclaration => {
                write!(out, "missing saved declaration symbol")
            }
            TypeResolutionErrorKind::NotTypeSymbol(symbol) => {
                write!(out, "symbol {} is not a type declaration", symbol.index())
            }
            TypeResolutionErrorKind::MissingSelfOwner => {
                write!(out, "receiver has no enclosing type or feature owner")
            }
            TypeResolutionErrorKind::RecursiveGenericDeclaration(symbol) => write!(
                out,
                "cyclic generic declaration arguments for symbol {}",
                symbol.index()
            ),
            TypeResolutionErrorKind::AddressArity(n) => {
                write!(out, "Address expects one target type, received {n}")
            }
            TypeResolutionErrorKind::FutureArity { expected, actual } => write!(
                out,
                "future type expects {expected} arguments, received {actual}"
            ),
            TypeResolutionErrorKind::ExpectedTupleType => {
                write!(out, "tuple binding requires a tuple type")
            }
            TypeResolutionErrorKind::TupleBindingArity { bindings, types } => write!(
                out,
                "tuple binding has {bindings} names but {types} declared types"
            ),
            TypeResolutionErrorKind::InvalidType(error) => error.fmt(out),
        }
    }
}
impl std::error::Error for TypeResolutionError {}

#[derive(Clone, Copy, Debug, Default)]
pub struct TypeResolver;
impl TypeResolver {
    pub fn new() -> Self {
        Self
    }
    /// Replaces type resources only on success. Existing AST/name resources and
    /// all resources present at entry survive failure unchanged.
    pub fn resolve(&self, program: &mut Program) -> Result<(), Vec<TypeResolutionError>> {
        if !program.is_resolved() {
            return Err(vec![TypeResolutionError {
                node_id: program.root_node(),
                span: program.ast().span,
                kind: TypeResolutionErrorKind::NameResolutionRequired,
            }]);
        }
        let mut pass = Pass::new(program);
        pass.run();
        if !pass.errors.is_empty() {
            return Err(pass.errors);
        }
        let Pass {
            types,
            nodes,
            symbols,
            signatures,
            ..
        } = pass;
        program.install_declaration_types(types, nodes, symbols, signatures);
        Ok(())
    }
}

struct Pass<'a> {
    program: &'a Program,
    types: TypeTable,
    nodes: HashMap<NodeId, TypeId>,
    symbols: HashMap<SymbolId, TypeId>,
    signatures: SignatureTable,
    failed: HashSet<NodeId>,
    visiting: HashSet<SymbolId>,
    errors: Vec<TypeResolutionError>,
}
impl<'a> Pass<'a> {
    fn new(program: &'a Program) -> Self {
        Self {
            program,
            types: TypeTable::new(),
            nodes: HashMap::new(),
            symbols: HashMap::new(),
            signatures: SignatureTable::default(),
            failed: HashSet::new(),
            visiting: HashSet::new(),
            errors: vec![],
        }
    }
    fn error(&mut self, node: &dyn Component, kind: TypeResolutionErrorKind) {
        self.errors.push(TypeResolutionError {
            node_id: id(node),
            span: node.span(),
            kind,
        });
    }
    fn intern(&mut self, node: &dyn Component, ty: Type) -> Option<TypeId> {
        match self.types.intern(ty) {
            Ok(ty) => Some(ty),
            Err(error) => {
                self.error(node, TypeResolutionErrorKind::InvalidType(error));
                None
            }
        }
    }
    fn declared_symbol(&mut self, node: &dyn Component, kind: SymbolKind) -> Option<SymbolId> {
        let symbol = self.program.symbols().declared_as(id(node), kind);
        if symbol.is_none() {
            self.error(node, TypeResolutionErrorKind::MissingDeclaration);
        }
        symbol
    }
    fn described(
        &mut self,
        node: &dyn Component,
        symbol: SymbolId,
        arguments: Vec<TypeId>,
    ) -> Option<TypeId> {
        let ty = match self.program.symbols().symbol(symbol).map(|s| s.kind) {
            Some(SymbolKind::Struct) => Type::Struct { symbol, arguments },
            Some(SymbolKind::Enum) => Type::Enum { symbol, arguments },
            Some(SymbolKind::TypeParameter) => Type::Parameter { symbol, arguments },
            Some(SymbolKind::Function | SymbolKind::Method) => {
                return self.future_type(node, symbol, arguments);
            }
            _ => {
                self.error(node, TypeResolutionErrorKind::NotTypeSymbol(symbol));
                return None;
            }
        };
        self.intern(node, ty)
    }
    fn future_type(
        &mut self,
        node: &dyn Component,
        symbol: SymbolId,
        arguments: Vec<TypeId>,
    ) -> Option<TypeId> {
        let source = self
            .program
            .node(self.program.symbols().symbol(symbol)?.declaration)?;
        if self.signatures.function(symbol).is_none() {
            if !self.visiting.insert(symbol) {
                self.error(
                    node,
                    TypeResolutionErrorKind::RecursiveGenericDeclaration(symbol),
                );
                return None;
            }
            if let Some(f) = source.as_any().downcast_ref::<ast::FunctionDefinition>() {
                self.function(
                    &f.header,
                    &f.header.parameters,
                    f.header.return_type.as_ref(),
                    None,
                    f.header.is_async,
                );
            } else if let Some(m) = source.as_any().downcast_ref::<ast::MethodDefinition>() {
                self.function(
                    &m.header,
                    &m.header.parameters,
                    m.header.return_type.as_ref(),
                    m.header.receiver.as_ref(),
                    m.header.is_async,
                );
            }
        }
        self.visiting.remove(&symbol);
        let sig = self.signatures.function(symbol)?.clone();
        if !sig.is_async {
            self.error(node, TypeResolutionErrorKind::NotTypeSymbol(symbol));
            return None;
        }
        if arguments.len() != sig.generic_parameters.len() {
            self.error(
                node,
                TypeResolutionErrorKind::FutureArity {
                    expected: sig.generic_parameters.len(),
                    actual: arguments.len(),
                },
            );
            return None;
        }
        let mut env = crate::types::Substitution::default();
        let mut bindings = vec![];
        for (&formal, actual) in sig.generic_parameters.iter().zip(arguments) {
            let formal = self.types.get(formal)?.symbol()?;
            env.insert(formal, actual);
            bindings.push((formal, actual));
        }
        let owner_path = node
            .as_any()
            .downcast_ref::<ast::NamedType>()
            .map(|named| &named.path)
            .or_else(|| {
                self.program
                    .parent(id(node))
                    .and_then(|parent| self.program.node(parent))
                    .and_then(|parent| parent.as_any().downcast_ref::<ast::Path>())
            });
        if let Some(path) = owner_path {
            for segment in path
                .segments
                .iter()
                .take(path.segments.len().saturating_sub(1))
                .take_while(|segment| id(*segment) != id(node))
            {
                let Some(owner) = self
                    .program
                    .symbol_of(id(&segment.name))
                    .and_then(|s| self.program.symbols().symbol(s))
                else {
                    continue;
                };
                for (&formal, ty) in owner.generic_parameters.iter().zip(&segment.type_arguments) {
                    let actual = self.lower(ty.as_component())?;
                    env.insert(formal, actual);
                    bindings.push((formal, actual));
                }
            }
        }
        let parameters = sig
            .receiver
            .iter()
            .chain(&sig.parameters)
            .map(|p| match &p.ty {
                SignatureType::Resolved(ty) => *ty,
                SignatureType::Partial(p) => p.base,
            })
            .collect();
        let output = sig
            .return_type
            .unwrap_or_else(|| self.types.intern(Type::Unit).unwrap());
        let future = self.intern(
            node,
            Type::Future(crate::types::CallableType {
                declaration: sig.declaration,
                parameters,
                partial_parameters: vec![],
                contracts: sig
                    .receiver
                    .iter()
                    .chain(&sig.parameters)
                    .map(|p| p.contract)
                    .collect(),
                return_type: output,
                generic_parameters: vec![],
                arguments: bindings,
                is_async: true,
                return_contract: Some(sig.return_contract.clone()),
            }),
        )?;
        match env.apply(&mut self.types, future) {
            Ok(ty) => Some(ty),
            Err(_) => None,
        }
    }
    fn declaration_type(&mut self, symbol: SymbolId) -> Option<TypeId> {
        if let Some(&ty) = self.symbols.get(&symbol) {
            return Some(ty);
        }
        let declaration = self.program.symbols().symbol(symbol)?;
        let node = self.program.node(declaration.declaration)?;
        if !self.visiting.insert(symbol) {
            self.error(
                node,
                TypeResolutionErrorKind::RecursiveGenericDeclaration(symbol),
            );
            return None;
        }
        // A formal constructor is a variable, not an application of itself to
        // its signature parameters. Its kind remains in symbol metadata.
        let arguments = if declaration.kind == SymbolKind::TypeParameter {
            Some(Vec::new())
        } else {
            declaration
                .generic_parameters
                .iter()
                .map(|&s| self.declaration_type(s))
                .collect::<Option<Vec<_>>>()
        };
        self.visiting.remove(&symbol);
        let ty = self.described(node, symbol, arguments?)?;
        self.symbols.insert(symbol, ty);
        self.nodes.insert(id(node), ty);
        if let Some(enumeration) = node.as_any().downcast_ref::<ast::EnumDefinition>() {
            self.nodes.insert(id(&enumeration.declaration), ty);
        }
        Some(ty)
    }
    fn lower(&mut self, node: &dyn Component) -> Option<TypeId> {
        if let Some(&ty) = self.nodes.get(&id(node)) {
            return Some(ty);
        }
        if self.failed.contains(&id(node)) {
            return None;
        }
        let result = self.lower_inner(node);
        match result {
            Some(ty) => {
                self.nodes.insert(id(node), ty);
            }
            None => {
                self.failed.insert(id(node));
            }
        }
        result
    }
    fn lower_inner(&mut self, node: &dyn Component) -> Option<TypeId> {
        let value = node.as_any();
        if value.is::<ast::UnitType>() {
            self.intern(node, Type::Unit)
        } else if let Some(builtin) = value.downcast_ref::<ast::BuiltinType>() {
            self.intern(node, Type::Builtin(builtin.kind))
        } else if let Some(sequence) = value.downcast_ref::<ast::SequenceType>() {
            let element = self.lower(sequence.element.as_component())?;
            self.intern(node, Type::Sequence(element))
        } else if let Some(tuple) = value.downcast_ref::<ast::TupleType>() {
            let elements = tuple
                .elements
                .iter()
                .map(|ty| self.lower(ty.as_component()))
                .collect::<Option<Vec<_>>>()?;
            self.intern(node, Type::Tuple(elements))
        } else if self.program.resolutions().address_types.contains(&id(node)) {
            let args = &value.downcast_ref::<ast::NamedType>()?.path.segments[0].type_arguments;
            let [target] = args.as_slice() else {
                self.error(node, TypeResolutionErrorKind::AddressArity(args.len()));
                return None;
            };
            let target = self.lower(target.as_component())?;
            self.intern(node, Type::Address(target))
        } else {
            let Some(symbol) = self.program.symbol_of(id(node)) else {
                self.error(node, TypeResolutionErrorKind::MissingNameBinding);
                return None;
            };
            if let Some(named) = value.downcast_ref::<ast::NamedType>() {
                let last = named.path.segments.last()?;
                if named.path.segments.len() == 1
                    && last.name.text == "Self"
                    && last.type_arguments.is_empty()
                {
                    return self.declaration_type(symbol);
                }
                let arguments = last
                    .type_arguments
                    .iter()
                    .map(|ty| self.lower(ty.as_component()))
                    .collect::<Option<Vec<_>>>()?;
                self.described(node, symbol, arguments)
            } else {
                self.declaration_type(symbol)
            }
        }
    }
    fn owner(&self, mut node: NodeId) -> Option<SymbolId> {
        while let Some(parent) = self.program.parent(node) {
            node = parent;
            let value = self.program.node(node)?.as_any();
            let declaration =
                if let Some(feature) = value.downcast_ref::<ast::FeatureTypeAnnotation>() {
                    id(&feature.declaration)
                } else if value.is::<ast::StructDefinition>() || value.is::<ast::EnumDefinition>() {
                    node
                } else {
                    continue;
                };
            return self.program.declared_symbols(declaration)?.first().copied();
        }
        None
    }
    fn self_parameter_type(&mut self, node: &dyn Component) -> Option<TypeId> {
        let Some(owner) = self.owner(id(node)) else {
            self.error(node, TypeResolutionErrorKind::MissingSelfOwner);
            return None;
        };
        self.declaration_type(owner)
    }
    fn partial(
        &mut self,
        node: &dyn Component,
        base: TypeId,
        fields: &ast::PartialFields,
    ) -> SignatureType {
        let signature = PartialTypeSignature {
            node_id: id(node),
            base,
            fields: id(fields),
        };
        self.signatures.insert_partial(signature.clone());
        SignatureType::Partial(signature)
    }
    fn partial_type(&mut self, partial: &ast::PartialType) -> Option<SignatureType> {
        let base = self.lower(partial.base.as_component())?;
        Some(self.partial(partial, base, &partial.fields))
    }
    fn bind(&mut self, node: &dyn Component, name: Option<&ast::Identifier>, ty: TypeId) {
        self.nodes.insert(id(node), ty);
        if let Some(name) = name {
            self.nodes.insert(id(name), ty);
        }
        for &symbol in self.program.declared_symbols(id(node)).unwrap() {
            self.symbols.insert(symbol, ty);
        }
    }
    fn parameter(&mut self, node: &dyn Component) -> Option<ParameterSignature> {
        let value = node.as_any();
        let (ty, contract, name) =
            if let Some(parameter) = value.downcast_ref::<ast::WholeParameter>() {
                (
                    SignatureType::Resolved(self.lower(parameter.ty.as_component())?),
                    ParameterContract {
                        send: parameter.contract.send,
                        retain: parameter.contract.retain,
                        read: parameter.contract.read,
                    },
                    Some(&parameter.name),
                )
            } else if let Some(parameter) = value.downcast_ref::<ast::PartialParameter>() {
                (
                    self.partial_type(&parameter.ty)?,
                    ParameterContract {
                        send: parameter.contract.send,
                        retain: false,
                        read: parameter.contract.read,
                    },
                    Some(&parameter.name),
                )
            } else if let Some(parameter) = value.downcast_ref::<ast::WholeSelfParameter>() {
                (
                    SignatureType::Resolved(self.self_parameter_type(node)?),
                    ParameterContract {
                        send: parameter.contract.send,
                        retain: parameter.contract.retain,
                        read: parameter.contract.read,
                    },
                    None,
                )
            } else if let Some(parameter) = value.downcast_ref::<ast::PartialSelfParameter>() {
                let base = self.self_parameter_type(node)?;
                (
                    self.partial(node, base, &parameter.fields),
                    ParameterContract {
                        send: parameter.contract.send,
                        retain: false,
                        read: parameter.contract.read,
                    },
                    None,
                )
            } else {
                return None;
            };
        let symbol = self.declared_symbol(node, SymbolKind::Parameter)?;
        if let Some(ty) = ty.type_id() {
            self.bind(node, name, ty);
        }
        let signature = ParameterSignature {
            declaration: id(node),
            symbol,
            ty,
            contract,
        };
        self.signatures.insert_parameter(signature.clone());
        Some(signature)
    }
    fn run(&mut self) {
        let program = self.program;
        for symbol in program.symbols().symbols() {
            let qualifier = program.node(symbol.declaration).and_then(|n| {
                let value = n.as_any();
                value
                    .downcast_ref::<ast::StructDefinition>()
                    .and_then(|s| s.read.as_ref())
                    .or_else(|| {
                        value
                            .downcast_ref::<ast::EnumDefinition>()
                            .and_then(|e| e.read.as_ref())
                    })
            });
            if let Some(qualifier) = qualifier {
                self.types.declare_read(symbol.id, id(qualifier));
            }
            let qualifier = program.node(symbol.declaration).and_then(|n| {
                let value = n.as_any();
                value
                    .downcast_ref::<ast::StructDefinition>()
                    .and_then(|s| s.scoped.as_ref())
                    .or_else(|| {
                        value
                            .downcast_ref::<ast::EnumDefinition>()
                            .and_then(|e| e.scoped.as_ref())
                    })
            });
            if let Some(qualifier) = qualifier {
                self.types.declare_scoped(symbol.id, id(qualifier));
            }
            if matches!(
                symbol.kind,
                SymbolKind::Struct | SymbolKind::Enum | SymbolKind::TypeParameter
            ) {
                self.declaration_type(symbol.id);
            }
        }
        for node in program.node_ids() {
            if program.is_active(node) != Some(true) {
                continue;
            }
            let node = program.node(node).unwrap();
            let value = node.as_any();
            if value.is::<ast::UnitType>()
                || value.is::<ast::BuiltinType>()
                || value.is::<ast::NamedType>()
                || value.is::<ast::SelfType>()
                || value.is::<ast::TupleType>()
                || value.is::<ast::SequenceType>()
            {
                self.lower(node);
            } else if let Some(partial) = value.downcast_ref::<ast::PartialType>() {
                self.partial_type(partial);
            }
        }
        for symbol in program.symbols().symbols() {
            if let Some(origin) = symbol.type_restriction {
                let restriction = program
                    .node(origin)
                    .unwrap()
                    .as_any()
                    .downcast_ref::<ast::TypeRestriction>()
                    .unwrap();
                if let Some(alternatives) = restriction
                    .alternatives
                    .iter()
                    .map(|ty| self.lower(ty.as_component()))
                    .collect::<Option<Vec<_>>>()
                {
                    self.signatures.insert_restriction(
                        symbol.id,
                        crate::types::TypeRestriction {
                            declaration: origin,
                            alternatives,
                        },
                    );
                }
            }
        }
        // Save the queried type independently of the expression's usize result.
        for (_, reference) in program.resolutions().layout_references() {
            let node = program.node(reference.target).unwrap();
            let ty = if let Some(kind) = reference.builtin {
                self.intern(node, Type::Builtin(kind))
            } else {
                let segment = node.as_any().downcast_ref::<ast::PathSegment>().unwrap();
                let symbol = program.symbol_of(reference.target).unwrap();
                if segment.type_arguments.is_empty() && segment.name.text == "Self" {
                    self.declaration_type(symbol)
                } else {
                    let arguments = segment
                        .type_arguments
                        .iter()
                        .map(|t| self.lower(t.as_component()))
                        .collect::<Option<Vec<_>>>();
                    arguments.and_then(|arguments| self.described(node, symbol, arguments))
                }
            };
            if let Some(ty) = ty {
                self.nodes.insert(reference.target, ty);
            }
        }
        for node in program.node_ids() {
            if program.is_active(node) != Some(true) {
                continue;
            }
            let node = program.node(node).unwrap();
            let value = node.as_any();
            if value.is::<ast::WholeParameter>()
                || value.is::<ast::PartialParameter>()
                || value.is::<ast::WholeSelfParameter>()
                || value.is::<ast::PartialSelfParameter>()
            {
                self.parameter(node);
            } else if let Some(field) = value.downcast_ref::<ast::StructFieldDefinition>() {
                if let Some(ty) = self.lower(field.ty.as_component()) {
                    self.bind(field, Some(&field.name), ty);
                }
            } else if let Some(constant) = value.downcast_ref::<ast::ConstantDefinition>() {
                if let Some(ty) = self.lower(constant.header.ty.as_component()) {
                    self.bind(constant, Some(&constant.header.name), ty);
                    self.nodes.insert(id(&constant.header), ty);
                }
            } else if let Some(variable) = value.downcast_ref::<ast::VariableDeclaration>() {
                self.variable(variable);
            } else if let Some(header) = value.downcast_ref::<ast::FunctionHeaderDefinition>() {
                self.function(
                    header,
                    &header.parameters,
                    header.return_type.as_ref(),
                    None,
                    header.is_async,
                );
            } else if let Some(header) = value.downcast_ref::<ast::MethodHeaderDefinition>() {
                self.function(
                    header,
                    &header.parameters,
                    header.return_type.as_ref(),
                    header.receiver.as_ref(),
                    header.is_async,
                );
            } else if let Some(constructor) = value.downcast_ref::<ast::ConstructorDefinition>() {
                self.constructor(constructor);
            } else if let Some(variant) = value.downcast_ref::<ast::EnumVariant>() {
                self.variant(variant);
            }
        }
        // Selection is based on the saved interface, regardless of whether
        // the method precedes the field in declaration order.
        let mut targets = HashMap::new();
        for signature in self.signatures.functions() {
            let Some(receiver) = &signature.receiver else {
                continue;
            };
            if receiver.ty.type_id().is_none()
                || signature.is_async
                || !signature.parameters.is_empty()
                || !signature.generic_parameters.is_empty()
                || receiver.contract.read
                || receiver.contract.retain
                || receiver.contract.send
                || signature.return_contract.alternatives
                    != [vec![crate::types::ReturnSource::input(0)]]
            {
                continue;
            }
            let Some(method) = program.symbols().symbol(signature.symbol) else {
                continue;
            };
            if method.name != "deref" {
                continue;
            }
            let Some(scope) = program.symbols().scope(method.scope_id) else {
                continue;
            };
            let mut candidates = scope.symbols().iter().filter(|field| {
                if !program.symbols().symbol(**field).is_some_and(|s| s.kind == crate::symbol::SymbolKind::Field) {
                    return false;
                }
                let field_type = self.symbols.get(field).and_then(|ty| self.types.get(*ty));
                matches!(field_type, Some(Type::Address(target)) if Some(*target) == signature.return_type)
            });
            if let Some(&field) = candidates.next().filter(|_| candidates.next().is_none()) {
                targets.insert(signature.declaration, field);
            }
        }
        self.signatures.dereference_fields = targets;
    }
    fn variable(&mut self, variable: &ast::VariableDeclaration) {
        let Some(ty) = variable
            .ty
            .as_ref()
            .and_then(|ty| self.lower(ty.as_component()))
        else {
            return;
        };
        match &variable.binding {
            ast::Binding::Name(name) => self.bind(variable, Some(name), ty),
            ast::Binding::Tuple(binding) => {
                let Some(Type::Tuple(elements)) = self.types.get(ty) else {
                    self.error(variable, TypeResolutionErrorKind::ExpectedTupleType);
                    return;
                };
                let elements = elements.clone();
                if elements.len() != binding.names.len() {
                    self.error(
                        binding,
                        TypeResolutionErrorKind::TupleBindingArity {
                            bindings: binding.names.len(),
                            types: elements.len(),
                        },
                    );
                    return;
                }
                self.nodes.insert(id(variable), ty);
                self.nodes.insert(id(binding), ty);
                for ((name, ty), symbol) in binding
                    .names
                    .iter()
                    .zip(elements)
                    .zip(self.program.declared_symbols(id(variable)).unwrap())
                {
                    self.nodes.insert(id(name), ty);
                    self.symbols.insert(*symbol, ty);
                }
            }
        }
    }
    fn function(
        &mut self,
        header: &dyn Component,
        parameters: &[ast::Parameter],
        result: Option<&ast::Type>,
        receiver: Option<&ast::SelfParameter>,
        is_async: bool,
    ) {
        let declaration = if self
            .program
            .declared_symbols(id(header))
            .is_some_and(|s| !s.is_empty())
        {
            id(header)
        } else {
            self.program.parent(id(header)).unwrap()
        };
        let node = self.program.node(declaration).unwrap();
        let kind = if header.as_any().is::<ast::MethodHeaderDefinition>() {
            SymbolKind::Method
        } else {
            SymbolKind::Function
        };
        let Some(symbol) = self.declared_symbol(node, kind) else {
            return;
        };
        let generic_parameters = self
            .program
            .symbols()
            .symbol(symbol)
            .unwrap()
            .generic_parameters
            .iter()
            .map(|&s| self.declaration_type(s))
            .collect::<Option<Vec<_>>>();
        let Some(generic_parameters) = generic_parameters else {
            return;
        };
        let receiver = match receiver {
            Some(receiver) => match self.parameter(receiver.as_component()) {
                Some(p) => Some(p),
                None => return,
            },
            None => None,
        };
        let Some(parameters) = parameters
            .iter()
            .map(|p| self.parameter(p.as_component()))
            .collect::<Option<Vec<_>>>()
        else {
            return;
        };
        let return_type = match result {
            Some(ty) => match self.lower(ty.as_component()) {
                Some(ty) => Some(ty),
                None => return,
            },
            None => None,
        };
        let semantic_return = return_type.unwrap_or_else(|| self.types.intern(Type::Unit).unwrap());
        let annotation = header
            .as_any()
            .downcast_ref::<ast::FunctionHeaderDefinition>()
            .and_then(|header| header.return_annotation.as_ref())
            .or_else(|| {
                header
                    .as_any()
                    .downcast_ref::<ast::MethodHeaderDefinition>()
                    .and_then(|header| header.return_annotation.as_ref())
            });
        let return_contract = match self.return_contract(
            annotation,
            receiver.iter().chain(&parameters),
            semantic_return,
        ) {
            Some(contract) => contract,
            None => return,
        };
        self.signatures.insert_function(
            FunctionSignature {
                declaration,
                header: id(header),
                symbol,
                generic_parameters,
                receiver,
                parameters,
                return_type,
                is_async,
                return_annotation: annotation.map(id),
                return_contract,
            },
            semantic_return,
        );
    }
    fn return_contract<'b>(
        &mut self,
        annotation: Option<&ast::ReturnAnnotation>,
        parameters: impl Iterator<Item = &'b ParameterSignature>,
        result: TypeId,
    ) -> Option<crate::types::ReturnContract> {
        let Some(annotation) = annotation else {
            return Some(crate::types::ReturnContract::default());
        };
        let parameters: Vec<_> = parameters.collect();
        let mut positions = HashMap::new();
        for (i, &parameter) in parameters.iter().enumerate() {
            positions.entry(parameter.symbol).or_insert((i, parameter));
        }
        let mut sources = vec![];
        let mut seen = HashSet::new();
        for source in &annotation.sources {
            let (mut selected, ty) = self.return_input(&source.path, &positions)?;
            selected.partial = source.partial;
            if let Some(key) = &source.unique {
                let Some(expression) = self.acquisition_key(key, &positions) else {
                    self.error(
                        key.as_component(),
                        TypeResolutionErrorKind::InvalidReturnRelationship,
                    );
                    return None;
                };
                if parameters[selected.parameter].contract.retain {
                    self.error(source, TypeResolutionErrorKind::InvalidReturnRelationship);
                    return None;
                }
                selected.unique = Some(expression);
            }
            self.nodes.insert(id(source), ty);
            if matches!(self.types.get(result), Some(Type::Unit))
                && !matches!(
                    self.types.get(ty),
                    Some(Type::Unit | Type::Parameter { .. })
                )
            {
                self.error(source, TypeResolutionErrorKind::InvalidReturnRelationship);
                return None;
            }
            if !seen.insert(selected.clone()) {
                self.error(source, TypeResolutionErrorKind::InvalidReturnRelationship);
                return None;
            }
            sources.push(selected);
        }
        let mut alternatives = match annotation.relationship {
            ast::ReturnRelationship::OneOf => {
                sources.into_iter().map(|position| vec![position]).collect()
            }
            ast::ReturnRelationship::Together => {
                sources.sort_unstable();
                vec![sources]
            }
        };
        alternatives.sort();
        Some(crate::types::ReturnContract { alternatives })
    }

    fn acquisition_key(
        &mut self,
        key: &ast::Expression,
        parameters: &HashMap<SymbolId, (usize, &ParameterSignature)>,
    ) -> Option<crate::types::AcquisitionKey> {
        use crate::types::AcquisitionKey as K;
        use ast::{BinaryOperatorKind as O, Expression as E};
        Some(match key {
            E::Name(name) => {
                let symbol = self.program.resolutions().get(id(name))?;
                let (ty, value) = if let Some(&(index, parameter)) = parameters.get(&symbol) {
                    (parameter.ty.type_id()?, K::Input(index))
                } else if self.program.symbols().symbol(symbol)?.kind == SymbolKind::Constant {
                    (*self.symbols.get(&symbol)?, K::Constant(symbol))
                } else {
                    return None;
                };
                if !matches!(self.types.get(ty), Some(Type::Builtin(k)) if crate::types::operations::integer(*k))
                {
                    return None;
                }
                self.nodes.insert(id(name), ty);
                value
            }
            E::Literal(ast::Literal::Integer(literal)) => K::Integer(literal.digits.parse().ok()?),
            E::Binary(b)
                if matches!(
                    b.operator.kind,
                    O::Add | O::Subtract | O::Multiply | O::Divide | O::Remainder
                ) =>
            {
                K::Binary(
                    b.operator.kind,
                    Box::new(self.acquisition_key(&b.left, parameters)?),
                    Box::new(self.acquisition_key(&b.right, parameters)?),
                )
            }
            _ => return None,
        })
    }

    fn return_input(
        &mut self,
        source: &ast::FieldPath,
        parameters: &HashMap<SymbolId, (usize, &ParameterSignature)>,
    ) -> Option<(crate::types::ReturnSource, TypeId)> {
        let Some(symbol) = self.program.resolutions().get(id(source)) else {
            self.error(source, TypeResolutionErrorKind::MissingNameBinding);
            return None;
        };
        let Some(&(position, parameter)) = parameters.get(&symbol) else {
            self.error(source, TypeResolutionErrorKind::InvalidReturnRelationship);
            return None;
        };
        let mut selected = match &parameter.ty {
            SignatureType::Resolved(ty) => *ty,
            SignatureType::Partial(partial) => partial.base,
        };
        if let SignatureType::Resolved(ty) = parameter.ty {
            self.nodes.insert(id(&source.segments[0]), ty);
        }
        let mut fields = vec![];
        for name in source.segments.iter().skip(1) {
            // A singleton allowed type is already an exact type fact. It
            // can name that type's fields without inventing fields on an
            // unconstrained parameter or joining different declarations.
            let mut field_owner = selected;
            let mut owners = HashSet::new();
            while owners.insert(field_owner) {
                match self.types.get(field_owner) {
                    Some(Type::Partial { base, .. }) => field_owner = *base,
                    Some(Type::Parameter { symbol, arguments }) if arguments.is_empty() => {
                        let Some(restriction) = self.signatures.restriction(*symbol) else {
                            break;
                        };
                        let [owner] = restriction.alternatives.as_slice() else {
                            break;
                        };
                        field_owner = *owner;
                    }
                    _ => break,
                }
            }
            let (owner, arguments) = match self.types.get(field_owner).cloned() {
                Some(Type::Struct { symbol, arguments }) => (symbol, arguments),
                Some(Type::Partial { base, .. }) => match self.types.get(base).cloned() {
                    Some(Type::Struct { symbol, arguments }) => (symbol, arguments),
                    other => {
                        self.error(
                            name,
                            TypeResolutionErrorKind::ReturnField(
                                crate::types::selection::PartialFieldErrorKind::NotStruct {
                                    type_name: format!("{other:?}"),
                                },
                            ),
                        );
                        return None;
                    }
                },
                other => {
                    self.error(
                        name,
                        TypeResolutionErrorKind::ReturnField(
                            crate::types::selection::PartialFieldErrorKind::NotStruct {
                                type_name: format!("{other:?}"),
                            },
                        ),
                    );
                    return None;
                }
            };
            let field = match crate::types::selection::field_declaration(self.program, owner, name)
            {
                Ok(field) => field,
                Err(error) => {
                    self.error(name, TypeResolutionErrorKind::ReturnField(error));
                    return None;
                }
            };
            let node = self
                .program
                .node(self.program.symbols().symbol(field).unwrap().declaration)
                .unwrap();
            let definition = node
                .as_any()
                .downcast_ref::<ast::StructFieldDefinition>()
                .unwrap();
            let base = self.lower(definition.ty.as_component())?;
            selected = match crate::types::selection::specialize_field(
                self.program,
                &mut self.types,
                owner,
                &arguments,
                base,
            ) {
                Ok(ty) => ty,
                Err(error) => {
                    self.error(name, TypeResolutionErrorKind::ReturnField(error));
                    return None;
                }
            };
            self.nodes.insert(id(name), selected);
            fields.push(field);
        }
        if !fields.is_empty() || matches!(parameter.ty, SignatureType::Resolved(_)) {
            self.nodes.insert(id(source), selected);
        }

        Some((
            crate::types::ReturnSource {
                parameter: position,
                fields,
                partial: false,
                unique: None,
            },
            selected,
        ))
    }

    fn constructor(&mut self, constructor: &ast::ConstructorDefinition) {
        let Some(symbol) = self.declared_symbol(constructor, SymbolKind::Constructor) else {
            return;
        };
        let Some(self_value) = self.parameter(&constructor.receiver) else {
            return;
        };
        let Some(constructed_type) = self_value.ty.type_id() else {
            return;
        };
        let Some(parameters) = constructor
            .parameters
            .iter()
            .map(|p| self.parameter(p.as_component()))
            .collect::<Option<Vec<_>>>()
        else {
            return;
        };
        let return_contract = match self.return_contract(
            constructor.return_annotation.as_ref(),
            parameters.iter(),
            constructed_type,
        ) {
            Some(contract) => contract,
            None => return,
        };
        self.signatures.insert_function(
            FunctionSignature {
                declaration: id(constructor),
                header: id(constructor),
                symbol,
                generic_parameters: vec![],
                receiver: None,
                parameters,
                return_type: Some(constructed_type),
                is_async: false,
                return_annotation: constructor.return_annotation.as_ref().map(id),
                return_contract,
            },
            constructed_type,
        );
        self.signatures
            .insert_constructor(crate::types::ConstructorSignature {
                declaration: id(constructor),
                self_value,
                constructed_type,
            });
    }

    fn variant(&mut self, variant: &ast::EnumVariant) {
        let Some(symbol) = self.declared_symbol(variant, SymbolKind::Variant) else {
            return;
        };
        let Some(owner) = self.owner(id(variant)) else {
            self.error(variant, TypeResolutionErrorKind::MissingSelfOwner);
            return;
        };
        let Some(enum_type) = self.declaration_type(owner) else {
            return;
        };
        let Some(payload) = variant
            .payload
            .iter()
            .map(|ty| self.lower(ty.as_component()))
            .collect::<Option<Vec<_>>>()
        else {
            return;
        };
        self.signatures.insert_variant(VariantSignature {
            declaration: id(variant),
            symbol,
            enum_type,
            payload,
        });
    }
}
fn id<T: Identified + ?Sized>(node: &T) -> NodeId {
    node.node_id().expect("Program indexes the existing AST")
}

#[cfg(test)]
mod tests;
