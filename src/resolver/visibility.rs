use super::*;

pub(super) fn declared_visibility(node: &dyn Component) -> ast::Visibility {
    let node = node.as_any();
    if let Some(node) = node.downcast_ref::<ast::FunctionDefinition>() {
        node.header.visibility
    } else if let Some(node) = node.downcast_ref::<ast::ConstructorDefinition>() {
        node.visibility
    } else if let Some(node) = node.downcast_ref::<ast::MethodDefinition>() {
        node.header.visibility
    } else if let Some(node) = node.downcast_ref::<ast::ConstantDefinition>() {
        node.header.visibility
    } else if let Some(node) = node.downcast_ref::<ast::StructDefinition>() {
        node.visibility
    } else if let Some(node) = node.downcast_ref::<ast::EnumDefinition>() {
        node.visibility
    } else if let Some(node) = node.downcast_ref::<ast::StructFieldDefinition>() {
        node.visibility
    } else if let Some(node) = node.downcast_ref::<ast::FunctionHeaderDefinition>() {
        node.visibility
    } else if let Some(node) = node.downcast_ref::<ast::MethodHeaderDefinition>() {
        node.visibility
    } else {
        ast::Visibility::Private
    }
}

impl Pass {
    pub(super) fn check_access(
        &mut self,
        symbol: SymbolId,
        origin: NodeId,
        usage: NodeId,
        span: Span,
    ) -> bool {
        let target = self.symbols.symbol(symbol).unwrap();
        if target.kind == SymbolKind::Module {
            if let (Some(source), Some(destination)) = (
                self.module_packages.get(&self.current_module),
                self.module_packages.get(&target.module),
            ) {
                if source != destination
                    && !self
                        .package_dependencies
                        .get(source)
                        .is_some_and(|d| d.contains(destination))
                {
                    self.errors.push(ResolutionError {
                        node_id: usage,
                        span,
                        kind: ResolutionErrorKind::PackageNotDependency {
                            name: target.name.clone(),
                        },
                    });
                    return false;
                }
            }
        }
        // Allowed-type clauses refer to the environment preceding the binder.
        // An imported type uses its local import origin, not foreign coordinates.
        if self.restriction_start.is_some_and(|start| {
            self.node_modules[&origin] == self.current_module
                && self.node_spans[&origin].start >= start
        }) {
            self.errors.push(ResolutionError {
                node_id: usage,
                span,
                kind: ResolutionErrorKind::UseBeforeDeclaration {
                    name: target.name.clone(),
                    declaration: origin,
                },
            });
            return false;
        }
        // Imports have no `pub` form. An alias belongs to its importing module,
        // while the canonical symbol still belongs to the declaring module.
        let private_alias =
            origin != target.declaration && self.node_modules[&origin] != self.current_module;
        let private_target =
            target.visibility != ast::Visibility::Public && target.module != self.current_module;
        if private_alias || private_target {
            self.errors.push(ResolutionError {
                node_id: usage,
                span,
                kind: ResolutionErrorKind::PrivateSymbol {
                    name: target.name.clone(),
                    declaration: if private_alias {
                        origin
                    } else {
                        target.declaration
                    },
                },
            });
            false
        } else {
            true
        }
    }
}
