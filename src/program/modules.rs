use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ModuleId(usize);
impl ModuleId {
    pub const fn new(index: usize) -> Self {
        Self(index)
    }
    pub const fn index(self) -> usize {
        self.0
    }
}

#[derive(Clone, Debug)]
pub struct Module {
    pub id: ModuleId,
    pub parent: ModuleId,
    pub path: Vec<String>,
    pub root: NodeId,
    pub(super) ast: ast::SourceFile,
}
impl Module {
    pub fn ast(&self) -> &ast::SourceFile {
        &self.ast
    }
}

impl Program {
    pub fn modules(&self) -> &[Module] {
        &self.modules
    }
    pub fn module_id(&self, path: &str) -> Option<ModuleId> {
        if path.is_empty() {
            Some(ModuleId::new(0))
        } else {
            self.modules
                .iter()
                .find(|module| module.path.join("::") == path)
                .map(|module| module.id)
        }
    }
    pub fn module_ast(&self, module: ModuleId) -> Option<&ast::SourceFile> {
        if module.index() == 0 {
            Some(&self.ast)
        } else {
            self.modules
                .get(module.index() - 1)
                .map(|module| &module.ast)
        }
    }
    pub fn module_of(&self, node: NodeId) -> Option<ModuleId> {
        self.nodes.get(node.index()).map(|node| node.module)
    }
    pub fn module_root(&self, module: ModuleId) -> Option<NodeId> {
        if module.index() == 0 {
            Some(self.root_node())
        } else {
            self.modules
                .get(module.index() - 1)
                .map(|module| module.root)
        }
    }
    /// Parents must be supplied first. Module ASTs are already built by the
    /// caller; registration never loads files or runs earlier compiler stages.
    /// Existing node IDs remain stable; previous analysis resources are cleared.
    pub fn add_module(
        &mut self,
        path: &str,
        mut ast: ast::SourceFile,
    ) -> Result<ModuleId, ProgramError> {
        let names: Vec<_> = path.split("::").map(str::to_owned).collect();
        if names.iter().any(String::is_empty) {
            return Err(ProgramError::InvalidModulePath(path.into()));
        }
        if self.module_id(path).is_some() {
            return Err(ProgramError::DuplicateModule(path.into()));
        }
        let parent_name = names[..names.len() - 1].join("::");
        let parent = self
            .module_id(&parent_name)
            .ok_or_else(|| ProgramError::MissingParentModule(parent_name))?;
        let module = ModuleId::new(self.modules.len() + 1);
        let root = index(&mut ast, None, 0, module, &mut self.nodes);
        self.modules.push(Module {
            id: module,
            parent,
            path: names,
            root,
            ast,
        });
        self.invalidate_resolution();
        Ok(module)
    }

    pub(super) fn module_ast_mut(&mut self, module: ModuleId) -> Option<&mut ast::SourceFile> {
        if module.index() == 0 {
            Some(&mut self.ast)
        } else {
            self.modules
                .get_mut(module.index() - 1)
                .map(|module| &mut module.ast)
        }
    }

    pub(super) fn invalidate_resolution(&mut self) {
        fn clear(node: &mut dyn Component) {
            node.set_scope_id(None);
            for child in node.children_mut() {
                clear(child);
            }
        }
        clear(&mut self.ast);
        for module in &mut self.modules {
            clear(&mut module.ast);
        }
        for node in &mut self.nodes {
            node.declared_symbols.clear();
        }
        self.symbols = SymbolTable::new();
        self.node_scopes.clear();
        self.ast.scope_id = Some(self.symbols.root_scope());
        self.node_scopes
            .insert(self.root_node(), self.symbols.root_scope());
        self.resolutions = ResolutionTable::default();
        self.inactive_nodes.clear();
        self.resolution_complete = false;
        self.clear_types();
    }
}
