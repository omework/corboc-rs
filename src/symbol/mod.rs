//! Declaration storage and lexical lookup. Populating the table and deciding
//! language visibility rules belong to the symbol resolution stage.

mod scope;
pub use scope::Scope;
mod resolution;
pub use resolution::{DependentPath, LayoutReference, ResolutionTable};

use crate::ast::{NodeId, ScopeId, Visibility};
use crate::program::ModuleId;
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
    Module,
    Function,
    Method,
    Constructor,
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
/// Compiler-generated cases link to their generation origin, not fabricated AST.
/// All IDs belong to the same compilation as the owning table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    pub id: SymbolId,
    pub name: String,
    pub kind: SymbolKind,
    pub scope_id: ScopeId,
    pub declaration: NodeId,
    pub visibility: Visibility,
    pub module: ModuleId,
    /// Member namespace owned by a module, struct or enum, distinct from its containing
    /// lexical scope. Member access still requires later type resolution.
    pub member_scope: Option<ScopeId>,
    /// Ordered generic declarations/signature arguments, preserving symbol links.
    pub generic_parameters: Vec<SymbolId>,
    /// Alternative feature requirement blocks; they are not merged namespaces.
    pub constraint_scopes: Vec<ScopeId>,
    /// Source of an explicit allowed-type list, resolved by the type pass.
    pub type_restriction: Option<NodeId>,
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

// Only inherited lookups need a walk. Both hits and misses expire when
// the spelling is declared or imported in any scope of this table.
type ByScope = std::collections::HashMap<ScopeId, Option<(SymbolId, NodeId)>>;
#[derive(Default)]
struct Inherited(std::sync::RwLock<std::collections::HashMap<String, ByScope>>);

impl Clone for Inherited {
    fn clone(&self) -> Self {
        Self::default()
    }
}
impl std::fmt::Debug for Inherited {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("Inherited")
    }
}

impl PartialEq for SymbolTable {
    fn eq(&self, other: &Self) -> bool {
        self.scopes == other.scopes && self.symbols == other.symbols
    }
}
impl Eq for SymbolTable {}

/// Append-only scope and symbol storage. IDs remain stable as entries are added.
/// Insertion never replaces an existing declaration in the same scope.
#[derive(Clone, Debug)]
pub struct SymbolTable {
    inherited: Inherited,
    declared: std::collections::HashMap<(NodeId, SymbolKind), SymbolId>,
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
            inherited: Inherited::default(),
            declared: Default::default(),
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
        self.declared.entry((declaration, kind)).or_insert(id);
        self.symbols.push(Symbol {
            id,
            name: name.clone(),
            kind,
            scope_id: scope,
            declaration,
            visibility: Visibility::Private,
            module: ModuleId::new(0),
            member_scope: None,
            generic_parameters: Vec::new(),
            constraint_scopes: Vec::new(),
            type_restriction: None,
        });
        let target = &mut self.scopes[scope.index()];
        self.inherited.0.get_mut().unwrap().remove(&name);
        target.declarations.insert(name, id);
        target
            .origins
            .insert(self.symbols[id.index()].name.clone(), declaration);
        target.symbols.push(id);
        Ok(id)
    }

    pub(crate) fn attach_member_scope(&mut self, symbol: SymbolId, scope: ScopeId) {
        debug_assert!(self.scope(scope).is_some());
        let symbol = &mut self.symbols[symbol.index()];
        debug_assert!(matches!(
            symbol.kind,
            SymbolKind::Struct | SymbolKind::Enum | SymbolKind::Module
        ));
        debug_assert!(symbol.member_scope.is_none());
        symbol.member_scope = Some(scope);
    }
    pub(crate) fn attach_generics(&mut self, symbol: SymbolId, parameters: Vec<SymbolId>) {
        self.symbols[symbol.index()].generic_parameters = parameters;
    }
    pub(crate) fn attach_access(
        &mut self,
        symbol: SymbolId,
        module: ModuleId,
        visibility: Visibility,
    ) {
        self.symbols[symbol.index()].module = module;
        self.symbols[symbol.index()].visibility = visibility;
    }
    pub(crate) fn attach_type_restriction(&mut self, symbol: SymbolId, node: NodeId) {
        self.symbols[symbol.index()].type_restriction = Some(node);
    }
    pub(crate) fn attach_constraints(&mut self, symbol: SymbolId, scopes: Vec<ScopeId>) {
        self.symbols[symbol.index()].constraint_scopes = scopes;
    }

    /// First declaration of this kind on a node, in symbol allocation order.
    pub(crate) fn declared_as(&self, node: NodeId, kind: SymbolKind) -> Option<SymbolId> {
        self.declared.get(&(node, kind)).copied()
    }

    /// Searches only the requested scope, for duplicate checks or member lookup.
    pub fn lookup_local(&self, scope: ScopeId, name: &str) -> Option<SymbolId> {
        self.scope(scope)?.declarations.get(name).copied()
    }

    /// Returns the declaration or import site without searching parent scopes.
    /// Searches only the requested scope, for duplicate checks or member lookup.
    pub fn lookup_local_binding(&self, scope: ScopeId, name: &str) -> Option<(SymbolId, NodeId)> {
        let scope = self.scope(scope)?;
        Some((*scope.declarations.get(name)?, *scope.origins.get(name)?))
    }

    /// Searches the containing scope, then its parents up to the module boundary.
    /// Sibling and child scopes are never searched implicitly.
    pub fn lookup(&self, scope: ScopeId, name: &str) -> Option<SymbolId> {
        self.lookup_binding(scope, name).map(|(symbol, _)| symbol)
    }

    pub fn lookup_binding(&self, scope: ScopeId, name: &str) -> Option<(SymbolId, NodeId)> {
        let local = self.scope(scope)?;
        if let Some(&symbol) = local.declarations.get(name) {
            return Some((symbol, local.origins[name]));
        }
        if local.is_module {
            return None;
        }
        if let Some(answer) = self
            .inherited
            .0
            .read()
            .unwrap()
            .get(name)
            .and_then(|entries| entries.get(&scope))
            .copied()
        {
            return answer;
        }
        let mut current = local;
        let answer = loop {
            let Some(parent) = current.parent else {
                break None;
            };
            current = self.scope(parent)?;
            if let Some(&symbol) = current.declarations.get(name) {
                break Some((symbol, current.origins[name]));
            }
            if current.is_module {
                break None;
            }
        };
        self.inherited
            .0
            .write()
            .unwrap()
            .entry(name.into())
            .or_default()
            .insert(scope, answer);
        answer
    }

    pub(crate) fn create_module_scope(&mut self, parent: ScopeId) -> ScopeId {
        let scope = self.create_scope(parent).expect("known parent module");
        self.scopes[scope.index()].is_module = true;
        scope
    }

    pub(crate) fn alias(
        &mut self,
        scope: ScopeId,
        name: &str,
        target: SymbolId,
        origin: NodeId,
    ) -> Result<(), SymbolTableError> {
        let existing = self
            .scope(scope)
            .ok_or(SymbolTableError::InvalidScope(scope))?
            .declarations
            .get(name)
            .copied();
        if let Some(existing) = existing {
            if existing == target {
                return Ok(());
            }
            return Err(SymbolTableError::DuplicateDeclaration {
                scope,
                name: name.into(),
                existing,
            });
        }
        let scope = &mut self.scopes[scope.index()];
        self.inherited.0.get_mut().unwrap().remove(name);
        scope.declarations.insert(name.into(), target);
        scope.origins.insert(name.into(), origin);
        scope.symbols.push(target);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
