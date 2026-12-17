use super::*;

struct ImportRequest {
    import: NodeId,
    node: NodeId,
    span: Span,
    segments: Vec<(String, NodeId)>,
    scope: ScopeId,
    module: ModuleId,
}

impl Pass {
    pub(super) fn compilation(&mut self, program: &Program) {
        self.target = program.target();
        self.module_packages = program.module_packages.clone();
        self.package_dependencies = program.package_dependencies.clone();
        self.node_visibility = program
            .node_ids()
            .map(|node| {
                (
                    node,
                    super::visibility::declared_visibility(program.node(node).unwrap()),
                )
            })
            .collect();
        self.async_declarations = program
            .node_ids()
            .filter(|&id| {
                let node = program.node(id).unwrap().as_any();
                node.downcast_ref::<ast::FunctionDefinition>()
                    .is_some_and(|f| f.header.is_async)
                    || node
                        .downcast_ref::<ast::MethodDefinition>()
                        .is_some_and(|m| m.header.is_async)
            })
            .collect();
        self.node_spans = program
            .node_ids()
            .map(|node| (node, program.node(node).unwrap().span()))
            .collect();
        self.node_modules = program
            .node_ids()
            .map(|node| (node, program.module_of(node).unwrap()))
            .collect();
        let root = self.symbols.root_scope();
        self.module_scopes.insert(ModuleId::new(0), root);
        for module in program.modules() {
            let parent = self.module_scopes[&module.parent];
            let scope = self.symbols.create_module_scope(parent);
            let symbol = self.register(
                module.ast(),
                module.path.last().unwrap(),
                SymbolKind::Module,
                module.root,
                parent,
            );
            if let Some(symbol) = symbol {
                self.symbols.attach_member_scope(symbol, scope);
            }
            self.module_scopes.insert(module.id, scope);
        }
        let mut files = vec![(ModuleId::new(0), program.ast(), root, root)];
        for module in program.modules() {
            files.push((
                module.id,
                module.ast(),
                self.module_scopes[&module.id],
                self.module_scopes[&module.parent],
            ));
        }
        let files: Vec<_> = files
            .into_iter()
            .map(|(module, file, scope, containing)| {
                let items = self.active_items(&file.items, scope);
                (module, file, scope, containing, items)
            })
            .collect();
        for (module, _, scope, _, items) in &files {
            self.current_module = *module;
            self.declare_file(items, *scope);
        }
        for (module, _, scope, _, items) in &files {
            self.current_module = *module;
            self.prepare_file(items, *scope);
        }
        let mut requests = Vec::new();
        for (module, _, scope, _, items) in &files {
            for &item in items {
                if let ast::Item::Import(import) = item {
                    collect(import, &import.path, &[], *scope, *module, &mut requests);
                }
            }
        }
        self.imports(requests);
        for (module, file, scope, containing, items) in files {
            self.current_module = module;
            self.current_type = None;
            self.current_receiver = None;
            self.source_file(file, &items, scope, containing);
        }
    }

    fn import_path(
        &self,
        segments: &[(String, NodeId)],
        scope: ScopeId,
    ) -> Option<(Vec<SymbolId>, ScopeId)> {
        let mut result = Vec::new();
        // Absolute namespaces remain the default. An explicitly imported local
        // namespace can also anchor a later import in this same module.
        let name = &segments.first()?.0;
        let start =
            if self
                .symbols
                .lookup_local_binding(scope, name)
                .is_some_and(|(symbol, origin)| {
                    self.symbols
                        .symbol(symbol)
                        .is_some_and(|s| origin != s.declaration)
                })
            {
                scope
            } else {
                self.symbols.root_scope()
            };
        let mut symbol = self.symbols.lookup_local(start, name)?;
        result.push(symbol);
        for (name, _) in &segments[1..] {
            symbol = self
                .symbols
                .lookup_local(self.symbols.symbol(symbol)?.member_scope?, name)?;
            result.push(symbol);
        }
        Some((result, start))
    }

    fn imports(&mut self, mut pending: Vec<ImportRequest>) {
        while !pending.is_empty() {
            let before = pending.len();
            let mut next = Vec::new();
            for request in pending {
                self.current_module = request.module;
                let Some((symbols, mut namespace)) =
                    self.import_path(&request.segments, request.scope)
                else {
                    next.push(request);
                    continue;
                };
                let target = *symbols.last().unwrap();
                let mut accessible = true;
                for ((name, node), &symbol) in request.segments.iter().zip(&symbols) {
                    let (_, origin) = self.symbols.lookup_local_binding(namespace, name).unwrap();
                    if !self.check_access(symbol, origin, *node, self.node_spans[node]) {
                        accessible = false;
                        break;
                    }
                    namespace = self
                        .symbols
                        .symbol(symbol)
                        .unwrap()
                        .member_scope
                        .unwrap_or(namespace);
                }
                if !accessible {
                    continue;
                }
                let name = &request.segments.last().unwrap().0;
                match self
                    .symbols
                    .alias(request.scope, name, target, request.node)
                {
                    Ok(()) => {
                        for ((_, node), symbol) in request.segments.iter().zip(symbols) {
                            self.resolutions.bind(*node, symbol);
                        }
                        self.resolutions.bind(request.node, target);
                        self.resolutions.record_import(request.import, target);
                    }
                    Err(SymbolTableError::DuplicateDeclaration { existing, .. }) => {
                        let previous = self
                            .symbols
                            .lookup_binding(request.scope, name)
                            .map(|(_, origin)| origin)
                            .unwrap_or(self.symbols.symbol(existing).unwrap().declaration);
                        self.errors.push(ResolutionError {
                            node_id: request.node,
                            span: request.span,
                            kind: ResolutionErrorKind::DuplicateDeclaration {
                                name: name.clone(),
                                previous,
                            },
                        });
                    }
                    Err(_) => unreachable!("import scope was created by this pass"),
                }
            }
            if next.len() == before {
                for request in next {
                    self.errors.push(ResolutionError {
                        node_id: request.node,
                        span: request.span,
                        kind: ResolutionErrorKind::UnresolvedImport {
                            path: request
                                .segments
                                .iter()
                                .map(|(name, _)| name.as_str())
                                .collect::<Vec<_>>()
                                .join("::"),
                        },
                    });
                }
                break;
            }
            pending = next;
        }
    }
}

fn collect(
    import: &ast::Import,
    path: &ast::ImportPath,
    prefix: &[(String, NodeId)],
    scope: ScopeId,
    module: ModuleId,
    requests: &mut Vec<ImportRequest>,
) {
    let mut segments = prefix.to_vec();
    segments.extend(
        path.segments
            .iter()
            .map(|name| (name.text.clone(), id(name))),
    );
    if let Some(group) = &path.group {
        for child in &group.paths {
            collect(import, child, &segments, scope, module, requests);
        }
    } else {
        requests.push(ImportRequest {
            import: id(import),
            node: id(path),
            span: path.span,
            segments,
            scope,
            module,
        });
    }
}
