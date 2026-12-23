//! Parametric fixed-point equations over independently saved proof fields.
//! Equations compare field observations, not complete execution cases.
//! Internal value predicates are quantified jointly, preserving correlations.
use super::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};
type Result<T> = std::result::Result<T, ValidationError>;
fn gap(e: impl std::fmt::Debug) -> ValidationError {
    ValidationError::ImplementationGap(format!("recursive interface equation: {e:?}"))
}
#[derive(Default, Debug)]
pub(super) struct ContractEquations {
    arena: GuardArena,
    formal: BTreeMap<String, GuardId>,
}
#[derive(Debug)]
pub(super) struct ContractRelation {
    /// A shared Boolean relation; no row represents a complete ownership world.
    observations: BTreeMap<String, GuardId>,
    reach: GuardId,
    internal: BTreeSet<PredicateId>,
    requirements: BTreeMap<String, GuardId>,
}
struct Reader<'a> {
    proof: &'a GuardedBodyProof,
    ids: &'a OwnershipIdentities,
    equations: &'a mut ContractEquations,
    bindings: HashMap<PredicateId, GuardId>,
    internal: BTreeSet<PredicateId>,
}
impl Reader<'_> {
    fn guard(&mut self, value: GuardId) -> Result<GuardId> {
        let saved = &self.proof.resources.guards;
        let mut pending = vec![value];
        let mut seen = BTreeSet::new();
        while let Some(g) = pending.pop() {
            if !seen.insert(g) {
                continue;
            }
            if let Some(d) = saved.decision(g).map_err(gap)? {
                if !self.bindings.contains_key(&d.predicate) {
                    let v = self.equations.arena.new_predicate();
                    self.internal
                        .extend(self.equations.arena.support(v).map_err(gap)?);
                    self.bindings.insert(d.predicate, v);
                }
                pending.extend([d.yes, d.no]);
            }
        }
        saved
            .instantiate(&mut self.equations.arena, value, &self.bindings)
            .map_err(gap)
    }
    fn conjunction(&mut self, terms: &[GuardId]) -> Result<GuardId> {
        let mut result = self.equations.arena.truth();
        for &g in terms {
            let g = self.guard(g)?;
            result = self.equations.arena.and(result, g).map_err(gap)?;
        }
        Ok(result)
    }
    fn component(&self, c: Component) -> String {
        match c {
            Component::Selected(id) | Component::Element(id) => match self.ids.selection_region(id)
            {
                Some(SelectionRegion::Element(Some(i))) => format!("Index({i})"),
                // The evaluated origin stays distinct; unknown coordinates are
                // never assumed disjoint or replaced by a fabricated index.
                other => format!("Selection({:?},{other:?})", self.ids.selection_origin(id)),
            },
            Component::Interval(range, _) => format!("Interval({range:?})"),
            other => format!("{other:?}"),
        }
    }
    fn path(&self, path: &[Component]) -> String {
        path.iter()
            .map(|c| self.component(*c))
            .collect::<Vec<_>>()
            .join("/")
    }
    fn input(&self, address: AddressId) -> Option<String> {
        let origin = self.proof.entry.input_origin(self.ids, address)?;
        Some(format!(
            "input{}:{}",
            origin.parameter,
            self.path(&origin.path)
        ))
    }
    fn add(&mut self, out: &mut BTreeMap<String, GuardId>, key: String, g: GuardId) -> Result<()> {
        if self.equations.arena.is_false(g).map_err(gap)? {
            return Ok(());
        }
        let old = out
            .get(&key)
            .copied()
            .unwrap_or(self.equations.arena.falsehood());
        out.insert(key, self.equations.arena.or(old, g).map_err(gap)?);
        Ok(())
    }
    fn anchor_positions(
        &self,
        point: StoragePointId,
        roots: &[(GuardId, OwnershipPosition, String)],
    ) -> Result<BTreeMap<OwnershipPosition, Vec<(Vec<GuardId>, String)>>> {
        let p = &self.proof.resources;
        let mut out: BTreeMap<OwnershipPosition, Vec<(Vec<GuardId>, String)>> = BTreeMap::new();
        for (under, root, role) in roots {
            let descendants = p
                .descendants
                .get(root)
                .into_iter()
                .flatten()
                .chain(std::iter::once(root));
            for position in descendants {
                let path = &position.path[root.path.len()..];
                let role = format!("{role}/{}", self.path(path));
                if out.get(position).is_some_and(|rows| {
                    rows.iter()
                        .any(|(terms, name)| name == &role && terms.first() == Some(under))
                }) {
                    continue;
                }
                for (g, _) in p
                    .storage
                    .at(&p.guards, position, point, *under)
                    .map_err(gap)?
                {
                    out.entry(position.clone())
                        .or_default()
                        .push((vec![*under, g], role.clone()));
                }
            }
        }
        Ok(out)
    }
    fn returns(&mut self, out: &mut BTreeMap<String, GuardId>) -> Result<GuardId> {
        let p = &self.proof.resources;
        let mut reach = self.equations.arena.falsehood();
        for &index in &self.proof.root_returns {
            let event = &self.proof.events[index];
            let GuardedWitness::Return {
                when,
                positions,
                output,
            } = &event.witness
            else {
                return Err(gap("non-return event"));
            };
            let returning = self.guard(*when)?;
            reach = self.equations.arena.or(reach, returning).map_err(gap)?;
            let mut roots = positions
                .iter()
                .map(|(g, pos)| (*g, pos.clone(), "result".to_owned()))
                .collect::<Vec<_>>();
            for (i, pos) in self.proof.entry.shadows.iter().enumerate() {
                roots.push((*when, pos.clone(), format!("shadow{i}")));
            }
            let roles = self.anchor_positions(event.point, &roots)?;
            let mut role_members: BTreeMap<&str, Vec<(&OwnershipPosition, &Vec<GuardId>)>> =
                BTreeMap::new();
            for (position, rows) in &roles {
                for (terms, role) in rows {
                    for (other, condition) in role_members.entry(role).or_default().iter() {
                        if *other != position {
                            let joint = condition
                                .iter()
                                .chain(terms)
                                .copied()
                                .chain(std::iter::once(*when))
                                .collect::<Vec<_>>();
                            if p.guards.all_compatible(&joint).map_err(gap)? {
                                return Err(gap(
                                    "distinct coexisting positions cannot share an interface role",
                                ));
                            }
                        }
                    }
                    role_members
                        .entry(role)
                        .or_default()
                        .push((position, terms));
                }
            }

            // Fresh storage roles are bound conditionally to the first reachable
            // interface endpoint. This preserves aliasing, including when a
            // different branch chooses a different endpoint for one identity.
            let mut aliases: BTreeMap<AddressId, BTreeMap<String, GuardId>> = BTreeMap::new();
            for (position, rs) in &roles {
                for (g, a) in p
                    .storage
                    .at(&p.guards, position, event.point, *when)
                    .map_err(gap)?
                {
                    for (terms, role) in rs {
                        let mut terms = terms.clone();
                        terms.extend([*when, g]);
                        let under = self.conjunction(&terms)?;
                        let entry = aliases.entry(*a).or_default();
                        self.add(entry, role.clone(), under)?;
                    }
                }
            }
            for (a, values) in &mut aliases {
                if let Some(input) = self.input(*a) {
                    let all = values
                        .values()
                        .try_fold(self.equations.arena.falsehood(), |acc, g| {
                            self.equations.arena.or(acc, *g).map_err(gap)
                        })?;
                    *values = BTreeMap::from([(input, all)]);
                    continue;
                }
                let mut covered = self.equations.arena.falsehood();
                for g in values.values_mut() {
                    let no = self.equations.arena.not(covered).map_err(gap)?;
                    let selected = self.equations.arena.and(*g, no).map_err(gap)?;
                    covered = self.equations.arena.or(covered, *g).map_err(gap)?;
                    *g = selected;
                }
            }
            for (g, operand) in output {
                if let Operand::Constant(c) = operand {
                    let under = self.conjunction(&[*when, *g])?;
                    self.add(out, format!("result.constant:{c:?}"), under)?;
                }
            }
            for (position, rs) in &roles {
                for (terms, role) in rs {
                    let mut terms = terms.clone();
                    terms.push(*when);
                    let base = self.conjunction(&terms)?;
                    macro_rules! field { ($($f:ident),*)=>{$(
                        for (g,v) in p.$f.at(&p.guards,position,event.point,*when).map_err(gap)? {
                            let g=self.guard(g)?; let g=self.equations.arena.and(base,g).map_err(gap)?;
                            self.add(out,format!("{role}.{}:{v:?}",stringify!($f)),g)?;
                        }
                    )*};}
                    field!(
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
                    self.add(
                        out,
                        format!("{role}.type:{:?}", p.types.get(position)),
                        base,
                    )?;
                    for (g, a) in p
                        .storage
                        .at(&p.guards, position, event.point, *when)
                        .map_err(gap)?
                    {
                        let g = self.guard(g)?;
                        let stored = self.equations.arena.and(base, g).map_err(gap)?;
                        let names = aliases.get(a).ok_or_else(|| gap("missing storage role"))?;
                        for (name, condition) in names {
                            let under =
                                self.equations.arena.and(stored, *condition).map_err(gap)?;
                            self.add(out, format!("{role}.storage:{name}"), under)?;
                        }
                        for (b, value) in p
                            .booleans
                            .at(&p.guards, a, event.point, *when)
                            .map_err(gap)?
                        {
                            let b = self.guard(b)?;
                            let at = self.equations.arena.and(stored, b).map_err(gap)?;
                            let yes = self.guard(*value)?;
                            let no = self.equations.arena.not(yes).map_err(gap)?;
                            for (v, c) in [(true, yes), (false, no)] {
                                let c = self.equations.arena.and(at, c).map_err(gap)?;
                                self.add(out, format!("{role}.boolean:{v}"), c)?;
                            }
                        }
                        for (address, tag) in p.tags.keys().filter(|(address, _)| address == a) {
                            for (b, ()) in p
                                .tags
                                .at(&p.guards, &(*address, *tag), event.point, *when)
                                .map_err(gap)?
                            {
                                let b = self.guard(b)?;
                                let b = self.equations.arena.and(stored, b).map_err(gap)?;
                                self.add(out, format!("{role}.tag:{tag:?}"), b)?;
                            }
                        }
                    }
                    for (g, v) in p
                        .bounds
                        .at(&p.guards, position, event.point, *when)
                        .map_err(gap)?
                    {
                        let g = self.guard(g)?;
                        let g = self.equations.arena.and(base, g).map_err(gap)?;
                        for (name, c) in aliases
                            .get(&v.storage)
                            .ok_or_else(|| gap("missing bounds role"))?
                        {
                            let g = self.equations.arena.and(g, *c).map_err(gap)?;
                            self.add(
                                out,
                                format!(
                                    "{role}.bounds:{name}:{:?}:{:?}:{}",
                                    v.address_range, v.bounds, v.derived
                                ),
                                g,
                            )?;
                        }
                    }
                    for (g, region) in p
                        .ownership_regions
                        .at(&p.guards, position, event.point, *when)
                        .map_err(gap)?
                    {
                        let g = self.guard(g)?;
                        let g = self.equations.arena.and(base, g).map_err(gap)?;
                        let names = if let Some(input) = self.input(region.address) {
                            BTreeMap::from([(input, self.equations.arena.truth())])
                        } else {
                            aliases
                                .get(&region.address)
                                .cloned()
                                .ok_or_else(|| gap("missing owner-stack region role"))?
                        };
                        for (name, c) in names {
                            let g = self.equations.arena.and(g, c).map_err(gap)?;
                            self.add(
                                out,
                                format!("{role}.region:{name}:{}", self.path(&region.path)),
                                g,
                            )?;
                        }
                    }
                    for (g, v) in p
                        .predecessor
                        .at(&p.guards, position, event.point, *when)
                        .map_err(gap)?
                    {
                        let g = self.guard(g)?;
                        let g = self.equations.arena.and(base, g).map_err(gap)?;
                        match v {
                            SavedPredecessor::Owner(previous) => {
                                let names = roles.get(previous).ok_or_else(|| {
                                    gap(format!("unrepresented surviving predecessor {previous:?}"))
                                })?;
                                for (terms, name) in names {
                                    let c = self.conjunction(terms)?;
                                    let g = self.equations.arena.and(g, c).map_err(gap)?;
                                    self.add(out, format!("{role}.predecessor:{name}"), g)?;
                                }
                            }
                            other => self.add(out, format!("{role}.predecessor:{other:?}"), g)?,
                        }
                    }
                    macro_rules! components { ($($f:ident),*)=>{$(
                        for (parent,c) in p.$f.keys().filter(|(parent,_)|parent==position) {
                            for (g,v) in p.$f.at(&p.guards,&(parent.clone(),*c),event.point,*when).map_err(gap)? {
                                let g=self.guard(g)?;let g=self.equations.arena.and(base,g).map_err(gap)?;
                                self.add(out,format!("{role}.{}:{}:{v:?}",stringify!($f),self.component(*c)),g)?;
                            }
                        }
                    )*};}
                    components!(children, constants);
                    for (parent, c) in p
                        .alternatives
                        .keys()
                        .filter(|(parent, _)| parent == position)
                    {
                        for (g, v) in p
                            .alternatives
                            .at(&p.guards, &(parent.clone(), *c), event.point, *when)
                            .map_err(gap)?
                        {
                            let g = self.guard(g)?;
                            let g = self.equations.arena.and(base, g).map_err(gap)?;
                            self.add(out, format!("{role}.alternative:{c:?}:{v:?}"), g)?;
                        }
                    }
                    for (parent, id) in p.insertions.keys().filter(|(parent, _)| parent == position)
                    {
                        for (g, c) in p
                            .insertions
                            .at(&p.guards, &(parent.clone(), *id), event.point, *when)
                            .map_err(gap)?
                        {
                            let g = self.guard(g)?;
                            let g = self.equations.arena.and(base, g).map_err(gap)?;
                            self.add(
                                out,
                                format!(
                                    "{role}.insertion:{:?}:{}",
                                    self.ids.selection_origin(*id),
                                    self.component(*c)
                                ),
                                g,
                            )?;
                        }
                    }
                }
            }
        }
        Ok(reach)
    }
}
impl ContractEquations {
    pub fn relation(
        &mut self,
        proof: &GuardedBodyProof,
        ids: &OwnershipIdentities,
    ) -> Result<ContractRelation> {
        let mut r = Reader {
            proof,
            ids,
            equations: self,
            bindings: HashMap::new(),
            internal: BTreeSet::new(),
        };
        // Formal input fields are shared between generations. Other predicates
        // are fresh equation variables, jointly existentially quantified below.
        let mut declared = BTreeSet::new();
        for origin in &proof.predicates {
            let key = match &origin.source {
                ValuePredicateSource::InputDisposition(input) => Some(format!("mode:{input:?}")),
                ValuePredicateSource::Storage(a) => {
                    r.input(*a).map(|name| format!("{name}:{:?}", origin.test))
                }
                ValuePredicateSource::Constant(c) => {
                    Some(format!("constant:{c:?}:{:?}", origin.test))
                }
                _ => None,
            };
            if let Some(key) = key {
                if declared.insert(key.clone()) {
                    if let Some(d) = proof
                        .resources
                        .guards
                        .decision(origin.condition)
                        .map_err(gap)?
                    {
                        let v = *r
                            .equations
                            .formal
                            .entry(key)
                            .or_insert_with(|| r.equations.arena.new_predicate());
                        r.bindings.insert(d.predicate, v);
                    }
                }
            }
        }
        let mut observations = BTreeMap::new();
        let reach = r.returns(&mut observations)?;
        let mut requirements = BTreeMap::new();
        for event in proof.events.iter() {
            if let GuardedWitness::Action(action) = &event.witness {
                for (g, position) in &action.position {
                    for (stored, address) in proof
                        .resources
                        .storage
                        .at(&proof.resources.guards, position, event.point, action.when)
                        .map_err(gap)?
                    {
                        if let Some(input) = r.input(*address) {
                            let under = r.conjunction(&[action.when, *g, stored])?;
                            let source = &proof.resources.points[event.point.ordinal()].source;
                            r.add(
                                &mut requirements,
                                format!(
                                    "{:?}:{:?}:{:?}:{:?}:{input}:{:?}",
                                    source.body,
                                    source.block,
                                    source.instruction,
                                    action.kind,
                                    action.ty
                                ),
                                under,
                            )?;
                        }
                    }
                }
                // Ending actions may already have removed their holder column.
                // Their saved storage/copy coordinates remain authoritative input
                // provenance; never infer that such a prefix had no effect.
                for (field, coordinates) in [
                    ("region", &action.region),
                    ("copied_from", &action.copied_from),
                ] {
                    for (g, address) in coordinates {
                        if let Some(input) = r.input(*address) {
                            let under = r.conjunction(&[action.when, *g])?;
                            let source = &proof.resources.points[event.point.ordinal()].source;
                            r.add(
                                &mut requirements,
                                format!(
                                    "{:?}:{:?}:{:?}:{:?}:{field}:{input}:{:?}",
                                    source.body,
                                    source.block,
                                    source.instruction,
                                    action.kind,
                                    action.ty
                                ),
                                under,
                            )?;
                        }
                    }
                }
                for (g, input) in &action.external {
                    let under = r.conjunction(&[action.when, *g])?;
                    r.add(
                        &mut requirements,
                        format!("external:{:?}:{input:?}", action.kind),
                        under,
                    )?;
                }
            }
        }
        for g in requirements.values_mut() {
            for variable in &r.internal {
                *g = r.equations.arena.exists(*g, *variable).map_err(gap)?;
            }
        }
        Ok(ContractRelation {
            observations,
            reach,
            internal: r.internal,
            requirements,
        })
    }
    fn simulation(
        &mut self,
        source: &ContractRelation,
        target: &ContractRelation,
        keys: &BTreeSet<String>,
    ) -> Result<ContractSimulation> {
        let mut factors = vec![source.reach];
        for key in keys {
            let left = source
                .observations
                .get(key)
                .copied()
                .unwrap_or(self.arena.falsehood());
            let right = target
                .observations
                .get(key)
                .copied()
                .unwrap_or(self.arena.falsehood());
            let mismatch = self.arena.xor(left, right).map_err(gap)?;
            let equal = self.arena.not(mismatch).map_err(gap)?;
            if !self.arena.is_true(equal).map_err(gap)? {
                factors.push(equal);
            }
        }
        let projected = self
            .arena
            .project_factors(&factors, &source.internal)
            .map_err(gap)?;
        Ok(ContractSimulation {
            factors,
            variables: source.internal.iter().copied().collect(),
            target: target.reach,
            projected,
        })
    }
    pub fn closure(
        &mut self,
        a: &ContractRelation,
        b: &ContractRelation,
        generation: usize,
    ) -> Result<Option<ContractFixedPoint>> {
        if a.requirements != b.requirements {
            return Ok(None);
        }
        let keys: BTreeSet<_> = a
            .observations
            .keys()
            .chain(b.observations.keys())
            .cloned()
            .collect();
        let forward = self.simulation(a, b, &keys)?;
        if !self
            .arena
            .implies(forward.target, forward.projected)
            .map_err(gap)?
        {
            return Ok(None);
        }
        let reverse = self.simulation(b, a, &keys)?;
        if !self
            .arena
            .implies(reverse.target, reverse.projected)
            .map_err(gap)?
        {
            return Ok(None);
        }
        Ok(Some(ContractFixedPoint {
            generation,
            guards: self.arena.save_proof(),
            simulations: vec![forward, reverse],
            fields: keys.into_iter().collect(),
            requirements: b
                .requirements
                .iter()
                .map(|(k, g)| (k.clone(), *g))
                .collect(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn relation(
        e: &ContractEquations,
        rows: BTreeMap<String, GuardId>,
        internal: BTreeSet<PredicateId>,
    ) -> ContractRelation {
        ContractRelation {
            observations: rows,
            reach: e.arena.truth(),
            internal,
            requirements: BTreeMap::new(),
        }
    }
    #[test]
    fn field_simulation_preserves_joint_correlations_in_both_directions() {
        let mut e = ContractEquations::default();
        let a = e.arena.new_predicate();
        let b = e.arena.new_predicate();
        let c = e.arena.new_predicate();
        let left = relation(
            &e,
            BTreeMap::from([("first".into(), a), ("second".into(), a)]),
            e.arena.support(a).unwrap(),
        );
        let mut right_vars = e.arena.support(b).unwrap();
        right_vars.extend(e.arena.support(c).unwrap());
        let independent = relation(
            &e,
            BTreeMap::from([("first".into(), b), ("second".into(), c)]),
            right_vars,
        );
        assert!(e.closure(&left, &independent, 2).unwrap().is_none());
        let renamed = relation(
            &e,
            BTreeMap::from([("first".into(), b), ("second".into(), b)]),
            e.arena.support(b).unwrap(),
        );
        let certificate = e.closure(&left, &renamed, 2).unwrap().unwrap();
        assert!(certificate.is_closed());
        assert_eq!(certificate.simulations.len(), 2);
    }
    #[test]
    fn forty_independent_fields_close_without_a_cartesian_output_relation() {
        let mut e = ContractEquations::default();
        let mut left = BTreeMap::new();
        let mut right = BTreeMap::new();
        let mut lv = BTreeSet::new();
        let mut rv = BTreeSet::new();
        for i in 0..40 {
            let a = e.arena.new_predicate();
            let b = e.arena.new_predicate();
            left.insert(format!("field{i}"), a);
            right.insert(format!("field{i}"), b);
            lv.extend(e.arena.support(a).unwrap());
            rv.extend(e.arena.support(b).unwrap());
        }
        let a = relation(&e, left, lv);
        let b = relation(&e, right, rv);
        let certificate = e.closure(&a, &b, 2).unwrap().unwrap();
        assert!(certificate.is_closed());
        assert_eq!(certificate.fields.len(), 40);
        assert!(
            certificate.guards.node_count() < 1024,
            "{} guard nodes",
            certificate.guards.node_count()
        );
    }
    #[test]
    fn input_modes_prefix_requirements_and_missing_fields_cannot_be_erased() {
        let mut e = ContractEquations::default();
        let mode = e.arena.new_predicate();
        let a = relation(&e, BTreeMap::from([("debt".into(), mode)]), BTreeSet::new());
        let mut b = relation(&e, BTreeMap::new(), BTreeSet::new());
        assert!(e.closure(&a, &b, 2).unwrap().is_none());
        b.observations = a.observations.clone();
        b.requirements.insert("write input".into(), mode);
        assert!(e.closure(&a, &b, 2).unwrap().is_none());
        b.requirements.clear();
        let mut certificate = e.closure(&a, &b, 2).unwrap().unwrap();
        assert!(certificate.is_closed());
        certificate.simulations[0].projected = certificate.guards.falsehood();
        assert!(!certificate.is_closed());
    }
}
