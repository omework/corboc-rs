use super::SymbolId;
use crate::ast::NodeId;
use std::collections::HashMap;

/// Bindings established for lexical name occurrences. Member names and named
/// types are resolved by later analyses and have no entry here yet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolutionTable {
    bindings: HashMap<NodeId, SymbolId>,
}

impl ResolutionTable {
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

    pub(crate) fn bind(&mut self, usage: NodeId, symbol: SymbolId) {
        self.bindings.insert(usage, symbol);
    }
}
