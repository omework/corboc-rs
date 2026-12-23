//! ABI adaptation of ownership's saved finalization resources.
use super::*;
use crate::ownership::{CallbackKind, CallbackMode, CallbackPlan};
impl Lowerer<'_> {
    fn callback_mode(
        &self,
        mode: &CallbackMode,
        replacement: Option<&crate::ownership::Place>,
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<Disposition, Error> {
        Ok(match mode {
            CallbackMode::Known(mode) => self.metadata_mode(mode)?,
            CallbackMode::Runtime(source) => {
                self.runtime_cleanup_disposition(source, replacement, types)?
            }
            CallbackMode::Selected {
                base,
                receipt,
                candidate,
            } => Disposition::All(vec![
                self.callback_mode(base, Some(candidate), types)?,
                Disposition::Selected {
                    receipt: self.place(receipt, types)?,
                    candidate: self.place(candidate, types)?,
                },
            ]),
        })
    }
    pub(super) fn callback_resources(
        &self,
        point: (BlockId, Option<usize>),
        types: &BTreeMap<SlotId, TypeId>,
        plan: Option<&CallbackPlan>,
    ) -> Result<Vec<Instruction>, Error> {
        let Some(plan) = plan else { return Ok(vec![]) };
        let plan = plan.as_ref().map_err(|why| self.gap(why.clone()))?;
        // Direct writes retire the target subtree. For an acquired target
        // the saved selection supplies the actual predecessor instead.
        let replacement = point.1.and_then(|index| {
            let block = &self.body.effects.graph.blocks[point.0.0];
            match &block.instructions[index].instruction {
                F::Assign {
                    target,
                    acquired: false,
                    ..
                }
                | F::Replace { target, .. } => Some(target),
                _ => None,
            }
        });
        let mut result = vec![];
        for saved in plan {
            let source = self.place(&saved.source, types)?;
            let disposition = self.callback_mode(&saved.mode, replacement, types)?;
            let guards = saved
                .guards
                .iter()
                .map(|(p, tag)| {
                    Ok((
                        self.place(p, types)?,
                        self.discriminant(self.place_type(p, types)?, *tag)?,
                    ))
                })
                .collect::<Result<_, Error>>()?;
            result.push(match &saved.kind {
                CallbackKind::Cleanup(key) => Instruction::Cleanup {
                    callee: self
                        .keys
                        .iter()
                        .position(|k| k == key)
                        .ok_or_else(|| self.gap("missing cleanup body"))?,
                    source,
                    disposition,
                    guards,
                    attachments: self.attachments(key, saved.invocation)?,
                    ownership: self.call_ownership(
                        key,
                        std::slice::from_ref(&saved.source),
                        point,
                        types,
                    )?,
                    allocation_context: self.allocation_context(point),
                },
                CallbackKind::Finalize(ty) => Instruction::Finalize {
                    source,
                    ty: *ty,
                    disposition,
                    guards,
                    region_capacity: self.allocation_context(point),
                },
            });
        }
        Ok(result)
    }
}
