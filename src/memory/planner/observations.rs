//! Evolve physical membership at the current flow coordinate.
//! Consecutive changes are an index into that table. They are never interpreted
//! as executed program order: a CFG edge always compares its actual endpoints.
use super::*;
use crate::ownership::{
    BindingState, GuardId, GuardProof, OwnerId, OwnershipPosition, PointMembership,
};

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
    activations: HashMap<ActivationId, Vec<StoragePointId>>,
}

/// Only the current guarded contributions survive a seek. A position can be
/// present under a different guard than its parent. Keep both until the
/// current observation's reach is known.
#[derive(Default)]
struct Contribution {
    values: Vec<(GuardId, AddressId)>,
    links: Vec<(GuardId, GuardId, Relation)>,
}

/// A held resource may also be present through another position or pin.
/// Only zero crossings change physical membership. Two crossings before
/// the next physical coordinate cancel, including across nonphysical flow boundaries.
struct Members<T> {
    counts: BTreeMap<T, usize>,
    changed: BTreeSet<T>,
}
impl<T: Ord + Copy> Members<T> {
    fn new() -> Self {
        Self {
            counts: BTreeMap::new(),
            changed: BTreeSet::new(),
        }
    }

    fn update(&mut self, key: T, add: bool) {
        let crossed = if add {
            let count = self.counts.entry(key).or_default();
            *count += 1;
            *count == 1
        } else {
            let count = self
                .counts
                .get_mut(&key)
                .expect("current resource contribution");
            *count -= 1;
            if *count == 0 {
                self.counts.remove(&key);
                true
            } else {
                false
            }
        };
        if crossed && !self.changed.insert(key) {
            self.changed.remove(&key);
        }
    }

    fn changes(&mut self) -> Vec<T> {
        std::mem::take(&mut self.changed).into_iter().collect()
    }
}

impl Contribution {
    fn select(
        &self,
        guards: &GuardProof,
        reach: GuardId,
        add: bool,
        live: &mut Members<AddressId>,
        links: &mut Members<Relation>,
    ) {
        for &(when, address) in &self.values {
            if guards.compatible(reach, when).expect("sealed reach") {
                live.update(address, add);
            }
        }
        for &(left, right, link) in &self.links {
            if guards
                .all_compatible(&[reach, left, right])
                .expect("sealed reach")
            {
                links.update(link, add);
            }
        }
    }
}

/// CFG order need not match journal order. Crossing an edit in either
/// direction invalidates that owner. Read the resulting field at the target
/// coordinate, never apply a predecessor's state to a sibling branch.
pub(super) struct Cursor<'a> {
    resources: &'a BindingState<'static>,
    edits: Vec<Vec<OwnerId>>,
    positions: BTreeMap<OwnerId, Vec<&'a OwnershipPosition>>,
    owners: BTreeMap<ActivationId, BTreeSet<OwnerId>>,
    current: BTreeMap<OwnerId, Contribution>,
    point: Option<StoragePointId>,
    live: Members<AddressId>,
    parents: Members<Relation>,
    pins: Vec<AddressId>,
}

impl<'a> Cursor<'a> {
    pub(super) fn new(resources: &'a BindingState<'static>) -> Self {
        let mut positions = BTreeMap::<_, Vec<_>>::new();
        let mut owners = BTreeMap::<_, BTreeSet<_>>::new();
        for p in resources.storage.keys() {
            if let Some(frame) = resources.storage.origin(p.owner) {
                positions.entry(p.owner).or_default().push(p);
                owners.entry(frame).or_default().insert(p.owner);
            }
        }
        Self {
            resources,
            edits: resources.storage.storage_edits(),
            positions,
            owners,
            current: Default::default(),
            point: None,
            live: Members::new(),
            parents: Members::new(),
            pins: vec![],
        }
    }

    fn seek(&mut self, point: StoragePointId) {
        let r = self.resources;
        let old = self.point.replace(point);
        let before = old.map_or(&[][..], |p| r.scopes.scope_candidates(p));
        let after = r.scopes.scope_candidates(point);
        let mut dirty = BTreeSet::new();
        for frame in before
            .iter()
            .filter(|f| !after.contains(f))
            .chain(after.iter().filter(|f| !before.contains(f)))
        {
            if let Some(owners) = self.owners.get(frame) {
                dirty.extend(owners.iter().copied());
            }
        }
        if let Some(old) = old {
            let (a, b) = (old.ordinal(), point.ordinal());
            for changes in &self.edits[a.min(b) + 1..a.max(b) + 1] {
                dirty.extend(changes.iter().copied());
            }
        }
        let reach = r.points[point.ordinal()].source.when;
        let prior = old.map_or(reach, |p| r.points[p.ordinal()].source.when);
        if prior != reach {
            // A guard change reselects existing alternatives without re-reading
            // the stored positions of otherwise unchanged owners.
            for (owner, row) in &self.current {
                if !dirty.contains(owner) {
                    row.select(&r.guards, prior, false, &mut self.live, &mut self.parents);
                    row.select(&r.guards, reach, true, &mut self.live, &mut self.parents);
                }
            }
        }
        for owner in dirty {
            if let Some(row) = self.current.remove(&owner) {
                row.select(&r.guards, prior, false, &mut self.live, &mut self.parents);
            }
            let Some(positions) = self.positions.get(&owner) else {
                continue;
            };
            if !r
                .storage
                .origin(owner)
                .is_some_and(|id| after.contains(&id))
            {
                continue;
            }
            let mut active = BTreeMap::new();
            let mut contribution = Contribution::default();
            for &position in positions {
                let values = r
                    .storage
                    .at(&r.guards, position, point, r.guards.truth())
                    .expect("sealed storage domain");
                if !values.is_empty() {
                    contribution
                        .values
                        .extend(values.iter().map(|&(g, &a)| (g, a)));
                    active.insert(position, values);
                }
            }
            for (position, children) in &active {
                let mut parent = (**position).clone();
                let Some(component) = parent.path.pop() else {
                    continue;
                };
                let Some(values) = active.get(&parent) else {
                    continue;
                };
                for &(child_when, &child) in children {
                    for &(parent_when, &address) in values {
                        if child != address {
                            contribution.links.push((
                                child_when,
                                parent_when,
                                (child, (address, component)),
                            ));
                        }
                    }
                }
            }
            if !contribution.values.is_empty() {
                contribution.select(&r.guards, reach, true, &mut self.live, &mut self.parents);
                self.current.insert(owner, contribution);
            }
        }
    }

    pub(super) fn observe(
        &mut self,
        point: StoragePointId,
        storage: &mut GuardedStorage,
        output: &mut Observations,
        parents: &mut BTreeMap<AddressId, BTreeSet<(AddressId, Component)>>,
        physical: bool,
    ) {
        self.seek(point);
        let r = self.resources;
        for &(child, (parent, component)) in self.parents.counts.keys() {
            if let Component::Index(index) = component {
                storage
                    .indexed_children
                    .entry(parent)
                    .or_default()
                    .entry(index as usize)
                    .or_default()
                    .insert(child);
            }
        }
        if !physical {
            return;
        }
        let at = output.changes.len();
        for address in self.pins.drain(..) {
            self.live.update(address, false);
        }
        for address in storage.pins(point) {
            self.pins.push(address);
            self.live.update(address, true);
            output.pins.entry(address).or_default().add(at);
        }
        for &activation in r.scopes.scope_candidates(point) {
            output
                .activations
                .entry(activation)
                .or_default()
                .push(point);
        }
        if storage.is_runtime_observation(point) {
            for &(address, parent) in self.parents.counts.keys() {
                parents.entry(address).or_default().insert(parent);
            }
        }
        let saved = output.storage.record_iter(
            &frames(storage, point),
            self.live.counts.keys().copied(),
            self.parents.counts.keys().copied(),
        );
        output.points.insert(point, saved);
        output.changes.push(Delta {
            addresses: self.live.changes(),
            parents: self.parents.changes(),
        });
    }
}

impl Observations {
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
