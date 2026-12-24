//! Read-only access to the saved field journal and conditional stack graph.
use super::*;
pub(super) enum SavedOrBorrowed<'a, T> {
    Saved(Arc<T>),
    Borrowed(&'a T),
}
impl<T> std::ops::Deref for SavedOrBorrowed<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        match self {
            Self::Saved(v) => v,
            Self::Borrowed(v) => v,
        }
    }
}
pub(super) enum StackAccess<'a> {
    Saved(ConditionalStacks<OwnershipPosition>),
    Borrowed(
        &'a mut ConditionalStacks<OwnershipPosition>,
        Option<crate::ownership::conditional_stack::StackQueryCache<OwnershipPosition>>,
    ),
}
impl std::ops::Deref for StackAccess<'_> {
    type Target = ConditionalStacks<OwnershipPosition>;
    fn deref(&self) -> &Self::Target {
        match self {
            Self::Saved(v) => v,
            Self::Borrowed(v, _) => v,
        }
    }
}
impl std::ops::DerefMut for StackAccess<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match self {
            Self::Saved(v) => v,
            Self::Borrowed(v, _) => v,
        }
    }
}
impl Drop for StackAccess<'_> {
    fn drop(&mut self) {
        if let Self::Borrowed(stack, cache) = self {
            if let Some(cache) = cache.take() {
                stack.restore_query_cache(cache);
            }
        }
    }
}
pub(super) struct LocalContext<'a> {
    pub(super) raw: SavedOrBorrowed<'a, LocalEvolution>,
    pub(super) guards: GuardProof,
    pub(super) stacks: Mutex<StackAccess<'a>>,
    pub(super) ids: Arc<IdentityLookup>,
    pub(super) reads: HashSet<TypeId>,
    pub(super) predecessors: BTreeMap<SavedPredecessor, SavedPredecessor>,
    changes: std::sync::OnceLock<Changes>,
    // Public guards and scratch arena IDs must never share a lookup table.
    pub(super) resolved: Mutex<HashMap<(usize, OwnershipPosition, &'static str), GuardId>>,
    /// Conditions are independent of caller reach. They are valid from the
    /// last relevant mutation until another mutation changes a dependency.
    /// This cache is not populated by instructions and contains no state roots.
    pub(super) conditions: Mutex<HashMap<(usize, OwnershipPosition, &'static str), GuardId>>,
}
impl std::fmt::Debug for LocalContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalEvolution")
            .field("changes", &self.raw.count())
            .finish()
    }
}
impl<'a> LocalContext<'a> {
    pub(super) fn new(
        raw: SavedOrBorrowed<'a, LocalEvolution>,
        stacks: StackAccess<'a>,
        guards: GuardProof,
        ids: Arc<IdentityLookup>,
        types: &crate::types::TypeTable,
    ) -> Self {
        let mut predecessors =
            BTreeMap::from([(SavedPredecessor::Definitive, SavedPredecessor::Definitive)]);
        let mut reads = HashSet::new();
        for p in raw
            .fields_by_position
            .keys()
            .chain(raw.positions.rows.keys())
        {
            let value = SavedPredecessor::Owner(p.clone());
            predecessors.insert(value.clone(), value);
        }
        for value in stacks.possible_predecessors() {
            predecessors.insert(value.clone(), value);
        }
        for rows in raw.storage.rows.values() {
            for (_, fact) in rows {
                for value in fact.values() {
                    if let StructuralValue::Storage(Some(address)) = value {
                        if let Some(address) = ids.address(*address) {
                            if types.is_read(address.ty) {
                                reads.insert(address.ty);
                            }
                        }
                    }
                }
            }
        }
        Self {
            raw,
            guards,
            stacks: Mutex::new(stacks),
            ids,
            reads,
            predecessors,
            changes: Default::default(),
            resolved: Default::default(),
            conditions: Mutex::new(HashMap::new()),
        }
    }
    pub(super) fn changes(&self) -> &Changes {
        self.changes.get_or_init(|| Changes::index(&self.raw))
    }

    /// One exported field condition per dependency revision. A different
    /// caller guard is applied by LocalColumn after reading this answer.
    pub(super) fn resolved_when(
        &self,
        point: StoragePointId,
        p: &OwnershipPosition,
        field: &'static str,
        read: impl FnOnce(&mut LocalQuery<'_, '_>) -> Result<GuardId, EvolvingError>,
    ) -> Result<GuardId, GuardedResourceError> {
        let key = (self.changes().revision(p.owner, point), p.clone(), field);
        if let Some(guard) = self
            .resolved
            .lock()
            .map_err(|_| GuardError::InvalidNode)?
            .get(&key)
            .copied()
        {
            return Ok(guard);
        }
        let answer = self.query(point, self.guards.truth(), |q| {
            let present = q.present(p)?;
            let guard = if q.guards.is_false(present)? {
                present
            } else {
                let value = read(q)?;
                q.guards.and(present, value)?
            };
            Ok(vec![(guard, ())])
        })?[0]
            .0;
        let mut map = self.resolved.lock().map_err(|_| GuardError::InvalidNode)?;
        if map.len() >= 65_536 {
            map.clear();
        }
        map.insert(key, answer);
        Ok(answer)
    }

    pub(super) fn validate(
        &self,
        proof: &GuardProof,
        point: StoragePointId,
        when: GuardId,
    ) -> Result<(), GuardedResourceError> {
        proof.is_false(when)?;
        proof.is_true(self.guards.truth())?;
        if self.raw.domain != Some(point.domain()) || point.ordinal() >= self.raw.frames.len() {
            return Err(GuardedResourceError::ForeignPoint);
        }
        Ok(())
    }
    pub(super) fn query<'c, T>(
        &'c self,
        point: StoragePointId,
        when: GuardId,
        action: impl FnOnce(&mut LocalQuery<'_, '_>) -> Result<Vec<(GuardId, T)>, EvolvingError>,
    ) -> Result<Vec<(GuardId, T)>, GuardedResourceError> {
        self.guards.query_values(when, |arena, when| {
            let mut stacks = self.stacks.lock().map_err(|_| GuardError::InvalidNode)?;
            let mut q = LocalQuery {
                ctx: self,
                point,
                chain: self.raw.chain(point),
                guards: arena,
                stacks: &mut stacks,
            };
            let values = action(&mut q).map_err(|e| match e {
                EvolvingError::Guard(g) => GuardedResourceError::Guard(g),
                _ => GuardedResourceError::ConflictingValues,
            })?;
            // Return field guards, not their intersection with the caller's
            // query: consumers keep query guard and field guard separately.
            let _ = when;
            Ok(values)
        })
    }
}
pub(super) struct LocalQuery<'a, 'b> {
    pub(super) ctx: &'a LocalContext<'b>,
    pub(super) point: StoragePointId,
    pub(super) chain: &'a [ActivationId],
    pub(super) guards: &'a mut GuardArena,
    pub(super) stacks: &'a mut ConditionalStacks<OwnershipPosition>,
}
impl LocalQuery<'_, '_> {
    pub(super) fn position(&self, p: &OwnershipPosition) -> Option<&EvolvingPositionFacts> {
        self.ctx
            .raw
            .positions
            .at(p, self.point)
            .and_then(Option::as_ref)
    }
    pub(super) fn structural(
        &self,
        p: &OwnershipPosition,
        field: StructuralField,
    ) -> ConditionalFact<StructuralValue> {
        self.structural_ref(p, &field)
            .cloned()
            .unwrap_or_else(|| ConditionalFact::known(field.absent()))
    }
    pub(super) fn structural_ref(
        &self,
        p: &OwnershipPosition,
        field: &StructuralField,
    ) -> Option<&ConditionalFact<StructuralValue>> {
        self.ctx.raw.structural_at(p, field, self.point)
    }
    pub(super) fn child_fields(&self, p: &OwnershipPosition) -> Vec<Component> {
        self.ctx
            .raw
            .fields_by_position
            .get(p)
            .into_iter()
            .flatten()
            .filter_map(|f| {
                if let StructuralField::Child(c) = f {
                    Some(*c)
                } else {
                    None
                }
            })
            .collect()
    }
    pub(super) fn resource_memberships(&self, p: &OwnershipPosition) -> Vec<ConditionalFact<Option<OwnershipPosition>>> {
        self.ctx.raw.fields_by_position.get(p).into_iter().flatten()
            .filter(|field| matches!(field, StructuralField::Resource(_)))
            .map(|field| self.structural(p, field.clone()).map(|value| match value {
                StructuralValue::Resource(member) => member.clone(), _ => None,
            })).collect()
    }
    pub(super) fn stack(&self, r: &StackRegion) -> Option<StackId> {
        self.ctx.raw.stacks.at(r, self.point).copied().flatten()
    }
    pub(super) fn activation_live_when(
        &mut self,
        id: ActivationId,
    ) -> Result<GuardId, EvolvingError> {
        if !self.chain.contains(&id) {
            return Ok(self.guards.falsehood());
        }
        let scope = self
            .ctx
            .raw
            .scopes
            .at(&id, self.point)
            .ok_or(EvolvingError::ForeignScope)?;
        let open = self.guards.not(scope.settled)?;
        Ok(self.guards.and(scope.entry, open)?)
    }
    pub(super) fn owner_live_when(&mut self, owner: OwnerId) -> Result<GuardId, EvolvingError> {
        // Origin metadata is attached to every position's scope activation.
        match self.ctx.raw.owner_origin(owner, self.point) {
            Some(id) => self.activation_live_when(id),
            None => Ok(self.guards.falsehood()),
        }
    }
    pub(super) fn cached(
        &mut self,
        kind: &'static str,
        p: &OwnershipPosition,
        read: impl FnOnce(&mut Self) -> Result<GuardId, EvolvingError>,
    ) -> Result<GuardId, EvolvingError> {
        let key = (
            self.ctx.changes().revision(p.owner, self.point),
            p.clone(),
            kind,
        );
        if let Some(value) = self
            .ctx
            .conditions
            .lock()
            .map_err(|_| GuardError::InvalidNode)?
            .get(&key)
            .copied()
        {
            return Ok(value);
        }
        let value = read(self)?;
        // Cache eviction changes no field or evidence. Absent resources do not
        // need an entry for every later point at which a consumer asks for them.
        if !self.guards.is_false(value)? {
            let mut cache = self
                .ctx
                .conditions
                .lock()
                .map_err(|_| GuardError::InvalidNode)?;
            if cache.len() >= 65_536 {
                cache.clear();
            }
            cache.insert(key, value);
        }
        Ok(value)
    }
    /// Return the bottom local owner only where this position belongs to
    /// its stack and actually masks another owner.
    pub(super) fn mask_sources(
        &mut self,
        p: &OwnershipPosition,
        when: GuardId,
    ) -> Result<Vec<(GuardId, OwnershipPosition)>, EvolvingError> {
        let mut sources = vec![];
        let regions = self.structural(p, StructuralField::Region);
        for (under, value) in regions.guarded_values(self.guards, when)? {
            let StructuralValue::Region(Some(region)) = value else {
                continue;
            };
            let Some(stack) = self.stack(region) else {
                continue;
            };
            let member = self.stacks.contains_when(self.guards, stack, p)?;
            let live = self.guards.and(under, member)?;
            if self.guards.is_false(live)? {
                continue;
            }
            if let Some(origin) = self.stacks.linear_origin(stack) {
                if origin != p {
                    sources.push((live, origin.clone()));
                }
                continue;
            }
            for (source, guard, below) in self.stacks.entries(self.guards, stack, live)? {
                if source == *p {
                    continue;
                }
                let bottom = below.predicate(self.guards, |target| {
                    !matches!(target, ConditionalTop::Owner(_))
                })?;
                let selected = self.guards.and(guard, bottom)?;
                if !self.guards.is_false(selected)? {
                    sources.push((selected, source));
                }
            }
        }
        Ok(sources)
    }

    pub(super) fn present(&mut self, p: &OwnershipPosition) -> Result<GuardId, EvolvingError> {
        let live = self.owner_live_when(p.owner)?;
        if self.guards.is_false(live)? {
            return Ok(live);
        }
        self.cached("present", p, |q| q.present_uncached(p))
    }
    fn present_uncached(&mut self, p: &OwnershipPosition) -> Result<GuardId, EvolvingError> {
        let mut live = self.position_present_when(p)?;
        if self.guards.is_false(live)? {
            return Ok(live);
        }
        for depth in 0..p.path.len() {
            let mut a = p.clone();
            a.path.truncate(depth);
            let active = self.position_active_when(&a)?;
            live = self.guards.and(live, active)?;
            if self.guards.is_false(live)? {
                return Ok(live);
            }
        }
        let regions = self.structural(p, StructuralField::Region);
        let mut member = self.guards.falsehood();
        for (under, value) in regions.guarded_values(self.guards, live)? {
            if let StructuralValue::Region(Some(r)) = value {
                if let Some(root) = self.stack(r) {
                    let contains = self.stacks.contains_when(self.guards, root, p)?;
                    let g = self.guards.and(under, contains)?;
                    member = self.guards.or(member, g)?;
                }
            }
        }
        Ok(member)
    }
}
position_queries!(LocalQuery<'_, '_>);

/// Sparse reverse index of the same committed changes used by the memory
/// cursor. Context changes split all intervals without copying any state.
pub(super) struct Changes {
    pub(super) owners: Vec<Vec<OwnerId>>,
    revisions: HashMap<OwnerId, Vec<usize>>,
    contexts: Vec<usize>,
}
impl Changes {
    fn index(raw: &LocalEvolution) -> Self {
        let mut edits = vec![vec![]; raw.frames.len()];
        for (position, rows) in &raw.positions.rows {
            for &(at, _) in rows {
                edits[at].push(position.owner);
            }
        }
        for (position, rows) in &raw.storage.rows {
            for &(at, _) in rows {
                edits[at].push(position.owner);
            }
        }
        for ((position, _), rows) in &raw.fields.rows {
            for &(at, _) in rows {
                edits[at].push(position.owner);
            }
        }
        for (position, regions) in &raw.regions_by_position {
            for region in regions {
                if let Some(rows) = raw.stacks.rows.get(region) {
                    for &(at, _) in rows {
                        edits[at].push(position.owner);
                    }
                }
            }
        }
        for (&owner, activation) in &raw.origins {
            if let Some(rows) = raw.scopes.rows.get(activation) {
                for &(at, _) in rows {
                    edits[at].push(owner);
                }
            }
        }
        for row in &mut edits {
            row.sort_unstable();
            row.dedup();
        }
        // A carrier's availability depends transitively on its members.
        // Include nested carriers and shared stacks without unfolding cases.
        let mut carriers = BTreeMap::<OwnerId, BTreeSet<OwnerId>>::new();
        for ((position, field), rows) in &raw.fields.rows {
            if !matches!(field, StructuralField::Resource(_)) {
                continue;
            }
            for (_, row) in rows {
                for value in row.values() {
                    if let StructuralValue::Resource(Some(member)) = value {
                        carriers
                            .entry(member.owner)
                            .or_default()
                            .insert(position.owner);
                    }
                }
            }
        }

        let mut revisions = HashMap::<_, Vec<_>>::new();
        for (at, owners) in edits.iter_mut().enumerate() {
            if !carriers.is_empty() {
                let mut pending = std::mem::take(owners);
                let mut seen = BTreeSet::new();
                while let Some(owner) = pending.pop() {
                    if seen.insert(owner)
                        && let Some(parents) = carriers.get(&owner)
                    {
                        pending.extend(parents);
                    }
                }
                owners.extend(seen);
            }
            for &owner in owners.iter() {
                revisions.entry(owner).or_default().push(at);
            }
        }
        let mut contexts = vec![0; raw.frames.len()];
        for &(at, _) in raw.scopes.rows.values().flatten() {
            contexts[at] = at;
        }
        for (at, pair) in raw.frames.windows(2).enumerate() {
            if pair[0] != pair[1] {
                contexts[at + 1] = at + 1;
            }
        }
        for at in 1..contexts.len() {
            contexts[at] = contexts[at].max(contexts[at - 1]);
        }
        Self {
            owners: edits,
            revisions,
            contexts,
        }
    }

    pub(super) fn revision(&self, owner: OwnerId, point: StoragePointId) -> usize {
        let at = point.ordinal();
        let context = self.contexts[at];
        let Some(changes) = self.revisions.get(&owner) else {
            return context;
        };
        let end = changes.partition_point(|&change| change <= at);
        if end == 0 {
            context
        } else {
            context.max(changes[end - 1])
        }
    }
}
