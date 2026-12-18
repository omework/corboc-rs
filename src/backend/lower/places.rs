//! Read saved typed places, ownership witnesses and physical storage provenance.
use super::*;
impl Lowerer<'_> {
    pub(super) fn place(
        &self,
        p: &crate::ownership::Place,
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<Place, Error> {
        let mut ty = *types
            .get(&p.slot)
            .ok_or_else(|| self.gap("missing place type"))?;
        let mut fields = vec![];
        for projection in &p.path {
            let crate::ownership::Projection::Static(component) = projection else {
                return Err(self.gap("dynamic selection requires sequence/enum lowering"));
            };
            let field = self
                .program
                .memory()
                .unwrap()
                .layouts
                .get(ty)
                .and_then(|l| l.fields.get(component))
                .ok_or_else(|| self.gap("missing component layout"))?
                .clone();
            ty = field.ty;
            fields.push(self.cell(&field)?);
        }
        Ok(Place {
            slot: p.slot,
            fields,
        })
    }
    pub(super) fn place_type(
        &self,
        p: &crate::ownership::Place,
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<TypeId, Error> {
        let place = self.place(p, types)?;
        Ok(place.fields.last().map(|f| f.ty).unwrap_or(types[&p.slot]))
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
    pub(super) fn assignment_target(
        &self,
        target: &crate::ownership::Place,
        point: (BlockId, Option<usize>),
    ) -> Result<crate::ownership::Place, Error> {
        let mut selected = None;
        for row in &self.body.proof.steps {
            if (row.block, row.instruction) != point
                || !row.calls.is_empty()
                || row
                    .context
                    .as_ref()
                    .is_some_and(|k| k != &self.body.effects.key)
            {
                continue;
            }
            let region = row
                .before
                .region(target)
                .map_err(|_| self.gap("missing assignment receipt"))?;
            let view = row
                .before
                .path
                .lookup(region.label)
                .ok_or_else(|| self.gap("missing receipt binding"))?;
            let owner = view
                .owners
                .and_then(|o| o.stack.entries().iter().find(|o| o.label() == region.label))
                .ok_or_else(|| self.gap("missing receipt owner"))?;
            let tree = owner
                .tree()
                .at(&region.path)
                .ok_or_else(|| self.gap("missing receipt component"))?;
            let crate::ownership::Possession::Temporary(origin) = tree.possession() else {
                return Err(self.gap("acquired target has no saved predecessor"));
            };
            let place = row
                .before
                .bindings
                .iter()
                .find_map(|(&slot, &label)| {
                    let owners = row.before.path.lookup(label)?.owners?;
                    if owners.stack.entries().iter().any(|o| {
                        o.scope() == origin.position.scope
                            && o.tree().address() == origin.position.address
                    }) {
                        Some(crate::ownership::Place {
                            slot,
                            path: origin
                                .position
                                .path
                                .iter()
                                .copied()
                                .map(crate::ownership::Projection::Static)
                                .collect(),
                        })
                    } else {
                        None
                    }
                })
                .ok_or_else(|| self.gap("assignment predecessor is not a callable place"))?;
            if selected.as_ref().is_some_and(|p| p != &place) {
                return Err(self.gap("assignment predecessor depends on path"));
            }
            selected = Some(place);
        }
        selected.ok_or_else(|| self.gap("missing acquired assignment proof"))
    }
    pub(super) fn cleanups(
        &self,
        point: (BlockId, Option<usize>),
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<Vec<Instruction>, Error> {
        let mut selected = None;
        for row in &self.body.proof.steps {
            if (row.block, row.instruction) != point
                || !row.calls.is_empty()
                || row
                    .context
                    .as_ref()
                    .is_some_and(|k| k != &self.body.effects.key)
            {
                continue;
            }
            let mut list = vec![];
            for (_, action) in &row.actions {
                if action.kind != crate::ownership::ActionKind::Clean {
                    continue;
                }
                let Some(key) = self
                    .program
                    .ownership()
                    .unwrap()
                    .effects()
                    .cleanup(action.ty)
                else {
                    continue;
                };
                // Ignore the flattened trace inside a saved clean/callee invocation.
                // That body executes its own CFG. Only ending caller positions
                // visible at this boundary become calls here.
                if !row
                    .before
                    .path
                    .scopes()
                    .iter()
                    .any(|f| f.scope() == action.position.scope)
                {
                    continue;
                }
                let source = row.before.bindings.iter().find_map(|(&slot, &label)| {
                    let owner = row
                        .before
                        .path
                        .lookup(label)?
                        .owners?
                        .stack
                        .entries()
                        .iter()
                        .find(|o| o.tree().address() == action.position.address)?;
                    if owner.scope() != action.position.scope {
                        return None;
                    }
                    Some(crate::ownership::Place {
                        slot,
                        path: action
                            .position
                            .path
                            .iter()
                            .copied()
                            .map(crate::ownership::Projection::Static)
                            .collect(),
                    })
                });
                if let Some(source) = source {
                    let ins = Instruction::Cleanup {
                        callee: self
                            .keys
                            .iter()
                            .position(|k| k == key)
                            .ok_or_else(|| self.gap("missing cleanup body"))?,
                        source: self.place(&source, types)?,
                        attachments: self.attachments(key, key.declaration)?,
                    };
                    list.push(ins);
                }
            }
            if selected.as_ref().is_some_and(|old| old != &list) {
                return Err(self.gap("path-dependent cleanup requires CFG refinement"));
            }
            selected = Some(list);
        }
        Ok(selected.unwrap_or_default())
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
                r.place.base == crate::memory::StorageBase::Reservation(r.id)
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
            layout,
        })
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
                ReservationKind::Linked { source } => (**source).clone(),
                _ => plan.sites[r.site.0].key.clone(),
            };
            let calls = std::iter::once(invocation)
                .chain(required.calls.iter().copied())
                .collect::<Vec<_>>();
            let candidates = self
                .plan
                .reservations
                .iter()
                .filter(|r| r.calls == calls && origin(self.plan, r) == origin(callee, required))
                .map(|r| {
                    let crate::memory::AddressSize::Known(size) = r.size else {
                        return Err(self.gap("unknown linked size"));
                    };
                    self.location(
                        &r.place,
                        crate::memory::Layout {
                            size,
                            align: r.alignment,
                        },
                    )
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
