//! Seal or borrow the local proof for normal consumers and cycle certification.
use super::*;
fn view<'a>(
    publisher: &publication::EvolvingResourcePublisher,
    ctx: Arc<LocalContext<'a>>,
) -> publication::EvolvingResourceView<'a> {
    let raw = &ctx.raw;
    let positions = publisher
        .known_positions
        .iter()
        .cloned()
        .collect::<Vec<_>>();
    let mut children_keys = vec![];
    let mut alternatives_keys = vec![];
    let mut constant_keys = vec![];
    let mut insertion_keys = vec![];
    let mut membership_keys = vec![];
    for (p, fields) in &raw.fields_by_position {
        for field in fields {
            match field {
                StructuralField::Child(c) => children_keys.push((p.clone(), *c)),
                StructuralField::Alternative(t) => alternatives_keys.push((p.clone(), *t)),
                StructuralField::StoredConstant(c) => constant_keys.push((p.clone(), *c)),
                StructuralField::Insertion(i) => insertion_keys.push((p.clone(), *i)),
                StructuralField::Resource(r) => membership_keys.push((p.clone(), r.clone())),
                _ => {}
            }
        }
    }
    publication::EvolvingResourceView {
        guards: ctx.guards.clone(),
        points: publisher.points.clone(),
        scopes: LocalColumn::new(&ctx, raw.scopes.rows.keys().copied(), scopes),
        slots: LocalColumn::new(&ctx, raw.known_slots.iter().copied(), slots),
        declarations: LocalColumn::new(&ctx, raw.known_slots.iter().copied(), declarations),
        projections: LocalColumn::new(&ctx, raw.known_operands.iter().copied(), projections),
        receiver_regions: LocalColumn::new(
            &ctx,
            raw.known_operands.iter().copied(),
            receiver_regions,
        ),
        receiver_positions: LocalColumn::new(
            &ctx,
            raw.known_operands.iter().copied(),
            receiver_positions,
        ),
        receiver_storage: LocalColumn::new(
            &ctx,
            raw.known_operands.iter().copied(),
            receiver_storage,
        ),
        booleans: LocalColumn::new(&ctx, raw.booleans.rows.keys().copied(), booleans),
        tags: LocalColumn::new(&ctx, raw.tags.rows.keys().copied(), tags),
        children: LocalColumn::new(&ctx, children_keys, children),
        memberships: LocalColumn::new(&ctx, membership_keys, memberships),
        alternatives: LocalColumn::new(&ctx, alternatives_keys, alternatives),
        constants: LocalColumn::new(&ctx, constant_keys, constants),
        insertions: LocalColumn::new(&ctx, insertion_keys, insertions),
        storage: LocalColumn::new(&ctx, positions.iter().cloned(), storage),
        bounds: LocalColumn::new(&ctx, positions.iter().cloned(), bounds),
        initialized: LocalColumn::new(&ctx, positions.iter().cloned(), initialized),
        initializing: LocalColumn::new(&ctx, positions.iter().cloned(), initializing),
        active: LocalColumn::new(&ctx, positions.iter().cloned(), active),
        available: LocalColumn::new(&ctx, positions.iter().cloned(), available),
        read: LocalColumn::new(&ctx, positions.iter().cloned(), read),
        predecessor: LocalColumn::new(&ctx, positions.iter().cloned(), predecessor),
        opaque: LocalColumn::new(&ctx, positions.iter().cloned(), opaque),
        lengths: LocalColumn::new(&ctx, positions.iter().cloned(), lengths),
        incoming: LocalColumn::new(&ctx, positions.iter().cloned(), incoming),
        contents: LocalColumn::new(&ctx, positions.iter().cloned(), contents),
        ownership_regions: LocalColumn::new(&ctx, positions.iter().cloned(), regions),
        storage_positions: publisher.storage_positions.clone(),
        sources: publisher.sources.clone(),
        named_positions: publisher.named_positions.clone(),
        descendants: publisher.descendants.clone(),
        constant_values: publisher.constant_values.clone(),
        owner_origins: publisher.owner_origins.clone(),
        types: publisher.types.clone(),
        births: publisher.births.clone(),
        owner_births: publisher.owner_births.clone(),
    }
}
pub(in crate::ownership::evolving) fn finish(
    publisher: publication::EvolvingResourcePublisher,
    guards: GuardProof,
    state: &mut EvolvingScopeState,
    ids: &OwnershipIdentities,
    types: &crate::types::TypeTable,
) -> publication::EvolvingResourceProof {
    let stacks = std::mem::replace(&mut state.stacks, ConditionalStacks::new(&state.guards));
    // Move the journal into immutable publication. Temporarily moving it out
    // leaves only identity/provenance indexes in publisher, never state roots.
    let mut publisher = publisher;
    let raw = std::mem::take(&mut publisher.local);
    let ctx = Arc::new(LocalContext::new(
        SavedOrBorrowed::Saved(Arc::new(raw)),
        StackAccess::Saved(stacks),
        guards,
        ids.snapshot_metadata(),
        types,
    ));
    view(&publisher, ctx)
}
impl publication::EvolvingResourcePublisher {
    fn borrowed<'a>(
        &'a self,
        engine: &Engine<'_>,
        stacks: &'a mut ConditionalStacks<OwnershipPosition>,
        guards: GuardProof,
    ) -> publication::EvolvingResourceView<'a> {
        let cache = stacks.take_query_cache();
        let ctx = Arc::new(LocalContext::new(
            SavedOrBorrowed::Borrowed(&self.local),
            StackAccess::Borrowed(stacks, Some(cache)),
            guards,
            engine.ids.snapshot_metadata(),
            engine.types,
        ));
        view(self, ctx)
    }
    pub fn boundary_equation(
        &self,
        engine: &Engine<'_>,
        state: &mut EvolvingScopeState,
        left: StoragePointId,
        right: StoragePointId,
        descriptors: &[DescriptorLifetime],
    ) -> Result<Option<BoundaryEquation>, ValidationError> {
        let guards = state.guards.save_proof();
        self.borrowed(engine, &mut state.stacks, guards)
            .boundary_equation(&state.guards, left, right, descriptors)
    }
    pub fn relational_boundary_equation(
        &self,
        engine: &Engine<'_>,
        state: &mut EvolvingScopeState,
        left: StoragePointId,
        right: StoragePointId,
        floor: StoragePointId,
        descriptors: &[DescriptorLifetime],
    ) -> Result<Option<BoundaryEquation>, ValidationError> {
        let guards = state.guards.save_proof();
        self.borrowed(engine, &mut state.stacks, guards)
            .relational_boundary_equation(&mut state.guards, left, right, floor, descriptors)
    }
    pub fn has_persistent_insertion_growth(
        &self,
        engine: &Engine<'_>,
        state: &mut EvolvingScopeState,
        left: StoragePointId,
        right: StoragePointId,
    ) -> Result<bool, ValidationError> {
        let guards = state.guards.save_proof();
        self.borrowed(engine, &mut state.stacks, guards)
            .has_persistent_insertion_growth(&state.guards, left, right)
    }
}
