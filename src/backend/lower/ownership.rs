//! Parametric finalization evidence for incoming value trees. This transports
//! saved possession facts; it performs no ownership transitions or validation.
use super::*;
use crate::ownership::Component;

impl Lowerer<'_> {
    pub(super) fn ownership_inputs(&self, key: &BodyKey) -> Vec<OwnershipInput> {
        fn walk(
            shape: &crate::ownership::ValueShape,
            parameter: usize,
            path: &mut Vec<Component>,
            out: &mut Vec<OwnershipInput>,
            effects: &crate::ownership::EffectTable,
            modes: &std::collections::BTreeMap<crate::ownership::InputRegion,crate::ownership::GuardId>,
        ) {
            if modes.contains_key(&crate::ownership::InputRegion{parameter,path:path.clone()})
                || effects.cleanup(shape.ty).is_some()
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
                walk(child, parameter, path, out, effects, modes);
                path.pop();
            }
        }
        let ownership = self.program.ownership().unwrap();
        let code = ownership.effects().get(key).unwrap();
        let mut result = vec![];
        for (index, p) in code.parameters.iter().enumerate() {
            if let Some(shape) = ownership.shapes().get(p.ty) {
                walk(
                    shape,
                    index,
                    &mut vec![],
                    &mut result,
                    ownership.effects(),
                    &ownership
                        .body(key)
                        .expect("saved callable ownership")
                        .proof
                        .entry
                        .input_modes,
                );
            }
        }
        // The layout of the carrier ends at an address cell. Tracked external
        // projections have their own bounded, non-inline component paths.
        if let Some(body) = ownership.body(key) {
            for input in body.proof.entry.origins.values() {
                if input.path.contains(&Component::Target) {
                    result.push(OwnershipInput {
                        parameter: input.parameter,
                        path: input.path.clone(),
                    });
                }
            }
        }
        result
    }
    pub(super) fn call_ownership(
        &self,
        key: &BodyKey,
        arguments: &[crate::ownership::Place],
        _point: (BlockId, Option<usize>),
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<Vec<Disposition>, Error> {
        // Validated executable bindings already carry their current ownership
        // disposition. Transport that saved metadata at the ABI boundary;
        // never infer it again by scanning ownership snapshots or case rows.
        self.ownership_inputs(key)
            .iter()
            .map(|input| {
                let source = arguments
                    .get(input.parameter)
                    .ok_or_else(|| self.gap("missing finalization operand"))?;
                self.runtime_disposition(source, &input.path, types)
            })
            .collect()
    }

    pub(super) fn runtime_disposition(
        &self,
        source: &crate::ownership::Place,
        path: &[Component],
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<Disposition, Error> {
        let mut current = source.clone();
        for component in path {
            current = current.component(*component);
        }
        let (source, guards) = self.guarded_place(&current, types)?;
        Ok(Disposition::Value { source, guards })
    }

    pub(super) fn runtime_cleanup_disposition(
        &self,
        source: &crate::ownership::Place,
        replacement: Option<&crate::ownership::Place>,
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<Disposition, Error> {
        // A temporary holder may replace an owned component. Only the
        // retiring value and its descendants govern that destruction.
        // Keep the full path for tag guards and for unrelated callbacks.
        let mut current = replacement
            .filter(|root| root.slot == source.slot && source.path.starts_with(&root.path))
            .cloned()
            .unwrap_or_else(|| crate::ownership::Place::whole(source.slot));
        let mut values = vec![self.runtime_disposition(&current, &[], types)?];
        for projection in &source.path[current.path.len()..] {
            current.path.push(projection.clone());
            values.push(self.runtime_disposition(&current, &[], types)?);
        }
        Ok(Disposition::All(values))
    }
}
