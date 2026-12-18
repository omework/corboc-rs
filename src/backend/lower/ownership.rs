//! Parametric finalization evidence for incoming value trees. This transports
//! saved possession facts; it performs no ownership transitions or validation.
use super::*;
use crate::ownership::{Component, FlowState, OwnershipTree, Possession};

impl Lowerer<'_> {
    pub(super) fn ownership_inputs(&self, key: &BodyKey) -> Vec<OwnershipInput> {
        fn walk(
            shape: &crate::ownership::ValueShape,
            parameter: usize,
            path: &mut Vec<Component>,
            out: &mut Vec<OwnershipInput>,
            effects: &crate::ownership::EffectTable,
        ) {
            if effects.cleanup(shape.ty).is_some()
                || !shape.children.is_empty()
                || effects
                    .finalizer(shape.ty)
                    .is_some_and(|f| f.element.is_some())
            {
                out.push(OwnershipInput {
                    parameter,
                    path: path.clone(),
                });
            }
            for (component, child) in &shape.children {
                path.push(*component);
                walk(child, parameter, path, out, effects);
                path.pop();
            }
        }
        let ownership = self.program.ownership().unwrap();
        let code = ownership.effects().get(key).unwrap();
        let mut result = vec![];
        for (index, p) in code.parameters.iter().enumerate() {
            if let Some(shape) = ownership.shapes().get(p.ty) {
                walk(shape, index, &mut vec![], &mut result, ownership.effects());
            }
        }
        result
    }
    pub(super) fn disposition(
        &self,
        state: &FlowState,
        tree: &OwnershipTree,
    ) -> Result<Disposition, Error> {
        if matches!(tree.possession(), Possession::Temporary(_)) {
            return Ok(Disposition::Definitive(false));
        }
        let inputs = self.ownership_inputs(&self.body.effects.key);
        // Incoming identities stay stable through transfers and reparenting.
        // Use the original saved input schema, not the current holder's spelling.
        let initial = self
            .body
            .proof
            .steps
            .iter()
            .find(|r| {
                r.calls.is_empty()
                    && r.context
                        .as_ref()
                        .is_none_or(|k| k == &self.body.effects.key)
            })
            .map(|r| &r.before)
            .unwrap_or(state);
        for (index, input) in inputs.iter().enumerate() {
            let Some(&address) = initial.inputs.get(input.parameter) else {
                continue;
            };
            let found = initial
                .path
                .scopes()
                .iter()
                .find_map(|f| f.ownership().owners().get(&address))
                .and_then(|o| o.entries().first())
                .and_then(|o| o.tree().at(&input.path));
            if found.is_some_and(|n| n.address() == tree.address()) {
                return Ok(Disposition::Input(index));
            }
        }
        Ok(Disposition::Definitive(true))
    }
    pub(super) fn call_ownership(
        &self,
        key: &BodyKey,
        arguments: &[crate::ownership::Place],
        point: (BlockId, Option<usize>),
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<Vec<Disposition>, Error> {
        let inputs = self.ownership_inputs(key);
        if inputs.is_empty() {
            return Ok(vec![]);
        }
        let mut result: Vec<Option<Disposition>> = vec![None; inputs.len()];
        let rows: Vec<_> = self
            .body
            .proof
            .steps
            .iter()
            .filter(|row| {
                row.calls.is_empty()
                    && row
                        .context
                        .as_ref()
                        .is_none_or(|k| k == &self.body.effects.key)
            })
            .collect();
        let mut states: Vec<_> = rows
            .iter()
            .filter(|r| (r.block, r.instruction) == point)
            .map(|r| &r.before)
            .collect();
        if states.is_empty() {
            if let Some(previous) = point.1.and_then(|i| i.checked_sub(1)) {
                states.extend(
                    rows.iter()
                        .filter(|r| (r.block, r.instruction) == (point.0, Some(previous)))
                        .map(|r| &r.after),
                );
            }
        }
        if states.is_empty() {
            return Err(self.gap("missing call finalization witness"));
        }
        for state in states {
            for (index, input) in inputs.iter().enumerate() {
                let source = arguments
                    .get(input.parameter)
                    .ok_or_else(|| self.gap("missing finalization operand"))?;
                if state.constants.contains_key(&source.slot) {
                    result[index] = Some(Disposition::Definitive(false));
                    continue;
                }
                let region = state
                    .region(source)
                    .map_err(|_| self.gap("missing finalization source"))?;
                let owner = state
                    .path
                    .lookup(region.label)
                    .and_then(|v| v.owners)
                    .and_then(|o| o.stack.entries().iter().find(|o| o.label() == region.label))
                    .ok_or_else(|| self.gap("missing finalization owner"))?;
                let mut path = region.path;
                path.extend(&input.path);
                let mut value = owner.tree();
                let mut active = true;
                for component in &path {
                    if let Component::Alternative(tag, _) = component {
                        if value.alternatives().is_some_and(|tags| !tags.contains(tag)) {
                            active = false;
                            break;
                        }
                    }
                    value = value
                        .children()
                        .get(component)
                        .ok_or_else(|| self.gap("missing incoming component disposition"))?;
                }
                if !active {
                    continue;
                }
                let disposition = self.disposition(state, value)?;
                if result[index]
                    .as_ref()
                    .is_some_and(|old| old != &disposition)
                {
                    result[index] = Some(self.runtime_disposition(source, &input.path, types)?);
                    continue;
                }
                result[index] = Some(disposition);
            }
        }
        Ok(result
            .into_iter()
            .map(|d| d.unwrap_or(Disposition::Definitive(false)))
            .collect())
    }

    pub(super) fn runtime_disposition(
        &self,
        source: &crate::ownership::Place,
        path: &[Component],
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<Disposition, Error> {
        // The source is already typed. Read the saved signature schema to form
        // its component path; this does not resolve or validate the call again.
        let mut current = crate::ownership::Place::whole(source.slot);
        let mut guards = vec![];
        let mut combined = vec![];
        for projection in &source.path {
            let crate::ownership::Projection::Static(component) = projection else {
                return Err(self.gap("missing dynamic disposition path"));
            };
            combined.push(*component);
        }
        combined.extend_from_slice(path);
        for component in &combined {
            if let Component::Alternative(tag, _) = component {
                guards.push((
                    self.place(&current, types)?,
                    self.discriminant(self.place_type(&current, types)?, *tag)?,
                ));
            }
            current = current.component(*component);
        }
        Ok(Disposition::Value {
            source: self.place(&current, types)?,
            guards,
        })
    }

    pub(super) fn runtime_cleanup_disposition(
        &self,
        source: &crate::ownership::Place,
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<Disposition, Error> {
        let mut current = crate::ownership::Place::whole(source.slot);
        let mut values = vec![self.runtime_disposition(&current, &[], types)?];
        for projection in &source.path {
            current.path.push(projection.clone());
            values.push(self.runtime_disposition(&current, &[], types)?);
        }
        Ok(Disposition::All(values))
    }
}
