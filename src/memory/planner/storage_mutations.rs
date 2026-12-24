//! Resolve execution-flow edits to physical binding changes. The symbolic AST
//! request supplies the operation; each execution of it has its own positions,
//! guards and addresses, including implicit construction and cleanup.
use super::lifetimes::Relation;
use super::*;
use crate::ownership::{GuardId, GuardProof, OwnershipPosition};

type Values = Vec<(GuardId, AddressId)>;

/// Concrete mutations for this visit. Empty values clear a holder.
/// Unchanged scope chains and pins require no update.
pub(super) struct StorageMutation {
    point: StoragePointId,
    physical: bool,
    changes: Vec<(usize, Values)>,
    prior: GuardId,
    reach: GuardId,
    scopes: Option<Vec<ScopeInstance>>,
    pins: Option<BTreeSet<AddressId>>,
}

/// A direction selects one committed write, never a snapshot. None is
/// an explicit unbind. Resolve a guarded input only when the edge uses it.
struct BindingWrite {
    id: usize,
    previous: Option<StoragePointId>,
    next: Option<StoragePointId>,
}

#[derive(Default)]
struct Writes {
    positions: Vec<BindingWrite>,
    scope: bool,
    pin: bool,
}

/// Only edit keys are indexed. A branch jump selects the target value of
/// each crossed key once, without executing any of the intervening edges.
pub(super) struct StorageMutations {
    writes: Vec<Writes>,
    positions: Vec<OwnershipPosition>,
    previous: Option<StoragePointId>,
    scope_changed: bool,
    pins_changed: bool,
}

impl StorageMutations {
    pub(super) fn new(source: &BodyFlow, state: &mut StorageState) -> Self {
        let r = &source.bindings;
        let mut writes: Vec<_> = r.points.iter().map(|_| Writes::default()).collect();
        let mut scopes = BTreeMap::<ActivationId, Vec<usize>>::new();
        for &id in r.scopes.keys() {
            for at in r.scopes.scope_write_points(id) {
                scopes.entry(id).or_default().push(at);
                writes[at].scope = true;
            }
        }
        let mut previous = &[][..];
        for point in &r.points {
            let at = point.id.ordinal();
            let chain = r.scopes.scope_candidates(point.id);
            if chain != previous {
                writes[at].scope = true;
                let shared = chain
                    .iter()
                    .zip(previous)
                    .take_while(|(a, b)| a == b)
                    .count();
                for &id in chain[shared..].iter().chain(&previous[shared..]) {
                    scopes.entry(id).or_default().push(at);
                }
                previous = chain;
            }
        }
        for descriptor in source.descriptors.iter() {
            writes[descriptor.opened.ordinal()].pin = true;
            for &(point, _) in &descriptor.live {
                writes[point.ordinal()].pin = true;
            }
        }
        let bindings = &mut state.bindings;
        let mut positions = Vec::with_capacity(r.storage.resource_count());
        let mut indices = HashMap::with_capacity(r.storage.resource_count());
        for p in r.storage.keys() {
            let Some(origin) = r.storage.origin(p.owner) else {
                continue;
            };
            let mut changes = r.storage.storage_write_points(p);
            let Some(&first) = changes.first() else {
                continue;
            };
            if let Some(frame_changes) = scopes.get(&origin) {
                changes.extend(frame_changes.iter().copied().filter(|&at| at >= first));
                changes.sort_unstable();
                changes.dedup();
            }
            let index = bindings.len();
            indices.insert(p, index);
            let mut previous = None;
            for at in changes {
                let point = r.points[at].id;
                let next = (r.scopes.scope_candidates(point).contains(&origin)
                    && !r.storage.binding_ended(p, point))
                .then_some(point);
                if previous != next {
                    writes[at].positions.push(BindingWrite {
                        id: index,
                        previous,
                        next,
                    });
                    previous = next;
                }
            }
            positions.push(p.clone());
            bindings.push(Binding {
                parent: None,
                children: vec![],
                values: vec![],
            });
        }
        for index in 0..bindings.len() {
            let mut parent = positions[index].clone();
            if let Some(component) = parent.path.pop()
                && let Some(&id) = indices.get(&parent)
            {
                bindings[index].parent = Some((id, component));
                bindings[id].children.push(index);
            }
        }
        Self {
            writes,
            positions,
            previous: None,
            scope_changed: true,
            pins_changed: true,
        }
    }

    pub(super) fn resolve(
        &mut self,
        body: &BodyState,
        point: StoragePointId,
        physical: bool,
    ) -> StorageMutation {
        let r = &body.bindings;
        let old = self.previous.replace(point);
        let at = point.ordinal();
        let reach = r.points[at].source.when;
        let prior = old.map_or(reach, |p| r.points[p.ordinal()].source.when);
        let crossed = match old.map(StoragePointId::ordinal) {
            None => &self.writes[..=at],
            Some(i) => &self.writes[i.min(at) + 1..i.max(at) + 1],
        };
        self.scope_changed |= prior != reach || crossed.iter().any(|w| w.scope);
        self.pins_changed |= self.scope_changed || crossed.iter().any(|w| w.pin);
        // Group by position, keeping the journal order within each group.
        // A binding created and ended entirely on a skipped branch contributes
        // no mutation in either direction.
        let reverse = old.is_some_and(|p| p.ordinal() > at);
        let mut edits = Vec::new();
        for row in crossed {
            edits.extend(&row.positions);
        }
        edits.sort_by_key(|w: &&BindingWrite| w.id);

        let mut updates = Vec::new();
        for group in edits.chunk_by(|a, b| a.id == b.id) {
            let first = group[0];
            let last = group[group.len() - 1];
            if first.previous == last.next {
                continue;
            }
            let source = if reverse { first.previous } else { last.next };
            let next: Values = match source {
                None => vec![],
                Some(source) => r
                    .storage
                    .at(
                        &r.guards,
                        &self.positions[first.id],
                        source,
                        r.guards.truth(),
                    )
                    .expect("sealed binding input")
                    .into_iter()
                    .map(|(g, a)| (g, *a))
                    .collect(),
            };
            updates.push((first.id, next));
        }
        StorageMutation {
            point,
            physical,
            changes: updates,
            prior,
            reach,
            scopes: (physical && std::mem::take(&mut self.scope_changed))
                .then(|| frames(&body.storage, point)),
            pins: (physical && std::mem::take(&mut self.pins_changed))
                .then(|| body.storage.pins(point).collect()),
        }
    }
}

/// One address can have several holders and a descriptor pin. Only the
/// first holder opens a lifetime and only the last removal closes it.
/// A transfer between holders within a single update cancels out.
struct Intervals<K> {
    counts: BTreeMap<K, usize>,
    changed: BTreeSet<K>,
    starts: BTreeMap<K, usize>,
}

impl<K> Default for Intervals<K> {
    fn default() -> Self {
        Self {
            counts: BTreeMap::new(),
            changed: BTreeSet::new(),
            starts: BTreeMap::new(),
        }
    }
}

impl<K: Ord + Copy> Intervals<K> {
    fn update(&mut self, key: K, add: bool) {
        let crossed = if add {
            let count = self.counts.entry(key).or_default();
            *count += 1;
            *count == 1
        } else {
            let count = self.counts.get_mut(&key).expect("live holder");
            *count -= 1;
            if *count > 0 {
                return;
            }
            self.counts.remove(&key);
            true
        };
        if crossed && !self.changed.insert(key) {
            self.changed.remove(&key);
        }
    }

    fn commit(&mut self, at: usize, mut close: impl FnMut(K, usize, usize)) -> Vec<K> {
        let edits = std::mem::take(&mut self.changed);
        for &key in &edits {
            if let Some(start) = self.starts.remove(&key) {
                close(key, start, at);
            } else {
                self.starts.insert(key, at);
            }
        }
        edits.into_iter().collect()
    }

    fn finish(self, end: usize, mut close: impl FnMut(K, usize, usize)) {
        // The last physical point can precede non-executing bookkeeping.
        for (key, start) in self.starts {
            close(key, start, end);
        }
    }
}

struct Binding {
    parent: Option<(usize, Component)>,
    children: Vec<usize>,
    values: Values,
}

#[derive(Default)]
pub(super) struct StorageState {
    bindings: Vec<Binding>,
    conditional: BTreeSet<usize>,
    occupied: BTreeSet<usize>,
    live: Intervals<AddressId>,
    links: Intervals<Relation>,
    pins: Intervals<AddressId>,
    new_links: BTreeSet<Relation>,
}

impl StorageState {
    /// Keep a link only when both endpoint guards hold on the same path.
    fn link(
        &mut self,
        id: usize,
        guards: &GuardProof,
        reach: GuardId,
        add: bool,
        storage: &mut GuardedStorage,
    ) {
        let binding = &self.bindings[id];
        let Some((parent, component)) = binding.parent else {
            return;
        };
        for &(child_when, child) in &binding.values {
            for &(parent_when, address) in &self.bindings[parent].values {
                if child == address
                    || !guards
                        .all_compatible(&[reach, child_when, parent_when])
                        .expect("sealed reach")
                {
                    continue;
                }
                let key = (child, (address, component));
                self.links.update(key, add);
                if add {
                    self.new_links.insert(key);
                    if let Component::Index(index) = component {
                        storage
                            .indexed_children
                            .entry(address)
                            .or_default()
                            .entry(index as usize)
                            .or_default()
                            .insert(child);
                    }
                }
            }
        }
    }

    fn select(&mut self, id: usize, guards: &GuardProof, reach: GuardId, add: bool) {
        for &(when, address) in &self.bindings[id].values {
            if guards.compatible(reach, when).expect("sealed reach") {
                self.live.update(address, add);
            }
        }
    }

    /// Apply one atomic group. Remove old edges before installing either
    /// endpoint, then connect the final values under the new path guard.
    fn install(
        &mut self,
        mut updates: Vec<(usize, Values)>,
        guards: &GuardProof,
        prior: GuardId,
        reach: GuardId,
        storage: &mut GuardedStorage,
    ) {
        updates.retain(|(id, values)| self.bindings[*id].values != *values);
        let mut changed: Vec<_> = updates.iter().map(|(id, _)| *id).collect();
        if prior != reach {
            let affected = if prior == guards.falsehood() || reach == guards.falsehood() {
                &self.occupied
            } else {
                &self.conditional
            };
            changed.extend(affected);
            changed.sort_unstable();
            changed.dedup();
        }
        if changed.is_empty() {
            return;
        }
        let mut links = changed.clone();
        for &id in &changed {
            links.extend_from_slice(&self.bindings[id].children);
        }
        links.sort_unstable();
        links.dedup();
        for &id in &links {
            self.link(id, guards, prior, false, storage);
        }
        for &id in &changed {
            self.select(id, guards, prior, false);
        }
        for (id, values) in updates {
            if values.is_empty() {
                self.occupied.remove(&id);
            } else {
                self.occupied.insert(id);
            }
            if values.iter().any(|&(g, _)| g != guards.truth()) {
                self.conditional.insert(id);
            } else {
                self.conditional.remove(&id);
            }
            self.bindings[id].values = values;
        }
        for id in changed {
            self.select(id, guards, reach, true);
        }
        for id in links {
            self.link(id, guards, reach, true, storage);
        }
    }

    pub(super) fn apply(
        &mut self,
        mutation: StorageMutation,
        output: &mut lifetimes::Lifetimes,
        parents: &mut BTreeMap<AddressId, BTreeSet<(AddressId, Component)>>,
        body: &mut BodyState,
    ) {
        let r = &body.bindings;
        let StorageMutation {
            point,
            physical,
            changes,
            prior,
            reach,
            scopes,
            pins,
        } = mutation;
        self.install(changes, &r.guards, prior, reach, &mut body.storage);
        if !physical {
            return;
        }
        let at = output.storage.points().len();
        if let Some(pins) = pins {
            for address in self
                .pins
                .counts
                .keys()
                .copied()
                .filter(|a| !pins.contains(a))
                .collect::<Vec<_>>()
            {
                self.pins.update(address, false);
                self.live.update(address, false);
            }
            for address in pins {
                if !self.pins.counts.contains_key(&address) {
                    self.pins.update(address, true);
                    self.live.update(address, true);
                }
            }
            self.pins.commit(at, |a, s, e| output.pin_interval(a, s, e));
        }
        if body.storage.is_runtime_observation(point) {
            for key @ (child, parent) in std::mem::take(&mut self.new_links) {
                if self.links.counts.contains_key(&key) {
                    parents.entry(child).or_default().insert(parent);
                }
            }
        }
        let addresses = self
            .live
            .commit(at, |a, s, e| output.storage.live_interval(a, s, e));
        let links = self
            .links
            .commit(at, |link, s, e| output.storage.link_interval(link, s, e));
        output.begin(
            point,
            scopes.as_deref(),
            r.scopes.scope_candidates(point),
            addresses,
            links,
        );
    }

    pub(super) fn finish(self, output: &mut lifetimes::Lifetimes) {
        let end = output.storage.points().len();
        self.live
            .finish(end, |a, s, e| output.storage.live_interval(a, s, e));
        self.links
            .finish(end, |link, s, e| output.storage.link_interval(link, s, e));
        self.pins
            .finish(end, |a, s, e| output.pin_interval(a, s, e));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temporary_transfer_restitution_and_pins_keep_one_continuous_lifetime() {
        let mut live = Intervals::default();
        let mut spans = Vec::new();
        let mut close = |key, start, end| spans.push((key, start, end));
        live.update(1, true);
        assert_eq!(live.commit(0, &mut close), [1]);

        // Transfer between two identifiers, then restore in reverse order.
        live.update(1, false);
        live.update(1, true);
        assert!(live.commit(1, &mut close).is_empty());
        live.update(1, true);
        live.update(1, false);
        assert!(live.commit(2, &mut close).is_empty());

        live.update(1, true); // pin
        assert!(live.commit(3, &mut close).is_empty());
        live.update(1, false); // holder ends
        assert!(live.commit(4, &mut close).is_empty());
        live.update(1, false); // last pin ends
        assert_eq!(live.commit(5, &mut close), [1]);
        live.finish(6, close);
        assert_eq!(spans, [(1, 0, 5)]);
    }

    #[test]
    fn intervals_preserve_gaps_and_ignore_unpublished_bookkeeping() {
        let mut live = Intervals::default();
        let mut spans = Vec::new();
        let mut close = |key, start, end| spans.push((key, start, end));
        live.update(1, true);
        live.commit(0, &mut close);
        live.update(1, false);
        live.commit(1, &mut close);
        live.update(1, true);
        live.commit(2, &mut close);
        live.update(1, false);
        live.update(2, true);
        live.finish(4, close);
        assert_eq!(spans, [(1, 0, 1), (1, 2, 4)]);
    }
}
