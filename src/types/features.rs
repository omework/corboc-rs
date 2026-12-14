use super::{FieldResolutionTable, Substitution, TypeId};
use crate::{
    ast::{NodeId, ScopeId},
    symbol::SymbolId,
};
use std::collections::HashMap;

/// A source application and one of its formal parameters. The application
/// retains all arguments: checking Pair<A, B> can depend on both A and B.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FeatureKey {
    pub node_id: NodeId,
    pub application: TypeId,
    pub parameter: SymbolId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureMemberWitness {
    pub requirement: SymbolId,
    pub implementation: SymbolId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureEvidence {
    pub required_block: ScopeId,
    /// Present when the argument is a parameter justified by its declared bound.
    pub provided_block: Option<ScopeId>,
    pub members: Vec<FeatureMemberWitness>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingFeature {
    UnprovenParameter(SymbolId),
    MissingReturnAnnotation(SymbolId),
    DependentSignature {
        requirement: SymbolId,
        implementation: SymbolId,
    },
    DependentSelection {
        node_id: NodeId,
        base: TypeId,
    },
    IntrinsicMembers(TypeId),
    ConstructorConstraint(SymbolId),
    RecursiveConstraint(SymbolId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeatureStatus {
    Satisfied { evidence: Vec<FeatureEvidence> },
    Deferred { reasons: Vec<PendingFeature> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureCheck {
    pub key: FeatureKey,
    pub actual: TypeId,
    pub substitution: Substitution,
    pub status: FeatureStatus,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FeatureTable {
    pub(crate) checks: HashMap<FeatureKey, FeatureCheck>,
    pub(crate) selections: FieldResolutionTable,
}
impl FeatureTable {
    pub fn get(&self, key: FeatureKey) -> Option<&FeatureCheck> {
        self.checks.get(&key)
    }
    pub fn checks(&self) -> impl ExactSizeIterator<Item = &FeatureCheck> {
        self.checks.values()
    }
    pub fn deferred(&self) -> impl Iterator<Item = &FeatureCheck> {
        self.checks
            .values()
            .filter(|check| matches!(check.status, FeatureStatus::Deferred { .. }))
    }
    /// Existing and newly instantiated partial signature contexts used in proofs.
    pub fn selections(&self) -> &FieldResolutionTable {
        &self.selections
    }
    pub fn is_empty(&self) -> bool {
        self.checks.is_empty()
    }
}
