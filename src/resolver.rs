//! Lexical symbol resolution over the already-built, indexed AST.
//!
//! File-level functions are visible throughout the file. Locals become visible
//! after their initializer. Inner scopes may shadow outer declarations; two
//! declarations with the same name in one scope are an error. Structs and enums
//! own isolated member namespaces. Imports, target selection, module privacy and
//! names in type positions are resolved here. Receiver-dependent member lookup
//! and semantic type construction follow later.

use crate::ast::{self, Component, Identified, NodeId, ScopeId, Span};
use crate::program::{ModuleId, Program};
use crate::symbol::{ResolutionTable, SymbolId, SymbolKind, SymbolTable, SymbolTableError};
use std::collections::{HashMap, HashSet};
use std::fmt;

mod conditional;
mod declarations;
mod generics;
mod imports;
mod named_types;
mod paths;
mod visibility;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolutionErrorKind {
    PackageNotDependency { name: String },
    PrivateSymbol { name: String, declaration: NodeId },
    MissingTarget,
    NativeOutsideUnchecked,
    InvalidReturnSource { name: String },
    ReservedTypeProperty { name: String },
    NotType { name: String },
    UseBeforeDeclaration { name: String, declaration: NodeId },
    UnknownName { name: String },
    DuplicateDeclaration { name: String, previous: NodeId },
    Unsupported { construct: &'static str },
    UnknownMember { owner: NodeId, name: String },
    NotNamespace { name: String },
    ExpectedVariant { name: String },
    UnresolvedImport { path: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolutionError {
    pub node_id: NodeId,
    pub span: Span,
    pub kind: ResolutionErrorKind,
}

impl fmt::Display for ResolutionError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}:{}: ", self.span.line, self.span.column)?;
        match &self.kind {
            ResolutionErrorKind::PackageNotDependency { name } => {
                write!(out, "package {name:?} is not a declared direct dependency")
            }
            ResolutionErrorKind::PrivateSymbol { name, .. } => {
                write!(out, "{name:?} is private to its defining module")
            }
            ResolutionErrorKind::ReservedTypeProperty { name } => {
                write!(out, "{name} is a compiler-provided type property")
            }
            ResolutionErrorKind::InvalidReturnSource { name } => write!(
                out,
                "return source {name:?} must name a formal input of this callable"
            ),
            ResolutionErrorKind::NativeOutsideUnchecked => write!(
                out,
                "native operations require an enclosing unchecked block"
            ),
            ResolutionErrorKind::MissingTarget => {
                write!(out, "conditional compilation requires an explicit target")
            }
            ResolutionErrorKind::NotType { name } => write!(out, "{name:?} does not name a type"),
            ResolutionErrorKind::UseBeforeDeclaration { name, .. } => {
                write!(out, "{name:?} must be declared above this annotation")
            }
            ResolutionErrorKind::UnresolvedImport { path } => {
                write!(out, "unresolved or cyclic import {path:?}")
            }
            ResolutionErrorKind::UnknownName { name } => write!(out, "unknown name {name:?}"),
            ResolutionErrorKind::DuplicateDeclaration { name, .. } => {
                write!(out, "duplicate declaration {name:?}")
            }
            ResolutionErrorKind::Unsupported { construct } => {
                write!(out, "{construct} is not supported by this resolver yet")
            }
            ResolutionErrorKind::UnknownMember { name, .. } => {
                write!(out, "unknown member {name:?}")
            }
            ResolutionErrorKind::NotNamespace { name } => {
                write!(out, "{name:?} has no member namespace")
            }
            ResolutionErrorKind::ExpectedVariant { name } => {
                write!(out, "{name:?} does not name an enum variant")
            }
        }
    }
}
impl std::error::Error for ResolutionError {}

#[derive(Clone, Copy, Debug, Default)]
pub struct Resolver;

impl Resolver {
    pub fn new() -> Self {
        Self
    }

    /// Publishes new scopes, symbols and usage bindings only if analysis succeeds.
    /// Errors carry existing AST node IDs and source spans; the program remains
    /// unchanged on failure. Re-running the pass replaces its previous results
    /// without rebuilding the AST or changing node IDs.
    pub fn resolve(&self, program: &mut Program) -> Result<(), Vec<ResolutionError>> {
        let mut pass = Pass::new();
        pass.compilation(program);
        if !pass.errors.is_empty() {
            return Err(pass.errors);
        }
        program.install_resolution(pass.symbols, pass.scopes, pass.resolutions, pass.inactive);
        program.install_introduced_scopes(pass.introduced_scopes);
        Ok(())
    }
}

struct Pass {
    unchecked_depth: usize,
    symbols: SymbolTable,
    scopes: HashMap<NodeId, ScopeId>,
    introduced_scopes: HashMap<NodeId, Vec<ScopeId>>,
    resolutions: ResolutionTable,
    errors: Vec<ResolutionError>,
    // Includes failed predeclarations so a later visit does not report the same
    // duplicate type a second time.
    type_symbols: HashMap<NodeId, Option<SymbolId>>,
    type_contexts: HashMap<NodeId, (ScopeId, ScopeId)>,
    current_type: Option<SymbolId>,
    current_receiver: Option<SymbolId>,
    restriction_start: Option<usize>,
    current_module: ModuleId,
    module_scopes: HashMap<ModuleId, ScopeId>,
    node_modules: HashMap<NodeId, ModuleId>,
    node_spans: HashMap<NodeId, Span>,
    async_declarations: HashSet<NodeId>,
    node_visibility: HashMap<NodeId, ast::Visibility>,
    target: Option<crate::program::Target>,
    inactive: HashSet<NodeId>,
    module_packages: HashMap<ModuleId, ModuleId>,
    package_dependencies: HashMap<ModuleId, HashSet<ModuleId>>,
}

impl Pass {
    fn new() -> Self {
        Self {
            unchecked_depth: 0,
            symbols: SymbolTable::new(),
            scopes: HashMap::new(),
            introduced_scopes: HashMap::new(),
            resolutions: ResolutionTable::default(),
            errors: Vec::new(),
            type_symbols: HashMap::new(),
            type_contexts: HashMap::new(),
            current_type: None,
            current_receiver: None,
            restriction_start: None,
            current_module: ModuleId::new(0),
            module_scopes: HashMap::new(),
            node_modules: HashMap::new(),
            node_spans: HashMap::new(),
            async_declarations: HashSet::new(),
            node_visibility: HashMap::new(),
            target: None,
            inactive: HashSet::new(),
            module_packages: HashMap::new(),
            package_dependencies: HashMap::new(),
        }
    }

    fn mark(&mut self, node: &dyn Component, scope: ScopeId) {
        self.scopes.insert(id(node), scope);
    }

    fn mark_only(&mut self, node: &dyn Component, scope: ScopeId) {
        self.mark(node, scope);
        for child in node.children() {
            self.mark_only(child, scope);
        }
    }

    fn children(&mut self, node: &dyn Component, scope: ScopeId) {
        for child in node.children() {
            self.visit(child, scope);
        }
    }

    fn new_scope(&mut self, parent: ScopeId) -> ScopeId {
        self.symbols
            .create_scope(parent)
            .expect("parent scope was created by this pass")
    }

    fn new_scope_for(&mut self, node: NodeId, parent: ScopeId) -> ScopeId {
        let scope = self.new_scope(parent);
        self.introduced_scopes.entry(node).or_default().push(scope);
        scope
    }

    fn declare(
        &mut self,
        name: &ast::Identifier,
        kind: SymbolKind,
        declaration: NodeId,
        scope: ScopeId,
    ) {
        self.register(name, &name.text, kind, declaration, scope);
    }

    fn register(
        &mut self,
        location: &dyn Component,
        name: &str,
        kind: SymbolKind,
        declaration: NodeId,
        scope: ScopeId,
    ) -> Option<SymbolId> {
        match self.symbols.declare(scope, name, kind, declaration) {
            Ok(symbol) => {
                let module = self
                    .node_modules
                    .get(&declaration)
                    .copied()
                    .unwrap_or(ModuleId::new(0));
                let visibility = if kind == SymbolKind::Module {
                    ast::Visibility::Public
                } else {
                    self.node_visibility
                        .get(&declaration)
                        .copied()
                        .unwrap_or(ast::Visibility::Private)
                };
                self.symbols.attach_access(symbol, module, visibility);
                Some(symbol)
            }
            Err(error) => {
                match error {
                    SymbolTableError::DuplicateDeclaration {
                        existing,
                        name: text,
                        ..
                    } => {
                        let previous = self
                            .symbols
                            .symbol(existing)
                            .expect("existing symbol")
                            .declaration;
                        self.errors.push(ResolutionError {
                            node_id: id(location),
                            span: location.span(),
                            kind: ResolutionErrorKind::DuplicateDeclaration {
                                name: text,
                                previous,
                            },
                        });
                    }
                    SymbolTableError::InvalidScope(_) => {
                        unreachable!("scope was created by this pass")
                    }
                }
                None
            }
        }
    }

    fn usage(&mut self, node: &dyn Component, name: &str, scope: ScopeId) -> Option<SymbolId> {
        match self.symbols.lookup_binding(scope, name) {
            Some((symbol, origin)) => {
                if !self.check_access(symbol, origin, id(node), node.span()) {
                    return None;
                }
                self.resolutions.bind(id(node), symbol);
                Some(symbol)
            }
            None => {
                self.errors.push(ResolutionError {
                    node_id: id(node),
                    span: node.span(),
                    kind: ResolutionErrorKind::UnknownName { name: name.into() },
                });
                None
            }
        }
    }

    fn declare_file(&mut self, items: &[&ast::Item], scope: ScopeId) {
        for &item in items {
            match item {
                ast::Item::Function(function) => self.declare(
                    &function.header.name,
                    SymbolKind::Function,
                    id(function),
                    scope,
                ),
                ast::Item::Struct(structure) => {
                    self.register_type(structure, &structure.name, SymbolKind::Struct, scope);
                }
                ast::Item::Enum(enumeration) => {
                    self.register_type(
                        enumeration,
                        &enumeration.declaration.name,
                        SymbolKind::Enum,
                        scope,
                    );
                }
                ast::Item::Constant(constant) => self.declare(
                    &constant.header.name,
                    SymbolKind::Constant,
                    id(constant),
                    scope,
                ),
                _ => {}
            }
        }
    }

    fn prepare_file(&mut self, items: &[&ast::Item], scope: ScopeId) {
        for &item in items {
            match item {
                ast::Item::Struct(node) => {
                    self.prepare_structure(node, scope);
                }
                ast::Item::Enum(node) => {
                    self.prepare_enum(node, scope);
                }
                _ => {}
            }
        }
    }

    fn source_file(
        &mut self,
        file: &ast::SourceFile,
        items: &[&ast::Item],
        scope: ScopeId,
        containing: ScopeId,
    ) {
        self.mark(file, containing);
        for &item in items {
            let node = item.as_component();
            match item {
                ast::Item::Function(_)
                | ast::Item::Struct(_)
                | ast::Item::Enum(_)
                | ast::Item::Constant(_)
                | ast::Item::Annotation(_) => self.visit(node, scope),
                ast::Item::Import(_) => self.mark_only(node, scope),
                ast::Item::Conditional(_) => {
                    unreachable!("conditional items were selected before declaration collection")
                }
            }
        }
    }

    fn visit(&mut self, node: &dyn Component, scope: ScopeId) {
        self.mark(node, scope);
        let value = node.as_any();
        if let Some(unchecked) = value.downcast_ref::<ast::UncheckedInstruction>() {
            self.unchecked_depth += 1;
            self.children(unchecked, scope);
            self.unchecked_depth -= 1;
        } else if value.is::<ast::NativeInstruction>()
            || value.is::<ast::AddressOfExpression>()
            || value.is::<ast::ValueOfExpression>()
        {
            if self.unchecked_depth == 0 {
                self.errors.push(ResolutionError {
                    node_id: id(node),
                    span: node.span(),
                    kind: ResolutionErrorKind::NativeOutsideUnchecked,
                });
            }
            self.children(node, scope);
        } else if let Some(function) = value.downcast_ref::<ast::FunctionDefinition>() {
            self.function(function, scope);
        } else if let Some(block) = value.downcast_ref::<ast::Block>() {
            self.block(block, scope);
        } else if let Some(variable) = value.downcast_ref::<ast::VariableDeclaration>() {
            self.children(variable, scope);
            match &variable.binding {
                ast::Binding::Name(name) => {
                    self.declare(name, SymbolKind::Variable, id(variable), scope)
                }
                ast::Binding::Tuple(tuple) => {
                    for name in &tuple.names {
                        self.declare(name, SymbolKind::Variable, id(variable), scope);
                    }
                }
            }
        } else if let Some(name) = value.downcast_ref::<ast::NameExpression>() {
            self.name(name, scope);
        } else if let Some(ty) = value.downcast_ref::<ast::NamedType>() {
            self.named_type(ty, scope);
        } else if value.is::<ast::SelfType>() {
            self.self_type(node);
        } else if value.is::<ast::SelfExpression>() {
            if let Some(receiver) = self.current_receiver {
                self.resolutions.bind(id(node), receiver);
            } else {
                self.errors.push(ResolutionError {
                    node_id: id(node),
                    span: node.span(),
                    kind: ResolutionErrorKind::UnknownName {
                        name: "self".into(),
                    },
                });
            }
        } else if let Some(place) = value.downcast_ref::<ast::PlaceExpression>() {
            self.children(place, scope);
            self.target(&place.base, id(place), scope);
        } else if let Some(binding) = value.downcast_ref::<ast::WholeWithBinding>() {
            self.children(binding, scope);
            self.target(&binding.target, id(binding), scope);
        } else if let Some(binding) = value.downcast_ref::<ast::PartialWithBinding>() {
            self.children(binding, scope);
            self.target(&binding.target, id(binding), scope);
        } else if let Some(closure) = value.downcast_ref::<ast::ClosureExpression>() {
            self.closure(closure, scope);
        } else if let Some(instruction) = value.downcast_ref::<ast::IfInstruction>() {
            let body_scope = self.condition(&instruction.condition, scope);
            self.visit(&instruction.body, body_scope);
            if let Some(branch) = &instruction.otherwise {
                self.visit(branch.as_component(), scope);
            }
        } else if let Some(instruction) = value.downcast_ref::<ast::WhileInstruction>() {
            let body_scope = self.condition(&instruction.condition, scope);
            self.visit(&instruction.body, body_scope);
        } else if let Some(instruction) = value.downcast_ref::<ast::ForInstruction>() {
            self.visit(instruction.iterator.as_component(), scope);
            let body_scope = self.new_scope_for(id(instruction), scope);
            self.mark_only(&instruction.binding, body_scope);
            self.declare(
                &instruction.binding,
                SymbolKind::Variable,
                id(&instruction.binding),
                body_scope,
            );
            self.visit(&instruction.body, body_scope);
        } else if let Some(arm) = value.downcast_ref::<ast::MatchArm>() {
            let arm_scope = self.new_scope_for(id(arm), scope);
            self.pattern(&arm.pattern, arm_scope);
            self.visit(&arm.body, arm_scope);
        } else if let Some(structure) = value.downcast_ref::<ast::StructDefinition>() {
            self.structure(structure, scope);
        } else if let Some(enumeration) = value.downcast_ref::<ast::EnumDefinition>() {
            self.enumeration(enumeration, scope);
        } else if let Some(section) = value.downcast_ref::<ast::ConditionalSection>() {
            if self.condition_enabled(section, &section.condition, scope) {
                for statement in &section.statements {
                    self.visit(statement.as_component(), scope);
                }
            }
        } else if value.is::<ast::TypeAnnotation>() || value.is::<ast::FeatureTypeAnnotation>() {
            // Owning declarations process these with annotations(). Generic
            // signatures must not be revisited as lexical value-name usages.
            self.mark_only(node, scope);
        } else {
            self.children(node, scope);
        }
    }

    fn function(&mut self, function: &ast::FunctionDefinition, scope: ScopeId) {
        let function_scope = self.new_scope_for(id(function), scope);
        self.mark(&function.header, scope);
        self.mark_only(&function.header.name, scope);
        let generics = self.annotations(&function.header.annotations, function_scope);
        self.owner_generics(&function.header.name, id(function), scope, generics);
        for parameter in &function.header.parameters {
            self.parameter(parameter, function_scope);
        }
        if let Some(ty) = &function.header.return_type {
            self.visit(ty.as_component(), function_scope);
        }
        if let Some(annotation) = &function.header.return_annotation {
            self.return_annotation(annotation, function_scope);
        }
        self.visit(&function.body, function_scope);
    }

    pub(super) fn return_annotation(&mut self, annotation: &ast::ReturnAnnotation, scope: ScopeId) {
        self.mark(annotation, scope);
        for source in &annotation.sources {
            self.mark_only(source, scope);
            self.return_input_path(&source.path, scope);
            if let Some(key) = &source.unique {
                self.visit(key.as_component(), scope);
            }
            if let Some(symbol) = self.resolutions.get(id(&source.path)) {
                self.resolutions.bind(id(source), symbol);
            }
        }
    }

    fn return_input_path(&mut self, source: &ast::FieldPath, scope: ScopeId) {
        self.mark_only(source, scope);
        for segment in &source.segments {
            self.mark_only(segment, scope);
        }
        let anchor = &source.segments[0];
        let symbol = self.symbols.lookup(scope, &anchor.text).filter(|&id| {
            self.symbols.symbol(id).is_some_and(|symbol| {
                symbol.kind == SymbolKind::Parameter && symbol.scope_id == scope
            })
        });
        match symbol {
            Some(symbol) => {
                self.resolutions.bind(id(source), symbol);
                self.resolutions.bind(id(anchor), symbol);
            }
            None => self.errors.push(ResolutionError {
                node_id: id(source),
                span: source.span,
                kind: ResolutionErrorKind::InvalidReturnSource {
                    name: anchor.text.clone(),
                },
            }),
        }
    }

    fn parameter(&mut self, parameter: &ast::Parameter, scope: ScopeId) {
        self.visit(parameter.as_component(), scope);
        let name = match parameter {
            ast::Parameter::Whole(parameter) => &parameter.name,
            ast::Parameter::Partial(parameter) => &parameter.name,
        };
        self.declare(name, SymbolKind::Parameter, id(parameter), scope);
    }

    fn block(&mut self, block: &ast::Block, parent: ScopeId) {
        let scope = self.new_scope_for(id(block), parent);
        for annotation in &block.annotations {
            self.visit(annotation.as_component(), scope);
        }
        for statement in &block.statements {
            self.visit(statement.as_component(), scope);
        }
        if let Some(tail) = &block.tail {
            self.visit(tail.as_component(), scope);
        }
    }

    fn name(&mut self, name: &ast::NameExpression, scope: ScopeId) {
        self.children(name, scope);
        if self.layout_name(name, scope) {
            return;
        }
        if name.path.segments.len() > 1 {
            let first = &name.path.segments[0];
            if let Some(symbol) = self.symbols.lookup(scope, &first.name.text) {
                if self.symbols.symbol(symbol).unwrap().kind == SymbolKind::TypeParameter {
                    self.usage(&first.name, &first.name.text, scope);
                    self.resolutions.bind(id(first), symbol);
                    self.resolutions.defer_path(crate::symbol::DependentPath {
                        node_id: id(name),
                        owner: symbol,
                        segments: name.path.segments.iter().skip(1).map(id).collect(),
                    });
                    return;
                }
            }
        }
        if let Some(symbol) = self.path(&name.path, scope) {
            self.resolutions.bind(id(name), symbol);
        }
    }

    fn target(&mut self, target: &ast::OwnershipTarget, occurrence: NodeId, scope: ScopeId) {
        let symbol = match target {
            ast::OwnershipTarget::Name(name) => self.usage(name, &name.text, scope),
            // The self expression was already visited with the other children.
            ast::OwnershipTarget::SelfValue(value) => self.resolutions.get(id(value)),
        };
        if let Some(symbol) = symbol {
            self.resolutions.bind(occurrence, symbol);
        }
    }

    fn closure(&mut self, closure: &ast::ClosureExpression, parent: ScopeId) {
        let scope = self.new_scope_for(id(closure), parent);
        for parameter in &closure.parameters {
            match parameter {
                ast::ClosureParameter::Typed(parameter) => self.parameter(parameter, scope),
                ast::ClosureParameter::Inferred(parameter) => {
                    self.visit(parameter, scope);
                    self.declare(&parameter.name, SymbolKind::Parameter, id(parameter), scope);
                }
            }
        }
        self.visit(&closure.body, scope);
    }

    fn condition(&mut self, condition: &ast::Condition, scope: ScopeId) -> ScopeId {
        match condition {
            ast::Condition::Expression(expression) => {
                self.visit(expression.as_component(), scope);
                scope
            }
            ast::Condition::Let(condition) => {
                self.mark(condition, scope);
                self.visit(condition.call.as_component(), scope);
                let body_scope = self.new_scope_for(id(condition), scope);
                self.mark_only(&condition.binding, body_scope);
                self.declare(
                    &condition.binding,
                    SymbolKind::Variable,
                    id(&condition.binding),
                    body_scope,
                );
                body_scope
            }
        }
    }

    fn pattern(&mut self, pattern: &ast::Pattern, scope: ScopeId) {
        self.mark_only(pattern.as_component(), scope);
        match pattern {
            ast::Pattern::Binding(binding) => {
                self.declare(&binding.name, SymbolKind::Variable, id(binding), scope)
            }
            ast::Pattern::Variant(variant) => {
                if variant.path.segments.len() > 1 {
                    if let Some(symbol) = self.path(&variant.path, scope) {
                        if self.symbols.symbol(symbol).unwrap().kind == SymbolKind::Variant {
                            self.resolutions.bind(id(variant), symbol);
                        } else {
                            self.errors.push(ResolutionError {
                                node_id: id(variant),
                                span: variant.span,
                                kind: ResolutionErrorKind::ExpectedVariant {
                                    name: self.symbols.symbol(symbol).unwrap().name.clone(),
                                },
                            });
                        }
                    }
                }
                for pattern in &variant.arguments {
                    self.pattern(pattern, scope);
                }
            }
            _ => {}
        }
    }
}

fn id<T: Identified + ?Sized>(node: &T) -> NodeId {
    node.node_id().expect("Program indexes every AST component")
}

#[cfg(test)]
mod tests;
