//! Lexical symbol resolution over the already-built, indexed AST.
//!
//! File-level functions are visible throughout the file. Locals become visible
//! after their initializer. Inner scopes may shadow outer declarations; two
//! declarations with the same name in one scope are an error. Types, members,
//! imports and additional declaration forms are separate follow-up work.

use crate::ast::{self, Component, Identified, NodeId, ScopeId, Span};
use crate::program::Program;
use crate::symbol::{ResolutionTable, SymbolId, SymbolKind, SymbolTable, SymbolTableError};
use std::collections::HashMap;
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolutionErrorKind {
    UnknownName { name: String },
    DuplicateDeclaration { name: String, previous: NodeId },
    Unsupported { construct: &'static str },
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
            ResolutionErrorKind::UnknownName { name } => write!(out, "unknown name {name:?}"),
            ResolutionErrorKind::DuplicateDeclaration { name, .. } => {
                write!(out, "duplicate declaration {name:?}")
            }
            ResolutionErrorKind::Unsupported { construct } => {
                write!(out, "{construct} is not supported by this resolver yet")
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
        pass.source_file(program.ast());
        if !pass.errors.is_empty() {
            return Err(pass.errors);
        }
        program.install_resolution(pass.symbols, pass.scopes, pass.resolutions);
        Ok(())
    }
}

struct Pass {
    symbols: SymbolTable,
    scopes: HashMap<NodeId, ScopeId>,
    resolutions: ResolutionTable,
    errors: Vec<ResolutionError>,
}

impl Pass {
    fn new() -> Self {
        Self {
            symbols: SymbolTable::new(),
            scopes: HashMap::new(),
            resolutions: ResolutionTable::default(),
            errors: Vec::new(),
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

    fn declare(
        &mut self,
        name: &ast::Identifier,
        kind: SymbolKind,
        declaration: NodeId,
        scope: ScopeId,
    ) {
        if let Err(error) = self
            .symbols
            .declare(scope, name.text.clone(), kind, declaration)
        {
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
                        node_id: id(name),
                        span: name.span,
                        kind: ResolutionErrorKind::DuplicateDeclaration {
                            name: text,
                            previous,
                        },
                    });
                }
                SymbolTableError::InvalidScope(_) => unreachable!("scope was created by this pass"),
            }
        }
    }

    fn usage(&mut self, node: &dyn Component, name: &str, scope: ScopeId) -> Option<SymbolId> {
        match self.symbols.lookup(scope, name) {
            Some(symbol) => {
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

    fn unsupported(&mut self, node: &dyn Component, scope: ScopeId, construct: &'static str) {
        self.mark_only(node, scope);
        self.errors.push(ResolutionError {
            node_id: id(node),
            span: node.span(),
            kind: ResolutionErrorKind::Unsupported { construct },
        });
    }

    fn source_file(&mut self, file: &ast::SourceFile) {
        let scope = self.symbols.root_scope();
        self.mark(file, scope);
        // Hoist functions so recursion and forward calls work independently of
        // the order in which function bodies are visited.
        for item in &file.items {
            if let ast::Item::Function(function) = item {
                self.declare(
                    &function.header.name,
                    SymbolKind::Function,
                    id(function),
                    scope,
                );
            }
        }
        for (item, node) in file.items.iter().zip(file.children()) {
            match item {
                ast::Item::Function(_) | ast::Item::Annotation(_) => self.visit(node, scope),
                ast::Item::Import(_) => self.unsupported(node, scope, "imports"),
                ast::Item::Constant(_) => self.unsupported(node, scope, "constant declarations"),
                ast::Item::Struct(_) => self.unsupported(node, scope, "struct declarations"),
                ast::Item::Enum(_) => self.unsupported(node, scope, "enum declarations"),
                ast::Item::Conditional(_) => {
                    self.unsupported(node, scope, "conditional compilation")
                }
            }
        }
    }

    fn visit(&mut self, node: &dyn Component, scope: ScopeId) {
        self.mark(node, scope);
        let value = node.as_any();
        if let Some(function) = value.downcast_ref::<ast::FunctionDefinition>() {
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
        } else if value.is::<ast::SelfExpression>() {
            self.usage(node, "self", scope);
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
            let body_scope = self.new_scope(scope);
            self.mark_only(&instruction.binding, body_scope);
            self.declare(
                &instruction.binding,
                SymbolKind::Variable,
                id(&instruction.binding),
                body_scope,
            );
            self.visit(&instruction.body, body_scope);
        } else if let Some(arm) = value.downcast_ref::<ast::MatchArm>() {
            let arm_scope = self.new_scope(scope);
            self.pattern(&arm.pattern, arm_scope);
            self.visit(&arm.body, arm_scope);
        } else if value.is::<ast::StructDefinition>() || value.is::<ast::EnumDefinition>() {
            self.unsupported(node, scope, "local type declarations");
        } else if value.is::<ast::ConditionalSection>() {
            self.unsupported(node, scope, "conditional compilation");
        } else if value.is::<ast::TypeAnnotation>() || value.is::<ast::FeatureTypeAnnotation>() {
            // These describe type parameters and signatures, handled by type
            // resolution rather than lexical value-name lookup.
            self.mark_only(node, scope);
        } else {
            self.children(node, scope);
        }
    }

    fn function(&mut self, function: &ast::FunctionDefinition, scope: ScopeId) {
        let function_scope = self.new_scope(scope);
        self.mark(&function.header, scope);
        self.mark_only(&function.header.name, scope);
        for parameter in &function.header.parameters {
            self.parameter(parameter, function_scope);
        }
        for annotation in &function.header.annotations {
            self.visit(annotation.as_component(), function_scope);
        }
        if let Some(ty) = &function.header.return_type {
            self.visit(ty.as_component(), function_scope);
        }
        self.visit(&function.body, function_scope);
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
        let scope = self.new_scope(parent);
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
        if name.path.segments.len() != 1 {
            self.errors.push(ResolutionError {
                node_id: id(name),
                span: name.span,
                kind: ResolutionErrorKind::Unsupported {
                    construct: "qualified value paths",
                },
            });
            return;
        }
        let segment = &name.path.segments[0];
        if let Some(symbol) = self.usage(&segment.name, &segment.name.text, scope) {
            for occurrence in [id(name), id(&name.path), id(segment)] {
                self.resolutions.bind(occurrence, symbol);
            }
        }
    }

    fn target(&mut self, target: &ast::OwnershipTarget, occurrence: NodeId, scope: ScopeId) {
        if let ast::OwnershipTarget::Name(name) = target {
            if let Some(symbol) = self.usage(name, &name.text, scope) {
                self.resolutions.bind(occurrence, symbol);
            }
        }
    }

    fn closure(&mut self, closure: &ast::ClosureExpression, parent: ScopeId) {
        let scope = self.new_scope(parent);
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
                self.visit(&condition.call, scope);
                let body_scope = self.new_scope(scope);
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
