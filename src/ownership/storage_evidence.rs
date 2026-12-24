//! Resource-oriented storage lifetime evidence. A point names a scope context;
//! liveness/initialization/dependency memberships live on individual resources.
//! No point retains bindings, owner stacks, trees, permissions or restitution.
use super::*;
use crate::ast::ScopeId;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StoragePointId {
    domain: usize,
    index: usize,
}
impl StoragePointId {
    pub(crate) fn ordinal(self) -> usize {
        self.index
    }
    pub(crate) fn domain(self) -> usize {
        self.domain
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct ScopeContextId(usize);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct ScopeContext {
    scope: ScopeId,
    activation: ActivationId,
    parent: Option<ScopeContextId>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PointMembership {
    ranges: Vec<std::ops::Range<usize>>,
}
impl PointMembership {
    /// Append one completed lifetime in physical visitation order. Adjacent
    /// holds form a single interval, as with consecutive calls to add.
    pub(crate) fn append_interval(&mut self, start: usize, end: usize) {
        assert!(start < end);
        if let Some(last) = self.ranges.last_mut() {
            assert!(last.end <= start);
            if last.end == start {
                last.end = end;
                return;
            }
        }
        self.ranges.push(start..end);
    }

    pub(crate) fn add(&mut self, point: usize) {
        if let Some(last) = self.ranges.last_mut() {
            if last.contains(&point) {
                return;
            }
            if last.end == point {
                last.end += 1;
                return;
            }
            assert!(last.end < point, "storage points are recorded in order");
        }
        self.ranges.push(point..point + 1);
    }
    /// Link a late-selected caller reservation to an earlier activation.
    /// Keep disjoint intervals ordered and coalesce both neighbours.
    pub(crate) fn insert(&mut self, point: usize) -> bool {
        let i = self.ranges.partition_point(|range| range.end <= point);
        if self.ranges.get(i).is_some_and(|range| range.contains(&point)) {
            return false;
        }
        let left = i > 0 && self.ranges[i - 1].end == point;
        let right = self.ranges.get(i).is_some_and(|range| range.start == point + 1);
        match (left, right) {
            (true, true) => self.ranges[i-1].end = self.ranges.remove(i).end,
            (true, false) => self.ranges[i-1].end += 1,
            (false, true) => self.ranges[i].start = point,
            (false, false) => self.ranges.insert(i, point..point+1),
        }
        true
    }
    pub(crate) fn contains(&self, point: usize) -> bool {
        let index = self.ranges.partition_point(|range| range.end <= point);
        self.ranges
            .get(index)
            .is_some_and(|range| range.contains(&point))
    }
    /// Walk two ordered sets of half-open intervals. Only expand points
    /// inside an overlap, so a caller can stop at the first actual conflict.
    pub(crate) fn intersection<'a>(&'a self, other: &'a Self) -> impl Iterator<Item = usize> + 'a {
        let mut left = self.ranges.iter().peekable();
        let mut right = other.ranges.iter().peekable();
        std::iter::from_fn(move || loop {
            let a = left.peek()?;
            let b = right.peek()?;
            let overlap = a.start.max(b.start)..a.end.min(b.end);
            let (advance_left, advance_right) = (a.end <= b.end, b.end <= a.end);
            if advance_left {
                left.next();
            }
            if advance_right {
                right.next();
            }
            if !overlap.is_empty() {
                return Some(overlap);
            }
        })
        .flatten()
    }
    pub fn segment_count(&self) -> usize {
        self.ranges.len()
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StorageLifetime {
    live: PointMembership,
    initialized: PointMembership,
    pinned: PointMembership,
    dependency: PointMembership,
    parents: BTreeMap<(AddressId, Component), PointMembership>,
}
impl StorageLifetime {
    pub fn live_segment_count(&self) -> usize {
        self.live.segment_count()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StorageTransition {
    pub before: StoragePointId,
    pub after: StoragePointId,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageExit {
    pub point: StoragePointId,
    pub value: Option<AddressId>,
    pub nodes: Vec<AddressId>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageSuspension {
    pub point: StoragePointId,
    pub destruction: Vec<StoragePointId>,
    pub roots: Vec<(AddressId, LabelId)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MembershipIndexes {
    live: super::membership_index::MembershipIndex<AddressId>,
    initialized: super::membership_index::MembershipIndex<AddressId>,
    pins: super::membership_index::MembershipIndex<AddressId>,
    dependencies: super::membership_index::MembershipIndex<AddressId>,
    parents: super::membership_index::MembershipIndex<(AddressId, (AddressId, Component))>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageEvidence {
    indexes: Option<std::sync::Arc<MembershipIndexes>>,
    domain: usize,
    scopes: Vec<ScopeContext>,
    scope_index: HashMap<ScopeContext, ScopeContextId>,
    points: Vec<Option<ScopeContextId>>,
    resources: BTreeMap<AddressId, StorageLifetime>,
    scope_points: HashMap<(ScopeId, ActivationId), PointMembership>,
    pub steps: Vec<StorageTransition>,
    pub exits: Vec<StorageExit>,
    pub suspensions: Vec<StorageSuspension>,
    pub convergences: Vec<StoragePointId>,
    pub indexed_children: BTreeMap<AddressId, BTreeMap<usize, BTreeSet<AddressId>>>,
}
impl Default for StorageEvidence {
    fn default() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        Self {
            indexes: None,
            domain: NEXT
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
                .expect("storage proof domain overflow"),
            scopes: vec![],
            scope_index: HashMap::new(),
            points: vec![],
            resources: BTreeMap::new(),
            scope_points: HashMap::new(),
            steps: vec![],
            exits: vec![],
            suspensions: vec![],
            convergences: vec![],
            indexed_children: BTreeMap::new(),
        }
    }
}
impl StorageEvidence {
    #[cfg(test)]
    pub(super) fn record_inventory(&mut self, state: &CurrentOwnership) {
        fn walk(
            tree: &OwnershipTree,
            out: &mut BTreeMap<AddressId, BTreeMap<usize, BTreeSet<AddressId>>>,
        ) {
            for (&component, child) in tree.children() {
                if let Component::Index(index) = component {
                    out.entry(tree.address())
                        .or_default()
                        .entry(index as usize)
                        .or_default()
                        .insert(child.address());
                }
                walk(child, out);
            }
        }
        for frame in state.path.scopes() {
            for stack in frame.ownership().owners().values() {
                if let Some(owner) = stack.active() {
                    walk(owner.tree(), &mut self.indexed_children);
                }
            }
        }
    }
    pub fn is_live(&self, address: AddressId, point: StoragePointId) -> bool {
        let point = self.index(point);
        self.resources
            .get(&address)
            .is_some_and(|r| r.live.contains(point))
    }
    pub fn is_initialized(&self, address: AddressId, point: StoragePointId) -> bool {
        let point = self.index(point);
        self.resources
            .get(&address)
            .is_some_and(|r| r.initialized.contains(point))
    }
    pub fn has_scope(
        &self,
        scope: ScopeId,
        activation: ActivationId,
        point: StoragePointId,
    ) -> bool {
        let point = self.index(point);
        self.scope_points
            .get(&(scope, activation))
            .is_some_and(|p| p.contains(point))
    }
    pub(super) fn assert_point(&self, point: StoragePointId) {
        self.index(point);
    }
    fn index(&self, point: StoragePointId) -> usize {
        assert_eq!(point.domain, self.domain, "foreign storage proof point");
        assert!(
            point.index < self.points.len(),
            "unknown storage proof point"
        );
        point.index
    }
    pub fn frames(&self, point: StoragePointId) -> Vec<(ScopeId, ActivationId)> {
        let mut current = self.points[self.index(point)];
        let mut frames = vec![];
        while let Some(id) = current {
            let frame = self.scopes[id.0];
            frames.push((frame.scope, frame.activation));
            current = frame.parent;
        }
        frames.reverse();
        frames
    }
    pub fn live(&self, point: StoragePointId) -> impl Iterator<Item = AddressId> + '_ {
        let point = self.index(point);
        let found = match &self.indexes {
            Some(index) => index.live.at(point),
            None => self
                .resources
                .iter()
                .filter(|(_, r)| r.live.contains(point))
                .map(|(&id, _)| id)
                .collect(),
        };
        found.into_iter()
    }
    pub fn initialized(&self, point: StoragePointId) -> impl Iterator<Item = AddressId> + '_ {
        let point = self.index(point);
        let found = match &self.indexes {
            Some(index) => index.initialized.at(point),
            None => self
                .resources
                .iter()
                .filter(|(_, r)| r.initialized.contains(point))
                .map(|(&id, _)| id)
                .collect(),
        };
        found.into_iter()
    }
    pub fn pins(&self, point: StoragePointId) -> impl Iterator<Item = AddressId> + '_ {
        let point = self.index(point);
        let found = match &self.indexes {
            Some(index) => index.pins.at(point),
            None => self
                .resources
                .iter()
                .filter(|(_, r)| r.pinned.contains(point))
                .map(|(&id, _)| id)
                .collect(),
        };
        found.into_iter()
    }
    pub fn dependencies(&self, point: StoragePointId) -> impl Iterator<Item = AddressId> + '_ {
        let point = self.index(point);
        let found = match &self.indexes {
            Some(index) => index.dependencies.at(point),
            None => self
                .resources
                .iter()
                .filter(|(_, r)| r.dependency.contains(point))
                .map(|(&id, _)| id)
                .collect(),
        };
        found.into_iter()
    }
    pub fn parents(
        &self,
        point: StoragePointId,
    ) -> impl Iterator<Item = (AddressId, (AddressId, Component))> + '_ {
        let point = self.index(point);
        let found = match &self.indexes {
            Some(index) => index.parents.at(point),
            None => self
                .resources
                .iter()
                .flat_map(|(&id, r)| {
                    r.parents
                        .iter()
                        .filter(move |(_, presence)| presence.contains(point))
                        .map(move |(&parent, _)| (id, parent))
                })
                .collect(),
        };
        found.into_iter()
    }
    /// Responsible-stage publication builds read-only query indexes once. A
    /// later consumer/getter never initializes or refreshes these resources.
    fn seal(&mut self) {
        use super::membership_index::MembershipIndex;
        let collect = |select: fn(&StorageLifetime) -> &PointMembership| {
            MembershipIndex::new(self.resources.iter().flat_map(|(&address, r)| {
                select(r)
                    .ranges
                    .iter()
                    .cloned()
                    .map(move |range| (range, address))
            }))
        };
        self.indexes = Some(std::sync::Arc::new(MembershipIndexes {
            live: collect(|r| &r.live),
            initialized: collect(|r| &r.initialized),
            pins: collect(|r| &r.pinned),
            dependencies: collect(|r| &r.dependency),
            parents: MembershipIndex::new(self.resources.iter().flat_map(|(&child, r)| {
                r.parents.iter().flat_map(move |(&parent, presence)| {
                    presence
                        .ranges
                        .iter()
                        .cloned()
                        .map(move |range| (range, (child, parent)))
                })
            })),
        }));
    }
    pub fn resource_ids(&self) -> impl Iterator<Item = AddressId> + '_ {
        self.resources.keys().copied()
    }
    pub fn has_parent(&self, child: AddressId, parent: AddressId, point: StoragePointId) -> bool {
        let point = self.index(point);
        self.resources.get(&child).is_some_and(|child| {
            child
                .parents
                .iter()
                .any(|(&(p, _), presence)| p == parent && presence.contains(point))
        })
    }
    pub fn resource(&self, address: AddressId) -> Option<&StorageLifetime> {
        self.resources.get(&address)
    }
    pub fn point_count(&self) -> usize {
        self.points.len()
    }
    /// Ownership-stage producer only. Consumers receive the completed immutable
    /// index and never call this to reconstruct a previous ownership state.
    /// Allocate a proof coordinate from already resolved scope identities.
    /// Both current and evolving publishers use this; it saves no ownership.
    pub(super) fn begin_point(
        &mut self,
        frames: impl IntoIterator<Item = (ScopeId, ActivationId)>,
    ) -> StoragePointId {
        self.indexes = None;
        let point = self.points.len();
        let mut parent = None;
        for (scope, activation) in frames {
            self.scope_points
                .entry((scope, activation))
                .or_default()
                .add(point);
            let context = ScopeContext {
                scope,
                activation,
                parent,
            };
            let id = if let Some(&id) = self.scope_index.get(&context) {
                id
            } else {
                let id = ScopeContextId(self.scopes.len());
                self.scopes.push(context);
                self.scope_index.insert(context, id);
                id
            };
            parent = Some(id);
        }
        self.points.push(parent);
        StoragePointId {
            domain: self.domain,
            index: point,
        }
    }
    #[cfg(test)]
    pub(crate) fn observe(&mut self, state: &CurrentOwnership) -> StoragePointId {
        let saved_point = self.begin_point(
            state
                .path
                .scopes()
                .iter()
                .map(|frame| (frame.scope(), frame.activation())),
        );
        let point = saved_point.ordinal();
        // This scratch map holds only the physical relationships being emitted
        // at this event; it is discarded before observe returns.
        let mut live = BTreeSet::new();
        let mut initialized = BTreeSet::new();
        let mut parents = BTreeMap::new();
        let mut dependencies = BTreeSet::new();
        let mut pins = BTreeSet::new();
        fn walk(
            tree: &OwnershipTree,
            parent: Option<(AddressId, Component)>,
            live: &mut BTreeSet<AddressId>,
            initialized: &mut BTreeSet<AddressId>,
            parents: &mut BTreeMap<AddressId, (AddressId, Component)>,
            dependencies: &mut BTreeSet<AddressId>,
        ) {
            if tree.initialization() == Initialization::Ended {
                return;
            }
            if let Some(parent) = parent {
                parents.insert(tree.address(), parent);
            }
            live.insert(tree.address());
            dependencies.insert(tree.address());
            dependencies.insert(tree.bounds().storage);
            if tree.initialization() == Initialization::Initialized {
                initialized.insert(tree.address());
            }
            for (&component, child) in tree.children() {
                if let Component::Alternative(tag, _) = component {
                    if tree.alternatives().is_some_and(|tags| !tags.contains(&tag)) {
                        continue;
                    }
                }
                walk(
                    child,
                    Some((tree.address(), component)),
                    live,
                    initialized,
                    parents,
                    dependencies,
                );
            }
        }
        let mut seen = BTreeSet::new();
        for frame in state.path.scopes().iter().rev() {
            for (&address, stack) in frame.ownership().owners() {
                if seen.insert(address) {
                    if let Some(owner) = stack.active() {
                        walk(
                            owner.tree(),
                            None,
                            &mut live,
                            &mut initialized,
                            &mut parents,
                            &mut dependencies,
                        );
                    }
                }
            }
        }
        for source in state.open_captures.values() {
            if let Some(view) = state
                .bindings
                .get(&source.slot)
                .and_then(|label| state.path.lookup(*label))
            {
                pins.insert(view.address);
                live.insert(view.address);
            }
        }
        for address in live {
            self.resources.entry(address).or_default().live.add(point);
        }
        for address in initialized {
            self.resources
                .entry(address)
                .or_default()
                .initialized
                .add(point);
        }
        for address in dependencies {
            self.resources
                .entry(address)
                .or_default()
                .dependency
                .add(point);
        }
        for address in pins {
            self.resources.entry(address).or_default().pinned.add(point);
        }
        for (address, parent) in parents {
            self.resources
                .entry(address)
                .or_default()
                .parents
                .entry(parent)
                .or_default()
                .add(point);
        }
        saved_point
    }
}

#[cfg(test)]
impl FlowResult {
    pub(super) fn resolve_storage(
        &mut self,
        ids: &OwnershipIdentities,
        types: &crate::types::TypeTable,
    ) {
        let mut resources = self.stream.0.borrow_mut();
        let steps = self
            .steps
            .iter()
            .map(|step| step.resources.storage.expect("streamed storage points"))
            .collect();
        let mut exits = vec![];
        let mut suspensions = vec![];
        for exit in &self.exits {
            let point = resources.observe(&exit.state, ids, types);
            let tree = exit
                .value
                .and_then(|slot| exit.state.bindings.get(&slot))
                .and_then(|label| exit.state.path.lookup(*label))
                .and_then(|v| v.owners)
                .and_then(|v| v.stack.active())
                .map(Owner::tree);
            let value = tree.map(OwnershipTree::address);
            let nodes = tree
                .map(|tree| tree.nodes().map(OwnershipTree::address).collect())
                .unwrap_or_default();
            exits.push(StorageExit {
                point,
                value,
                nodes,
            });
        }
        for s in &self.suspensions {
            let point = resources.observe(&s.state, ids, types);
            let destruction = s
                .destruction
                .iter()
                .map(|(s, _)| resources.observe(s, ids, types))
                .collect();
            suspensions.push(StorageSuspension {
                point,
                destruction,
                roots: s
                    .state
                    .path
                    .scopes()
                    .iter()
                    .rev()
                    .flat_map(|frame| {
                        frame.ownership().owners().values().filter_map(|stack| {
                            stack.active().map(|o| (o.tree().address(), o.label()))
                        })
                    })
                    .collect(),
            });
        }
        resources.storage.steps = steps;
        resources.storage.exits = exits;
        resources.storage.suspensions = suspensions;
        resources.storage.convergences =
            self.convergences.iter().map(|proof| proof.point).collect();
        resources.storage.seal();
        self.storage = resources.storage.clone();
    }
}

#[test]
fn late_holds_merge_adjacent_ranges_without_filling_unrelated_holes() {
    let mut points = PointMembership::default();
    for at in [4, 1, 0, 3, 8, 2] {
        assert!(points.insert(at));
    }
    assert!(!points.insert(1));
    assert_eq!(points.segment_count(), 2);
    for at in 0..10 {
        assert_eq!(points.contains(at), at <= 4 || at == 8);
    }
}
