//! Finite insertion updates ordinary guarded child positions. No separate item
//! debt table, payload relocation, capacity allocator or sequence world exists.
use super::access::{guard_error, invalid};
use super::*;
use crate::types::{ParameterContract, Type};
use std::collections::VecDeque;

#[derive(Debug)]
struct Target {
    position: OwnershipPosition,
    when: GuardId,
    component: Component,
    next: Option<u64>,
}
#[derive(Debug)]
pub struct EvolvingInsertion {
    actions: VecDeque<EvolvingAction>,
    finalizer: Option<EvolvingFinalization>,
    targets: Vec<Target>,
    stored: Option<Region>,
    selection: SelectionId,
    live: GuardId,
    value: ConditionalFact<Option<OwnershipPosition>>,
}
#[derive(Debug)]
pub enum InsertionEvent {
    Effect(FinalizationEvent),
    Done {
        value: ConditionalFact<Option<OwnershipPosition>>,
        continuing: GuardId,
    },
}
impl EvolvingInsertion {
    pub fn resume(
        &mut self,
        state: &mut EvolvingScopeState,
        continuing: GuardId,
    ) -> Result<(), ValidationError> {
        self.finalizer
            .as_mut()
            .ok_or_else(|| {
                ValidationError::ImplementationGap("insertion has no suspended cleanup".into())
            })?
            .resume(state, continuing)
    }
    pub fn next(
        &mut self,
        engine: &mut Engine<'_>,
        state: &mut EvolvingScopeState,
        effects: &EffectTable,
    ) -> Result<InsertionEvent, ValidationError> {
        loop {
            if let Some(action) = self.actions.pop_front() {
                return Ok(InsertionEvent::Effect(FinalizationEvent::Action(action)));
            }
            if let Some(finalizer) = &mut self.finalizer {
                match finalizer.next(engine, state, effects)? {
                    FinalizationEvent::Done { continuing } => {
                        self.live = continuing;
                        self.finalizer = None;
                    }
                    event => return Ok(InsertionEvent::Effect(event)),
                }
                continue;
            }
            if let Some(stored) = self.stored.take() {
                for target in &self.targets {
                    let when = state
                        .guards
                        .and(self.live, target.when)
                        .map_err(guard_error)?;
                    if state.guards.is_false(when).map_err(guard_error)? {
                        continue;
                    }
                    state.set_reachable(when).map_err(invalid)?;
                    let inserted = engine.attach_evolving_insertion(
                        state,
                        &target.position,
                        target.component,
                        target.next,
                        self.selection,
                        &stored,
                    )?;
                    self.value =
                        ConditionalFact::select(&state.guards, when, &inserted.value, &self.value)
                            .map_err(guard_error)?;
                    self.actions.extend(inserted.actions);
                }
                continue;
            }
            state.set_reachable(self.live).map_err(invalid)?;
            return Ok(InsertionEvent::Done {
                value: self.value.clone(),
                continuing: self.live,
            });
        }
    }
}

impl Engine<'_> {
    fn contains_evolving_storage(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
        needle: &ConditionalFact<Option<AddressId>>,
        memo: &mut HashMap<OwnershipPosition, GuardId>,
    ) -> Result<GuardId, ValidationError> {
        if let Some(&known) = memo.get(position) {
            return Ok(known);
        }
        let storage = state
            .structural(position, StructuralField::Storage)
            .map(|v| {
                if let StructuralValue::Storage(a) = v {
                    *a
                } else {
                    None
                }
            });
        let equal = storage
            .bind::<bool, GuardError>(&mut state.guards, |a, _| {
                Ok(needle.map(|b| a.is_some() && a == b))
            })
            .map_err(guard_error)?;
        let mut found = equal
            .predicate(&mut state.guards, |v| *v)
            .map_err(guard_error)?;
        for component in state.child_fields(position) {
            let present = state
                .relevant_child_when(position, component)
                .map_err(invalid)?;
            let mut child = position.clone();
            child.path.push(component);
            let descendant = self.contains_evolving_storage(state, &child, needle, memo)?;
            let descendant = state.guards.and(present, descendant).map_err(guard_error)?;
            found = state.guards.or(found, descendant).map_err(guard_error)?;
        }
        memo.insert(position.clone(), found);
        Ok(found)
    }

    pub fn begin_insertion_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        sequence: &Region,
        item: &Region,
        selection: SelectionId,
    ) -> Result<EvolvingInsertion, ValidationError> {
        self.begin_insertion_fields_evolving(
            state,
            &ConditionalFact::known(Some(sequence.clone())),
            &ConditionalFact::known(Some(item.clone())),
            selection,
        )
    }

    pub fn begin_insertion_fields_evolving(
        &mut self,
        state: &mut EvolvingScopeState,
        sequence: &ConditionalFact<Option<Region>>,
        item: &ConditionalFact<Option<Region>>,
        selection: SelectionId,
    ) -> Result<EvolvingInsertion, ValidationError> {
        let when = state.reachable();
        if state.guards.is_false(when).map_err(guard_error)? {
            return Ok(EvolvingInsertion {
                actions: VecDeque::new(),
                finalizer: None,
                targets: vec![],
                stored: None,
                selection,
                live: when,
                value: ConditionalFact::known(None),
            });
        }
        self.evolving_transaction(state, |engine, state| {
            engine.ids.selection_origin(selection).ok_or_else(|| {
                ValidationError::ImplementationGap("unknown insertion instance".into())
            })?;
            let receivers = engine.resolve_evolving_regions(state, sequence, true)?;
            let receiver_storage = engine.evolving_storage(state, &receivers, when)?;
            let ty = engine.evolving_storage_type(state, &receiver_storage, when)?;
            let Some(Type::Sequence(element)) = engine.types.get(ty) else {
                return Err(ValidationError::ImplementationGap(
                    "append requires sequence storage".into(),
                ));
            };
            let element = *element;
            let mut targets = vec![];
            for (under, receiver) in receivers
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let receiver = receiver.as_ref().unwrap();
                let derived = state
                    .position(receiver)
                    .unwrap()
                    .bounds
                    .clone()
                    .predicate(&mut state.guards, |b| b.derived)
                    .map_err(guard_error)?;
                let derived = state.guards.and(under, derived).map_err(guard_error)?;
                if !state.guards.is_false(derived).map_err(guard_error)? {
                    return Err(ValidationError::Bounds(BoundsError::OutOfBounds));
                }
                let reused = state
                    .structural(receiver, StructuralField::Insertion(selection))
                    .predicate(&mut state.guards, |v| {
                        !matches!(v, StructuralValue::Insertion(None))
                    })
                    .map_err(guard_error)?;
                let reused = state.guards.and(under, reused).map_err(guard_error)?;
                if !state.guards.is_false(reused).map_err(guard_error)? {
                    return Err(ValidationError::ImplementationGap(
                        "insertion selection was reused".into(),
                    ));
                }
                for (length_when, length) in state
                    .structural(receiver, StructuralField::InitializedElements)
                    .guarded_values(&mut state.guards, under)
                    .map_err(guard_error)?
                {
                    let StructuralValue::Count(length) = length else {
                        return Err(ValidationError::ImplementationGap(
                            "invalid sequence length resource".into(),
                        ));
                    };
                    let next = length
                        .map(|n| {
                            n.checked_add(1)
                                .ok_or(ValidationError::Bounds(BoundsError::Overflow))
                        })
                        .transpose()?;
                    let component = length
                        .map(Component::Index)
                        .unwrap_or(Component::Element(selection));
                    let present = state
                        .structural_flag(receiver, StructuralField::Child(component))
                        .map_err(invalid)?;
                    let occupied = state
                        .guards
                        .and(length_when, present)
                        .map_err(guard_error)?;
                    if !state.guards.is_false(occupied).map_err(guard_error)? {
                        return Err(ValidationError::ImplementationGap(
                            "insertion instance already has a stored item".into(),
                        ));
                    }
                    targets.push(Target {
                        position: receiver.clone(),
                        when: length_when,
                        component,
                        next,
                    });
                }
            }
            let items = engine.resolve_evolving_regions(state, item, false)?;
            let item_storage = engine.evolving_storage(state, &items, when)?;
            let actual = engine.evolving_storage_type(state, &item_storage, when)?;
            if actual != element {
                return Err(ValidationError::TypeMismatch {
                    expected: element,
                    actual,
                });
            }
            for target in &targets {
                if let Some(field) = engine.containing_field(&target.position) {
                    state.require_owned_field(field, &items, target.when)?;
                }
            }
            let mut memo = HashMap::new();
            for (under, item) in items
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let cycle = engine.contains_evolving_storage(
                    state,
                    item.as_ref().unwrap(),
                    &receiver_storage,
                    &mut memo,
                )?;
                let cycle = state.guards.and(under, cycle).map_err(guard_error)?;
                if !state.guards.is_false(cycle).map_err(guard_error)? {
                    return Err(ValidationError::OverlappingRegions);
                }
            }
            let label = engine.ids.fresh_label(LabelOrigin::Temporary(
                engine.ids.selection_origin(selection).unwrap(),
            ));
            let mut actions = VecDeque::new();
            for (under, item) in item
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                state.set_reachable(under).map_err(invalid)?;
                let retained = engine.transfer_evolving(
                    state,
                    item.as_ref().unwrap(),
                    label,
                    ParameterContract {
                        retain: true,
                        read: false,
                        send: false,
                    },
                )?;
                actions.extend(retained.actions);
            }
            state.set_reachable(when).map_err(invalid)?;
            let (stored, finalizer) = if engine.is_scalar(actual) {
                let copied = engine.ids.fresh_label(LabelOrigin::Temporary(
                    engine.ids.selection_origin(selection).unwrap(),
                ));
                actions.extend(
                    engine
                        .copy_evolving(state, &Region::whole(label), copied)?
                        .actions,
                );
                let finalizer = engine.begin_finalization_evolving(state, &Region::whole(label))?;
                (Region::whole(copied), Some(finalizer))
            } else {
                (Region::whole(label), None)
            };
            Ok(EvolvingInsertion {
                actions,
                finalizer,
                targets,
                stored: Some(stored),
                selection,
                live: when,
                value: ConditionalFact::known(None),
            })
        })
    }

    fn attach_evolving_insertion(
        &mut self,
        state: &mut EvolvingScopeState,
        receiver: &OwnershipPosition,
        component: Component,
        next: Option<u64>,
        selection: SelectionId,
        stored: &Region,
    ) -> Result<EvolvingTransition, ValidationError> {
        self.evolving_transaction(state, |engine, state| {
            let when = state.reachable();
            let sources = engine.resolve_evolving(state, stored, false)?;
            let mut field = receiver.clone();
            field.path.push(component);
            for (under, source) in sources
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                state.set_reachable(under).map_err(invalid)?;
                engine.move_into_evolving_position(state, source.as_ref().unwrap(), &field)?;
            }
            state.set_reachable(when).map_err(invalid)?;
            let contents = state
                .structural_flag(receiver, StructuralField::SequenceContents)
                .map_err(invalid)?;
            let absent = state.guards.not(contents).map_err(guard_error)?;
            let initial = state.guards.and(when, absent).map_err(guard_error)?;
            let incoming = state.structural(receiver, StructuralField::InitializedElements);
            state.set_reachable(initial).map_err(invalid)?;
            state
                .update_structural(
                    receiver.clone(),
                    StructuralField::IncomingElements,
                    incoming,
                )
                .map_err(invalid)?;
            state.set_reachable(when).map_err(invalid)?;
            for (key, value) in [
                (
                    StructuralField::Child(component),
                    StructuralValue::Flag(true),
                ),
                (
                    StructuralField::SequenceContents,
                    StructuralValue::Flag(true),
                ),
                (
                    StructuralField::InitializedElements,
                    StructuralValue::Count(next),
                ),
                (
                    StructuralField::Insertion(selection),
                    StructuralValue::Insertion(Some(component)),
                ),
            ] {
                state
                    .update_structural(receiver.clone(), key, ConditionalFact::known(value))
                    .map_err(invalid)?;
            }
            let mut facts = state.position(receiver).unwrap().clone();
            facts.bounds = facts.bounds.map(|b| {
                let mut b = *b;
                b.bounds.end = None;
                b
            });
            state
                .update_position(receiver.clone(), facts)
                .map_err(invalid)?;
            let value = ConditionalFact::select(
                &state.guards,
                when,
                &ConditionalFact::known(Some(field)),
                &ConditionalFact::known(None),
            )
            .map_err(guard_error)?;
            let mut moved = engine.evolving_action(state, ActionKind::Move, value.clone())?;
            moved.related = sources;
            let mutated = engine.evolving_action(
                state,
                ActionKind::Mutate,
                ConditionalFact::known(Some(receiver.clone())),
            )?;
            Ok(EvolvingTransition {
                value,
                actions: vec![moved, mutated],
            })
        })
    }
}
