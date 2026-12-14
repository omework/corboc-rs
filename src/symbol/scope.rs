use super::SymbolId;
use crate::ast::ScopeId;
use std::collections::HashMap;

/// A lexical scope. IDs are local to the symbol table owning this scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub id: ScopeId,
    pub parent: Option<ScopeId>,
    pub is_module: bool,
    pub(super) children: Vec<ScopeId>,
    pub(super) declarations: HashMap<String, SymbolId>,
    pub(super) symbols: Vec<SymbolId>,
    pub(super) origins: HashMap<String, crate::ast::NodeId>,
}

impl Scope {
    pub(super) fn new(id: ScopeId, parent: Option<ScopeId>) -> Self {
        Self {
            id,
            parent,
            is_module: parent.is_none(),
            children: Vec::new(),
            declarations: HashMap::new(),
            symbols: Vec::new(),
            origins: HashMap::new(),
        }
    }

    pub fn children(&self) -> &[ScopeId] {
        &self.children
    }

    /// Bindings in insertion order, including imported targets but no inherited symbols.
    pub fn symbols(&self) -> &[SymbolId] {
        &self.symbols
    }
}
