//! Saved marker facts and contract obligations; getters perform no analysis.
use super::TypeId;
use crate::{ast::NodeId, body_typer::BodyKey, symbol::SymbolId};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendStatus {
    Send,
    NotSend { declaration: NodeId },
    Dependent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendCheck {
    pub node_id: NodeId,
    pub context: Option<BodyKey>,
    pub ty: TypeId,
    pub status: SendStatus,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SendTable {
    pub(crate) complete: bool,
    pub(crate) types: BTreeMap<TypeId, SendStatus>,
    pub(crate) checks: Vec<SendCheck>,
    pub(crate) captures: BTreeMap<TypeId, Vec<(SymbolId, TypeId)>>,
}
impl SendTable {
    pub fn is_complete(&self) -> bool {
        self.complete
    }
    pub fn status(&self, ty: TypeId) -> Option<&SendStatus> {
        self.types.get(&ty)
    }
    pub fn checks(&self) -> impl ExactSizeIterator<Item = &SendCheck> {
        self.checks.iter()
    }
    pub fn captures(&self, ty: TypeId) -> Option<&[(SymbolId, TypeId)]> {
        self.captures.get(&ty).map(Vec::as_slice)
    }
}
