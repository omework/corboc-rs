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
        let mut fields = vec![];
        for projection in &p.path {
            if matches!(self.program.types().get(ty), Some(Type::Sequence(_))) {
                return Err(self.unsupported(
                    self.body.effects.key.declaration,
                    "sequence item access physical lowering is not yet available",
                ));
            }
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
                        o.id() == origin.position.owner
                            && o.label() == label
                            && o.scope() == origin.position.scope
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
            let (place, guards) = self.guarded_place(&place, types)?;
            let candidate = AssignmentCandidate { place, guards };
            if !selected.contains(&candidate) {
                selected.push(candidate);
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
        let mut prefix = Place::whole(source.slot);
        let mut ty = types[&source.slot];
        for projection in &source.path {
            let crate::ownership::Projection::Static(component) = projection else {
                return Err(self.gap("selected place requires saved component layout"));
            };
            let layout = self
                .program
                .memory()
                .unwrap()
                .layouts
                .get(ty)
                .ok_or_else(|| self.gap("missing selected container layout"))?;
            if let crate::ownership::Component::Alternative(tag, _) = component {
                let enumeration = layout
                    .enumeration
                    .as_ref()
                    .ok_or_else(|| self.gap("missing selected variant layout"))?;
                guards.push((
                    prefix.clone(),
                    Discriminant {
                        offset: enumeration.tag_offset,
                        value: enumeration.variants[tag],
                    },
                ));
            }
            let field = layout
                .fields
                .get(component)
                .ok_or_else(|| self.gap("missing selected field layout"))?;
            prefix.fields.push(self.cell(field)?);
            ty = field.ty;
        }
        Ok((prefix, guards))
    }
    pub(super) fn ownership_source(
        &self,
        state: &crate::ownership::FlowState,
        position: &crate::ownership::OwnershipPosition,
    ) -> Option<crate::ownership::Place> {
        state.bindings.iter().find_map(|(&slot, &label)| {
            let owners = state.path.lookup(label)?.owners?;
            owners.stack.entries().iter().find(|o| {
                o.tree().address() == position.address
                    && o.id() == position.owner
                    && o.scope() == position.scope
            })?;
            Some(crate::ownership::Place {
                slot,
                path: position
                    .path
                    .iter()
                    .copied()
                    .map(crate::ownership::Projection::Static)
                    .collect(),
            })
        })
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
        let rows = self
            .body
            .proof
            .steps
            .iter()
            .filter(|row| {
                (row.block, row.instruction) == point
                    && row.calls.is_empty()
                    && row
                        .context
                        .as_ref()
                        .is_none_or(|key| key == &self.body.effects.key)
            })
            .map(|row| (&row.before, row.actions.iter().map(|(_, a)| a).collect()));
        self.cleanup_boundaries(point, types, rows)
    }
    pub(super) fn cleanup_boundaries<'b>(
        &self,
        point: (BlockId, Option<usize>),
        types: &BTreeMap<SlotId, TypeId>,
        rows: impl IntoIterator<
            Item = (
                &'b crate::ownership::FlowState,
                Vec<&'b crate::ownership::Action>,
            ),
        >,
    ) -> Result<Vec<Instruction>, Error> {
        let activated = point
            .1
            .and_then(|index| {
                self.body
                    .effects
                    .graph
                    .blocks
                    .get(point.0.0)?
                    .instructions
                    .get(index)
            })
            .and_then(|loc| match &loc.instruction {
                F::OpenCapture { source, .. } => Some(source),
                _ => None,
            });
        let mut variants: Vec<Vec<Instruction>> = vec![];
        let mut states = vec![];
        let mut sources = vec![];
        let mut guard_sources = vec![];
        for (state, actions) in rows {
            let mut list = vec![];
            let within = |child: &crate::ownership::OwnershipPosition,
                          parent: &crate::ownership::OwnershipPosition| {
                child.address == parent.address
                    && child.owner == parent.owner
                    && child.scope == parent.scope
                    && child.path.starts_with(&parent.path)
            };
            let deferred: Vec<_> = actions
                .iter()
                .copied()
                .filter(|a| {
                    a.kind == crate::ownership::ActionKind::Destroy
                        && matches!(self.program.types().get(a.ty), Some(Type::Future(_)))
                        && self.ownership_source(state, &a.position).is_some()
                })
                .collect();
            let mut dropped = std::collections::HashSet::new();
            for action in actions {
                if let Some(root) = deferred
                    .iter()
                    .filter(|root| within(&action.position, &root.position))
                    .min_by_key(|r| r.position.path.len())
                {
                    // Opening a stored activation transfers its captured inputs
                    // into execution. The descriptor shell ends here, while its
                    // pinned native task is consumed by the following Invoke.
                    let opening = activated
                        .and_then(|source| {
                            let region = state.region(source).ok()?;
                            let owner = state
                                .path
                                .lookup(region.label)?
                                .owners?
                                .stack
                                .entries()
                                .iter()
                                .find(|o| o.label() == region.label)?;
                            owner
                                .tree()
                                .at(&region.path)
                                .map(|tree| tree.address() == root.region)
                        })
                        .unwrap_or(false);
                    if opening {
                        continue;
                    }
                    if dropped.insert(root.position.clone()) {
                        let source = self
                            .ownership_source(state, &root.position)
                            .ok_or_else(|| self.gap("missing deferred finalization source"))?;
                        let tree = state
                            .path
                            .position(&root.position)
                            .ok_or_else(|| self.gap("missing deferred finalization state"))?;
                        let guard_places = root
                            .guards
                            .iter()
                            .map(|(position, tag)| {
                                self.ownership_source(state, position)
                                    .map(|p| (p, *tag))
                                    .ok_or_else(|| self.gap("missing deferred finalization guard"))
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                        let guards = guard_places
                            .iter()
                            .map(|(p, tag)| {
                                Ok((
                                    self.place(p, types)?,
                                    self.discriminant(self.place_type(p, types)?, *tag)?,
                                ))
                            })
                            .collect::<Result<Vec<_>, Error>>()?;
                        let instruction = Instruction::Finalize {
                            source: self.place(&source, types)?,
                            ty: root.ty,
                            disposition: self.disposition(state, tree)?,
                            guards,
                            region_capacity: self.allocation_context(point),
                        };
                        guard_sources.push((instruction.clone(), guard_places));
                        sources.push((instruction.clone(), source));
                        list.push(instruction);
                    }
                    continue;
                }

                if matches!(
                    action.kind,
                    crate::ownership::ActionKind::FinalizeRecursive
                        | crate::ownership::ActionKind::FinalizeElements
                ) {
                    if let Some(source) = self.ownership_source(state, &action.position) {
                        if let Some(tree) = state.path.position(&action.position) {
                            let guards = action
                                .guards
                                .iter()
                                .map(|(position, tag)| {
                                    let guard = self
                                        .ownership_source(state, position)
                                        .ok_or_else(|| self.gap("missing finalization guard"))?;
                                    Ok((
                                        self.place(&guard, types)?,
                                        self.discriminant(self.place_type(&guard, types)?, *tag)?,
                                    ))
                                })
                                .collect::<Result<Vec<_>, Error>>()?;
                            let instruction = Instruction::Finalize {
                                source: self.place(&source, types)?,
                                ty: action.ty,
                                disposition: self.disposition(state, tree)?,
                                guards,
                                region_capacity: self.allocation_context(point),
                            };
                            guard_sources.push((
                                instruction.clone(),
                                action
                                    .guards
                                    .iter()
                                    .map(|(position, tag)| {
                                        self.ownership_source(state, position)
                                            .map(|p| (p, *tag))
                                            .ok_or_else(|| {
                                                self.gap("missing finalization guard source")
                                            })
                                    })
                                    .collect::<Result<Vec<_>, Error>>()?,
                            ));
                            sources.push((instruction.clone(), source));
                            list.push(instruction);
                        }
                    }
                    continue;
                }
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
                if !state
                    .path
                    .scopes()
                    .iter()
                    .any(|f| f.scope() == action.position.scope)
                {
                    continue;
                }
                let source = state.bindings.iter().find_map(|(&slot, &label)| {
                    let owner = state
                        .path
                        .lookup(label)?
                        .owners?
                        .stack
                        .entries()
                        .iter()
                        .find(|o| {
                            o.tree().address() == action.position.address
                                && o.scope() == action.position.scope
                                && o.id() == action.position.owner
                        })?;
                    let _ = owner;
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
                        disposition: {
                            let region = state
                                .region(&source)
                                .map_err(|_| self.gap("missing cleanup region"))?;
                            let tree = state
                                .path
                                .lookup(region.label)
                                .and_then(|v| v.owners)
                                .and_then(|o| {
                                    o.stack
                                        .entries()
                                        .iter()
                                        .find(|o| o.id() == action.position.owner)
                                })
                                .and_then(|o| o.tree().at(&region.path))
                                .ok_or_else(|| self.gap("missing cleanup disposition"))?;
                            self.disposition(state, tree)?
                        },
                        allocation_context: self.allocation_context(point),
                        ownership: self.call_ownership(
                            key,
                            std::slice::from_ref(&source),
                            point,
                            types,
                        )?,
                        guards: action
                            .guards
                            .iter()
                            .map(|(position, tag)| {
                                let guard = state
                                    .bindings
                                    .iter()
                                    .find_map(|(&slot, &label)| {
                                        let owner = state
                                            .path
                                            .lookup(label)?
                                            .owners?
                                            .stack
                                            .entries()
                                            .iter()
                                            .find(|o| {
                                                o.tree().address() == position.address
                                                    && o.scope() == position.scope
                                                    && o.id() == position.owner
                                            })?;
                                        let _ = owner;
                                        Some(crate::ownership::Place {
                                            slot,
                                            path: position
                                                .path
                                                .iter()
                                                .copied()
                                                .map(crate::ownership::Projection::Static)
                                                .collect(),
                                        })
                                    })
                                    .ok_or_else(|| self.gap("missing cleanup alternative guard"))?;
                                Ok((
                                    self.place(&guard, types)?,
                                    self.discriminant(self.place_type(&guard, types)?, *tag)?,
                                ))
                            })
                            .collect::<Result<_, Error>>()?,
                    };
                    guard_sources.push((
                        ins.clone(),
                        action
                            .guards
                            .iter()
                            .map(|(position, tag)| {
                                self.ownership_source(state, position)
                                    .map(|p| (p, *tag))
                                    .ok_or_else(|| self.gap("missing cleanup guard source"))
                            })
                            .collect::<Result<Vec<_>, Error>>()?,
                    ));
                    sources.push((ins.clone(), source));
                    list.push(ins);
                }
            }
            variants.push(list);
            states.push(state);
        }
        // Guarded alternatives may have different callbacks at the same source
        // boundary. Merge their order constraints, never execute a proof trace.
        let mut nodes = vec![];
        for list in &variants {
            for instruction in list {
                if !nodes.contains(instruction) {
                    nodes.push(instruction.clone());
                }
            }
        }
        let originals = nodes.clone();
        for (index, node) in originals.iter().enumerate() {
            let source = &sources.iter().find(|(i, _)| i == node).unwrap().1;
            let mut dynamic = false;
            // A saved acquired assignment selects one predecessor. Its receipt
            // is also the runtime witness for cleanup of the replaced subtree.
            let selection = point
                .1
                .and_then(|i| {
                    match &self.body.effects.graph.blocks[point.0.0].instructions[i].instruction {
                        F::Assign {
                            target,
                            acquired: true,
                            ..
                        } => Some(target),
                        _ => None,
                    }
                })
                .and_then(|receipt| {
                    let mut candidate = None;
                    for (list, state) in variants.iter().zip(&states) {
                        let region = state.region(receipt).ok()?;
                        let view = state.path.lookup(region.label)?;
                        let tree = view
                            .owners?
                            .stack
                            .entries()
                            .iter()
                            .find(|o| o.label() == region.label)?
                            .tree()
                            .at(&region.path)?;
                        let crate::ownership::Possession::Temporary(origin) = tree.possession()
                        else {
                            return None;
                        };
                        let selected = self.ownership_source(state, &origin.position)?;
                        let contains =
                            source.slot == selected.slot && source.path.starts_with(&selected.path);
                        if list.contains(node) != contains {
                            return None;
                        }
                        if contains {
                            candidate = Some(selected);
                        }
                    }
                    Some(Disposition::Selected {
                        receipt: self.place(receipt, types).ok()?,
                        candidate: self.place(&candidate?, types).ok()?,
                    })
                });
            if let Some(selection) = selection {
                match &mut nodes[index] {
                    Instruction::Cleanup { disposition, .. }
                    | Instruction::Finalize { disposition, .. } => {
                        *disposition = Disposition::All(vec![disposition.clone(), selection])
                    }
                    _ => unreachable!(),
                }
                continue;
            }
            for (list, state) in variants.iter().zip(&states) {
                if list.contains(node) {
                    continue;
                }
                if list.iter().any(|other| same_callback(node, other)) {
                    dynamic = true;
                    continue;
                }
                let inactive = guard_sources
                    .iter()
                    .find(|(i, _)| i == node)
                    .unwrap()
                    .1
                    .iter()
                    .any(|(guard, tag)| {
                        let Ok(region) = state.region(guard) else {
                            return false;
                        };
                        state
                            .path
                            .lookup(region.label)
                            .and_then(|v| v.owners)
                            .and_then(|o| {
                                o.stack.entries().iter().find(|o| o.label() == region.label)
                            })
                            .and_then(|o| o.tree().at(&region.path))
                            .and_then(|t| t.alternatives())
                            .is_some_and(|tags| !tags.contains(tag))
                    });
                if inactive {
                    continue;
                }
                let region = state
                    .region(source)
                    .map_err(|_| self.gap("path-dependent cleanup source"))?;
                let owner = state
                    .path
                    .lookup(region.label)
                    .and_then(|v| v.owners)
                    .and_then(|o| o.stack.entries().iter().find(|o| o.label() == region.label))
                    .ok_or_else(|| self.gap("path-dependent cleanup owner"))?;
                let mut tree = owner.tree();
                let mut excluded = matches!(
                    tree.possession(),
                    crate::ownership::Possession::Temporary(_)
                );
                for component in &region.path {
                    if let crate::ownership::Component::Alternative(tag, _) = component {
                        if tree.alternatives().is_some_and(|tags| !tags.contains(tag)) {
                            excluded = true;
                            break;
                        }
                    }
                    tree = tree
                        .children()
                        .get(component)
                        .ok_or_else(|| self.gap("path-dependent cleanup component"))?;
                    excluded |= matches!(
                        tree.possession(),
                        crate::ownership::Possession::Temporary(_)
                    );
                }
                if excluded {
                    dynamic = true;
                    continue;
                }
                // Transactional finalization can split an initially unknown
                // enum without changing the boundary's before-state. The
                // saved ordered tag guards are its executable witnesses.
                if matches!(node,Instruction::Cleanup{guards,..}|Instruction::Finalize{guards,..} if !guards.is_empty())
                {
                    continue;
                }
                return Err(self
                    .gap("cleanup presence has no saved runtime disposition or variant witness"));
            }
            if dynamic {
                let mode = self.runtime_cleanup_disposition(source, types)?;
                match &mut nodes[index] {
                    Instruction::Cleanup { disposition, .. }
                    | Instruction::Finalize { disposition, .. } => *disposition = mode,
                    _ => unreachable!(),
                }
            }
        }
        for list in &mut variants {
            for instruction in list.iter_mut() {
                *instruction =
                    nodes[originals.iter().position(|n| n == instruction).unwrap()].clone();
            }
            list.dedup();
        }
        let mut unique = vec![];
        for node in nodes {
            if !unique.contains(&node) {
                unique.push(node);
            }
        }
        let nodes = unique;
        let mut edges = BTreeSet::new();
        for list in variants {
            for pair in list.windows(2) {
                edges.insert((
                    nodes.iter().position(|n| n == &pair[0]).unwrap(),
                    nodes.iter().position(|n| n == &pair[1]).unwrap(),
                ));
            }
        }
        let mut done = BTreeSet::new();
        let mut result = vec![];
        while done.len() < nodes.len() {
            let next = (0..nodes.len())
                .find(|i| {
                    !done.contains(i) && edges.iter().all(|(a, b)| b != i || done.contains(a))
                })
                .ok_or_else(|| self.gap("inconsistent cleanup order"))?;
            done.insert(next);
            result.push(nodes[next].clone());
        }
        Ok(result)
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
fn same_callback(a: &Instruction, b: &Instruction) -> bool {
    fn erase(value: &Instruction) -> Instruction {
        let mut result = value.clone();
        match &mut result {
            Instruction::Cleanup { disposition, .. }
            | Instruction::Finalize { disposition, .. } => {
                *disposition = Disposition::Definitive(true)
            }
            _ => {}
        }
        result
    }
    erase(a) == erase(b)
}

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
