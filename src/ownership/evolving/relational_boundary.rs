//! Guarded simulation between cycle boundaries. Relations are factored by
//! resource field, with existentially bound equation variables. No ownership
//! worlds, serialized environments or instruction checkpoints are constructed.
use super::super::local_evolution::ColumnRead;
use super::equations::BoundaryRelation;
use super::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};
fn gap(e: impl std::fmt::Debug) -> ValidationError {
    ValidationError::ImplementationGap(format!("invalid relational boundary: {e:?}"))
}
type Result<T> = std::result::Result<T, ValidationError>;
struct Equation<'a, 'b> {
    publisher: &'a EvolvingResourceView<'b>,
    proof: GuardProof,
    arena: &'a mut GuardArena,
    points: [StoragePointId; 2],
    reach: [GuardId; 2],
    bindings: HashMap<PredicateId, GuardId>,
    families: BTreeMap<AddressId, AddressId>,
    references: [HashMap<AddressId, Vec<(AddressId, GuardId)>>; 2],
    floor: StoragePointId,
    owner_roles: HashMap<(ActivationId, LabelOrigin, AddressId, crate::ast::ScopeId), OwnerId>,
    owners: BTreeMap<(OwnerId, AddressId, crate::ast::ScopeId), OwnerId>,
    owner_references: [HashMap<OwnerId, Vec<(OwnerId, GuardId)>>; 2],
    factors: Vec<GuardId>,
    fields: usize,
    independent: bool,
}
impl Equation<'_, '_> {
    fn rename(&mut self, source: GuardId) -> Result<GuardId> {
        self.proof
            .bind_equation_variables(self.arena, source, &mut self.bindings)
            .map_err(gap)
    }
    fn address(&mut self, address: AddressId, side: usize, under: GuardId) -> Result<AddressId> {
        let role = self.families.get(&address).copied().unwrap_or(address);
        let references = self.references[side].entry(role).or_default();
        for &(other, when) in references.iter() {
            if other != address
                && self
                    .proof
                    .all_compatible(&[self.reach[side], under, when])
                    .map_err(gap)?
            {
                // Distinct coexisting identities can never be one generation.
                self.independent = false;
            }
        }
        if !references.contains(&(address, under)) {
            references.push((address, under));
        }
        Ok(role)
    }
    fn position(
        &mut self,
        p: &OwnershipPosition,
        side: usize,
        under: GuardId,
    ) -> Result<OwnershipPosition> {
        let mut p = p.clone();
        p.address = self.address(p.address, side, under)?;
        let owner = p.owner;
        if let Some(&(born, origin)) = self.publisher.owner_births.get(&owner) {
            if born.ordinal() >= self.floor.ordinal() {
                if let Some(&activation) = self.publisher.owner_origins.get(&owner) {
                    let role = *self
                        .owner_roles
                        .entry((activation, origin, p.address, p.scope))
                        .or_insert(owner);
                    self.owners.insert((owner, p.address, p.scope), role);
                    let references = self.owner_references[side].entry(role).or_default();
                    for &(other, when) in references.iter() {
                        if other != owner
                            && self
                                .proof
                                .all_compatible(&[self.reach[side], under, when])
                                .map_err(gap)?
                        {
                            self.independent = false;
                        }
                    }
                    if !references.contains(&(owner, under)) {
                        references.push((owner, under));
                    }
                    p.owner = role;
                }
            }
        }
        Ok(p)
    }
    fn region(&mut self, r: &StackRegion, side: usize, under: GuardId) -> Result<StackRegion> {
        let mut r = r.clone();
        r.address = self.address(r.address, side, under)?;
        Ok(r)
    }
    fn plain<T: Clone + Eq>(&self, value: &T) -> Vec<(GuardId, T)> {
        vec![(self.arena.truth(), value.clone())]
    }
    fn column<K: Ord, V: Eq, NK: Ord, NV: Eq>(
        &mut self,
        column: &impl ColumnRead<K, V>,
        mut key: impl FnMut(&mut Self, &K, usize, GuardId) -> Result<NK>,
        mut value: impl FnMut(&mut Self, &V, usize, GuardId) -> Result<Vec<(GuardId, NV)>>,
    ) -> Result<()> {
        // Scratch for this single field column only. It is discarded before
        // the next column; it is not an environment or a saved state root.
        let mut rows: BTreeMap<NK, [Vec<(GuardId, NV)>; 2]> = BTreeMap::new();
        for side in 0..2 {
            for k in column.keys() {
                for (under, v) in column
                    .at(&self.proof, k, self.points[side], self.proof.truth())
                    .map_err(gap)?
                {
                    if !self
                        .proof
                        .all_compatible(&[self.reach[side], under])
                        .map_err(gap)?
                    {
                        continue;
                    }
                    let k = key(self, k, side, under)?;
                    let values = value(self, v, side, under)?;
                    let under = if side == 0 {
                        self.rename(under)?
                    } else {
                        self.proof
                            .import_same_domain(self.arena, under)
                            .map_err(gap)?
                    };
                    let field = &mut rows.entry(k).or_default()[side];
                    for (guard, v) in values {
                        let guard = self.arena.and(under, guard).map_err(gap)?;
                        if !self.arena.is_false(guard).map_err(gap)? {
                            field.push((guard, v));
                        }
                    }
                }
            }
        }
        for (_, [left, right]) in rows {
            self.fields += 1;
            let mut l = self.arena.falsehood();
            let mut r = l;
            let mut equal = l;
            for &(g, _) in &left {
                l = self.arena.or(l, g).map_err(gap)?;
            }
            for &(g, _) in &right {
                r = self.arena.or(r, g).map_err(gap)?;
            }
            for (g, a) in &left {
                for (h, b) in &right {
                    if a == b {
                        let same = self.arena.and(*g, *h).map_err(gap)?;
                        equal = self.arena.or(equal, same).map_err(gap)?;
                    }
                }
            }
            let nl = self.arena.not(l).map_err(gap)?;
            let nr = self.arena.not(r).map_err(gap)?;
            let absent = self.arena.and(nl, nr).map_err(gap)?;
            let factor = self.arena.or(equal, absent).map_err(gap)?;
            if !self.arena.is_true(factor).map_err(gap)? {
                self.factors.push(factor);
            }
        }
        Ok(())
    }
    /// Column queries may synthesize guards in the proof's query arena.
    /// Import both operands before combining them in the live equation.
    fn live_guard(&mut self, field: GuardId, live: GuardId) -> Result<GuardId> {
        let field = self
            .proof
            .import_same_domain(self.arena, field)
            .map_err(gap)?;
        let live = self.proof.import_same_domain(self.arena, live).map_err(gap)?;
        self.arena.and(field, live).map_err(gap)
    }

    fn add_columns(&mut self) -> Result<()> {
        let p = self.publisher;
        macro_rules! plain { ($($field:ident),* $(,)?) => {$ (
            self.column(&p.$field,|_,k,_,_|Ok(k.clone()),|s,v,_,_|Ok(s.plain(v)))?;
        )*}; }
        macro_rules! position_flags { ($($field:ident),* $(,)?) => {$ (
            self.column(&p.$field,|s,k,side,g|s.position(k,side,g),|s,v,_,_|Ok(s.plain(v)))?;
        )*}; }
        plain!(scopes, declarations, projections, receiver_regions);
        position_flags!(
            initialized,
            initializing,
            active,
            available,
            read,
            opaque,
            lengths,
            incoming,
            contents
        );
        self.column(
            &p.slots,
            |_, k, _, _| Ok(*k),
            |s, v, side, g| {
                let v = match v {
                    SavedSlotValue::Owned(p) => SavedSlotValue::Owned(s.position(p, side, g)?),
                    SavedSlotValue::Constant(c) => SavedSlotValue::Constant(*c),
                };
                Ok(s.plain(&v))
            },
        )?;
        self.column(
            &p.storage,
            |s, k, side, g| s.position(k, side, g),
            |s, v, side, g| {
                let a = s.address(*v, side, g)?;
                Ok(s.plain(&a))
            },
        )?;
        self.column(
            &p.bounds,
            |s, k, side, g| s.position(k, side, g),
            |s, v, side, g| {
                let mut v = *v;
                v.storage = s.address(v.storage, side, g)?;
                Ok(s.plain(&v))
            },
        )?;
        self.column(
            &p.ownership_regions,
            |s, k, side, g| s.position(k, side, g),
            |s, v, side, g| {
                let v = s.region(v, side, g)?;
                Ok(s.plain(&v))
            },
        )?;
        self.column(
            &p.predecessor,
            |s, k, side, g| s.position(k, side, g),
            |s, v, side, g| {
                let v = match v {
                    SavedPredecessor::Owner(p) => SavedPredecessor::Owner(s.position(p, side, g)?),
                    other => other.clone(),
                };
                Ok(s.plain(&v))
            },
        )?;
        self.column(
            &p.children,
            |s, (k, c), side, g| Ok((s.position(k, side, g)?, *c)),
            |s, v, _, _| Ok(s.plain(v)),
        )?;
        self.column(
            &p.memberships,
            |s, (holder, region), side, g| {
                Ok((s.position(holder, side, g)?, s.region(region, side, g)?))
            },
            |s, member, side, g| {
                let member = s.position(member, side, g)?;
                Ok(s.plain(&member))
            },
        )?;
        self.column(
            &p.alternatives,
            |s, (k, t), side, g| Ok((s.position(k, side, g)?, *t)),
            |s, v, _, _| Ok(s.plain(v)),
        )?;
        self.column(
            &p.constants,
            |s, (k, c), side, g| Ok((s.position(k, side, g)?, *c)),
            |s, v, _, _| Ok(s.plain(v)),
        )?;
        self.column(
            &p.insertions,
            |s, (k, c), side, g| Ok((s.position(k, side, g)?, *c)),
            |s, v, _, _| Ok(s.plain(v)),
        )?;
        self.column(
            &p.receiver_positions,
            |_, k, _, _| Ok(*k),
            |s, v, side, g| {
                let v = s.position(v, side, g)?;
                Ok(s.plain(&v))
            },
        )?;
        self.column(
            &p.receiver_storage,
            |_, k, _, _| Ok(*k),
            |s, v, side, g| {
                let v = s.address(*v, side, g)?;
                Ok(s.plain(&v))
            },
        )?;
        // Ignore inaccessible value payloads, retaining their past witnesses.
        // Live Boolean contents remain a relation, not merely a set of flags.
        let mut bools = GuardedResourceColumns::default();
        let mut tags = GuardedResourceColumns::default();
        for side in 0..2 {
            let at = self.points[side];
            for a in p.booleans.keys() {
                let mut values = vec![];
                for (g, v) in p
                    .booleans
                    .at(&self.proof, a, at, self.reach[side])
                    .map_err(gap)?
                {
                    for live in p
                        .live_value_terms(&self.proof, *a, at, self.reach[side])
                        .map_err(gap)?
                    {
                        let under = self.live_guard(g, live)?;
                        values.push((under, *v));
                    }
                }
                bools.record(self.arena, *a, at, values).map_err(gap)?;
            }
            for key in p.tags.keys() {
                let mut values = vec![];
                for (g, ()) in p
                    .tags
                    .at(&self.proof, key, at, self.reach[side])
                    .map_err(gap)?
                {
                    for live in p
                        .live_value_terms(&self.proof, key.0, at, self.reach[side])
                        .map_err(gap)?
                    {
                        let under = self.live_guard(g, live)?;
                        values.push((under, ()));
                    }
                }
                tags.record(self.arena, *key, at, values).map_err(gap)?;
            }
        }
        // These scratch columns use conjunction guards formed above. Extend
        // only the immutable predicate view, never current ownership data.
        self.proof = self.arena.save_proof();
        self.column(
            &tags,
            |s, (a, t), side, g| Ok((s.address(*a, side, g)?, *t)),
            |s, v, _, _| Ok(s.plain(v)),
        )?;
        self.column(
            &bools,
            |s, a, side, g| s.address(*a, side, g),
            |s, v, side, _| {
                let yes = if side == 0 { s.rename(*v)? } else { *v };
                let no = s.arena.not(yes).map_err(gap)?;
                Ok(vec![(yes, true), (no, false)])
            },
        )?;
        for &value in p.constant_values.values() {
            let previous = self.rename(value)?;
            let not_old = self.arena.not(previous).map_err(gap)?;
            let not_now = self.arena.not(value).map_err(gap)?;
            let yes = self.arena.and(previous, value).map_err(gap)?;
            let no = self.arena.and(not_old, not_now).map_err(gap)?;
            let same = self.arena.or(yes, no).map_err(gap)?;
            self.factors.push(same);
        }
        Ok(())
    }
}
impl EvolvingResourceView<'_> {
    pub fn relational_boundary_equation(
        &self,
        arena: &mut GuardArena,
        left: StoragePointId,
        right: StoragePointId,
        floor: StoragePointId,
        descriptors: &[DescriptorLifetime],
    ) -> Result<Option<BoundaryEquation>> {
        let a = &self.points[left.ordinal()];
        let b = &self.points[right.ordinal()];
        if a.namespace != b.namespace || left.domain() != right.domain() {
            return Ok(None);
        }
        // A live execution lease is an exact resource. It is never silently
        // merged with a different lease or made dead by identity renaming.
        for d in descriptors {
            let live = |at: StoragePointId| -> Result<bool> {
                if d.opened.ordinal() > at.ordinal() {
                    return Ok(false);
                }
                let i = d
                    .live
                    .partition_point(|(point, _)| point.ordinal() <= at.ordinal());
                let Some((_, when)) = i.checked_sub(1).map(|i| d.live[i]) else {
                    return Ok(false);
                };
                let p = arena.save_proof();
                for (scope, _) in self.scopes.at(&p, &d.creator, at, p.truth()).map_err(gap)? {
                    if p.all_compatible(&[self.points[at.ordinal()].source.when, when, scope])
                        .map_err(gap)?
                    {
                        return Ok(true);
                    }
                }
                Ok(false)
            };
            if live(left)? || live(right)? {
                return Ok(None);
            }
        }
        let mut representatives: HashMap<StorageBirthSite, AddressId> = HashMap::new();
        let mut families = BTreeMap::new();
        for (&address, birth) in &self.births {
            let role = if birth.point.ordinal() < floor.ordinal() {
                address
            } else {
                *representatives.entry(birth.site.clone()).or_insert(address)
            };
            families.insert(address, role);
        }
        let mut e = Equation {
            publisher: self,
            proof: arena.save_proof(),
            arena,
            points: [left, right],
            reach: [a.source.when, b.source.when],
            bindings: HashMap::new(),
            families,
            references: Default::default(),
            floor,
            owner_roles: HashMap::new(),
            owners: BTreeMap::new(),
            owner_references: Default::default(),
            factors: vec![],
            fields: 0,
            independent: true,
        };
        let entry = e.rename(a.source.when)?;
        e.factors.push(entry);
        e.add_columns()?;
        if !e.independent {
            return Ok(None);
        }
        let variables = e
            .bindings
            .values()
            .map(|&g| e.arena.support(g).map_err(gap))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect::<BTreeSet<_>>();
        let projected = e
            .arena
            .project_factors(&e.factors, &variables)
            .map_err(gap)?;
        if !e.arena.implies(b.source.when, projected).map_err(gap)? {
            return Ok(None);
        }
        let owners = e
            .owners
            .iter()
            .filter(|((actual, _, _), role)| *actual != **role)
            .map(|((actual, address, _), role)| (*actual, *address, *role))
            .collect();
        let mut predicate_bindings = e.bindings.iter().map(|(p, g)| (*p, *g)).collect::<Vec<_>>();
        predicate_bindings.sort_by_key(|(p, _)| *p);
        let owner_births = e
            .owners
            .iter()
            .filter(|((actual, _, _), role)| *actual != **role)
            .flat_map(|((actual, _, _), role)| [*actual, *role])
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter_map(|owner| {
                self.owner_births
                    .get(&owner)
                    .map(|(point, _)| (owner, *point))
            })
            .collect();
        let addresses = e
            .families
            .into_iter()
            .filter(|(a, b)| {
                a != b
                    && e.references
                        .iter()
                        .any(|r| r.values().flatten().any(|(address, _)| address == a))
            })
            .collect::<Vec<_>>();
        let address_births = addresses
            .iter()
            .flat_map(|(a, b)| [*a, *b])
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter_map(|address| {
                self.births
                    .get(&address)
                    .map(|birth| (address, birth.point))
            })
            .collect();
        Ok(Some(BoundaryEquation {
            entry: left,
            reentry: right,
            when: b.source.when,
            checked_fields: e.fields,
            relation: Some(BoundaryRelation {
                factors: e.factors,
                variables: variables.into_iter().collect(),
                predicate_bindings,
                address_births,
                owner_births,
                projected,
                addresses,
                owners,
            }),
        }))
    }
}
