//! Finite test-only oracle for the removed derived publication path. Never
//! compiled into the compiler or selected as a production fallback.
use super::access::{guard_error, invalid};
use super::publication::*;
use super::*;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Debug)]
pub struct RecordedResourceProof {
    pub guards: GuardProof,
    pub points: Vec<GuardedResourcePoint>,
    pub scopes: GuardedResourceColumns<ActivationId, SavedScope>,
    pub slots: GuardedResourceColumns<(ActivationId, SlotId), SavedSlotValue>,
    pub declarations: GuardedResourceColumns<(ActivationId, SlotId), SavedSlotPhase>,
    pub initializing: GuardedResourceColumns<OwnershipPosition, ()>,
    pub ownership_regions: GuardedResourceColumns<OwnershipPosition, StackRegion>,
    pub opaque: GuardedResourceColumns<OwnershipPosition, ()>,
    pub insertions: GuardedResourceColumns<(OwnershipPosition, SelectionId), Component>,
    pub projections: GuardedResourceColumns<(ActivationId, crate::ast::NodeId), Component>,
    pub receiver_regions: GuardedResourceColumns<(ActivationId, crate::ast::NodeId), Region>,
    pub receiver_positions:
        GuardedResourceColumns<(ActivationId, crate::ast::NodeId), OwnershipPosition>,
    pub receiver_storage: GuardedResourceColumns<(ActivationId, crate::ast::NodeId), AddressId>,
    pub storage: GuardedResourceColumns<OwnershipPosition, AddressId>,
    pub storage_positions: BTreeMap<AddressId, BTreeSet<OwnershipPosition>>,
    pub sources: BTreeMap<OwnershipPosition, BTreeSet<(ActivationId, SlotId)>>,
    pub named_positions: BTreeMap<crate::symbol::SymbolId, BTreeSet<OwnershipPosition>>,
    pub descendants: BTreeMap<OwnershipPosition, BTreeSet<OwnershipPosition>>,
    pub bounds: GuardedResourceColumns<OwnershipPosition, PositionBounds>,
    pub initialized: GuardedResourceColumns<OwnershipPosition, ()>,
    pub active: GuardedResourceColumns<OwnershipPosition, ()>,
    pub available: GuardedResourceColumns<OwnershipPosition, ()>,
    pub read: GuardedResourceColumns<OwnershipPosition, ()>,
    pub predecessor: GuardedResourceColumns<OwnershipPosition, SavedPredecessor>,
    pub children: GuardedResourceColumns<(OwnershipPosition, Component), ()>,
    pub memberships: GuardedResourceColumns<(OwnershipPosition, StackRegion), OwnershipPosition>,
    pub alternatives: GuardedResourceColumns<(OwnershipPosition, crate::symbol::SymbolId), ()>,
    pub constants: GuardedResourceColumns<(OwnershipPosition, Component), ConstantValue>,
    pub lengths: GuardedResourceColumns<OwnershipPosition, Option<u64>>,
    pub incoming: GuardedResourceColumns<OwnershipPosition, Option<u64>>,
    pub contents: GuardedResourceColumns<OwnershipPosition, bool>,
    pub booleans: GuardedResourceColumns<AddressId, GuardId>,
    pub tags: GuardedResourceColumns<(AddressId, crate::symbol::SymbolId), ()>,
    pub constant_values: BTreeMap<ConstantValue, GuardId>,
    pub owner_origins: BTreeMap<OwnerId, ActivationId>,
    pub types: BTreeMap<OwnershipPosition, crate::types::TypeId>,
}
/// Static provenance of a saved storage identity, not a dynamic allocation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct StorageBirthSite {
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
struct StorageBirth {
    point: StoragePointId,
    site: StorageBirthSite,
}
#[derive(Default, Debug)]
pub struct RecordedResourcePublisher {
    coordinates: StorageEvidence,
    points: Vec<GuardedResourcePoint>,
    scopes: GuardedResourceColumns<ActivationId, SavedScope>,
    slots: GuardedResourceColumns<(ActivationId, SlotId), SavedSlotValue>,
    declarations: GuardedResourceColumns<(ActivationId, SlotId), SavedSlotPhase>,
    initializing: GuardedResourceColumns<OwnershipPosition, ()>,
    ownership_regions: GuardedResourceColumns<OwnershipPosition, StackRegion>,
    opaque: GuardedResourceColumns<OwnershipPosition, ()>,
    insertions: GuardedResourceColumns<(OwnershipPosition, SelectionId), Component>,
    projections: GuardedResourceColumns<(ActivationId, crate::ast::NodeId), Component>,
    receiver_regions: GuardedResourceColumns<(ActivationId, crate::ast::NodeId), Region>,
    receiver_positions:
        GuardedResourceColumns<(ActivationId, crate::ast::NodeId), OwnershipPosition>,
    receiver_storage: GuardedResourceColumns<(ActivationId, crate::ast::NodeId), AddressId>,
    storage: GuardedResourceColumns<OwnershipPosition, AddressId>,
    storage_positions: BTreeMap<AddressId, BTreeSet<OwnershipPosition>>,
    sources: BTreeMap<OwnershipPosition, BTreeSet<(ActivationId, SlotId)>>,
    named_positions: BTreeMap<crate::symbol::SymbolId, BTreeSet<OwnershipPosition>>,
    bounds: GuardedResourceColumns<OwnershipPosition, PositionBounds>,
    initialized: GuardedResourceColumns<OwnershipPosition, ()>,
    active: GuardedResourceColumns<OwnershipPosition, ()>,
    available: GuardedResourceColumns<OwnershipPosition, ()>,
    read: GuardedResourceColumns<OwnershipPosition, ()>,
    predecessor: GuardedResourceColumns<OwnershipPosition, SavedPredecessor>,
    children: GuardedResourceColumns<(OwnershipPosition, Component), ()>,
    memberships: GuardedResourceColumns<(OwnershipPosition, StackRegion), OwnershipPosition>,
    alternatives: GuardedResourceColumns<(OwnershipPosition, crate::symbol::SymbolId), ()>,
    constants: GuardedResourceColumns<(OwnershipPosition, Component), ConstantValue>,
    lengths: GuardedResourceColumns<OwnershipPosition, Option<u64>>,
    incoming: GuardedResourceColumns<OwnershipPosition, Option<u64>>,
    contents: GuardedResourceColumns<OwnershipPosition, bool>,
    booleans: GuardedResourceColumns<AddressId, GuardId>,
    tags: GuardedResourceColumns<(AddressId, crate::symbol::SymbolId), ()>,
    constant_values: BTreeMap<ConstantValue, GuardId>,
    owner_origins: BTreeMap<OwnerId, ActivationId>,
    types: BTreeMap<OwnershipPosition, crate::types::TypeId>,
    births: BTreeMap<AddressId, StorageBirth>,
    owner_births: BTreeMap<OwnerId, (StoragePointId, LabelOrigin)>,
    known_positions: BTreeSet<OwnershipPosition>,
    descendants: BTreeMap<OwnershipPosition, BTreeSet<OwnershipPosition>>,
    region_members: BTreeMap<StackRegion, BTreeSet<OwnershipPosition>>,
    position_regions: BTreeMap<OwnershipPosition, BTreeSet<StackRegion>>,
    known_scopes: BTreeSet<ActivationId>,
    known_operands: BTreeSet<(ActivationId, crate::ast::NodeId)>,
    known_slots: BTreeSet<(ActivationId, SlotId)>,
    label_slots: BTreeMap<LabelId, BTreeSet<(ActivationId, SlotId)>>,
    fields: BTreeMap<OwnershipPosition, BTreeSet<StructuralField>>,
}
fn publication_error(error: GuardedResourceError) -> ValidationError {
    ValidationError::ImplementationGap(format!("invalid guarded resource publication: {error:?}"))
}
impl RecordedResourcePublisher {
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
    fn namespace(state: &EvolvingScopeState, frame: usize) -> ActivationId {
        state.frames[..=frame]
            .iter()
            .rev()
            .find(|frame| frame.call_boundary)
            .unwrap()
            .activation
    }
    fn slot_at(
        state: &mut EvolvingScopeState,
        namespace: ActivationId,
        slot: SlotId,
    ) -> Result<Option<(ConditionalFact<SlotValue>, GuardId)>, ValidationError> {
        let Some(start) = state
            .frames
            .iter()
            .position(|frame| frame.activation == namespace)
        else {
            return Ok(None);
        };
        let end = state.frames[start + 1..]
            .iter()
            .position(|frame| frame.call_boundary)
            .map_or(state.frames.len(), |index| start + 1 + index);
        let Some(declaration) = state.frames[start..end]
            .iter()
            .find(|frame| frame.slots.contains_key(&slot))
            .map(|frame| frame.activation)
        else {
            return Ok(None);
        };
        let values = state.frames[start..end]
            .iter()
            .rev()
            .find_map(|frame| frame.slots.get(&slot).cloned())
            .unwrap();
        let exports: Vec<_> = state.frames[start..end]
            .iter()
            .filter_map(|frame| frame.slot_exports.get(&slot).copied())
            .collect();
        let mut permitted = state.activation_live_when(declaration).map_err(invalid)?;
        for exported in exports {
            permitted = state.guards.or(permitted, exported).map_err(guard_error)?;
        }
        Ok(Some((values, permitted)))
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
        let all = state.guards.truth();
        let mut positions = BTreeSet::new();
        let mut regions = BTreeSet::new();
        let mut slots = BTreeSet::new();
        let mut context = false;
        let mut operands = BTreeSet::new();
        for change in &dirty {
            match change {
                ResourceChange::Position(position) | ResourceChange::Structural(position, _) => {
                    self.register(position);
                    positions.insert(position.clone());
                }
                ResourceChange::Stack(region) => {
                    regions.insert(region.clone());
                }
                ResourceChange::Binding(label) => {
                    if let Some(keys) = self.label_slots.get(label) {
                        slots.extend(keys.iter().copied());
                    }
                    if let Some(values) = state.binding(*label).cloned() {
                        for (_, binding) in values
                            .guarded_values(&mut state.guards, all)
                            .map_err(guard_error)?
                        {
                            if let EncounteredBinding::Position { position, .. } = binding {
                                self.register(position);
                                positions.insert(position.clone());
                            }
                        }
                    }
                }
                ResourceChange::Slot(slot) => {
                    for (index, frame) in state.frames.iter().enumerate() {
                        if frame.slots.contains_key(slot) {
                            slots.insert((Self::namespace(state, index), *slot));
                        }
                    }
                    slots.extend(
                        self.known_slots
                            .iter()
                            .copied()
                            .filter(|(_, key)| key == slot),
                    );
                }
                ResourceChange::OwnerOrigin(owner) => {
                    if let Some(origin) = engine
                        .ids
                        .owner_label(*owner)
                        .and_then(|label| engine.ids.label_origin(label))
                    {
                        self.owner_births.entry(*owner).or_insert((point, origin));
                    }
                    if let Some(origin) = state.owner_activation(*owner) {
                        if self
                            .owner_origins
                            .insert(*owner, origin)
                            .is_some_and(|previous| previous != origin)
                        {
                            return Err(ValidationError::ImplementationGap(
                                "ownership origin changed during publication".into(),
                            ));
                        }
                    }
                }
                ResourceChange::Activation(_) | ResourceChange::CurrentScope => context = true,
                ResourceChange::BooleanValue(address) => {
                    let values = state
                        .boolean_values
                        .get(address)
                        .cloned()
                        .unwrap_or_else(|| ConditionalFact::known(None));
                    let values = values
                        .guarded_values(&mut state.guards, all)
                        .map_err(guard_error)?
                        .into_iter()
                        .filter_map(|(when, value)| value.map(|value| (when, value)))
                        .collect::<Vec<_>>();
                    self.booleans
                        .record(&mut state.guards, *address, point, values)
                        .map_err(publication_error)?;
                }
                ResourceChange::ConstantValue(value) => {
                    if let Some(condition) = state.constant_booleans.get(value) {
                        self.constant_values.insert(*value, *condition);
                    }
                }
                ResourceChange::EnumTag(address, tag) => {
                    let when = state
                        .enum_tags
                        .get(&(*address, *tag))
                        .copied()
                        .unwrap_or(state.guards.falsehood());
                    self.tags
                        .record(&mut state.guards, (*address, *tag), point, [(when, ())])
                        .map_err(publication_error)?;
                }
                ResourceChange::Projection(node) | ResourceChange::Receiver(node) => {
                    for (index, frame) in state.frames.iter().enumerate() {
                        if frame.projections.contains_key(node)
                            || frame.receivers.contains_key(node)
                        {
                            operands.insert((Self::namespace(state, index), *node));
                        }
                    }
                    operands.extend(
                        self.known_operands
                            .iter()
                            .copied()
                            .filter(|(_, key)| key == node),
                    );
                }
                ResourceChange::EnumValue(_) | ResourceChange::ValuePredicate(_) => {}
            }
        }
        if context {
            // This is a scope boundary, not a scan of all facts at every
            // instruction. Namespace keys preserve paused caller operands.
            positions.extend(self.known_positions.iter().cloned());
            slots.extend(self.known_slots.iter().copied());
            operands.extend(self.known_operands.iter().copied());
            for (index, frame) in state.frames.iter().enumerate() {
                self.known_scopes.insert(frame.activation);
                for &node in frame.projections.keys().chain(frame.receivers.keys()) {
                    operands.insert((Self::namespace(state, index), node));
                }
                for &slot in frame.slots.keys() {
                    slots.insert((Self::namespace(state, index), slot));
                }
            }
            for &activation in &self.known_scopes {
                let mut values = vec![];
                if let Some(index) = state
                    .frames
                    .iter()
                    .position(|frame| frame.activation == activation)
                {
                    let frame = &state.frames[index];
                    let value = SavedScope {
                        scope: frame.scope,
                        parent: index
                            .checked_sub(1)
                            .map(|index| state.frames[index].activation),
                        call_boundary: frame.call_boundary,
                    };
                    let when = state.activation_live_when(activation).map_err(invalid)?;
                    values.push((when, value));
                }
                self.scopes
                    .record(&mut state.guards, activation, point, values)
                    .map_err(publication_error)?;
            }
        }
        // Refresh only changed region membership. The index stores identities,
        // never the stack root or a checkpoint of its fields.
        for region in &regions {
            let mut members = BTreeSet::new();
            if let Some(root) = state.stack(region) {
                for (position, _, _) in state
                    .stacks
                    .entries(&mut state.guards, root, all)
                    .map_err(|error| invalid(error.into()))?
                {
                    members.insert(position);
                }
            }
            if let Some(old) = self.region_members.insert(region.clone(), members.clone()) {
                positions.extend(old);
            }
            for position in &members {
                self.register(position);
                self.position_regions
                    .entry(position.clone())
                    .or_default()
                    .insert(region.clone());
            }
            positions.extend(members);
        }
        let direct: Vec<_> = positions.iter().cloned().collect();
        for position in direct {
            if let Some(children) = self.descendants.get(&position) {
                positions.extend(children.iter().cloned());
            }
        }
        let affected: Vec<_> = positions.iter().cloned().collect();
        for position in affected {
            for depth in 0..position.path.len() {
                let mut ancestor = position.clone();
                ancestor.path.truncate(depth);
                if self.known_positions.contains(&ancestor) {
                    positions.insert(ancestor);
                }
            }
        }
        for position in &positions {
            for (_, value) in state
                .structural(position, StructuralField::Region)
                .guarded_values(&mut state.guards, all)
                .map_err(guard_error)?
            {
                if let StructuralValue::Region(Some(region)) = value {
                    self.position_regions
                        .entry(position.clone())
                        .or_default()
                        .insert(region.clone());
                    regions.insert(region.clone());
                }
            }
        }
        for position in &positions {
            if let Some(previous) = self.position_regions.get(position) {
                regions.extend(previous.iter().cloned());
            }
        }
        let mut relationships: BTreeMap<
            OwnershipPosition,
            ConditionalFact<Option<SavedPredecessor>>,
        > = BTreeMap::new();
        for region in regions {
            for link in engine.evolving_region_relationships(state, &region, all)? {
                let value = link.predecessor.map(|target| {
                    Some(match target {
                        ConditionalTop::Empty => SavedPredecessor::Definitive,
                        ConditionalTop::Owner(position) => {
                            SavedPredecessor::Owner(position.clone())
                        }
                        ConditionalTop::Input(input) => SavedPredecessor::Input(input.clone()),
                    })
                });
                let old = relationships
                    .entry(link.holder)
                    .or_insert_with(|| ConditionalFact::known(None));
                *old = ConditionalFact::select(&state.guards, link.when, &value, old)
                    .map_err(guard_error)?;
            }
        }
        for position in positions {
            if let Some(LabelOrigin::Binding(symbol)) = engine
                .ids
                .owner_label(position.owner)
                .and_then(|label| engine.ids.label_origin(label))
            {
                if position.path.is_empty() {
                    self.named_positions
                        .entry(symbol)
                        .or_default()
                        .insert(position.clone());
                }
            }
            let relation = relationships
                .remove(&position)
                .unwrap_or_else(|| ConditionalFact::known(None));
            let present = relation
                .predicate(&mut state.guards, Option::is_some)
                .map_err(guard_error)?;
            let predecessor = relation
                .guarded_values(&mut state.guards, present)
                .map_err(guard_error)?
                .into_iter()
                .filter_map(|(when, value)| value.as_ref().map(|value| (when, value.clone())))
                .collect::<Vec<_>>();
            self.predecessor
                .record(&mut state.guards, position.clone(), point, predecessor)
                .map_err(publication_error)?;
            let mut storage = vec![];
            for (when, value) in state
                .structural(&position, StructuralField::Storage)
                .guarded_values(&mut state.guards, present)
                .map_err(guard_error)?
            {
                let StructuralValue::Storage(Some(address)) = value else {
                    return Err(ValidationError::DanglingTarget(position.clone()));
                };
                let ty = engine
                    .ids
                    .address(*address)
                    .ok_or(StateError::InvalidAddress(*address))?
                    .ty;
                if self
                    .types
                    .insert(position.clone(), ty)
                    .is_some_and(|previous| previous != ty)
                {
                    return Err(ValidationError::ImplementationGap(
                        "published position changed its stored type".into(),
                    ));
                }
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
                self.storage_positions
                    .entry(*address)
                    .or_default()
                    .insert(position.clone());
                storage.push((when, *address));
            }
            self.storage
                .record(&mut state.guards, position.clone(), point, storage)
                .map_err(publication_error)?;
            let mut bounds = vec![];
            let mut initialized = state.guards.falsehood();
            let mut initializing = state.guards.falsehood();
            if let Some(facts) = state.position(&position).cloned() {
                bounds = facts
                    .bounds
                    .guarded_values(&mut state.guards, present)
                    .map_err(guard_error)?
                    .into_iter()
                    .map(|(when, value)| (when, *value))
                    .collect();
                let flag = facts
                    .initialization
                    .predicate(&mut state.guards, |value| {
                        *value == Initialization::Initialized
                    })
                    .map_err(guard_error)?;
                initialized = state.guards.and(present, flag).map_err(guard_error)?;
                initializing = state
                    .guards
                    .and(present, facts.initializing)
                    .map_err(guard_error)?;
            }
            self.initializing
                .record(
                    &mut state.guards,
                    position.clone(),
                    point,
                    [(initializing, ())],
                )
                .map_err(publication_error)?;
            self.bounds
                .record(&mut state.guards, position.clone(), point, bounds)
                .map_err(publication_error)?;
            self.initialized
                .record(
                    &mut state.guards,
                    position.clone(),
                    point,
                    [(initialized, ())],
                )
                .map_err(publication_error)?;
            let active = state.position_active_when(&position).map_err(invalid)?;
            let active = state.guards.and(present, active).map_err(guard_error)?;
            self.active
                .record(&mut state.guards, position.clone(), point, [(active, ())])
                .map_err(publication_error)?;
            let available = state
                .position_available_when(&position, engine.ids)
                .map_err(invalid)?;
            let available = state.guards.and(present, available).map_err(guard_error)?;
            self.available
                .record(
                    &mut state.guards,
                    position.clone(),
                    point,
                    [(available, ())],
                )
                .map_err(publication_error)?;
            let read = state
                .position_read_when(&position, engine.ids, engine.types)
                .map_err(invalid)?;
            let read = state.guards.and(present, read).map_err(guard_error)?;
            self.read
                .record(&mut state.guards, position.clone(), point, [(read, ())])
                .map_err(publication_error)?;
            let fields = self.fields.entry(position.clone()).or_default();
            fields.extend(state.structural_fields(&position));
            for field in fields.iter().cloned() {
                let values = state.structural(&position, field.clone());
                let mut flags = state.guards.falsehood();
                for (when, value) in values
                    .guarded_values(&mut state.guards, present)
                    .map_err(guard_error)?
                {
                    if *value == StructuralValue::Flag(true) {
                        flags = state.guards.or(flags, when).map_err(guard_error)?;
                    }
                }
                match field {
                    StructuralField::ScopeLimit(_) | StructuralField::AddressBinding => {}
                    StructuralField::Child(component) => self
                        .children
                        .record(
                            &mut state.guards,
                            (position.clone(), component),
                            point,
                            [(flags, ())],
                        )
                        .map_err(publication_error)?,
                    StructuralField::Alternative(tag) => self
                        .alternatives
                        .record(
                            &mut state.guards,
                            (position.clone(), tag),
                            point,
                            [(flags, ())],
                        )
                        .map_err(publication_error)?,
                    StructuralField::StoredConstant(component) => {
                        let values = values
                            .guarded_values(&mut state.guards, present)
                            .map_err(guard_error)?
                            .into_iter()
                            .filter_map(|(when, value)| match value {
                                StructuralValue::Constant(Some(value)) => Some((when, *value)),
                                _ => None,
                            })
                            .collect::<Vec<_>>();
                        self.constants
                            .record(
                                &mut state.guards,
                                (position.clone(), component),
                                point,
                                values,
                            )
                            .map_err(publication_error)?;
                    }
                    StructuralField::InitializedElements | StructuralField::IncomingElements => {
                        let values = values
                            .guarded_values(&mut state.guards, present)
                            .map_err(guard_error)?
                            .into_iter()
                            .filter_map(|(when, value)| match value {
                                StructuralValue::Count(value) => Some((when, *value)),
                                _ => None,
                            })
                            .collect::<Vec<_>>();
                        let column = if field == StructuralField::InitializedElements {
                            &mut self.lengths
                        } else {
                            &mut self.incoming
                        };
                        column
                            .record(&mut state.guards, position.clone(), point, values)
                            .map_err(publication_error)?;
                    }
                    StructuralField::SequenceContents => {
                        let values = values
                            .guarded_values(&mut state.guards, present)
                            .map_err(guard_error)?
                            .into_iter()
                            .filter_map(|(when, value)| match value {
                                StructuralValue::Flag(value) => Some((when, *value)),
                                _ => None,
                            })
                            .collect::<Vec<_>>();
                        self.contents
                            .record(&mut state.guards, position.clone(), point, values)
                            .map_err(publication_error)?;
                    }
                    StructuralField::Region => {
                        let values = values
                            .guarded_values(&mut state.guards, present)
                            .map_err(guard_error)?
                            .into_iter()
                            .filter_map(|(when, value)| match value {
                                StructuralValue::Region(Some(value)) => Some((when, value.clone())),
                                _ => None,
                            })
                            .collect::<Vec<_>>();
                        self.ownership_regions
                            .record(&mut state.guards, position.clone(), point, values)
                            .map_err(publication_error)?;
                    }
                    StructuralField::Opaque => self
                        .opaque
                        .record(&mut state.guards, position.clone(), point, [(flags, ())])
                        .map_err(publication_error)?,
                    StructuralField::Insertion(selection) => {
                        let values = values
                            .guarded_values(&mut state.guards, present)
                            .map_err(guard_error)?
                            .into_iter()
                            .filter_map(|(when, value)| match value {
                                StructuralValue::Insertion(Some(value)) => Some((when, *value)),
                                _ => None,
                            })
                            .collect::<Vec<_>>();
                        self.insertions
                            .record(
                                &mut state.guards,
                                (position.clone(), selection),
                                point,
                                values,
                            )
                            .map_err(publication_error)?;
                    }
                    StructuralField::Storage => {}
                    StructuralField::Resource(region) => {
                        let members = values.guarded_values(&mut state.guards, present).map_err(guard_error)?
                            .into_iter().filter_map(|(when, value)| match value {
                                StructuralValue::Resource(Some(member)) => Some((when, member.clone())), _ => None,
                            }).collect::<Vec<_>>();
                        self.memberships.record(&mut state.guards, (position.clone(), region), point, members).map_err(publication_error)?;
                    }
                }
            }
        }
        for key @ (namespace, node) in operands {
            self.known_operands.insert(key);
            let mut projections = vec![];
            let mut receiver_regions = vec![];
            let mut receiver_positions = vec![];
            let mut receiver_storage = vec![];
            if let Some(start) = state
                .frames
                .iter()
                .position(|frame| frame.activation == namespace)
            {
                let end = state.frames[start + 1..]
                    .iter()
                    .position(|frame| frame.call_boundary)
                    .map_or(state.frames.len(), |index| start + 1 + index);
                let scope = state.activation_live_when(namespace).map_err(invalid)?;
                if let Some(declaration) = state.frames[start..end]
                    .iter()
                    .find(|frame| frame.projections.contains_key(&node))
                    .map(|frame| frame.activation)
                {
                    let live = state.activation_live_when(declaration).map_err(invalid)?;
                    let permitted = state.guards.and(scope, live).map_err(guard_error)?;
                    let values = state.frames[start..end]
                        .iter()
                        .rev()
                        .find_map(|frame| frame.projections.get(&node))
                        .unwrap()
                        .clone();
                    projections = values
                        .guarded_values(&mut state.guards, permitted)
                        .map_err(guard_error)?
                        .into_iter()
                        .filter_map(|(when, value)| value.map(|value| (when, value)))
                        .collect();
                }
                if let Some(declaration) = state.frames[start..end]
                    .iter()
                    .find(|frame| frame.receivers.contains_key(&node))
                    .map(|frame| frame.activation)
                {
                    let live = state.activation_live_when(declaration).map_err(invalid)?;
                    let permitted = state.guards.and(scope, live).map_err(guard_error)?;
                    let saved = state.frames[start..end]
                        .iter()
                        .rev()
                        .find_map(|frame| frame.receivers.get(&node))
                        .unwrap()
                        .clone();
                    let permitted = state
                        .guards
                        .and(permitted, saved.when)
                        .map_err(guard_error)?;
                    receiver_regions = saved
                        .regions
                        .guarded_values(&mut state.guards, permitted)
                        .map_err(guard_error)?
                        .into_iter()
                        .filter_map(|(when, value)| value.clone().map(|value| (when, value)))
                        .collect();
                    receiver_positions = saved
                        .positions
                        .guarded_values(&mut state.guards, permitted)
                        .map_err(guard_error)?
                        .into_iter()
                        .filter_map(|(when, value)| value.clone().map(|value| (when, value)))
                        .collect();
                    receiver_storage = saved
                        .storage
                        .guarded_values(&mut state.guards, permitted)
                        .map_err(guard_error)?
                        .into_iter()
                        .filter_map(|(when, value)| value.map(|value| (when, value)))
                        .collect();
                }
            }
            self.projections
                .record(&mut state.guards, key, point, projections)
                .map_err(publication_error)?;
            self.receiver_regions
                .record(&mut state.guards, key, point, receiver_regions)
                .map_err(publication_error)?;
            self.receiver_positions
                .record(&mut state.guards, key, point, receiver_positions)
                .map_err(publication_error)?;
            self.receiver_storage
                .record(&mut state.guards, key, point, receiver_storage)
                .map_err(publication_error)?;
        }
        for (namespace, slot) in slots {
            self.known_slots.insert((namespace, slot));
            let scope = state.activation_live_when(namespace).map_err(invalid)?;
            let mut values = vec![];
            let mut phases = vec![];
            if let Some((operands, permitted)) = Self::slot_at(state, namespace, slot)? {
                let permitted = state.guards.and(scope, permitted).map_err(guard_error)?;
                for (when, value) in operands
                    .guarded_values(&mut state.guards, permitted)
                    .map_err(guard_error)?
                {
                    match value {
                        SlotValue::Constant(value) => {
                            values.push((when, SavedSlotValue::Constant(*value)));
                            phases.push((when, SavedSlotPhase::Constant));
                        }
                        SlotValue::Owned(label) => {
                            self.label_slots
                                .entry(*label)
                                .or_default()
                                .insert((namespace, slot));
                            if let Some(bindings) = state.binding(*label).cloned() {
                                for (under, binding) in bindings
                                    .guarded_values(&mut state.guards, when)
                                    .map_err(guard_error)?
                                {
                                    phases.push((
                                        under,
                                        match binding {
                                            EncounteredBinding::Position { .. } => {
                                                SavedSlotPhase::Position
                                            }
                                            EncounteredBinding::Ended => SavedSlotPhase::Ended,
                                            EncounteredBinding::Consumed => {
                                                SavedSlotPhase::Consumed
                                            }
                                            EncounteredBinding::Absent => SavedSlotPhase::Absent,
                                        },
                                    ));
                                    if let EncounteredBinding::Position { position, .. } = binding {
                                        let present = state
                                            .position_present_when(position)
                                            .map_err(invalid)?;
                                        let under = state
                                            .guards
                                            .and(under, present)
                                            .map_err(guard_error)?;
                                        self.sources
                                            .entry(position.clone())
                                            .or_default()
                                            .insert((namespace, slot));
                                        values
                                            .push((under, SavedSlotValue::Owned(position.clone())));
                                    }
                                }
                            } else {
                                phases.push((when, SavedSlotPhase::Absent));
                            }
                        }
                        SlotValue::Vacant => {}
                    }
                }
            }
            self.declarations
                .record(&mut state.guards, (namespace, slot), point, phases)
                .map_err(publication_error)?;
            self.slots
                .record(&mut state.guards, (namespace, slot), point, values)
                .map_err(publication_error)?;
        }
        Ok(point)
    }
    pub fn last_point(&self) -> Option<StoragePointId> {
        self.points.last().map(|point| point.id)
    }
    pub fn change_count(&self) -> usize {
        self.projections.change_count()
            + self.receiver_regions.change_count()
            + self.receiver_positions.change_count()
            + self.receiver_storage.change_count()
            + self.scopes.change_count()
            + self.slots.change_count()
            + self.declarations.change_count()
            + self.initializing.change_count()
            + self.ownership_regions.change_count()
            + self.opaque.change_count()
            + self.insertions.change_count()
            + self.storage.change_count()
            + self.bounds.change_count()
            + self.initialized.change_count()
            + self.active.change_count()
            + self.available.change_count()
            + self.read.change_count()
            + self.predecessor.change_count()
            + self.children.change_count()
            + self.memberships.change_count()
            + self.alternatives.change_count()
            + self.constants.change_count()
            + self.lengths.change_count()
            + self.incoming.change_count()
            + self.contents.change_count()
            + self.booleans.change_count()
            + self.tags.change_count()
    }
    pub fn finish(self, guards: GuardProof) -> RecordedResourceProof {
        RecordedResourceProof {
            guards,
            points: self.points,
            scopes: self.scopes,
            slots: self.slots,
            declarations: self.declarations,
            initializing: self.initializing,
            ownership_regions: self.ownership_regions,
            opaque: self.opaque,
            insertions: self.insertions,
            projections: self.projections,
            receiver_regions: self.receiver_regions,
            receiver_positions: self.receiver_positions,
            receiver_storage: self.receiver_storage,
            storage: self.storage,
            storage_positions: self.storage_positions,
            sources: self.sources,
            named_positions: self.named_positions,
            descendants: self.descendants,
            bounds: self.bounds,
            initialized: self.initialized,
            active: self.active,
            available: self.available,
            read: self.read,
            predecessor: self.predecessor,
            children: self.children,
            memberships: self.memberships,
            alternatives: self.alternatives,
            constants: self.constants,
            lengths: self.lengths,
            incoming: self.incoming,
            contents: self.contents,
            booleans: self.booleans,
            tags: self.tags,
            constant_values: self.constant_values,
            owner_origins: self.owner_origins,
            types: self.types,
        }
    }
}
