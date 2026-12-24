//! Physical liveness columns. Points retain a scope-context handle; each live
//! allocation/parent relationship retains its own compressed memberships.
//! No point saves an environment or an ownership checkpoint.
use super::*;
use crate::ownership::PointMembership;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct MemoryPointId(pub(super) usize);
#[derive(Clone, Debug, PartialEq, Eq)]
struct ScopeContext {
    scope: ScopeInstance,
    parent: Option<usize>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PhysicalLifetimes {
    points: Vec<Option<usize>>,
    contexts: Vec<ScopeContext>,
    context_index: BTreeMap<(ScopeInstance, Option<usize>), usize>,
    live: BTreeMap<AddressId, PointMembership>,
    parents: BTreeMap<(AddressId, AddressId, Component), PointMembership>,
}
impl PhysicalLifetimes {
    #[cfg(test)]
    pub(crate) fn record(
        &mut self,
        scopes: &[ScopeInstance],
        live: &BTreeSet<AddressId>,
        parents: &BTreeSet<(AddressId, (AddressId, Component))>,
    ) -> MemoryPointId {
        self.record_iter(scopes, live.iter().copied(), parents.iter().copied())
    }
    #[cfg(test)]
    pub(crate) fn record_iter(
        &mut self,
        scopes: &[ScopeInstance],
        live: impl IntoIterator<Item = AddressId>,
        parents: impl IntoIterator<Item = (AddressId, (AddressId, Component))>,
    ) -> MemoryPointId {
        let point = self.begin_point(Some(scopes)).0;
        for address in live {
            self.live.entry(address).or_default().add(point);
        }
        for (child, (parent, component)) in parents {
            self.parents
                .entry((child, parent, component))
                .or_default()
                .add(point);
        }
        MemoryPointId(point)
    }
    /// Reuse the current scope handle until a frame or guard changes.
    pub(super) fn begin_point(&mut self, scopes: Option<&[ScopeInstance]>) -> MemoryPointId {
        let Some(scopes) = scopes else {
            let at = MemoryPointId(self.points.len());
            self.points
                .push(*self.points.last().expect("initial scope chain"));
            return at;
        };
        let point = self.points.len();
        let mut context = None;
        for &scope in scopes {
            let key = (scope, context);
            let id = *self.context_index.entry(key).or_insert_with(|| {
                let id = self.contexts.len();
                self.contexts.push(ScopeContext {
                    scope,
                    parent: context,
                });
                id
            });
            context = Some(id);
        }
        self.points.push(context);
        MemoryPointId(point)
    }

    pub(super) fn live_interval(&mut self, address: AddressId, start: usize, end: usize) {
        self.live
            .entry(address)
            .or_default()
            .append_interval(start, end);
    }

    pub(super) fn link_interval(
        &mut self,
        (child, (parent, component)): (AddressId, (AddressId, Component)),
        start: usize,
        end: usize,
    ) {
        self.parents
            .entry((child, parent, component))
            .or_default()
            .append_interval(start, end);
    }

    pub(super) fn extend_live(&mut self, point: usize, address: AddressId) -> bool {
        self.live.entry(address).or_default().insert(point)
    }
    pub fn points(&self) -> impl ExactSizeIterator<Item = MemoryPointId> + '_ {
        (0..self.points.len()).map(MemoryPointId)
    }
    pub fn is_live(&self, point: MemoryPointId, address: AddressId) -> bool {
        self.live.get(&address).is_some_and(|p| p.contains(point.0))
    }
    /// Simultaneous physical presence is only a candidate for interference.
    /// The caller still checks runtime reach and the two selection guards.
    pub(super) fn overlap(
        &self,
        a: AddressId,
        b: AddressId,
    ) -> impl Iterator<Item = MemoryPointId> + '_ {
        self.live
            .get(&a)
            .zip(self.live.get(&b))
            .into_iter()
            .flat_map(|(a, b)| a.intersection(b))
            .map(MemoryPointId)
    }
    pub fn live(&self, point: MemoryPointId) -> impl Iterator<Item = AddressId> + '_ {
        self.live
            .iter()
            .filter(move |(_, p)| p.contains(point.0))
            .map(|(&a, _)| a)
    }
    pub fn scopes(&self, point: MemoryPointId) -> Vec<ScopeInstance> {
        let mut current = self.points[point.0];
        let mut scopes = vec![];
        while let Some(id) = current {
            let context = &self.contexts[id];
            scopes.push(context.scope);
            current = context.parent;
        }
        scopes.reverse();
        scopes
    }
    pub fn has_scope(&self, point: MemoryPointId, scope: ScopeInstance) -> bool {
        let mut current = self.points[point.0];
        while let Some(id) = current {
            let context = &self.contexts[id];
            if context.scope == scope {
                return true;
            }
            current = context.parent;
        }
        false
    }
    pub(super) fn has_link(
        &self,
        point: MemoryPointId,
        (child, (parent, component)): (AddressId, (AddressId, Component)),
    ) -> bool {
        self.parents
            .get(&(child, parent, component))
            .is_some_and(|p| p.contains(point.0))
    }
    pub fn parent_relations(&self) -> impl Iterator<Item = (AddressId, AddressId, Component)> + '_ {
        self.parents.keys().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ast::BuiltinTypeKind,
        ownership::{Component, OwnershipIdentities, PathState, ValueShape},
        symbol::SymbolTable,
        types::{Type, TypeTable},
    };
    fn resources(count: usize) -> (ScopeInstance, Vec<AddressId>) {
        let symbols = SymbolTable::new();
        let path = PathState::new(&symbols);
        let scope = ScopeInstance {
            scope: path.current_scope(),
            activation: path.current_activation(),
        };
        let mut types = TypeTable::new();
        let ty = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let mut ids = OwnershipIdentities::new();
        (
            scope,
            (0..count)
                .map(|_| ids.tree(&ValueShape::leaf(ty)).address())
                .collect(),
        )
    }
    #[test]
    fn interval_overlap_matches_every_pair_of_six_point_lifetimes() {
        let (_, addresses) = resources(64);
        let mut storage = PhysicalLifetimes::default();
        for bit in 0..6 {
            let live = addresses
                .iter()
                .enumerate()
                .filter_map(|(mask, &id)| (mask & (1 << bit) != 0).then_some(id));
            storage.record_iter(&[], live, []);
        }
        for &a in &addresses {
            for &b in &addresses {
                let expected = storage
                    .points()
                    .filter(|&p| storage.is_live(p, a) && storage.is_live(p, b));
                assert!(storage.overlap(a, b).eq(expected));
            }
        }

        // A late caller hold joins previously separate segments.
        let (a, b) = (addresses[0b101], addresses[0b111]);
        assert!(storage.extend_live(1, a));
        assert!(storage.overlap(a, b).eq((0..3).map(MemoryPointId)));
    }

    #[test]
    fn memberships_preserve_holes_parent_changes_and_ended_lifetimes() {
        let (scope, addresses) = resources(3);
        let [parent, child, other] = addresses.as_slice() else {
            unreachable!()
        };
        let (parent, child, other) = (*parent, *child, *other);
        let mut evidence = PhysicalLifetimes::default();
        let mut points = vec![];
        for (live, parents) in [
            (
                BTreeSet::from([parent, child]),
                BTreeMap::from([(child, (parent, Component::Index(0)))]),
            ),
            (
                BTreeSet::from([parent, other]),
                BTreeMap::from([(other, (parent, Component::Index(0)))]),
            ),
            (
                BTreeSet::from([parent, child]),
                BTreeMap::from([(child, (other, Component::Index(1)))]),
            ),
            (BTreeSet::new(), BTreeMap::new()),
        ] {
            points.push(evidence.record(&[scope], &live, &parents.into_iter().collect()));
        }
        assert_eq!(
            evidence.live(points[0]).collect::<Vec<_>>(),
            vec![parent, child]
        );
        assert!(!evidence.is_live(points[1], child));
        assert!(evidence.is_live(points[2], child));
        assert!(!evidence.is_live(points[3], child));
        assert_eq!(evidence.live[&child].segment_count(), 2);
        assert_eq!(evidence.contexts.len(), 1);
        assert!(evidence.has_scope(points[3], scope));
        assert_eq!(evidence.parent_relations().count(), 3);
    }
    #[test]
    fn unchanged_resources_extend_columns_without_storing_instruction_maps() {
        let (scope, addresses) = resources(256);
        let live: BTreeSet<_> = addresses.into_iter().collect();
        let mut evidence = PhysicalLifetimes::default();
        for _ in 0..1024 {
            evidence.record(&[scope], &live, &BTreeSet::new());
        }
        assert_eq!(evidence.contexts.len(), 1);
        assert_eq!(evidence.points().len(), 1024);
        assert_eq!(evidence.live.len(), 256);
        assert!(
            evidence
                .live
                .values()
                .all(|points| points.segment_count() == 1)
        );
    }
}
