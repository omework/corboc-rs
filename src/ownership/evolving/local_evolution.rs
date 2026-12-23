//! Committed local field deltas. There are no instruction snapshots and no
//! second history of derived availability, masking, read flags or predecessor
//! relationships. The conditional stack graph is the authoritative relation.
use super::position_queries::{IntrinsicRead, position_queries};
use super::*;
use crate::ownership::identities::IdentityLookup;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};

/// Hash by the exact resource identity. Timelines contain committed writes
/// only. Ordered traversal is needed for evidence and canonical key sets.
pub(super) struct Versions<K: Ord, V> {
    rows: HashMap<K, Vec<(usize, V)>>,
}
impl<K: Ord, V: std::fmt::Debug> std::fmt::Debug for Versions<K, V>
where
    K: std::fmt::Debug,
{
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ordered = self.rows.iter().collect::<BTreeMap<_, _>>();
        out.debug_struct("Versions")
            .field("rows", &ordered)
            .finish()
    }
}
impl<K: Ord, V> Default for Versions<K, V> {
    fn default() -> Self {
        Self {
            rows: HashMap::new(),
        }
    }
}
impl<K: Ord + std::hash::Hash, V: LocalField> Versions<K, V> {
    fn save(&mut self, key: K, point: StoragePointId, value: V) {
        let rows = self.rows.entry(key).or_default();
        assert!(rows.last().is_none_or(|(p, _)| *p <= point.ordinal()));
        if rows.last().is_some_and(|(_, old)| old.same_field(&value)) {
            return;
        }
        if rows.last().is_some_and(|(p, _)| *p == point.ordinal()) {
            rows.pop();
        }
        rows.push((point.ordinal(), value));
    }
    fn at(&self, key: &K, point: StoragePointId) -> Option<&V> {
        let rows = self.rows.get(key)?;
        if let Some((at, value)) = rows.last()
            && *at <= point.ordinal()
        {
            return Some(value);
        }
        let i = rows.partition_point(|(p, _)| *p <= point.ordinal());
        i.checked_sub(1).map(|i| &rows[i].1)
    }
    fn count(&self) -> usize {
        self.rows.values().map(Vec::len).sum()
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct LocalScope {
    saved: SavedScope,
    entry: GuardId,
    settled: GuardId,
}
#[derive(Debug)]
struct LocalSlot {
    raw: ConditionalFact<SlotValue>,
    constants: ConditionalFact<Option<SavedSlotValue>>,
    declaration: ActivationId,
}
#[derive(Debug)]
struct LocalBinding {
    raw: ConditionalFact<EncounteredBinding>,
    value: ConditionalFact<Option<SavedSlotValue>>,
}
#[derive(Debug)]
struct LocalProjection {
    value: ConditionalFact<Option<Component>>,
    declaration: ActivationId,
}
#[derive(Debug)]
struct LocalReceiver {
    value: EvaluatedReceiver,
    declaration: ActivationId,
}
#[derive(Default, Debug)]
pub(super) struct LocalEvolution {
    frames: Vec<ActivationId>,
    /// Immutable lexical ancestry per activation, not per-instruction state.
    ancestry: BTreeMap<ActivationId, Vec<ActivationId>>,
    domain: Option<usize>,
    origins: BTreeMap<OwnerId, ActivationId>,
    scopes: Versions<ActivationId, LocalScope>,
    positions: Versions<OwnershipPosition, Option<EvolvingPositionFacts>>,
    storage: Versions<OwnershipPosition, ConditionalFact<StructuralValue>>,
    fields: Versions<(OwnershipPosition, StructuralField), ConditionalFact<StructuralValue>>,
    stacks: Versions<StackRegion, Option<StackId>>,
    bindings: Versions<LabelId, Option<LocalBinding>>,
    slots: Versions<(ActivationId, SlotId), Option<LocalSlot>>,
    exports: Versions<(ActivationId, SlotId), GuardId>,
    projections: Versions<(ActivationId, crate::ast::NodeId), Option<LocalProjection>>,
    receivers: Versions<(ActivationId, crate::ast::NodeId), Option<LocalReceiver>>,
    booleans: Versions<AddressId, ConditionalFact<Option<GuardId>>>,
    tags: Versions<(AddressId, crate::symbol::SymbolId), GuardId>,
    fields_by_position: BTreeMap<OwnershipPosition, BTreeSet<StructuralField>>,
    /// Identity candidates for incremental link checks; guards and permissions
    /// still come from the actual current stack/field, not this index.
    regions_by_position: BTreeMap<OwnershipPosition, BTreeSet<StackRegion>>,
    known_slots: BTreeSet<(ActivationId, SlotId)>,
    known_operands: BTreeSet<(ActivationId, crate::ast::NodeId)>,
}
/// Compare committed persistent handles, never traverse conditional cases to
/// discover whether an untouched parent overlay should be recorded again.
pub(super) trait LocalField {
    fn same_field(&self, other: &Self) -> bool;
}
impl<T> LocalField for ConditionalFact<T> {
    fn same_field(&self, other: &Self) -> bool {
        self.same_node(other)
    }
}
impl LocalField for EvolvingPositionFacts {
    fn same_field(&self, other: &Self) -> bool {
        self.read == other.read
            && self.initializing == other.initializing
            && self.initialization.same_node(&other.initialization)
            && self.bounds.same_node(&other.bounds)
    }
}
impl LocalField for LocalBinding {
    fn same_field(&self, other: &Self) -> bool {
        self.raw.same_node(&other.raw)
    }
}
impl LocalField for LocalSlot {
    fn same_field(&self, other: &Self) -> bool {
        self.declaration == other.declaration && self.raw.same_node(&other.raw)
    }
}
impl LocalField for EvaluatedReceiver {
    fn same_field(&self, other: &Self) -> bool {
        self.when == other.when
            && self.regions.same_node(&other.regions)
            && self.positions.same_node(&other.positions)
            && self.storage.same_node(&other.storage)
    }
}
impl<T: LocalField> LocalField for Option<T> {
    fn same_field(&self, other: &Self) -> bool {
        match (self, other) {
            (Some(a), Some(b)) => a.same_field(b),
            (None, None) => true,
            _ => false,
        }
    }
}
impl LocalField for LocalProjection {
    fn same_field(&self, other: &Self) -> bool {
        self.declaration == other.declaration && self.value.same_node(&other.value)
    }
}
impl LocalField for LocalReceiver {
    fn same_field(&self, other: &Self) -> bool {
        self.declaration == other.declaration && self.value.same_field(&other.value)
    }
}
impl LocalField for LocalScope {
    fn same_field(&self, other: &Self) -> bool {
        self == other
    }
}
impl LocalField for GuardId {
    fn same_field(&self, other: &Self) -> bool {
        self == other
    }
}
impl LocalField for StackId {
    fn same_field(&self, other: &Self) -> bool {
        self == other
    }
}

impl LocalEvolution {
    pub(super) fn count(&self) -> usize {
        self.scopes.count()
            + self.positions.count()
            + self.storage.count()
            + self.fields.count()
            + self.stacks.count()
            + self.bindings.count()
            + self.slots.count()
            + self.exports.count()
            + self.projections.count()
            + self.receivers.count()
            + self.booleans.count()
            + self.tags.count()
    }
    fn structural_at(
        &self,
        position: &OwnershipPosition,
        field: &StructuralField,
        point: StoragePointId,
    ) -> Option<&ConditionalFact<StructuralValue>> {
        match field {
            StructuralField::Storage => self.storage.at(position, point),
            _ => self.fields.at(&(position.clone(), field.clone()), point),
        }
    }

    fn chain(&self, point: StoragePointId) -> &[ActivationId] {
        &self.ancestry[&self.frames[point.ordinal()]]
    }
    fn namespace_chain(&self, namespace: ActivationId, point: StoragePointId) -> &[ActivationId] {
        let chain = self.chain(point);
        let Some(start) = chain.iter().position(|f| *f == namespace) else {
            return &[];
        };
        let end = chain[start + 1..]
            .iter()
            .position(|f| {
                self.scopes
                    .at(f, point)
                    .is_some_and(|f| f.saved.call_boundary)
            })
            .map_or(chain.len(), |i| start + 1 + i);
        &chain[start..end]
    }
    pub(super) fn record(
        &mut self,
        state: &EvolvingScopeState,
        point: StoragePointId,
        dirty: &BTreeSet<ResourceChange>,
    ) {
        self.domain = Some(point.domain());
        self.frames.push(state.activation());
        if dirty.iter().any(|d| {
            matches!(
                d,
                ResourceChange::Activation(_) | ResourceChange::CurrentScope
            )
        }) || self.scopes.rows.is_empty()
        {
            for (i, frame) in state.frames.iter().enumerate() {
                self.ancestry
                    .entry(frame.activation)
                    .or_insert_with(|| state.frames[..=i].iter().map(|f| f.activation).collect());
                self.scopes.save(
                    frame.activation,
                    point,
                    LocalScope {
                        saved: SavedScope {
                            scope: frame.scope,
                            parent: i.checked_sub(1).map(|i| state.frames[i].activation),
                            call_boundary: frame.call_boundary,
                        },
                        entry: frame
                            .continuation
                            .as_ref()
                            .map_or(state.guards.truth(), |c| c.guard),
                        settled: frame.settled,
                    },
                );
                for (&slot, &guard) in &frame.slot_exports {
                    self.exports.save((frame.activation, slot), point, guard);
                }
            }
        }
        for key in dirty {
            match key {
                ResourceChange::Position(p) => {
                    self.positions
                        .save(p.clone(), point, state.position(p).cloned())
                }
                ResourceChange::Structural(p, field) => {
                    let value = state.structural(p, field.clone());
                    if *field == StructuralField::Region {
                        for value in value.values() {
                            if let StructuralValue::Region(Some(r)) = value {
                                self.regions_by_position
                                    .entry(p.clone())
                                    .or_default()
                                    .insert(r.clone());
                            }
                        }
                    }
                    self.fields_by_position
                        .entry(p.clone())
                        .or_default()
                        .insert(field.clone());
                    if *field == StructuralField::Storage {
                        self.storage.save(p.clone(), point, value);
                    } else {
                        self.fields.save((p.clone(), field.clone()), point, value);
                    }
                }
                ResourceChange::Stack(r) => self.stacks.save(r.clone(), point, state.stack(r)),
                ResourceChange::Binding(label) => self.bindings.save(
                    *label,
                    point,
                    state.binding(*label).map(|value| LocalBinding {
                        raw: value.clone(),
                        value: value.map(|binding| match binding {
                            EncounteredBinding::Position { position, .. } => {
                                Some(SavedSlotValue::Owned(position.clone()))
                            }
                            _ => None,
                        }),
                    }),
                ),
                ResourceChange::Slot(slot) => {
                    for (namespace, frames) in scope_groups(state) {
                        let declaration = frames.iter().find(|f| f.slots.contains_key(slot));
                        let value = frames.iter().rev().find_map(|f| f.slots.get(slot));
                        let key = (namespace, *slot);
                        if let (Some(declaration), Some(value)) = (declaration, value) {
                            self.known_slots.insert(key);
                            self.slots.save(
                                key,
                                point,
                                Some(LocalSlot {
                                    raw: value.clone(),
                                    constants: value.map(|v| match v {
                                        SlotValue::Constant(v) => {
                                            Some(SavedSlotValue::Constant(*v))
                                        }
                                        _ => None,
                                    }),
                                    declaration: declaration.activation,
                                }),
                            );
                        } else if self.known_slots.contains(&key) {
                            self.slots.save(key, point, None);
                        }
                        for frame in frames {
                            if let Some(&export) = frame.slot_exports.get(slot) {
                                self.exports.save((frame.activation, *slot), point, export);
                            }
                        }
                    }
                }
                ResourceChange::Projection(node) | ResourceChange::Receiver(node) => {
                    for (namespace, frames) in scope_groups(state) {
                        let key = (namespace, *node);
                        let declaration = frames.iter().find(|f| f.projections.contains_key(node));
                        let value = frames.iter().rev().find_map(|f| f.projections.get(node));
                        if let (Some(declaration), Some(value)) = (declaration, value) {
                            self.known_operands.insert(key);
                            self.projections.save(
                                key,
                                point,
                                Some(LocalProjection {
                                    value: value.clone(),
                                    declaration: declaration.activation,
                                }),
                            );
                        } else if self.known_operands.contains(&key) {
                            self.projections.save(key, point, None);
                        }
                        let declaration = frames.iter().find(|f| f.receivers.contains_key(node));
                        let value = frames.iter().rev().find_map(|f| f.receivers.get(node));
                        if let (Some(declaration), Some(value)) = (declaration, value) {
                            self.known_operands.insert(key);
                            self.receivers.save(
                                key,
                                point,
                                Some(LocalReceiver {
                                    value: value.clone(),
                                    declaration: declaration.activation,
                                }),
                            );
                        } else if self.known_operands.contains(&key) {
                            self.receivers.save(key, point, None);
                        }
                    }
                }
                ResourceChange::BooleanValue(address) => self.booleans.save(
                    *address,
                    point,
                    state
                        .boolean_values
                        .get(address)
                        .cloned()
                        .unwrap_or_else(|| ConditionalFact::known(None)),
                ),
                ResourceChange::EnumTag(address, tag) => self.tags.save(
                    (*address, *tag),
                    point,
                    state
                        .enum_tags
                        .get(&(*address, *tag))
                        .copied()
                        .unwrap_or(state.guards.falsehood()),
                ),
                ResourceChange::OwnerOrigin(owner) => {
                    if let Some(origin) = state.owner_activation(*owner) {
                        self.origins.insert(*owner, origin);
                    }
                }
                _ => {}
            }
        }
    }
    pub(super) fn region_candidates(
        &self,
        p: &OwnershipPosition,
    ) -> impl Iterator<Item = &StackRegion> {
        self.regions_by_position.get(p).into_iter().flatten()
    }
    fn owner_origin(&self, owner: OwnerId, _point: StoragePointId) -> Option<ActivationId> {
        self.origins.get(&owner).copied()
    }
}

/// Namespace slices contain only control identities/references. No frame or
/// variable maps are copied; each changed field is resolved once at commit.
fn scope_groups(
    state: &EvolvingScopeState,
) -> impl Iterator<Item = (ActivationId, &[ScopeLedger])> {
    let starts = state
        .frames
        .iter()
        .enumerate()
        .filter(|(_, f)| f.call_boundary)
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    (0..starts.len()).map(move |i| {
        let a = starts[i];
        let b = starts.get(i + 1).copied().unwrap_or(state.frames.len());
        (state.frames[a].activation, &state.frames[a..b])
    })
}

mod columns;
mod fields;
mod query;
#[path = "local_evolution/publication.rs"]
mod sealing;
pub(super) use columns::ColumnRead;
pub use columns::LocalColumn;
use fields::*;
use query::{LocalContext, LocalQuery, SavedOrBorrowed, StackAccess};
pub(super) use sealing::finish;
