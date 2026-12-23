//! Read saved typed places, ownership witnesses and physical storage provenance.
use super::*;
impl Lowerer<'_> {
    pub(super) fn unit_resource(&self, id: usize) -> bool {
        matches!(
            self.program
                .types()
                .get(self.plan.sites[self.plan.reservations[id].site.0].key.ty),
            Some(Type::Unit)
        )
    }
    pub(super) fn place(
        &self,
        p: &crate::ownership::Place,
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<Place, Error> {
        let mut ty = *types
            .get(&p.slot)
            .ok_or_else(|| self.gap("missing place type"))?;
        let mut result = Place::whole(p.slot);
        for projection in &p.path {
            if let Some(Type::Sequence(element)) = self.program.types().get(ty) {
                let element = *element;
                match projection {
                    crate::ownership::Projection::Saved(node) => {
                        let selected = self
                            .sequence_slots
                            .borrow()
                            .get(node)
                            .copied()
                            .ok_or_else(|| self.gap("missing captured sequence element"))?;
                        result = Place::whole(selected.1);
                    }
                    crate::ownership::Projection::Static(component) => {
                        if let Some(slot) = self.stored_sequence_slot(*component) {
                            result = Place::whole(slot);
                        } else {
                            result.fields.push(self.sequence_component(ty, *component)?);
                        }
                    }
                }
                ty = element;
                continue;
            }
            let crate::ownership::Projection::Static(component) = projection else {
                return Err(self.gap("dynamic selection requires saved element binding"));
            };
            let field = self
                .program
                .memory()
                .unwrap()
                .layouts
                .get(ty)
                .and_then(|l| l.fields.get(component))
                .ok_or_else(|| self.gap("missing component layout"))?;
            ty = field.ty;
            result.fields.push(self.cell(field)?);
        }
        Ok(result)
    }
    pub(super) fn place_type(
        &self,
        p: &crate::ownership::Place,
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<TypeId, Error> {
        let mut ty = *types
            .get(&p.slot)
            .ok_or_else(|| self.gap("missing place type"))?;
        for projection in &p.path {
            if let Some(Type::Sequence(element)) = self.program.types().get(ty) {
                ty = *element;
            } else {
                let crate::ownership::Projection::Static(component) = projection else {
                    return Err(self.gap("missing typed dynamic projection"));
                };
                ty = self
                    .program
                    .memory()
                    .unwrap()
                    .layouts
                    .get(ty)
                    .and_then(|l| l.fields.get(component))
                    .ok_or_else(|| self.gap("missing typed component"))?
                    .ty;
            }
        }
        Ok(ty)
    }
    pub(super) fn cell(&self, f: &crate::memory::FieldLayout) -> Result<ComponentLayout, Error> {
        let layout = self
            .program
            .memory()
            .unwrap()
            .layouts
            .get(f.ty)
            .ok_or_else(|| self.gap("missing child layout"))?
            .layout;
        Ok(ComponentLayout {
            sequence: None,
            ty: f.ty,
            link_offset: f.link_offset,
            inline_offset: f.inline_offset,
            layout,
        })
    }
    pub(super) fn fields(&self, ty: TypeId) -> Result<Vec<ComponentLayout>, Error> {
        self.value_kind(ty)?;
        Ok(self
            .program
            .memory()
            .unwrap()
            .layouts
            .get(ty)
            .ok_or_else(|| self.gap("missing layout"))?
            .fields
            .values()
            .map(|f| self.cell(f))
            .collect::<Result<_, _>>()?)
    }
    pub(super) fn assignment_candidates(
        &self,
        target: &crate::ownership::Place,
        point: (BlockId, Option<usize>),
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<Vec<AssignmentCandidate>, Error> {
        let mut selected = vec![];
        for row in &self.body.proof.steps {
            if (row.block, row.instruction) != point
                || !row.calls.is_empty()
                || row.source.body != self.body.effects.key
            {
                continue;
            }
            let assignment = row
                .assignment
                .as_ref()
                .filter(|w| &w.receipt == target)
                .ok_or_else(|| self.gap("missing resolved assignment receipt"))?;
            let namespace = self.body.proof.resources.points[row.before.ordinal()].namespace;
            for source in assignment
                .predecessors
                .as_ref()
                .map_err(|why| self.gap(why.clone()))?
            {
                if source.value.0 != namespace {
                    return Err(
                        self.gap("assignment predecessor belongs to another executable namespace")
                    );
                }
                let (place, guards) = self.guarded_place(&source.value.1, types)?;
                let candidate = AssignmentCandidate { place, guards };
                if !selected.contains(&candidate) {
                    selected.push(candidate);
                }
            }
        }
        if selected.is_empty() {
            return Err(self.gap("missing acquired assignment proof"));
        }
        Ok(selected)
    }
    pub(super) fn guarded_place(
        &self,
        source: &crate::ownership::Place,
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<(Place, Vec<(Place, Discriminant)>), Error> {
        let mut guards = vec![];
        let mut prefix = crate::ownership::Place::whole(source.slot);
        for projection in &source.path {
            if let crate::ownership::Projection::Static(crate::ownership::Component::Alternative(
                tag,
                _,
            )) = projection
            {
                guards.push((
                    self.place(&prefix, types)?,
                    self.discriminant(self.place_type(&prefix, types)?, *tag)?,
                ));
            }
            prefix.path.push(projection.clone());
        }
        Ok((self.place(source, types)?, guards))
    }
    pub(super) fn allocation_context(&self, point: (BlockId, Option<usize>)) -> AllocationContext {
        let saved = self.plan.finalization_contexts.get(&point);
        AllocationContext {
            block: saved.and_then(|c| c.block.map(|s| s.bytes)),
            global: saved.and_then(|c| c.global.map(|s| s.bytes)),
        }
    }
    pub(super) fn cleanups(
        &self,
        point: (BlockId, Option<usize>),
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<Vec<Instruction>, Error> {
        self.callback_resources(point, types, self.body.proof.callbacks.get(&point))
    }
    pub(super) fn canonical_resource(&self, id: usize) -> usize {
        let source = &self.plan.reservations[id];
        self.plan
            .reservations
            .iter()
            .find(|r| {
                r.place.base == crate::memory::StorageBase::Reservation(r.id)
                    && r.site == source.site
                    && r.calls == source.calls
                    && same_reservation_role(r, source)
            })
            .map(|r| r.id.0)
            .unwrap_or(id)
    }
    pub(super) fn resource(&self, id: usize) -> usize {
        let canonical = self.canonical_resource(id);
        self.plan
            .reservations
            .iter()
            .filter(|r| {
                !self.unit_resource(r.id.0)
                    && r.place.base == crate::memory::StorageBase::Reservation(r.id)
                    && self.canonical_resource(r.id.0) == r.id.0
            })
            .position(|r| r.id.0 == canonical)
            .expect("saved resource root")
    }
    pub(super) fn requirement_index(&self, id: usize) -> Result<usize, Error> {
        self.requirements(self.plan)
            .iter()
            .position(|i| *i == id)
            .ok_or_else(|| self.gap("missing attachment identity"))
    }
    pub(super) fn requirements(&self, p: &BodyMemoryPlan) -> Vec<usize> {
        p.reservations
            .iter()
            .filter(|r| {
                r.place.base == crate::memory::StorageBase::Attached(r.id) && r.place.offset == 0
            })
            .map(|r| r.id.0)
            .collect()
    }
    pub(super) fn location(
        &self,
        p: &crate::memory::StoragePlace,
        layout: crate::memory::Layout,
    ) -> Result<Location, Error> {
        use crate::memory::StorageBase as S;
        let base = match &p.base {
            S::Reservation(id) => LocationBase::Resource(self.resource(id.0)),
            S::Attached(id) => LocationBase::Attached(self.requirement_index(id.0)?),
            S::Input(i) => LocationBase::Input(self.body.effects.parameters[*i].slot),
            S::Result => LocationBase::Result,
            S::StateFrame => LocationBase::StateFrame,
            S::Component(parent, ty, component) => {
                let layout = self
                    .program
                    .memory()
                    .unwrap()
                    .layouts
                    .get(*ty)
                    .ok_or_else(|| self.gap("missing projected parent layout"))?;
                let field = self.cell(
                    layout
                        .fields
                        .get(component)
                        .ok_or_else(|| self.gap("missing projected component layout"))?,
                )?;
                LocationBase::Component(Box::new(self.location(parent, layout.layout)?), field)
            }
            S::Projection(parent, component) => {
                let ty = self
                    .program
                    .ownership()
                    .unwrap()
                    .identities()
                    .address(*parent)
                    .ok_or_else(|| self.gap("missing projected parent"))?
                    .ty;
                let parent_layout = self
                    .program
                    .memory()
                    .unwrap()
                    .layouts
                    .get(ty)
                    .ok_or_else(|| self.gap("parent layout missing"))?;
                let field = self.cell(
                    parent_layout
                        .fields
                        .get(component)
                        .ok_or_else(|| self.gap("component missing"))?,
                )?;
                let location = self.location(
                    self.plan
                        .place(*parent)
                        .ok_or_else(|| self.gap("parent storage missing"))?,
                    parent_layout.layout,
                )?;
                LocationBase::Component(Box::new(location), field)
            }
            _ => return Err(self.gap("unsupported storage base")),
        };
        Ok(Location {
            base,
            offset: p.offset,
            extent: Extent::Fixed(layout.size),
            alignment: layout.align,
        })
    }
    pub(super) fn call_destination(
        &self,
        point: (BlockId, usize),
        key: &BodyKey,
    ) -> Result<Option<Location>, Error> {
        let ty = self
            .program
            .ownership()
            .unwrap()
            .effects()
            .get(key)
            .ok_or_else(|| self.gap("missing call signature"))?
            .return_type;
        if matches!(self.program.types().get(ty), Some(Type::Unit)) {
            return Ok(None);
        }
        let layout = self
            .program
            .memory()
            .unwrap()
            .layouts
            .get(ty)
            .ok_or_else(|| self.gap("missing call result layout"))?
            .layout;
        let places = self
            .plan
            .calls
            .iter()
            .filter(|c| c.point == point)
            .filter_map(|c| c.destination.as_ref())
            .collect::<BTreeSet<_>>();
        if places.len() > 1 {
            return Err(self.gap("call destination is not stable across saved alternatives"));
        }
        places
            .into_iter()
            .next()
            .map(|p| self.location(p, layout))
            .transpose()
    }
    pub(super) fn attachments(
        &self,
        key: &BodyKey,
        invocation: NodeId,
    ) -> Result<Vec<(usize, Location)>, Error> {
        let callee = self
            .program
            .memory()
            .unwrap()
            .body(key)
            .ok_or_else(|| self.gap("callee plan missing"))?;
        let mut output = vec![];
        for (index, id) in self.requirements(callee).into_iter().enumerate() {
            let required = &callee.reservations[id];
            let origin = |plan: &BodyMemoryPlan, r: &crate::memory::Reservation| match &r.kind {
                ReservationKind::Linked { source } | ReservationKind::Returned { source } => {
                    (**source).clone()
                }
                _ => plan.sites[r.site.0].key.clone(),
            };
            let calls = std::iter::once(invocation)
                .chain(required.calls.iter().copied())
                .collect::<Vec<_>>();
            // The planner has already chosen the exact requirement instances
            // for this caller-supplied result holder. Do not select a different
            // allocation merely because it has the same source site/call path.
            let holders: BTreeSet<_> = self
                .plan
                .calls
                .iter()
                .filter(|call| call.node == invocation && call.callee == *key)
                .filter_map(|call| call.destination.as_ref())
                .collect();
            let supplied: BTreeSet<_> = self
                .plan
                .owned_bindings
                .iter()
                .filter(|binding| {
                    binding.body == *key
                        && binding.requirement.0 == id
                        && holders.contains(&binding.holder)
                })
                .map(|binding| binding.reservation)
                .collect();
            let candidates = self
                .plan
                .reservations
                .iter()
                .filter(|r| {
                    if supplied.is_empty() {
                        r.calls == calls
                            && origin(self.plan, r) == origin(callee, required)
                            && matches!(r.kind, ReservationKind::Backing { .. })
                                == matches!(required.kind, ReservationKind::Backing { .. })
                    } else {
                        supplied.contains(&r.id)
                    }
                })
                .map(|r| {
                    let mut location = self.location(
                        &r.place,
                        crate::memory::Layout {
                            size: r.size.fixed().unwrap_or(0),
                            align: r.alignment,
                        },
                    )?;
                    if r.size.fixed().is_none() {
                        location.extent = Extent::Bound;
                    }
                    Ok(location)
                })
                .collect::<Result<Vec<_>, _>>()?;
            let mut candidates = candidates.into_iter();
            let first = candidates.next().ok_or_else(|| {
                self.gap(format!("missing linked requirement {id} at {invocation:?}"))
            })?;
            if candidates.any(|l| l != first) {
                return Err(self.gap("ambiguous linked requirement"));
            }
            output.push((index, first));
        }
        Ok(output)
    }
}

// Compare a callback's physical operation separately from its saved branch's
// disposition. Runtime evidence selects whether the operation is applicable.
fn same_reservation_role(a: &crate::memory::Reservation, b: &crate::memory::Reservation) -> bool {
    match (&a.kind, &b.kind) {
        (ReservationKind::Value, ReservationKind::Value) => true,
        (ReservationKind::Linked { source: a }, ReservationKind::Linked { source: b })
        | (ReservationKind::Returned { source: a }, ReservationKind::Returned { source: b }) => {
            a == b
        }
        (ReservationKind::CallDestination, ReservationKind::CallDestination) => true,
        (ReservationKind::Backing { .. }, ReservationKind::Backing { .. })
        | (ReservationKind::DeferredResult { .. }, ReservationKind::DeferredResult { .. }) => {
            a.holder == b.holder
                && a.size == b.size
                && a.alignment == b.alignment
                && a.forbidden_tail == b.forbidden_tail
        }
        _ => false,
    }
}
