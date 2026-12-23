//! Owned compilation data. This module never invokes the parser or AST builder.

use crate::ast::{self, Component, NodeId, ScopeId};
use crate::symbol::{ResolutionTable, SymbolId, SymbolKind, SymbolTable, SymbolTableError};
use crate::types::{TypeInfo, TypeTableError};
use std::collections::{HashMap, HashSet};
use std::fmt;
mod modules;
pub use modules::{Module, ModuleId};
mod target;
pub use target::{Architecture, OperatingSystem, Target};
mod types;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProgramError {
    InvalidModulePath(String),
    DuplicateModule(String),
    MissingParentModule(String),
    InvalidNode(NodeId),
    InvalidSymbol(SymbolId),
    TypeSymbolKindMismatch {
        symbol: SymbolId,
        expected: SymbolKind,
        actual: SymbolKind,
    },
    DeclarationScopeMismatch {
        declaration: NodeId,
        existing: ScopeId,
        requested: ScopeId,
    },
    Symbols(SymbolTableError),
    Types(TypeTableError),
}

impl From<SymbolTableError> for ProgramError {
    fn from(error: SymbolTableError) -> Self {
        Self::Symbols(error)
    }
}
impl From<TypeTableError> for ProgramError {
    fn from(error: TypeTableError) -> Self {
        Self::Types(error)
    }
}
impl fmt::Display for ProgramError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidModulePath(path) => write!(out, "invalid module path {path:?}"),
            Self::DuplicateModule(path) => write!(out, "duplicate module {path:?}"),
            Self::MissingParentModule(path) => write!(out, "missing parent module {path:?}"),
            Self::InvalidNode(id) => write!(out, "unknown AST node {}", id.index()),
            Self::InvalidSymbol(id) => write!(out, "unknown declaration symbol {}", id.index()),
            Self::TypeSymbolKindMismatch {
                symbol,
                expected,
                actual,
            } => write!(
                out,
                "symbol {} has kind {actual:?}, expected {expected:?}",
                symbol.index()
            ),
            Self::DeclarationScopeMismatch {
                declaration,
                existing,
                requested,
            } => write!(
                out,
                "declaration {} is registered in scope {}, cannot assign scope {}",
                declaration.index(),
                existing.index(),
                requested.index(),
            ),
            Self::Symbols(error) => error.fmt(out),
            Self::Types(error) => error.fmt(out),
        }
    }
}
impl std::error::Error for ProgramError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Symbols(error) => Some(error),
            Self::Types(error) => Some(error),
            _ => None,
        }
    }
}

/// An AST and its compilation resources. The structure of the owned AST is kept
/// immutable so that node IDs and declaration links cannot become stale.
///
/// Construction indexes the existing AST and assigns its file scope. It does
/// not collect declarations or resolve identifier usages.
#[derive(Clone, Debug)]
pub struct Program {
    ast: ast::SourceFile,
    symbols: SymbolTable,
    nodes: Vec<IndexedNode>,
    node_scopes: HashMap<NodeId, ScopeId>,
    introduced_scopes: HashMap<NodeId, Vec<ScopeId>>,
    resolutions: ResolutionTable,
    modules: Vec<Module>,
    module_paths: HashMap<String, ModuleId>,
    pub(crate) entry_module: ModuleId,
    pub(crate) module_packages: HashMap<ModuleId, ModuleId>,
    pub(crate) package_dependencies: HashMap<ModuleId, HashSet<ModuleId>>,
    target: Option<Target>,
    inactive_nodes: HashSet<NodeId>,
    resolution_complete: bool,
    typing: TypeInfo,
    ownership: Option<std::sync::Arc<crate::ownership::OwnershipInfo>>,
    execution: Option<std::sync::Arc<crate::ownership::execution::ExecutionFlow>>,
    memory: Option<std::sync::Arc<crate::memory::MemoryInfo>>,
    constants: Option<std::sync::Arc<crate::constant_eval::ConstantInfo>>,
    backend: Option<std::sync::Arc<crate::backend::BackendInfo>>,
}

#[derive(Clone, Debug)]
struct IndexedNode {
    module: ModuleId,
    parent: Option<NodeId>,
    path: Box<[usize]>,
    subtree_end: usize,
    callable: Option<NodeId>,
    typing_boundary: Option<NodeId>,
    children: Vec<NodeId>,
    declared_symbols: Vec<SymbolId>,
}

impl Program {
    pub(crate) fn symbols_inspection(&self) -> impl fmt::Debug + '_ {
        struct View<'a>(&'a Program);
        impl fmt::Debug for View<'_> {
            fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
                let p = self.0;
                out.debug_struct("SymbolResolutionOutput")
                    .field("symbols", &p.symbols)
                    .field("resolutions", &p.resolutions)
                    .field("node_scopes", &p.node_scopes)
                    .field("introduced_scopes", &p.introduced_scopes)
                    .field("inactive_nodes", &p.inactive_nodes)
                    .field("complete", &p.resolution_complete)
                    .finish()
            }
        }
        View(self)
    }
    pub(crate) fn types_inspection(&self) -> &TypeInfo {
        &self.typing
    }
    /// Starts a fresh compilation. Any old node/scope assignments on the AST
    /// are replaced because their IDs belonged to a different compilation.
    pub fn new(mut ast: ast::SourceFile) -> Self {
        let symbols = SymbolTable::new();
        let mut nodes = Vec::new();
        index(&mut ast, None, 0, ModuleId::new(0), &mut nodes);
        ast.scope_id = Some(symbols.root_scope());
        let node_scopes = HashMap::from([(NodeId::new(0), symbols.root_scope())]);
        Self {
            ast,
            symbols,
            nodes,
            node_scopes,
            introduced_scopes: HashMap::new(),
            resolutions: ResolutionTable::default(),
            modules: Vec::new(),
            module_paths: HashMap::new(),
            entry_module: ModuleId::new(0),
            module_packages: HashMap::new(),
            package_dependencies: HashMap::new(),
            target: None,
            inactive_nodes: HashSet::new(),
            resolution_complete: false,
            typing: TypeInfo::new(),
            ownership: None,
            execution: None,
            memory: None,
            constants: None,
            backend: None,
        }
    }

    pub fn ast(&self) -> &ast::SourceFile {
        &self.ast
    }

    /// Saved ownership analysis only. Stale results are inaccessible after any
    /// upstream type/name/scope/module/target publication or invalidation.
    pub fn ownership(&self) -> Option<&crate::ownership::OwnershipInfo> {
        self.ownership.as_deref().filter(|info| {
            self.has_type_resolution()
                && std::sync::Arc::ptr_eq(&info.type_generation, self.typing.generation())
        })
    }

    pub fn has_ownership_validation(&self) -> bool {
        self.ownership().is_some_and(|info| info.is_complete())
    }

    pub(crate) fn install_ownership(
        &mut self,
        types: crate::types::TypeTable,
        mut info: crate::ownership::OwnershipInfo,
        flow: Option<crate::ownership::execution::ExecutionFlow>,
    ) {
        self.typing.install_type_extension(types);
        info.type_generation = self.typing.generation().clone();
        self.memory = None;
        self.execution = flow.map(|mut flow| {
            flow.type_generation = self.typing.generation().clone();
            std::sync::Arc::new(flow)
        });
        self.ownership = Some(std::sync::Arc::new(info));
    }
    pub(crate) fn execution_flow(&self) -> Option<&std::sync::Arc<crate::ownership::execution::ExecutionFlow>> {
        self.execution.as_ref().filter(|flow| {
            self.has_type_resolution() && std::sync::Arc::ptr_eq(&flow.type_generation, self.typing.generation())
        })
    }
    /// Compiler-computed layout constants from the current successful memory pass.
    pub fn layout_constants(&self) -> Option<&crate::memory::LayoutConstantTable> {
        self.memory().map(|m| &m.constants)
    }
    /// Saved physical storage plan; upstream invalidation hides stale evidence.
    /// Reading this resource never invokes an earlier compilation stage.
    pub fn memory(&self) -> Option<&crate::memory::MemoryInfo> {
        self.memory.as_deref().filter(|memory| {
            self.execution_flow().is_some_and(|flow| std::sync::Arc::ptr_eq(&memory.flow,flow))
        })
    }
    /// Compiler-owned bounded addresses for the current immutable memory plan.
    pub fn addresses(&self) -> Option<&crate::memory::AddressResource> {
        self.memory().map(|m| &m.addresses)
    }
    
    pub fn has_memory_plan(&self) -> bool {
        self.memory().is_some()
    }
    
    pub(crate) fn ownership_resource(
        &self,
    ) -> Option<std::sync::Arc<crate::ownership::OwnershipInfo>> {
        self.ownership()?;
        self.ownership.clone()
    }
    
    pub(crate) fn install_memory(&mut self, memory: crate::memory::MemoryInfo) {
        self.constants = None;
        self.memory = Some(std::sync::Arc::new(memory));
    }
    /// Saved checked constant values; a new memory/type/name/target generation hides stale data.
    pub fn constants(&self) -> Option<&crate::constant_eval::ConstantInfo> {
        self.constants.as_deref().filter(|info| {
            self.memory()
                .is_some_and(|memory| std::ptr::eq(memory, info.memory.as_ref()))
        })
    }
    
    pub fn has_constant_evaluation(&self) -> bool {
        self.constants().is_some()
    }
    
    pub(crate) fn memory_resource(&self) -> Option<std::sync::Arc<crate::memory::MemoryInfo>> {
        self.memory()?;
        self.memory.clone()
    }
    
    pub(crate) fn install_constants(&mut self, constants: crate::constant_eval::ConstantInfo) {
        self.backend = None;
        self.constants = Some(std::sync::Arc::new(constants));
    }
    /// Saved executable IR. Reading it never invokes a compilation stage.
    pub fn backend(&self) -> Option<&crate::backend::BackendInfo> {
        self.backend.as_deref().filter(|info| {
            self.constants()
                .is_some_and(|constants| std::ptr::eq(constants, info.constants.as_ref()))
        })
    }
    
    pub(crate) fn constant_resource(
        &self,
    ) -> Option<std::sync::Arc<crate::constant_eval::ConstantInfo>> {
        self.constants()?;
        self.constants.clone()
    }
    
    pub(crate) fn install_backend(&mut self, info: crate::backend::BackendInfo) {
        self.backend = Some(std::sync::Arc::new(info));
    }
    
    pub fn symbols(&self) -> &SymbolTable {
        &self.symbols
    }
    
    pub fn resolutions(&self) -> &ResolutionTable {
        &self.resolutions
    }
    
    pub fn symbol_of(&self, usage: NodeId) -> Option<SymbolId> {
        self.resolutions.get(usage)
    }
    
    pub fn resolved_declaration(&self, usage: NodeId) -> Option<&dyn Component> {
        self.declaration(self.symbol_of(usage)?)
    }
    
    pub fn node_scopes(&self) -> &HashMap<NodeId, ScopeId> {
        &self.node_scopes
    }
    
    pub fn root_node(&self) -> NodeId {
        NodeId::new(0)
    }
    
    pub fn root_scope(&self) -> ScopeId {
        self.symbols.root_scope()
    }
    
    pub fn node_ids(&self) -> impl ExactSizeIterator<Item = NodeId> {
        (0..self.nodes.len()).map(NodeId::new)
    }

    /// The child path is indexed once. The nested AST retains sole ownership.
    /// Following that path still takes one child access per nesting level.
    pub fn node(&self, id: NodeId) -> Option<&dyn Component> {
        let path = self.path(id)?;
        let mut node: &dyn Component = self.module_ast(self.module_of(id)?)?;
        for &child in path {
            node = node.child(child)?;
        }
        Some(node)
    }

    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.nodes.get(id.index())?.parent
    }
    
    pub fn children(&self, id: NodeId) -> Option<&[NodeId]> {
        Some(&self.nodes.get(id.index())?.children)
    }
    
    pub fn scope_of(&self, node: NodeId) -> Option<ScopeId> {
        self.node_scopes.get(&node).copied()
    }

    /// Existing scopes opened by this AST component, recorded by resolution.
    /// Different from scope_of(node), which is the containing scope.
    pub fn introduced_scopes(&self, node: NodeId) -> &[ScopeId] {
        self.introduced_scopes
            .get(&node)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub(crate) fn install_introduced_scopes(&mut self, scopes: HashMap<NodeId, Vec<ScopeId>>) {
        self.introduced_scopes = scopes;
    }
    /// Symbols introduced by this declaration, distinct from resolved usages.
    pub fn declared_symbols(&self, node: NodeId) -> Option<&[SymbolId]> {
        Some(&self.nodes.get(node.index())?.declared_symbols)
    }
    
    pub fn create_scope(&mut self, parent: ScopeId) -> Result<ScopeId, ProgramError> {
        let scope = self.symbols.create_scope(parent)?;
        self.resolution_complete = false;
        self.clear_types();
        Ok(scope)
    }

    /// Records a scope assignment both on the AST component and in the map.
    /// Descendants are assigned individually by the resolver when visited.
    pub fn assign_scope(&mut self, node: NodeId, scope: ScopeId) -> Result<(), ProgramError> {
        let path = self
            .path(node)
            .ok_or(ProgramError::InvalidNode(node))?
            .to_vec();
        self.check_declaration_scope(node, scope)?;
        let module = self
            .module_of(node)
            .ok_or(ProgramError::InvalidNode(node))?;
        let component = node_at_mut(self.module_ast_mut(module).unwrap(), &path)
            .ok_or(ProgramError::InvalidNode(node))?;
        component.set_scope_id(Some(scope));
        self.node_scopes.insert(node, scope);
        self.resolution_complete = false;
        self.clear_types();
        Ok(())
    }

    /// Registers an existing AST declaration and assigns its containing scope.
    /// Validation failures leave the program unchanged.
    pub fn declare(
        &mut self,
        scope: ScopeId,
        name: impl Into<String>,
        kind: SymbolKind,
        declaration: NodeId,
    ) -> Result<SymbolId, ProgramError> {
        if self.nodes.get(declaration.index()).is_none() {
            return Err(ProgramError::InvalidNode(declaration));
        }
        self.check_declaration_scope(declaration, scope)?;
        let symbol = self.symbols.declare(scope, name, kind, declaration)?;
        self.assign_scope(declaration, scope)?;
        self.nodes[declaration.index()]
            .declared_symbols
            .push(symbol);
        Ok(symbol)
    }

    /// Jumps from a symbol to its actual AST declaration, without copying it.
    pub fn declaration(&self, symbol: SymbolId) -> Option<&dyn Component> {
        self.node(self.symbols.symbol(symbol)?.declaration)
    }

    /// Installs a complete analysis of this existing AST, retaining its nodes,
    /// IDs, values and CST origins. Failed resolver passes never call this.
    pub(crate) fn install_resolution(
        &mut self,
        symbols: SymbolTable,
        scopes: HashMap<NodeId, ScopeId>,
        resolutions: ResolutionTable,
        inactive: HashSet<NodeId>,
    ) {
        fn assign(node: &mut dyn Component, scopes: &HashMap<NodeId, ScopeId>) {
            node.set_scope_id(node.node_id().and_then(|id| scopes.get(&id).copied()));
            for child in node.children_mut() {
                assign(child, scopes);
            }
        }
        debug_assert_eq!(scopes.len(), self.nodes.len());
        assign(&mut self.ast, &scopes);
        for module in &mut self.modules {
            assign(&mut module.ast, &scopes);
        }
        for node in &mut self.nodes {
            node.declared_symbols.clear();
        }
        for symbol in symbols.symbols() {
            self.nodes[symbol.declaration.index()]
                .declared_symbols
                .push(symbol.id);
        }
        // Index concrete typing boundaries after generic declarations are
        // installed. Inference excludes nested callable and generic struct bodies.
        for index in 0..self.nodes.len() {
            let node = &self.nodes[index];
            let id = NodeId::new(index);
            let boundary = node.callable == Some(id)
                || (node
                    .declared_symbols
                    .iter()
                    .any(|&s| !symbols.symbol(s).unwrap().generic_parameters.is_empty())
                    && self
                        .node(id)
                        .is_some_and(|n| n.as_any().is::<ast::StructDefinition>()));
            self.nodes[index].typing_boundary = if boundary {
                Some(id)
            } else {
                node.parent
                    .and_then(|parent| self.nodes[parent.index()].typing_boundary)
            };
        }
        self.symbols = symbols;
        self.introduced_scopes.clear();
        self.node_scopes = scopes;
        self.resolutions = resolutions;
        self.inactive_nodes = inactive;
        self.resolution_complete = true;
        self.clear_types();
    }

    fn check_declaration_scope(&self, node: NodeId, scope: ScopeId) -> Result<(), ProgramError> {
        let entry = self
            .nodes
            .get(node.index())
            .ok_or(ProgramError::InvalidNode(node))?;
        if self.symbols.scope(scope).is_none() {
            return Err(SymbolTableError::InvalidScope(scope).into());
        }
        for &id in &entry.declared_symbols {
            if let Some(symbol) = self.symbols.symbol(id) {
                if symbol.scope_id != scope {
                    return Err(ProgramError::DeclarationScopeMismatch {
                        declaration: node,
                        existing: symbol.scope_id,
                        requested: scope,
                    });
                }
            }
        }
        Ok(())
    }

    fn path(&self, node: NodeId) -> Option<&[usize]> {
        Some(&self.nodes.get(node.index())?.path)
    }

    pub(crate) fn nodes_under(&self, root: Option<NodeId>) -> impl Iterator<Item = NodeId> {
        let range = match root {
            None => 0..self.nodes.len(),
            Some(id) => {
                id.index()
                    ..self
                        .nodes
                        .get(id.index())
                        .map_or(0, |node| node.subtree_end)
            }
        };
        range.map(NodeId::new)
    }

    /// Preorder assigns each subtree one contiguous, module-local interval.
    pub(crate) fn within(&self, node: NodeId, root: NodeId) -> bool {
        self.nodes
            .get(root.index())
            .is_some_and(|entry| root.index() <= node.index() && node.index() < entry.subtree_end)
    }

    pub(crate) fn within_typing_body(&self, node: NodeId, root: NodeId) -> bool {
        self.within(node, root)
            && self.nodes[node.index()].typing_boundary == self.nodes[root.index()].typing_boundary
    }

    pub(crate) fn callable_of(&self, node: NodeId) -> Option<NodeId> {
        self.nodes.get(node.index())?.callable
    }
}

fn index(
    node: &mut dyn Component,
    parent: Option<NodeId>,
    child_index: usize,
    module: ModuleId,
    nodes: &mut Vec<IndexedNode>,
) -> NodeId {
    let id = NodeId::new(nodes.len());
    node.set_node_id(Some(id));
    node.set_scope_id(None);
    let mut path = Vec::new();
    if let Some(parent) = parent {
        path.extend_from_slice(&nodes[parent.index()].path);
        path.push(child_index);
    }
    let any = node.as_any();
    let callable = if any.is::<ast::FunctionDefinition>()
        || any.is::<ast::MethodDefinition>()
        || any.is::<ast::ConstructorDefinition>()
    {
        Some(id)
    } else {
        parent.and_then(|id| nodes[id.index()].callable)
    };
    nodes.push(IndexedNode {
        module,
        parent,
        path: path.into_boxed_slice(),
        subtree_end: 0,
        callable,
        typing_boundary: callable,
        children: Vec::new(),
        declared_symbols: Vec::new(),
    });
    let children = node
        .children_mut()
        .into_iter()
        .enumerate()
        .map(|(position, child)| index(child, Some(id), position, module, nodes))
        .collect();
    nodes[id.index()].children = children;
    nodes[id.index()].subtree_end = nodes.len();
    id
}

fn node_at_mut<'a>(node: &'a mut dyn Component, path: &[usize]) -> Option<&'a mut dyn Component> {
    match path.split_first() {
        None => Some(node),
        Some((&position, rest)) => node_at_mut(node.child_mut(position)?, rest),
    }
}

#[cfg(test)]
mod tests;
