//! Local-state publication and identity indexes. Current facts and conditional
//! owner stacks remain authoritative; public columns are on-demand read views.
#[path = "boundary_equations.rs"]
mod equations;
#[path = "publication_queries.rs"]
mod queries;
#[path = "relational_boundary.rs"]
mod relational;
use super::access::invalid;
use super::local_evolution::{LocalColumn, LocalEvolution};
use super::*;
pub use equations::{BoundaryEquation, BoundaryRelation};
pub use queries::{ResourceCondition, SavedResourceValue};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SavedPredecessor {
    Definitive,
    Owner(OwnershipPosition),
    Input(InputRegion),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SavedSlotValue {
    Owned(OwnershipPosition),
    Constant(ConstantValue),
}
/// Encounter status is independent of whether a physical source is currently
/// readable. In particular a consumed identifier is not a vacant destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavedSlotPhase {
    Position,
    Ended,
    Consumed,
    Absent,
    Constant,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedScope {
    pub scope: crate::ast::ScopeId,
    pub parent: Option<ActivationId>,
    pub call_boundary: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuardedResourcePoint {
    /// False only for nonreturn proof-context settlement, never a runtime exit.
    pub runtime: bool,
    pub id: StoragePointId,
    pub namespace: ActivationId,
    pub source: EvolvingFlowPoint,
}
pub type EvolvingResourceProof = EvolvingResourceView<'static>;
/// Direct read access to the shared, committed binding edits. The flow
/// walker and the validator use the same coordinate domain. Contracts,
/// validation hypotheses and operation witnesses are deliberately absent.
#[derive(Debug)]
pub struct BindingState<'a> {
    pub guards: GuardProof,
    pub points: Vec<GuardedResourcePoint>,
    pub scopes: LocalColumn<'a, ActivationId, SavedScope>,
    pub slots: LocalColumn<'a, (ActivationId, SlotId), SavedSlotValue>,
    pub insertions: LocalColumn<'a, (OwnershipPosition, SelectionId), Component>,
    pub projections: LocalColumn<'a, (ActivationId, crate::ast::NodeId), Component>,
    pub storage: LocalColumn<'a, OwnershipPosition, AddressId>,
    pub storage_positions: BTreeMap<AddressId, BTreeSet<OwnershipPosition>>,
    pub named_positions: BTreeMap<crate::symbol::SymbolId, BTreeSet<OwnershipPosition>>,
    pub descendants: BTreeMap<OwnershipPosition, BTreeSet<OwnershipPosition>>,
    pub bounds: LocalColumn<'a, OwnershipPosition, PositionBounds>,
    pub initialized: LocalColumn<'a, OwnershipPosition, ()>,
    pub active: LocalColumn<'a, OwnershipPosition, ()>,
    pub available: LocalColumn<'a, OwnershipPosition, ()>,
    pub predecessor: LocalColumn<'a, OwnershipPosition, SavedPredecessor>,
    pub children: LocalColumn<'a, (OwnershipPosition, Component), ()>,
    pub lengths: LocalColumn<'a, OwnershipPosition, Option<u64>>,
    pub types: BTreeMap<OwnershipPosition, crate::types::TypeId>,
}

pub struct EvolvingResourceView<'a> {
    pub(crate) bindings: std::sync::Arc<BindingState<'a>>,
    pub declarations: LocalColumn<'a, (ActivationId, SlotId), SavedSlotPhase>,
    pub initializing: LocalColumn<'a, OwnershipPosition, ()>,
    pub ownership_regions: LocalColumn<'a, OwnershipPosition, StackRegion>,
    pub opaque: LocalColumn<'a, OwnershipPosition, ()>,
    pub receiver_regions: LocalColumn<'a, (ActivationId, crate::ast::NodeId), Region>,
    pub receiver_positions: LocalColumn<'a, (ActivationId, crate::ast::NodeId), OwnershipPosition>,
    pub receiver_storage: LocalColumn<'a, (ActivationId, crate::ast::NodeId), AddressId>,
    pub sources: BTreeMap<OwnershipPosition, BTreeSet<(ActivationId, SlotId)>>,
    pub read: LocalColumn<'a, OwnershipPosition, ()>,
    pub memberships: LocalColumn<'a, (OwnershipPosition, StackRegion), OwnershipPosition>,
    pub alternatives: LocalColumn<'a, (OwnershipPosition, crate::symbol::SymbolId), ()>,
    pub constants: LocalColumn<'a, (OwnershipPosition, Component), ConstantValue>,
    pub incoming: LocalColumn<'a, OwnershipPosition, Option<u64>>,
    pub contents: LocalColumn<'a, OwnershipPosition, bool>,
    pub booleans: LocalColumn<'a, AddressId, GuardId>,
    pub tags: LocalColumn<'a, (AddressId, crate::symbol::SymbolId), ()>,
    pub constant_values: BTreeMap<ConstantValue, GuardId>,
    pub owner_origins: BTreeMap<OwnerId, ActivationId>,
    pub(super) births: BTreeMap<AddressId, StorageBirth>,
    pub(super) owner_births: BTreeMap<OwnerId, (StoragePointId, LabelOrigin)>,
}
impl<'a> std::ops::Deref for EvolvingResourceView<'a> {
    type Target = BindingState<'a>;
    fn deref(&self) -> &Self::Target {
        &self.bindings
    }
}
impl std::fmt::Debug for EvolvingResourceView<'_> {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Persist actual evidence once, rather than dumping query-view counters
        // or repeating the same journal once per typed field adapter.
        out.debug_struct("EvolvingResourceProof")
            .field("guards", &self.guards)
            .field("points", &self.points)
            .field("local_evolution", &self.storage.evidence())
            .field("storage_positions", &self.storage_positions)
            .field("sources", &self.sources)
            .field("named_positions", &self.named_positions)
            .field("descendants", &self.descendants)
            .field("constant_values", &self.constant_values)
            .field("owner_origins", &self.owner_origins)
            .field("types", &self.types)
            .field("births", &self.births)
            .field("owner_births", &self.owner_births)
            .finish()
    }
}

impl EvolvingResourceView<'_> {
    /// Saved-only traversal of resources carried by a value. Physical children
    /// keep their existing typed paths; abstract membership edges never enter
    /// the physical descendant index or become invented storage components.
    pub fn member_positions_at(
        &self,
        root: &OwnershipPosition,
        point: StoragePointId,
        when: GuardId,
    ) -> Result<Vec<SavedResourceValue<OwnershipPosition>>, GuardedResourceError> {
        let context = self.point_condition(point, when)?;
        let mut pending = vec![(context, root.clone())];
        let mut seen = std::collections::BTreeSet::new();
        let mut output = vec![];
        while let Some((condition, parent)) = pending.pop() {
            let mut terms = condition.terms().to_vec();
            terms.sort();
            terms.dedup();
            if !seen.insert((parent.clone(), terms)) {
                continue;
            }
            let physical = std::iter::once(&parent).chain(
                self.descendants
                    .get(&parent)
                    .into_iter()
                    .flatten()
                    .filter(|p| **p != parent),
            );
            for position in physical {
                for key in self.memberships.keys().filter(|(p, _)| p == position) {
                    for (under, member) in self.memberships.at(&self.guards, key, point, when)? {
                        if let Some(condition) = condition.and(&self.guards, under)? {
                            for held in std::iter::once(member).chain(
                                self.descendants
                                    .get(member)
                                    .into_iter()
                                    .flatten()
                                    .filter(|p| *p != member),
                            ) {
                                output.push(SavedResourceValue {
                                    condition: condition.clone(),
                                    value: held.clone(),
                                });
                            }
                            pending.push((condition, member.clone()));
                        }
                    }
                }
            }
        }
        Ok(output)
    }
}
/// Static provenance of a saved storage identity, not a dynamic allocation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct StorageBirthSite {
    body: crate::body_typer::BodyKey,
    block: BlockId,
    instruction: Option<usize>,
    node: crate::ast::NodeId,
    calls: Vec<crate::ast::NodeId>,
    mode: EvolvingFlowMode,
    ty: TypeId,
    path: Vec<Component>,
}
#[derive(Clone, Debug)]
pub(super) struct StorageBirth {
    point: StoragePointId,
    site: StorageBirthSite,
}
#[derive(Default, Debug)]
pub struct EvolvingResourcePublisher {
    pub(super) coordinates: StorageEvidence,
    pub(super) points: Vec<GuardedResourcePoint>,
    pub(super) local: LocalEvolution,
    pub(super) known_positions: BTreeSet<OwnershipPosition>,
    pub(super) descendants: BTreeMap<OwnershipPosition, BTreeSet<OwnershipPosition>>,
    pub(super) storage_positions: BTreeMap<AddressId, BTreeSet<OwnershipPosition>>,
    pub(super) sources: BTreeMap<OwnershipPosition, BTreeSet<(ActivationId, SlotId)>>,
    pub(super) named_positions: BTreeMap<crate::symbol::SymbolId, BTreeSet<OwnershipPosition>>,
    pub(super) owner_origins: BTreeMap<OwnerId, ActivationId>,
    pub(super) types: BTreeMap<OwnershipPosition, TypeId>,
    pub(super) births: BTreeMap<AddressId, StorageBirth>,
    pub(super) owner_births: BTreeMap<OwnerId, (StoragePointId, LabelOrigin)>,
    pub(super) constant_values: BTreeMap<ConstantValue, GuardId>,
    pub(super) label_slots: BTreeMap<LabelId, BTreeSet<(ActivationId, SlotId)>>,
}
impl EvolvingResourcePublisher {
    fn register(&mut self, position: &OwnershipPosition) {
        if self.known_positions.insert(position.clone()) {
            for depth in 0..=position.path.len() {
                let mut ancestor = position.clone();
                ancestor.path.truncate(depth);
                self.descendants
                    .entry(ancestor)
                    .or_default()
                    .insert(position.clone());
            }
        }
    }
    pub fn observe(
        &mut self,
        engine: &Engine<'_>,
        state: &mut EvolvingScopeState,
        source: &EvolvingFlowPoint,
    ) -> Result<StoragePointId, ValidationError> {
        self.observe_classified(engine, state, source, true)
    }
    pub(crate) fn observe_classified(
        &mut self,
        engine: &Engine<'_>,
        state: &mut EvolvingScopeState,
        source: &EvolvingFlowPoint,
        runtime: bool,
    ) -> Result<StoragePointId, ValidationError> {
        let dirty = state.take_changed_resources().map_err(invalid)?;
        let point = self.coordinates.begin_point([]);
        self.points.push(GuardedResourcePoint {
            runtime,
            id: point,
            namespace: state.call_activation(),
            source: source.clone(),
        });
        self.local.record(state, point, &dirty);
        let mut labels = BTreeSet::new();
        let mut regions = BTreeSet::new();
        for change in &dirty {
            match change {
                ResourceChange::Position(p) | ResourceChange::Structural(p, _) => {
                    self.register(p);
                    // A changed schema must not leave an invalid historical link
                    // in its old region. Include affected descendants whose
                    // presence can change when an ancestor is ended/resumed.
                    regions.extend(self.local.region_candidates(p).cloned());
                    for child in self.descendants.get(p).into_iter().flatten() {
                        regions.extend(self.local.region_candidates(child).cloned());
                    }
                    if p.path.is_empty() {
                        if let Some(LabelOrigin::Binding(symbol)) = engine
                            .ids
                            .owner_label(p.owner)
                            .and_then(|l| engine.ids.label_origin(l))
                        {
                            self.named_positions
                                .entry(symbol)
                                .or_default()
                                .insert(p.clone());
                        }
                    }
                    if matches!(
                        change,
                        ResourceChange::Structural(_, StructuralField::Storage)
                    ) {
                        for value in state.structural(p, StructuralField::Storage).values() {
                            if let StructuralValue::Storage(Some(address)) = value {
                                let ty = engine
                                    .ids
                                    .address(*address)
                                    .ok_or(StateError::InvalidAddress(*address))?
                                    .ty;
                                if self
                                    .types
                                    .insert(p.clone(), ty)
                                    .is_some_and(|old| old != ty)
                                {
                                    return Err(ValidationError::ImplementationGap(
                                        "published position changed its stored type".into(),
                                    ));
                                }
                                self.storage_positions
                                    .entry(*address)
                                    .or_default()
                                    .insert(p.clone());
                                if !self.births.contains_key(address) {
                                    let mut path = vec![];
                                    let mut ancestor = *address;
                                    while let Some((parent, component)) =
                                        engine.ids.address(ancestor).and_then(|a| a.parent)
                                    {
                                        path.push(component);
                                        ancestor = parent;
                                    }
                                    path.reverse();
                                    self.births.insert(
                                        *address,
                                        StorageBirth {
                                            point,
                                            site: StorageBirthSite {
                                                body: source.body.clone(),
                                                block: source.block,
                                                instruction: source.instruction,
                                                node: source.node,
                                                calls: source.calls.clone(),
                                                mode: source.mode.clone(),
                                                ty,
                                                path,
                                            },
                                        },
                                    );
                                }
                            }
                        }
                    }
                    if matches!(
                        change,
                        ResourceChange::Structural(_, StructuralField::Region)
                    ) {
                        for value in state.structural(p, StructuralField::Region).values() {
                            if let StructuralValue::Region(Some(r)) = value {
                                regions.insert(r.clone());
                            }
                        }
                    }
                }
                ResourceChange::Stack(r) => {
                    regions.insert(r.clone());
                }
                ResourceChange::Binding(label) => {
                    labels.insert(*label);
                }
                ResourceChange::Slot(slot) => {
                    for (i, frame) in state.frames.iter().enumerate() {
                        if let Some(values) = frame.slots.get(slot) {
                            let namespace = state.frames[..=i]
                                .iter()
                                .rev()
                                .find(|f| f.call_boundary)
                                .unwrap()
                                .activation;
                            for value in values.values() {
                                if let SlotValue::Owned(label) = value {
                                    self.label_slots
                                        .entry(*label)
                                        .or_default()
                                        .insert((namespace, *slot));
                                    labels.insert(*label);
                                }
                            }
                        }
                    }
                }
                ResourceChange::OwnerOrigin(owner) => {
                    if let Some(origin) = engine
                        .ids
                        .owner_label(*owner)
                        .and_then(|l| engine.ids.label_origin(l))
                    {
                        self.owner_births.entry(*owner).or_insert((point, origin));
                    }
                    if let Some(origin) = state.owner_activation(*owner) {
                        if self
                            .owner_origins
                            .insert(*owner, origin)
                            .is_some_and(|old| old != origin)
                        {
                            return Err(ValidationError::ImplementationGap(
                                "ownership origin changed during publication".into(),
                            ));
                        }
                    }
                }
                ResourceChange::ConstantValue(value) => {
                    if let Some(&condition) = state.constant_booleans.get(value) {
                        self.constant_values.insert(*value, condition);
                    }
                }
                _ => {}
            }
        }
        for label in labels {
            if let Some(bindings) = state.binding(label) {
                for binding in bindings.values() {
                    if let EncounteredBinding::Position { position, .. } = binding {
                        self.sources
                            .entry(position.clone())
                            .or_default()
                            .extend(self.label_slots.get(&label).into_iter().flatten().copied());
                    }
                }
            }
        }
        // Keep the existing link-coherence check. Its scope is the actually
        // changed region, never all known positions or a global state product.
        for region in regions {
            engine.evolving_region_relationships(state, &region, state.guards.truth())?;
        }
        Ok(point)
    }
    pub fn last_point(&self) -> Option<StoragePointId> {
        self.points.last().map(|p| p.id)
    }
    pub fn change_count(&self) -> usize {
        self.local.count()
    }
    pub fn finish(
        self,
        guards: GuardProof,
        state: &mut EvolvingScopeState,
        ids: &OwnershipIdentities,
        types: &crate::types::TypeTable,
    ) -> EvolvingResourceProof {
        super::local_evolution::finish(self, guards, state, ids, types)
    }
}
