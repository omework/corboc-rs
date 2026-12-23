//! Whole wrapper consumption or temporary component acquisition. The wrapper's
//! clean runs once before extraction; remaining contents use the same finalizer.
use super::access::{guard_error, invalid};
use super::*;
use crate::types::{ParameterContract, Type};
use std::collections::{BTreeMap, VecDeque};

#[derive(Debug)]
enum Phase {
    Clean,
    CallClean,
    Extract,
    Remaining,
}
#[derive(Debug)]
struct Wrapper {
    position: OwnershipPosition,
    when: GuardId,
    phase: Phase,
    finalizer: Option<EvolvingFinalization>,
}
#[derive(Debug)]
pub enum UnpackEvent {
    Effect(FinalizationEvent),
    Done {
        value: ConditionalFact<Option<OwnershipPosition>>,
        continuing: GuardId,
    },
}
#[derive(Debug)]
pub struct EvolvingUnpack {
    actions: VecDeque<EvolvingAction>,
    wrappers: Vec<Wrapper>,
    destinations: BTreeMap<Component, ConditionalFact<Option<LabelId>>>,
    live: GuardId,
    value: ConditionalFact<Option<OwnershipPosition>>,
    waiting: Option<(GuardId, ActivationId)>,
}
impl EvolvingUnpack {
    pub fn resume(
        &mut self,
        state: &mut EvolvingScopeState,
        continuing: GuardId,
    ) -> Result<(), ValidationError> {
        if let Some((when, activation)) = self.waiting {
            if activation != state.activation()
                || !state
                    .guards
                    .implies(continuing, when)
                    .map_err(guard_error)?
            {
                return Err(ValidationError::ImplementationGap(
                    "unpack cleanup did not resume its calling scope/guard".into(),
                ));
            }
            let other = state.guards.not(when).map_err(guard_error)?;
            let other = state.guards.and(self.live, other).map_err(guard_error)?;
            self.live = state.guards.or(other, continuing).map_err(guard_error)?;
            self.waiting = None;
            return Ok(());
        }
        self.wrappers
            .last_mut()
            .and_then(|w| w.finalizer.as_mut())
            .ok_or_else(|| {
                ValidationError::ImplementationGap("unpack has no suspended cleanup".into())
            })?
            .resume(state, continuing)
    }
    pub fn next(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        effects: &EffectTable,
    ) -> Result<UnpackEvent, ValidationError> {
        if self.waiting.is_some() {
            return Err(ValidationError::ImplementationGap(
                "unpack cleanup has not resumed".into(),
            ));
        }
        loop {
            if let Some(action) = self.actions.pop_front() {
                return Ok(UnpackEvent::Effect(FinalizationEvent::Action(action)));
            }
            let Some(wrapper) = self.wrappers.last_mut() else {
                state.set_reachable(self.live).map_err(invalid)?;
                return Ok(UnpackEvent::Done {
                    value: self.value.clone(),
                    continuing: self.live,
                });
            };
            let when = state
                .guards
                .and(wrapper.when, self.live)
                .map_err(guard_error)?;
            if state.guards.is_false(when).map_err(guard_error)? {
                self.wrappers.pop();
                continue;
            }
            state.set_reachable(when).map_err(invalid)?;
            match wrapper.phase {
                Phase::Clean => {
                    wrapper.phase = Phase::CallClean;
                    let action = engine.evolving_action(
                        state,
                        ActionKind::Clean,
                        ConditionalFact::known(Some(wrapper.position.clone())),
                    )?;
                    return Ok(UnpackEvent::Effect(FinalizationEvent::Action(action)));
                }
                Phase::CallClean => {
                    wrapper.phase = Phase::Extract;
                    if let Some(event) =
                        engine.evolving_cleanup_request(state, effects, &wrapper.position)?
                    {
                        self.waiting = Some((when, state.activation()));
                        return Ok(UnpackEvent::Effect(event));
                    }
                }
                Phase::Extract => {
                    let label = engine
                        .ids
                        .owner_label(wrapper.position.owner)
                        .ok_or_else(|| ValidationError::DanglingTarget(wrapper.position.clone()))?;
                    for (&component, destinations) in &self.destinations {
                        for (under, destination) in destinations
                            .guarded_values(&mut state.guards, when)
                            .map_err(guard_error)?
                        {
                            let Some(destination) = destination else {
                                continue;
                            };
                            state.set_reachable(under).map_err(invalid)?;
                            let source = Region::whole(label).component(component);
                            let moved =
                                engine.move_evolving_component(state, &source, *destination)?;
                            if self
                                .destinations
                                .first_key_value()
                                .is_some_and(|(first, _)| *first == component)
                            {
                                self.value = ConditionalFact::select(
                                    &state.guards,
                                    under,
                                    &moved.value,
                                    &self.value,
                                )
                                .map_err(guard_error)?;
                            }
                            self.actions.extend(moved.actions);
                        }
                    }
                    state.set_reachable(when).map_err(invalid)?;
                    wrapper.finalizer = Some(
                        engine
                            .finalize_evolving_remaining_children(state, wrapper.position.clone()),
                    );
                    wrapper.phase = Phase::Remaining;
                }
                Phase::Remaining => {
                    match wrapper
                        .finalizer
                        .as_mut()
                        .unwrap()
                        .next(engine, state, effects)?
                    {
                        FinalizationEvent::Done { continuing } => {
                            let other = state.guards.not(wrapper.when).map_err(guard_error)?;
                            let other = state.guards.and(self.live, other).map_err(guard_error)?;
                            self.live = state.guards.or(other, continuing).map_err(guard_error)?;
                            self.wrappers.pop();
                        }
                        event => return Ok(UnpackEvent::Effect(event)),
                    }
                }
            }
        }
    }
}
impl Engine<'_> {
    pub fn begin_unpack_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
        destinations: &BTreeMap<Component, LabelId>,
    ) -> Result<EvolvingUnpack, ValidationError> {
        self.begin_unpack_fields_evolving(
            state,
            &ConditionalFact::known(Some(source.clone())),
            destinations,
        )
    }
    pub fn begin_unpack_fields_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &ConditionalFact<Option<Region>>,
        destinations: &BTreeMap<Component, LabelId>,
    ) -> Result<EvolvingUnpack, ValidationError> {
        let destinations = destinations
            .iter()
            .map(|(&component, &label)| (component, ConditionalFact::known(Some(label))))
            .collect();
        self.begin_unpack_selection_evolving(state, source, &destinations)
    }
    pub(super) fn begin_unpack_selection_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &ConditionalFact<Option<Region>>,
        destinations: &BTreeMap<Component, ConditionalFact<Option<LabelId>>>,
    ) -> Result<EvolvingUnpack, ValidationError> {
        let when = state.reachable();
        if state.guards.is_false(when).map_err(guard_error)? {
            return Ok(EvolvingUnpack {
                actions: VecDeque::new(),
                wrappers: vec![],
                destinations: destinations.clone(),
                live: when,
                value: ConditionalFact::known(None),
                waiting: None,
            });
        }
        for (_, source) in source
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            if source.as_ref().is_none_or(|source| !source.path.is_empty()) {
                return Err(ValidationError::RootRequired);
            }
        }
        self.evolving_transaction(state, |engine, state| {
            let sources = engine.resolve_evolving_regions(state, source, false)?;
            let storage = engine.evolving_storage(state, &sources, when)?;
            let ty = engine.evolving_storage_type(state, &storage, when)?;
            if !matches!(
                engine.types.get(ty),
                Some(
                    Type::Tuple(_)
                        | Type::Enum { .. }
                        | Type::Callable(_)
                        | Type::Future(_)
                        | Type::Partial { .. }
                )
            ) {
                return Err(ValidationError::ImplementationGap(
                    "unpack requires a structural aggregate or acquisition group".into(),
                ));
            }
            for (&component, labels) in destinations {
                for (under, label) in labels
                    .guarded_values(&mut state.guards, when)
                    .map_err(guard_error)?
                {
                    let Some(label) = label else { continue };
                    state.set_reachable(under).map_err(invalid)?;
                    engine.evolving_destination(state, *label)?;
                    let child = source
                        .map(|source| source.as_ref().map(|source| source.component(component)));
                    engine.resolve_evolving_regions(state, &child, false)?;
                }
            }
            state.set_reachable(when).map_err(invalid)?;
            let mut temporary = state.guards.falsehood();
            let mut wrappers = vec![];
            for (under, position) in sources
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let position = position.as_ref().unwrap();
                let opaque = state
                    .structural_flag(position, StructuralField::Opaque)
                    .map_err(invalid)?;
                let opaque = state.guards.and(under, opaque).map_err(guard_error)?;
                if !state.guards.is_false(opaque).map_err(guard_error)? {
                    return Err(ValidationError::ImplementationGap(
                        "unpacking recursive storage requires a represented structural layer"
                            .into(),
                    ));
                }
                let mut borrowed = state.guards.falsehood();
                for (region_when, region) in state
                    .structural(position, StructuralField::Region)
                    .guarded_values(&mut state.guards, under)
                    .map_err(guard_error)?
                {
                    let StructuralValue::Region(Some(region)) = region else {
                        return Err(ValidationError::DanglingTarget(position.clone()));
                    };
                    let root = state
                        .stack(region)
                        .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?;
                    let predecessor = state
                        .stacks
                        .predecessor(&mut state.guards, root, position, region_when)
                        .map_err(|e| invalid(e.into()))?;
                    let has_predecessor = predecessor
                        .predicate(&mut state.guards, |p| *p != ConditionalTop::Empty)
                        .map_err(guard_error)?;
                    let borrowed_here = state
                        .guards
                        .and(region_when, has_predecessor)
                        .map_err(guard_error)?;
                    borrowed = state
                        .guards
                        .or(borrowed, borrowed_here)
                        .map_err(guard_error)?;
                }
                temporary = state.guards.or(temporary, borrowed).map_err(guard_error)?;
                let owned = state.guards.not(borrowed).map_err(guard_error)?;
                let owned = state.guards.and(under, owned).map_err(guard_error)?;
                if !state.guards.is_false(owned).map_err(guard_error)? {
                    wrappers.push(Wrapper {
                        position: position.clone(),
                        when: owned,
                        phase: Phase::Clean,
                        finalizer: None,
                    });
                }
            }
            let mut value = ConditionalFact::known(None);
            let mut actions = VecDeque::new();
            if !state.guards.is_false(temporary).map_err(guard_error)? {
                state.set_reachable(temporary).map_err(invalid)?;
                for (&component, labels) in destinations {
                    for (under, destination) in labels
                        .guarded_values(&mut state.guards, temporary)
                        .map_err(guard_error)?
                    {
                        let Some(destination) = destination else {
                            continue;
                        };
                        for (under, source) in source
                            .guarded_values(&mut state.guards, under)
                            .map_err(guard_error)?
                        {
                            state.set_reachable(under).map_err(invalid)?;
                            let borrowed = engine.transfer_evolving(
                                state,
                                &source.as_ref().unwrap().component(component),
                                *destination,
                                ParameterContract {
                                    retain: false,
                                    read: false,
                                    send: false,
                                },
                            )?;
                            if destinations
                                .first_key_value()
                                .is_some_and(|(first, _)| *first == component)
                            {
                                value = ConditionalFact::select(
                                    &state.guards,
                                    under,
                                    &borrowed.value,
                                    &value,
                                )
                                .map_err(guard_error)?;
                            }
                            actions.extend(borrowed.actions);
                        }
                    }
                }
            }
            state.set_reachable(when).map_err(invalid)?;
            Ok(EvolvingUnpack {
                actions,
                wrappers,
                destinations: destinations.clone(),
                live: when,
                value,
                waiting: None,
            })
        })
    }

    fn move_evolving_component(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &Region,
        destination: LabelId,
    ) -> Result<EvolvingTransition, ValidationError> {
        self.evolving_transaction(state, |engine, state| {
            engine.evolving_destination(state, destination)?;
            let sources = engine.resolve_evolving(state, source, false)?;
            let when = state.reachable();
            let mut value = ConditionalFact::known(None);
            let mut binding = ConditionalFact::known(EncounteredBinding::Absent);
            for (under, position) in sources
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let position = position.as_ref().unwrap();
                let storage = engine.evolving_storage(
                    state,
                    &ConditionalFact::known(Some(position.clone())),
                    under,
                )?;
                for (storage_when, address) in storage
                    .guarded_values(&mut state.guards, under)
                    .map_err(guard_error)?
                {
                    let address =
                        address.ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?;
                    state.set_reachable(storage_when).map_err(invalid)?;
                    let read = state
                        .position_read_when(position, engine.ids, engine.types)
                        .map_err(invalid)?;
                    let new = engine
                        .ids
                        .owner_position(state.scope(), destination, address)?;
                    state
                        .register_owner_origin(new.owner, state.activation())
                        .map_err(invalid)?;
                    engine.move_into_evolving_position(state, position, &new)?;
                    let mut facts = state.position(&new).unwrap().clone();
                    facts.read = read;
                    state.update_position(new.clone(), facts).map_err(invalid)?;
                    let region = state
                        .structural(&new, StructuralField::Region)
                        .map(|r| match r {
                            StructuralValue::Region(Some(region)) => EncounteredBinding::Position {
                                position: new.clone(),
                                region: region.clone(),
                            },
                            _ => EncounteredBinding::Absent,
                        });
                    binding =
                        ConditionalFact::select(&state.guards, storage_when, &region, &binding)
                            .map_err(guard_error)?;
                    value = ConditionalFact::select(
                        &state.guards,
                        storage_when,
                        &ConditionalFact::known(Some(new)),
                        &value,
                    )
                    .map_err(guard_error)?;
                    let (&component, parent_path) = position
                        .path
                        .split_last()
                        .ok_or(ValidationError::RootRequired)?;
                    let mut parent = position.clone();
                    parent.path = parent_path.to_vec();
                    state
                        .update_structural(
                            parent,
                            StructuralField::Child(component),
                            ConditionalFact::known(StructuralValue::Flag(false)),
                        )
                        .map_err(invalid)?;
                }
            }
            state.set_reachable(when).map_err(invalid)?;
            state.declare(destination, binding).map_err(invalid)?;
            let mut action = engine.evolving_action(state, ActionKind::Move, value.clone())?;
            action.related = sources;
            Ok(EvolvingTransition {
                value,
                actions: vec![action],
            })
        })
    }
}
