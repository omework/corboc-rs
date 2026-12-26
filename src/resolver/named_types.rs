use super::*;

impl Pass {
    pub(super) fn named_type(&mut self, ty: &ast::NamedType, scope: ScopeId) {
        // Type arguments are existing Type nodes. Resolve them independently,
        // including arguments attached to value paths in the normal traversal.
        self.children(ty, scope);
        if matches!(ty.path.segments.as_slice(), [name] if name.name.text == "Address") {
            self.resolutions.address_types.insert(id(ty));
            return;
        }
        if let Some(symbol) = self.path(&ty.path, scope) {
            let target = self.symbols.symbol(symbol).unwrap();
            let future = self.async_declarations.contains(&target.declaration);
            if future
                || matches!(
                    target.kind,
                    SymbolKind::Struct | SymbolKind::Enum | SymbolKind::TypeParameter
                )
            {
                self.resolutions.bind(id(ty), symbol);
            } else {
                let name = &ty.path.segments.last().unwrap().name;
                self.errors.push(ResolutionError {
                    node_id: id(name),
                    span: name.span,
                    kind: ResolutionErrorKind::NotType {
                        name: name.text.clone(),
                    },
                });
            }
        }
    }

    pub(super) fn self_type(&mut self, node: &dyn Component) {
        if let Some(owner) = self.current_type {
            self.resolutions.bind(id(node), owner);
        } else {
            self.errors.push(ResolutionError {
                node_id: id(node),
                span: node.span(),
                kind: ResolutionErrorKind::UnknownName {
                    name: "Self".into(),
                },
            });
        }
    }
}
