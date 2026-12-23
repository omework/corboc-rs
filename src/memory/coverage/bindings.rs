//! One working set per body. Only current answers live here. The published
//! coverage table still stores independent, compressed location memberships.
use super::*;
use crate::ownership::{GuardedCoverageOperand, OwnershipIdentities};

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Binding {
    pub operand: GuardedCoverageOperand,
    pub symbol: Option<crate::symbol::SymbolId>,
    pub storage: Vec<Result<AddressId, AddressError>>,
}

type Key = (ActivationId, SlotId);

pub(super) struct Bindings {
    edits: Vec<Option<BTreeSet<Key>>>,
    children: BTreeMap<OwnershipPosition, Vec<Component>>,
    current: HashMap<Key, Vec<Binding>>,
    projections: HashMap<ActivationId, Vec<NodeId>>,
    point: Option<StoragePointId>,
}

impl Bindings {
    pub fn new(state: &BindingState<'_>) -> Self {
        let mut projections = HashMap::<_, Vec<_>>::new();
        for &(namespace, node) in state.projections.keys() {
            projections.entry(namespace).or_default().push(node);
        }
        Self {
            projections,
            edits: state.storage.binding_edits(),
            children: state.component_index(),
            current: HashMap::new(),
            point: None,
        }
    }

    pub fn projections(&self, namespace: ActivationId) -> &[NodeId] {
        self.projections
            .get(&namespace)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// The flow visitor can resume an earlier point after checking a child.
    /// Crossed edits invalidate in either direction, including skipped points.
    pub fn seek(&mut self, state: &BindingState<'_>, point: StoragePointId) {
        let Some(last) = self.point.replace(point) else {
            return;
        };
        let (a, b) = (last.ordinal(), point.ordinal());
        let prior = &state.points[a];
        let next = &state.points[b];
        if prior.namespace != next.namespace
            || prior.source.when != next.source.when
            || prior.source.activation != next.source.activation
            || prior.source.body != next.source.body
            || prior.source.calls != next.source.calls
            || prior.source.mode != next.source.mode
            || prior.runtime != next.runtime
        {
            self.current.clear();
            return;
        }
        for at in a.min(b) + 1..=a.max(b) {
            let Some(changes) = &self.edits[at] else {
                self.current.clear();
                break;
            };
            for key in changes {
                self.current.remove(key);
            }
        }
    }

    pub fn get(
        &mut self,
        state: &BindingState<'_>,
        slot: SlotId,
        ids: &OwnershipIdentities,
        types: &crate::types::TypeTable,
        timings: &AddressProfile,
    ) -> Result<&[Binding], MemoryErrorKind> {
        use std::collections::hash_map::Entry;
        let point = self.point.expect("binding cursor positioned before lookup");
        let key = (state.points[point.ordinal()].namespace, slot);
        let resolve = || {
            let operands = state
                .coverage_for_slot(slot, point, ids, types, &self.children, timings)
                .map_err(|e| {
                    MemoryErrorKind::MissingEvidence(format!("invalid saved coverage: {e:?}"))
                })?;
            operands
                .into_iter()
                .map(|operand| Binding::resolve(operand, state, point, ids, timings))
                .collect::<Result<Vec<_>, _>>()
        };
        match self.current.entry(key) {
            Entry::Occupied(entry) => {
                let _hit = timings.start(Phase::BindingHits);
                #[cfg(test)]
                assert_eq!(
                    entry.get(),
                    &resolve()?,
                    "stale binding at {point:?} for {key:?}"
                );
                Ok(entry.into_mut())
            }
            Entry::Vacant(entry) => Ok(entry.insert(resolve()?)),
        }
    }
}

impl Binding {
    fn resolve(
        coverage: GuardedCoverageOperand,
        bindings: &BindingState<'_>,
        point: StoragePointId,
        ids: &OwnershipIdentities,
        timings: &AddressProfile,
    ) -> Result<Self, MemoryErrorKind> {
        let root = &coverage.root.value;
        let mut storage = Vec::new();
        let symbol = match ids
            .owner_label(root.position.owner)
            .and_then(|label| ids.label_origin(label))
        {
            Some(LabelOrigin::Binding(symbol)) => Some(symbol),
            _ => None,
        };
        if symbol.is_some() {
            let _symbols = timings.start(Phase::Symbols);
            let r = bindings;
            let invalid =
                |e| MemoryErrorKind::MissingEvidence(format!("invalid symbol binding: {e:?}"));
            let when = r.points[point.ordinal()].source.when;
            let available = timings
                .measure(Phase::SymbolAvailability, || {
                    r.available.at(&r.guards, &root.position, point, when)
                })
                .map_err(invalid)?
                .into_iter()
                .map(|(g, _)| g)
                .collect::<Vec<_>>();
            let ready = coverage
                .root
                .condition
                .covered_by(&r.guards, &available)
                .map_err(invalid)?;

            #[cfg(test)]
            {
                let mut expected = Vec::new();
                for (under, &address) in r
                    .storage
                    .at(&r.guards, &root.position, point, when)
                    .map_err(invalid)?
                {
                    if let Some(condition) = coverage
                        .root
                        .condition
                        .and(&r.guards, under)
                        .map_err(invalid)?
                    {
                        expected.push((condition, address));
                    }
                }
                assert_eq!(
                    expected,
                    coverage
                        .root_storage
                        .iter()
                        .map(|binding| (binding.condition.clone(), binding.value))
                        .collect::<Vec<_>>()
                );
            }
            for selected in &coverage.root_storage {
                let address = selected.value;
                let binding = if ready {
                    Ok(address)
                } else {
                    Err(AddressError::Unavailable)
                };
                storage.push(binding);
            }
        }
        Ok(Self {
            operand: coverage,
            symbol,
            storage,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jumps_in_both_directions_preserve_guarded_roots_and_holes() {
        let p = crate::memory::tests::planned(
            "fn inspect(data:[u8],flag:read bool){let value=1;if flag {{let part:=data[1..3];let x=data[4];}}else{let y=data[0];}let after:=data;}",
        );
        let flow = p.execution_flow().unwrap();
        let timings = AddressProfile::default();
        let mut hits = 0;
        let mut changed = 0;
        for body in flow.bodies.values() {
            let state = &body.bindings;
            let mut index = Bindings::new(state);
            let points = body
                .updates
                .visits
                .iter()
                .flat_map(|visit| {
                    std::iter::once(visit.before).chain(visit.endings.iter().map(|&(_, end)| end))
                })
                .collect::<Vec<_>>();
            for &point in points
                .iter()
                .chain(points.iter().rev())
                .chain(points.iter().step_by(3))
            {
                let prior = index.current.len();
                index.seek(state, point);
                changed += prior - index.current.len();
                let namespace = state.points[point.ordinal()].namespace;
                let expected = state
                    .coverage_at(point, &flow.identities, p.types())
                    .unwrap();
                let mut expected = expected.iter();
                for slot in state.slots.position_slots(namespace, point) {
                    hits += usize::from(index.current.contains_key(&(namespace, slot)));
                    for actual in index
                        .get(state, slot, &flow.identities, p.types(), &timings)
                        .unwrap()
                    {
                        assert_eq!(Some(&actual.operand), expected.next());
                    }
                }
                assert!(expected.next().is_none());
            }
        }
        assert!(hits > 0 && changed > 0);
    }
}
