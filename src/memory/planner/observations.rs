//! Compile immutable ownership columns into the physical lifetime table once.
//! Consecutive changes are an index into that table. They are never interpreted
//! as executed program order: a CFG edge always compares its actual endpoints.
use super::*;
use crate::ownership::PointMembership;

type Relation = (AddressId, (AddressId, Component));

#[derive(Default)]
struct Delta {
    addresses: Vec<AddressId>,
    parents: Vec<Relation>,
}

#[derive(Default)]
pub(super) struct Observations {
    pub(super) storage: PhysicalLifetimes,
    points: HashMap<StoragePointId, MemoryPointId>,
    changes: Vec<Delta>,
    pins: BTreeMap<AddressId, PointMembership>,
}

impl Observations {
    pub(super) fn project(pass: &mut Pass<'_>) -> Self {
        let _span = crate::timing::Span::new("memory.project");
        let proof = &pass.body.proof;
        let mut points = pass.lifetime_points.clone();
        for (i, step) in proof.steps.iter().enumerate() {
            if pass.own[i] && (!step.actions.is_empty() || !step.endings.is_empty()) {
                points.push(step.before);
                points.extend(after_points(step));
            }
        }
        points.sort_unstable_by_key(|p| p.ordinal());
        points.dedup();

        let mut held = BTreeMap::<ScopeInstance, BTreeSet<AddressId>>::new();
        for (&address, birth) in &pass.births {
            if let Some(frame) = birth.call_frame {
                held.entry(frame).or_default().insert(address);
            }
        }
        for (&address, frames) in &pass.hold_frames {
            for &frame in frames {
                held.entry(frame).or_default().insert(address);
            }
        }
        let mut index = Self::default();
        let mut previous_live = BTreeSet::new();
        let mut previous_parents = BTreeSet::new();
        proof
            .storage
            .visit_positions(&points, |point, mut live, parents| {
                let at = index.changes.len();
                for address in proof.storage.pins(point) {
                    live.insert(address);
                    index.pins.entry(address).or_default().add(at);
                }
                // Optional call frames can hold a resource even when the frame
                // isn't part of the guaranteed lexical ancestry.
                for (frame, addresses) in &held {
                    if proof
                        .storage
                        .has_scope(frame.scope, frame.activation, point)
                    {
                        live.extend(addresses);
                    }
                }
                let delta = Delta {
                    addresses: live.symmetric_difference(&previous_live).copied().collect(),
                    parents: parents
                        .symmetric_difference(&previous_parents)
                        .copied()
                        .collect(),
                };
                if proof.storage.is_runtime_observation(point) {
                    for &(address, parent) in &parents {
                        pass.parents.entry(address).or_default().insert(parent);
                    }
                }
                let saved = index.storage.record_iter(
                    &frames(&proof.storage, point),
                    live.iter().copied(),
                    parents.iter().copied(),
                );
                index.points.insert(point, saved);
                index.changes.push(delta);
                previous_live = live;
                previous_parents = parents;
            });
        index
    }

    pub(super) fn lookup(&self, point: StoragePointId) -> Option<MemoryPointId> {
        self.points.get(&point).copied()
    }

    pub(super) fn id(&self, point: StoragePointId) -> MemoryPointId {
        self.points[&point]
    }

    pub(super) fn frames(&self, point: StoragePointId) -> Vec<ScopeInstance> {
        self.storage.scopes(self.id(point))
    }

    pub(super) fn pins(&self, point: StoragePointId) -> BTreeSet<AddressId> {
        let id = self.id(point);
        self.pins
            .iter()
            .filter_map(|(&a, membership)| membership.contains(id.0).then_some(a))
            .collect()
    }

    fn between(&self, before: StoragePointId, after: StoragePointId) -> &[Delta] {
        let a = self.id(before).0;
        let b = self.id(after).0;
        &self.changes[a.min(b) + 1..b.max(a) + 1]
    }

    pub(super) fn touched(
        &self,
        before: StoragePointId,
        after: StoragePointId,
    ) -> impl Iterator<Item = AddressId> + '_ {
        self.between(before, after)
            .iter()
            .flat_map(|d| d.addresses.iter().copied())
    }

    pub(super) fn linked(
        &self,
        before: StoragePointId,
        after: StoragePointId,
    ) -> BTreeSet<Relation> {
        self.between(before, after)
            .iter()
            .flat_map(|d| d.parents.iter().copied())
            .filter(|&relation| {
                self.storage.has_link(self.id(after), relation)
                    && !self.storage.has_link(self.id(before), relation)
            })
            .collect()
    }
}
