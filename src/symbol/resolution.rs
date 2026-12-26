use super::SymbolId;
use crate::ast::NodeId;
use std::collections::{BTreeMap, HashMap};

/// A value path rooted in a declared type parameter. Its namespace is supplied
/// by a concrete type instantiation; the source path and tail nodes already exist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DependentPath {
    pub node_id: NodeId,
    pub owner: SymbolId,
    pub segments: Vec<NodeId>,
}
/// A compiler-provided type property, not a user declaration or runtime member.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutReference {
    pub target: NodeId,
    pub property: crate::ast::LayoutProperty,
    pub builtin: Option<crate::ast::BuiltinTypeKind>,
}
/// Bindings established for lexical/qualified value names, named type syntax
/// and Self types. Receiver-dependent dot-member access follows in later analyses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolutionTable {
    /// Source occurrences of the compiler address constructor, never a nominal symbol.
    pub(crate) address_types: std::collections::HashSet<NodeId>,
    dependent: HashMap<NodeId, DependentPath>,
    layouts: BTreeMap<NodeId, LayoutReference>,
    bindings: HashMap<NodeId, SymbolId>,
    imports: HashMap<NodeId, Vec<SymbolId>>,
}

impl ResolutionTable {
    pub fn layout_reference(&self, node: NodeId) -> Option<&LayoutReference> {
        self.layouts.get(&node)
    }
    pub fn layout_references(&self) -> impl Iterator<Item = (NodeId, &LayoutReference)> {
        self.layouts.iter().map(|(&n, r)| (n, r))
    }
    pub(crate) fn bind_layout(&mut self, node: NodeId, reference: LayoutReference) {
        self.layouts.insert(node, reference);
    }

    pub fn dependent_path(&self, node: NodeId) -> Option<&DependentPath> {
        self.dependent.get(&node)
    }
    pub fn dependent_paths(&self) -> impl ExactSizeIterator<Item = &DependentPath> {
        self.dependent.values()
    }
    pub(crate) fn defer_path(&mut self, path: DependentPath) {
        self.dependent.insert(path.node_id, path);
    }

    pub fn get(&self, usage: NodeId) -> Option<SymbolId> {
        self.bindings.get(&usage).copied()
    }

    pub fn len(&self) -> usize {
        self.bindings.len()
    }
    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty()
    }
    pub fn iter(&self) -> impl Iterator<Item = (NodeId, SymbolId)> + '_ {
        self.bindings
            .iter()
            .map(|(&usage, &symbol)| (usage, symbol))
    }
    pub fn import_targets(&self, import: NodeId) -> &[SymbolId] {
        self.imports
            .get(&import)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
    pub(crate) fn record_import(&mut self, import: NodeId, target: SymbolId) {
        let targets = self.imports.entry(import).or_default();
        if !targets.contains(&target) {
            targets.push(target);
        }
    }

    pub(crate) fn bind(&mut self, usage: NodeId, symbol: SymbolId) {
        self.bindings.insert(usage, symbol);
    }
}
