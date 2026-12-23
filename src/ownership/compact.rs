//! Current facts are reduced values, never a sequence of past states. Immutable
//! subresources are shared; a primitive edits only a private copy of its branch.
use super::*;
use crate::ast::NodeId;
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::{Deref, DerefMut},
    sync::Arc,
};

/// Compiler metadata sharing, unrelated to source-language ownership or storage.
#[derive(PartialEq, Eq)]
pub struct Shared<T>(Arc<T>);
impl<T: std::fmt::Debug> std::fmt::Debug for Shared<T> {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(out)
    }
}
impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<T> From<T> for Shared<T> {
    fn from(value: T) -> Self {
        Self(Arc::new(value))
    }
}
impl<T: Default> Default for Shared<T> {
    fn default() -> Self {
        T::default().into()
    }
}
impl<T> Deref for Shared<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}
impl<T: Clone> DerefMut for Shared<T> {
    fn deref_mut(&mut self) -> &mut T {
        Arc::make_mut(&mut self.0)
    }
}
impl<'a, K: Ord, V> IntoIterator for &'a Shared<BTreeMap<K, V>> {
    type Item = (&'a K, &'a V);
    type IntoIter = std::collections::btree_map::Iter<'a, K, V>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
impl<'a, K: Ord> IntoIterator for &'a Shared<BTreeSet<K>> {
    type Item = &'a K;
    type IntoIter = std::collections::btree_set::Iter<'a, K>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
impl<'a, T> IntoIterator for &'a Shared<Vec<T>> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
impl<'a, K, V> IntoIterator for &'a Shared<std::collections::HashMap<K, V>> {
    type Item = (&'a K, &'a V);
    type IntoIter = std::collections::hash_map::Iter<'a, K, V>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}
impl<T, A> FromIterator<A> for Shared<T>
where
    T: FromIterator<A>,
{
    fn from_iter<I: IntoIterator<Item = A>>(iter: I) -> Self {
        T::from_iter(iter).into()
    }
}
impl<T> Shared<T> {
    pub fn shares_with(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Only facts true at this point. Types/origins live once in OwnershipIdentities
/// and Program. Initialization and access remain independent dimensions.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(test)]
pub struct CurrentOwnership {
    pub constants: Shared<BTreeMap<SlotId, (ConstantValue, usize)>>,
    pub path: PathState,
    pub bindings: Shared<BTreeMap<SlotId, LabelId>>,
    pub selections: Shared<BTreeMap<NodeId, SelectionId>>,
    pub projections: Shared<BTreeMap<NodeId, Component>>,
    pub captured_regions: Shared<BTreeMap<NodeId, (Region, OwnershipPosition, AddressId)>>,
    pub inputs: Shared<Vec<AddressId>>,
    pub booleans: Shared<BTreeMap<AddressId, u8>>,
    pub boolean_snapshots: BooleanSnapshots,
    pub constant_fields: Shared<BTreeMap<AddressId, BTreeMap<usize, ConstantValue>>>,
    /// Currently opened descriptors only. Closing a call removes its entry.
    pub open_captures: Shared<BTreeMap<NodeId, Place>>,
}

/// Net access effects do not disappear when an acquisition is restituted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccessEffects {
    pub reads: Shared<BTreeSet<InputRegion>>,
    pub writes: Shared<BTreeSet<InputRegion>>,
}

/// A scope entry/return/suspension context, without cumulative actions or
/// traces. Ordinary instruction and convergence proofs save resources instead.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(test)]
pub struct OwnershipCheckpoint {
    pub facts: CurrentOwnership,
    pub effects: AccessEffects,
}
#[cfg(test)]
impl Deref for OwnershipCheckpoint {
    type Target = CurrentOwnership;
    fn deref(&self) -> &CurrentOwnership {
        &self.facts
    }
}

/// Source operation required by storage/backend consumers. A call records its
/// boundary, not a second copy of the complete nested effect witness.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProofOperation {
    Instruction(LocatedInstruction),
    Call {
        node: NodeId,
        instruction: FlowInstruction,
    },
    Unwind {
        block: BlockId,
        unwind: usize,
        carry: Option<SlotId>,
    },
    Exit {
        unwind: usize,
        value: Option<SlotId>,
    },
}
#[cfg(test)]
impl From<&TraceStep> for ProofOperation {
    fn from(step: &TraceStep) -> Self {
        match step {
            TraceStep::Instruction(i) => Self::Instruction(i.clone()),
            TraceStep::Call {
                node, instruction, ..
            } => Self::Call {
                node: *node,
                instruction: instruction.clone(),
            },
            TraceStep::Unwind {
                block,
                unwind,
                carry,
            } => Self::Unwind {
                block: *block,
                unwind: *unwind,
                carry: *carry,
            },
            TraceStep::Exit { unwind, value } => Self::Exit {
                unwind: *unwind,
                value: *value,
            },
        }
    }
}

/// Ordered semantic/requirement witnesses are separate from current facts.
/// Shared prefixes retain prerequisites and observable ordering, even if the
/// net ownership change is empty. Never infer absence of effects from that.
#[derive(Clone, Debug, Default)]
#[cfg(test)]
pub struct EffectWitness {
    pub trace: EffectTrace,
    pub actions: ProofLog<Action>,
}

#[cfg(test)]
impl PartialEq for EffectWitness {
    fn eq(&self, other: &Self) -> bool {
        self.trace == other.trace
            && (self.actions.shares_with(&other.actions) || self.actions == other.actions)
    }
}
#[cfg(test)]
impl Eq for EffectWitness {}
