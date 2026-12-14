//! Declaration storage and lexical lookup. Populating the table and deciding
//! language visibility rules belong to the symbol resolution stage.

mod scope;
pub use scope::Scope;
mod resolution;
pub use resolution::ResolutionTable;

use crate::ast::{NodeId, ScopeId};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SymbolId(usize);

impl SymbolId {
    pub const fn new(index: usize) -> Self {
        Self(index)
    }
    pub const fn index(self) -> usize {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    Function,
    Method,
    Constant,
    Struct,
    Enum,
    Variant,
    Field,
    Parameter,
    Variable,
    TypeParameter,
    Import,
}

/// A symbol links to the existing AST declaration instead of copying it.
/// All IDs belong to the same compilation as the owning table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    pub id: SymbolId,
    pub name: String,
    pub kind: SymbolKind,
    pub scope_id: ScopeId,
    pub declaration: NodeId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SymbolTableError {
    InvalidScope(ScopeId),
    DuplicateDeclaration {
        scope: ScopeId,
        name: String,
        existing: SymbolId,
    },
}

impl fmt::Display for SymbolTableError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidScope(id) => write!(out, "unknown scope {}", id.index()),
            Self::DuplicateDeclaration { scope, name, .. } => {
                write!(
                    out,
                    "{name:?} is already declared in scope {}",
                    scope.index()
                )
            }
        }
    }
}
impl std::error::Error for SymbolTableError {}

/// Append-only scope and symbol storage. IDs remain stable as entries are added.
/// Insertion never replaces an existing declaration in the same scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolTable {
    scopes: Vec<Scope>,
    symbols: Vec<Symbol>,
}

impl Default for SymbolTable {
    fn default() -> Self {
        Self::new()
    }
}

impl SymbolTable {
    pub fn new() -> Self {
        Self {
            scopes: vec![Scope::new(ScopeId::new(0), None)],
            symbols: Vec::new(),
        }
    }

    pub fn root_scope(&self) -> ScopeId {
        ScopeId::new(0)
    }
    pub fn scopes(&self) -> &[Scope] {
        &self.scopes
    }
    pub fn symbols(&self) -> &[Symbol] {
        &self.symbols
    }
    pub fn scope(&self, id: ScopeId) -> Option<&Scope> {
        self.scopes.get(id.index())
    }
    pub fn symbol(&self, id: SymbolId) -> Option<&Symbol> {
        self.symbols.get(id.index())
    }

    pub fn create_scope(&mut self, parent: ScopeId) -> Result<ScopeId, SymbolTableError> {
        if self.scope(parent).is_none() {
            return Err(SymbolTableError::InvalidScope(parent));
        }
        let id = ScopeId::new(self.scopes.len());
        self.scopes.push(Scope::new(id, Some(parent)));
        self.scopes[parent.index()].children.push(id);
        Ok(id)
    }

    /// Registers one declaration. The resolver controls which declarations are
    /// inserted and when, including any declaration-order visibility rules.
    pub fn declare(
        &mut self,
        scope: ScopeId,
        name: impl Into<String>,
        kind: SymbolKind,
        declaration: NodeId,
    ) -> Result<SymbolId, SymbolTableError> {
        let name = name.into();
        let target = self
            .scope(scope)
            .ok_or(SymbolTableError::InvalidScope(scope))?;
        if let Some(&existing) = target.declarations.get(&name) {
            return Err(SymbolTableError::DuplicateDeclaration {
                scope,
                name,
                existing,
            });
        }
        let id = SymbolId::new(self.symbols.len());
        self.symbols.push(Symbol {
            id,
            name: name.clone(),
            kind,
            scope_id: scope,
            declaration,
        });
        let target = &mut self.scopes[scope.index()];
        target.declarations.insert(name, id);
        target.symbols.push(id);
        Ok(id)
    }

    /// Searches only the requested scope, for duplicate checks or member lookup.
    pub fn lookup_local(&self, scope: ScopeId, name: &str) -> Option<SymbolId> {
        self.scope(scope)?.declarations.get(name).copied()
    }

    /// Searches the containing scope, then its parents. Sibling and child scopes
    /// are never searched implicitly.
    pub fn lookup(&self, scope: ScopeId, name: &str) -> Option<SymbolId> {
        let mut current = Some(scope);
        while let Some(id) = current {
            let scope = self.scope(id)?;
            if let Some(&symbol) = scope.declarations.get(name) {
                return Some(symbol);
            }
            current = scope.parent;
        }
        None
    }
}

#[cfg(test)]
mod tests;
