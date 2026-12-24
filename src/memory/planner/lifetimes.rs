//! Physical intervals produced by flow mutations. The delta index narrows
//! edge queries. Only the two actual endpoints determine a release or link.
use super::*;
use crate::ownership::PointMembership;

pub(super) type Relation = (AddressId, (AddressId, Component));

#[derive(Default)]
struct Delta {
    addresses: Vec<AddressId>,
    parents: Vec<Relation>,
}

#[derive(Default)]
pub(super) struct Lifetimes {
    pub(super) storage: PhysicalLifetimes,
    points: HashMap<StoragePointId, MemoryPointId>,
    changes: Vec<Delta>,
    pins: BTreeMap<AddressId, PointMembership>,
    activations: HashMap<ActivationId, Vec<StoragePointId>>,
}

impl Lifetimes {
    pub(super) fn begin(
        &mut self,
        point: StoragePointId,
        scopes: Option<&[ScopeInstance]>,
        activations: &[ActivationId],
        addresses: Vec<AddressId>,
        parents: Vec<Relation>,
    ) {
        for &activation in activations {
            self.activations.entry(activation).or_default().push(point);
        }
        let at = self.storage.begin_point(scopes);
        assert!(self.points.insert(point, at).is_none());
        self.changes.push(Delta { addresses, parents });
    }

    pub(super) fn pin_interval(&mut self, address: AddressId, start: usize, end: usize) {
        self.pins
            .entry(address)
            .or_default()
            .append_interval(start, end);
    }

    /// An output can select a construction in a previously visited frame.
    /// Extend only that activation's memberships. An optional frame must be
    /// possible at the point, even when absent from guaranteed ancestry.
    pub(super) fn hold(
        &mut self,
        storage: &GuardedStorage,
        frame: ScopeInstance,
        addresses: &BTreeSet<AddressId>,
    ) {
        let Some(points) = self.activations.get(&frame.activation) else {
            return;
        };
        for &point in points {
            if !storage.has_scope(frame.scope, frame.activation, point) {
                continue;
            }
            let at = self.points[&point].0;
            for &address in addresses {
                if self.storage.extend_live(at, address) {
                    self.changes[at].addresses.push(address);
                    if let Some(next) = self.changes.get_mut(at + 1) {
                        next.addresses.push(address);
                    }
                }
            }
        }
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
