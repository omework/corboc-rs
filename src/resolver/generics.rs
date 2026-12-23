use super::*;

impl Pass {
    pub(super) fn owner_generics(
        &mut self,
        name: &ast::Identifier,
        owner: NodeId,
        scope: ScopeId,
        parameters: Vec<SymbolId>,
    ) {
        if let Some(symbol) = self.symbols.lookup_local(scope, &name.text) {
            if self.symbols.symbol(symbol).unwrap().declaration == owner {
                self.symbols.attach_generics(symbol, parameters);
            }
        }
    }

    pub(super) fn annotations(
        &mut self,
        annotations: &[ast::Annotation],
        scope: ScopeId,
    ) -> Vec<SymbolId> {
        let mut parameters = Vec::new();
        for annotation in annotations {
            let (declaration, restriction, blocks) = match annotation {
                ast::Annotation::Type(annotation) => (
                    &annotation.declaration,
                    annotation.restriction.as_ref(),
                    &[][..],
                ),
                ast::Annotation::FeatureType(annotation) => (
                    &annotation.declaration,
                    annotation.restriction.as_ref(),
                    annotation.blocks.as_slice(),
                ),
                _ => {
                    self.visit(annotation.as_component(), scope);
                    continue;
                }
            };
            self.mark_only(annotation.as_component(), scope);
            if let Some(restriction) = restriction {
                let previous = self
                    .restriction_start
                    .replace(annotation.as_component().span().start);
                self.visit(restriction, scope);
                self.restriction_start = previous;
            }
            let mut arguments = Vec::new();
            // These are references to preceding declarations, not new binders.
            for argument in &declaration.parameters {
                let Some((symbol, origin)) = self.symbols.lookup_binding(scope, &argument.text)
                else {
                    self.errors.push(ResolutionError {
                        node_id: id(argument),
                        span: argument.span,
                        kind: ResolutionErrorKind::UnknownName {
                            name: argument.text.clone(),
                        },
                    });
                    continue;
                };
                if !self.check_access(symbol, origin, id(argument), argument.span) {
                    continue;
                }
                if !matches!(
                    self.symbols.symbol(symbol).unwrap().kind,
                    SymbolKind::TypeParameter | SymbolKind::Struct | SymbolKind::Enum
                ) {
                    self.errors.push(ResolutionError {
                        node_id: id(argument),
                        span: argument.span,
                        kind: ResolutionErrorKind::NotType {
                            name: argument.text.clone(),
                        },
                    });
                    continue;
                }
                if self.node_modules[&origin] != self.current_module
                    || self.node_spans[&origin].start >= annotation.as_component().span().start
                {
                    self.errors.push(ResolutionError {
                        node_id: id(argument),
                        span: argument.span,
                        kind: ResolutionErrorKind::UseBeforeDeclaration {
                            name: argument.text.clone(),
                            declaration: origin,
                        },
                    });
                    continue;
                }
                arguments.push(symbol);
                self.resolutions.bind(id(argument), symbol);
            }
            if let Some(parameter) = self.register(
                &declaration.name,
                &declaration.name.text,
                SymbolKind::TypeParameter,
                id(declaration),
                scope,
            ) {
                self.symbols.attach_generics(parameter, arguments);
                if let Some(restriction) = restriction {
                    self.symbols
                        .attach_type_restriction(parameter, id(restriction));
                }
                let mut constraints = Vec::new();
                for block in blocks {
                    // A requirement describes this parameter's operations. Self
                    // refers to that parameter for the duration of the block,
                    // including nested types in its signatures.
                    let previous_type = self.current_type.replace(parameter);
                    let constraint = self.new_scope(scope);
                    self.mark(block, constraint);
                    for member in &block.members {
                        match member {
                            ast::FeatureTypeMember::Function(header) => {
                                self.declare(
                                    &header.name,
                                    SymbolKind::Function,
                                    id(header),
                                    constraint,
                                );
                                self.feature_signature(
                                    header,
                                    &header.name,
                                    &header.annotations,
                                    &header.parameters,
                                    header.return_type.as_ref(),
                                    None,
                                    constraint,
                                );
                            }
                            ast::FeatureTypeMember::Method(header) => {
                                self.declare(
                                    &header.name,
                                    SymbolKind::Method,
                                    id(header),
                                    constraint,
                                );
                                self.feature_signature(
                                    header,
                                    &header.name,
                                    &header.annotations,
                                    &header.parameters,
                                    header.return_type.as_ref(),
                                    header.receiver.as_ref(),
                                    constraint,
                                );
                            }
                        }
                    }
                    self.current_type = previous_type;
                    constraints.push(constraint);
                }
                self.symbols.attach_constraints(parameter, constraints);
                parameters.push(parameter);
            }
        }
        parameters
    }

    #[allow(clippy::too_many_arguments)]
    fn feature_signature(
        &mut self,
        header: &dyn Component,
        name: &ast::Identifier,
        annotations: &[ast::Annotation],
        parameters: &[ast::Parameter],
        result: Option<&ast::Type>,
        receiver: Option<&ast::SelfParameter>,
        containing: ScopeId,
    ) {
        self.mark(header, containing);
        self.mark_only(name, containing);
        let scope = self.new_scope(containing);
        let generics = self.annotations(annotations, scope);
        self.owner_generics(name, id(header), containing, generics);
        if let Some(receiver) = receiver {
            self.mark_only(receiver.as_component(), scope);
            self.register(
                receiver.as_component(),
                "self",
                SymbolKind::Parameter,
                id(receiver),
                scope,
            );
        }
        for parameter in parameters {
            self.parameter(parameter, scope);
        }
        if let Some(result) = result {
            self.visit(result.as_component(), scope);
        }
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
        if let Some(annotation) = annotation {
            self.return_annotation(annotation, scope);
        }
    }
}
