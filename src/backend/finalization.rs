//! Executable finalization equations from the saved shared contracts and ABI.
use super::*;
use crate::{
    Program,
    ownership::Component,
    types::{Type, TypeId},
};
use std::collections::BTreeSet;
pub(super) fn build(
    p: &Program,
    keys: &std::collections::HashMap<BodyKey, usize>,
    functions: &[Function],
    types: &BTreeSet<TypeId>,
) -> Result<Vec<Finalizer>, String> {
    let memory = p.memory().unwrap();
    let effects = p.ownership().unwrap().effects();
    let cell = |field: &crate::memory::FieldLayout| -> Result<ComponentLayout, String> {
        Ok(ComponentLayout {
            sequence: None,
            ty: field.ty,
            link_offset: field.link_offset,
            inline_offset: field.inline_offset,
            layout: memory
                .layouts
                .get(field.ty)
                .ok_or("missing child finalizer layout")?
                .layout,
        })
    };
    let mut result = vec![];
    for &ty in types {
        let contract = effects
            .finalizer(ty)
            .ok_or_else(|| format!("missing saved finalization contract {ty:?}"))?;
        let layout = memory
            .layouts
            .get(ty)
            .ok_or("missing finalization layout")?;
        let cleanup = if let Some(key) = &contract.cleanup {
            let index = keys
                .get(key)
                .copied()
                .ok_or("missing finalization cleanup entry")?;
            let function = &functions[index];
            let plan = memory.body(key).unwrap();
            let mut attachments = vec![];
            for (id, &required) in function.requirements.iter().enumerate() {
                let r = &plan.reservations[required];
                let size = match &r.size {
                    crate::memory::AddressSize::Known(n) => CallbackSize::Fixed(*n),
                    crate::memory::AddressSize::Capacity(crate::memory::RegionCapacity::Fixed(
                        setting,
                    )) => CallbackSize::Fixed(setting.bytes),
                    crate::memory::AddressSize::Capacity(
                        crate::memory::RegionCapacity::Inherited { fallback },
                    ) => CallbackSize::CallerCapacity {
                        fallback: fallback.map(|s| s.bytes),
                    },
                };
                attachments.push(CallbackResource {
                    id,
                    size,
                    alignment: r.alignment,
                    tail: r.forbidden_tail,
                });
            }
            let mut ownership = vec![];
            for input in &function.ownership_inputs {
                let mut current = ty;
                let mut fields = vec![];
                let mut guards = vec![];
                for component in &input.path {
                    let layout = memory
                        .layouts
                        .get(current)
                        .ok_or("missing cleanup evidence layout")?;
                    if let Component::Alternative(tag, _) = component {
                        let enumeration = layout
                            .enumeration
                            .as_ref()
                            .ok_or("missing cleanup variant")?;
                        guards.push((
                            fields.clone(),
                            Discriminant {
                                offset: enumeration.tag_offset,
                                value: enumeration.variants[tag],
                            },
                        ));
                    }
                    let f = cell(
                        layout
                            .fields
                            .get(component)
                            .ok_or("missing cleanup evidence field")?,
                    )?;
                    current = f.ty;
                    fields.push(f);
                }
                ownership.push(RuntimePath { fields, guards });
            }
            Some(FinalizerCleanup {
                function: index,
                attachments,
                ownership,
            })
        } else {
            None
        };
        let mut fields = vec![];
        for component in contract.children.keys().rev() {
            let field = cell(
                layout
                    .fields
                    .get(component)
                    .ok_or("missing finalizer component")?,
            )?;
            let guard = if let Component::Alternative(tag, _) = component {
                let enumeration = layout
                    .enumeration
                    .as_ref()
                    .ok_or("missing finalizer discriminant")?;
                Some(Discriminant {
                    offset: enumeration.tag_offset,
                    value: enumeration.variants[tag],
                })
            } else {
                None
            };
            fields.push((field, guard));
        }
        let sequence = if let Some(element) = contract.element {
            let saved = memory
                .layouts
                .sequence_cell(element)
                .ok_or("missing saved sequence-cell ABI")?;
            let storage = saved.cell;
            let element_cell = saved.field.as_ref().map(cell).transpose()?;
            Some(SequenceFinalizer {
                element,
                stride: storage.size,
                alignment: storage.align,
                cell: element_cell,
            })
        } else {
            None
        };
        result.push(Finalizer {
            deferred: matches!(p.types().get(ty), Some(Type::Future(_))),
            ty,
            cleanup,
            fields,
            sequence,
        });
    }
    Ok(result)
}
