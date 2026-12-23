//! Factored current ownership. Every column uses the same condition domain, so
//! availability, holder identity and restitution cannot choose unrelated arms.
//! Ordinary shared primitives evaluate exact cofactors. Saved cofactor views
//! contain immutable COW metadata, not copies of language values or new owners.
use super::*;
use crate::ast::{NodeId, ScopeId};
use std::collections::{BTreeMap, BTreeSet};

fn malformed(error: ConditionalError) -> ValidationError {
    ValidationError::ImplementationGap(format!("malformed conditional ownership: {error:?}"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionalAcquisition {
    pub holder: CanBe<Option<OwnershipPosition>>,
    pub predecessor: CanBe<Option<RestitutionTarget>>,
}

/// A saved query cache. The acquisition index names the sole conditional
/// restitution record; there is no independently mutable target in this cache.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionalPositionFacts {
    pub availability: CanBe<Availability>,
    pub initialization: CanBe<Option<Initialization>>,
    pub position: CanBe<Option<OwnershipPosition>>,
    pub bounds: CanBe<Option<PositionBounds>>,
    pub stored_read: CanBe<Option<bool>>,
    /// This node's explicit predecessor; inherited restrictions/relationships
    /// remain on ancestor positions and in the conditional owner stack.
    pub acquisition: Option<usize>,
}

/// Exact per-resource columns, including explicit absent entries. A missing
/// conditional owner never falls back to another available ancestor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionalScopeFacts {
    pub scope: CanBe<Option<ScopeId>>,
    pub activation: CanBe<Option<ActivationId>>,
    pub labels: BTreeMap<LabelId, CanBe<Option<AddressId>>>,
    pub owners: BTreeMap<AddressId, CanBe<Option<OwnerStack>>>,
}

/// One shared fact graph at a program point. Per-resource columns produce only
/// the current cofactor view required by the existing transition kernel, with
/// exact identities; no whole PathState alternatives are saved in this graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionalStates {
    domain: ChoiceDomain,
    scopes: Vec<ConditionalScopeFacts>,
    positions: BTreeMap<Place, ConditionalPositionFacts>,
    acquisitions: Vec<ConditionalAcquisition>,
    next_activation: CanBe<ActivationId>,
    constants: CanBe<Shared<BTreeMap<SlotId, (ConstantValue, usize)>>>,
    bindings: CanBe<Shared<BTreeMap<SlotId, LabelId>>>,
    selections: CanBe<Shared<BTreeMap<NodeId, SelectionId>>>,
    projections: CanBe<Shared<BTreeMap<NodeId, Component>>>,
    captured_regions: CanBe<Shared<BTreeMap<NodeId, (Region, OwnershipPosition, AddressId)>>>,
    inputs: CanBe<Shared<Vec<AddressId>>>,
    booleans: CanBe<Shared<BTreeMap<AddressId, u8>>>,
    boolean_snapshots: CanBe<BooleanSnapshots>,
    constant_fields: CanBe<Shared<BTreeMap<AddressId, BTreeMap<usize, ConstantValue>>>>,
    open_captures: CanBe<Shared<BTreeMap<NodeId, Place>>>,
    effects: CanBe<AccessEffects>,
    evidence: CanBe<EffectWitness>,
}

#[derive(Clone)]
struct Observation {
    availability: Availability,
    initialization: Option<Initialization>,
    position: Option<OwnershipPosition>,
    bounds: Option<PositionBounds>,
    read: Option<bool>,
    predecessor: Option<RestitutionTarget>,
}
impl Observation {
    fn unavailable() -> Self {
        Self {
            availability: Availability::Transferred,
            initialization: None,
            position: None,
            bounds: None,
            read: None,
            predecessor: None,
        }
    }
}

fn observe(state: &FlowState, place: &Place) -> Observation {
    let Ok(region) = state.region(place) else {
        return Observation::unavailable();
    };
    let Some(view) = state.path.lookup(region.label) else {
        return Observation::unavailable();
    };
    let Some(stack) = view.owners.map(|v| v.stack) else {
        return Observation::unavailable();
    };
    let Some(owner) = stack.entries().iter().find(|o| o.label() == region.label) else {
        return Observation::unavailable();
    };
    let Some(tree) = owner.tree().at(&region.path) else {
        return Observation::unavailable();
    };
    let active = stack.active().is_some_and(|o| o.id() == owner.id());
    let availability = if active {
        owner
            .tree()
            .effective_availability(&region.path)
            .unwrap_or(Availability::Transferred)
    } else {
        Availability::Transferred
    };
    let mut position = owner.position();
    position.path = region.path;
    Observation {
        availability,
        initialization: Some(tree.initialization()),
        position: Some(position),
        bounds: Some(tree.bounds()),
        read: owner
            .tree()
            .effective_read(&position_path(place, state))
            .ok(),
        predecessor: match tree.possession() {
            Possession::Temporary(target) => Some(target.clone()),
            Possession::Definitive => None,
        },
    }
}
fn position_path(place: &Place, state: &FlowState) -> Vec<Component> {
    state.region(place).map(|p| p.path).unwrap_or_default()
}

impl ConditionalStates {
    pub fn from_states(states: &[FlowState]) -> Result<Self, ConditionalError> {
        Self::in_domain(states, ChoiceDomain::new(states.len())?)
    }
    fn in_domain(states: &[FlowState], domain: ChoiceDomain) -> Result<Self, ConditionalError> {
        if states.len() != domain.case_count() {
            return Err(ConditionalError::WrongCaseCount {
                expected: domain.case_count(),
                actual: states.len(),
            });
        }
        let next_activation = domain.factor(
            &states
                .iter()
                .map(|s| s.path.next_activation_id())
                .collect::<Vec<_>>(),
        )?;
        let mut scopes = vec![];
        let depth = states.iter().map(|s| s.path.scopes().len()).max().unwrap();
        for i in 0..depth {
            let frames: Vec<_> = states.iter().map(|s| s.path.scopes().get(i)).collect();
            let labels: BTreeSet<_> = frames
                .iter()
                .flatten()
                .flat_map(|f| f.ownership().labels().keys().copied())
                .collect();
            let owners: BTreeSet<_> = frames
                .iter()
                .flatten()
                .flat_map(|f| f.ownership().owners().keys().copied())
                .collect();
            scopes.push(ConditionalScopeFacts {
                scope: domain.factor(
                    &frames
                        .iter()
                        .map(|f| f.map(ScopeFrame::scope))
                        .collect::<Vec<_>>(),
                )?,
                activation: domain.factor(
                    &frames
                        .iter()
                        .map(|f| f.map(ScopeFrame::activation))
                        .collect::<Vec<_>>(),
                )?,
                labels: labels
                    .into_iter()
                    .map(|key| {
                        Ok((
                            key,
                            domain.factor(
                                &frames
                                    .iter()
                                    .map(|f| {
                                        f.and_then(|f| f.ownership().labels().get(&key).copied())
                                    })
                                    .collect::<Vec<_>>(),
                            )?,
                        ))
                    })
                    .collect::<Result<_, ConditionalError>>()?,
                owners: owners
                    .into_iter()
                    .map(|key| {
                        Ok((
                            key,
                            domain.factor(
                                &frames
                                    .iter()
                                    .map(|f| {
                                        f.and_then(|f| f.ownership().owners().get(&key).cloned())
                                    })
                                    .collect::<Vec<_>>(),
                            )?,
                        ))
                    })
                    .collect::<Result<_, ConditionalError>>()?,
            });
        }
        let mut places = BTreeSet::new();
        fn children(tree: &OwnershipTree, place: &Place, out: &mut BTreeSet<Place>) {
            out.insert(place.clone());
            for (component, child) in tree.children() {
                children(child, &place.component(*component), out);
            }
        }
        for state in states {
            for (&slot, &label) in &state.bindings {
                let place = Place::whole(slot);
                places.insert(place.clone());
                if let Some(owner) = state
                    .path
                    .lookup(label)
                    .and_then(|v| v.owners)
                    .and_then(|v| v.stack.entries().iter().find(|o| o.label() == label))
                {
                    children(owner.tree(), &place, &mut places);
                }
            }
        }
        let mut positions = BTreeMap::new();
        let mut acquisitions = vec![];
        for place in places {
            let observations: Vec<_> = states.iter().map(|s| observe(s, &place)).collect();
            let position = domain.factor(
                &observations
                    .iter()
                    .map(|o| o.position.clone())
                    .collect::<Vec<_>>(),
            )?;
            let predecessor = domain.factor(
                &observations
                    .iter()
                    .map(|o| o.predecessor.clone())
                    .collect::<Vec<_>>(),
            )?;
            let acquisition = if predecessor.all(Option::is_none) {
                None
            } else {
                let record = ConditionalAcquisition {
                    holder: position.clone(),
                    predecessor,
                };
                let index = acquisitions
                    .iter()
                    .position(|old| old == &record)
                    .unwrap_or_else(|| {
                        let i = acquisitions.len();
                        acquisitions.push(record);
                        i
                    });
                Some(index)
            };
            positions.insert(
                place,
                ConditionalPositionFacts {
                    availability: domain.factor(
                        &observations
                            .iter()
                            .map(|o| o.availability)
                            .collect::<Vec<_>>(),
                    )?,
                    initialization: domain.factor(
                        &observations
                            .iter()
                            .map(|o| o.initialization)
                            .collect::<Vec<_>>(),
                    )?,
                    bounds: domain
                        .factor(&observations.iter().map(|o| o.bounds).collect::<Vec<_>>())?,
                    stored_read: domain
                        .factor(&observations.iter().map(|o| o.read).collect::<Vec<_>>())?,
                    position,
                    acquisition,
                },
            );
        }
        macro_rules! field {
            ($field:ident) => {
                domain.factor(
                    &states
                        .iter()
                        .map(|s| s.facts.$field.clone())
                        .collect::<Vec<_>>(),
                )?
            };
        }
        Ok(Self {
            constants: field!(constants),
            bindings: field!(bindings),
            selections: field!(selections),
            projections: field!(projections),
            captured_regions: field!(captured_regions),
            inputs: field!(inputs),
            booleans: field!(booleans),
            boolean_snapshots: field!(boolean_snapshots),
            constant_fields: field!(constant_fields),
            open_captures: field!(open_captures),
            effects: domain
                .factor(&states.iter().map(|s| s.effects.clone()).collect::<Vec<_>>())?,
            evidence: domain.factor(
                &states
                    .iter()
                    .map(|s| s.evidence.clone())
                    .collect::<Vec<_>>(),
            )?,
            domain,
            scopes,
            positions,
            acquisitions,
            next_activation,
        })
    }
    pub fn domain(&self) -> &ChoiceDomain {
        &self.domain
    }
    pub fn acquisitions(&self) -> &[ConditionalAcquisition] {
        &self.acquisitions
    }
    pub fn position(&self, place: &Place) -> Option<&ConditionalPositionFacts> {
        self.positions.get(place)
    }
    /// Internal cofactor view for the responsible ownership stage. Later stages
    /// use saved checkpoints/conditional facts; they never ask for this operation.
    pub(super) fn case(&self, case: usize) -> Result<FlowState, ConditionalError> {
        let condition = self.domain.condition(case)?;
        macro_rules! field {
            ($field:ident) => {
                self.$field.evaluate(&condition)?.clone()
            };
        }
        // Instantiate only this kernel view from the authoritative per-resource
        // columns. No opaque PathState leaf retains a second set of whole maps
        // for every combination; owner entries and position trees remain shared.
        let mut frames = vec![];
        for frame in &self.scopes {
            let scope = frame.scope.evaluate(&condition)?;
            let activation = frame.activation.evaluate(&condition)?;
            let (Some(scope), Some(activation)) = (scope, activation) else {
                debug_assert!(scope.is_none() && activation.is_none());
                continue;
            };
            let mut ownership = ScopeOwnership::default();
            for (&label, value) in &frame.labels {
                if let Some(address) = value.evaluate(&condition)? {
                    ownership.labels.insert(label, *address);
                }
            }
            for (&address, value) in &frame.owners {
                if let Some(stack) = value.evaluate(&condition)? {
                    ownership.owners.insert(address, stack.clone());
                }
            }
            frames.push(ScopeFrame {
                scope: *scope,
                activation: *activation,
                ownership: ownership.into(),
            });
        }
        Ok(FlowState {
            facts: CurrentOwnership {
                path: PathState {
                    journal: Default::default(),
                    scopes: frames.into(),
                    next_activation: self.next_activation.evaluate(&condition)?.index(),
                },
                constants: field!(constants),
                bindings: field!(bindings),
                selections: field!(selections),
                projections: field!(projections),
                captured_regions: field!(captured_regions),
                inputs: field!(inputs),
                booleans: field!(booleans),
                boolean_snapshots: field!(boolean_snapshots),
                constant_fields: field!(constant_fields),
                open_captures: field!(open_captures),
            },
            effects: field!(effects),
            evidence: field!(evidence),
        })
    }

    /// Apply a common primitive to all cases permitted by a condition. Every
    /// selected case must pass. Failure rolls back identities and publication.
    /// This is a pointwise lifting of Engine::apply, not another validator.
    pub fn apply(
        &self,
        engine: &mut Engine<'_>,
        operation: &Operation,
        condition: &ChoiceCondition,
    ) -> Result<(Self, CanBe<Transition>), ValidationError> {
        if !self.domain.accepts(condition) {
            return Err(malformed(ConditionalError::DifferentDomains));
        }
        if engine.cleanup.is_some() {
            return Err(ValidationError::ImplementationGap(
                "conditional cleanup needs the flow runner's per-case exploration context".into(),
            ));
        }
        let checkpoint = engine.ids.checkpoint();
        let attempt = (|| {
            let mut states = vec![];
            let mut transitions = vec![];
            for case in 0..self.domain.case_count() {
                let selected = self.domain.condition(case).map_err(malformed)?;
                if selected.and(condition).is_none() {
                    continue;
                }
                let mut state = self.case(case).map_err(malformed)?;
                let transition = engine.apply(&mut state.path, operation)?;
                super::flow::record_boolean_effects(&mut state, &transition.actions, engine.types);
                super::flow::record_action_effects(
                    &mut state,
                    &transition.actions,
                    engine.ids,
                    engine.types,
                    None,
                );
                transitions.push(transition);
                states.push(state);
            }
            let domain = self
                .domain
                .restricted(condition)
                .map_err(|error| match error {
                    ConditionalError::UnreachableCondition => {
                        ValidationError::ImpossibleAlternative
                    }
                    other => malformed(other),
                })?;
            let result = Self::in_domain(&states, domain).map_err(malformed)?;
            let transitions = result.domain.factor(&transitions).map_err(malformed)?;
            Ok((result, transitions))
        })();
        if attempt.is_err() {
            engine.ids.rollback(checkpoint);
        } else {
            engine.ids.commit(checkpoint);
        }
        attempt
    }
}
