use super::SymbolId;
use crate::ast::ScopeId;
use std::collections::HashMap;

/// A lexical scope. IDs are local to the symbol table owning this scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub id: ScopeId,
    pub parent: Option<ScopeId>,
    pub(super) children: Vec<ScopeId>,
    pub(super) declarations: HashMap<String, SymbolId>,
    pub(super) symbols: Vec<SymbolId>,
}

impl Scope {
    pub(super) fn new(id: ScopeId, parent: Option<ScopeId>) -> Self {
        Self {
            id,
            parent,
            children: Vec::new(),
            declarations: HashMap::new(),
            symbols: Vec::new(),
        }
    }

    pub fn children(&self) -> &[ScopeId] {
        &self.children
    }

    /// Symbols in declaration insertion order, without inherited symbols.
    pub fn symbols(&self) -> &[SymbolId] {
        &self.symbols
    }
}
