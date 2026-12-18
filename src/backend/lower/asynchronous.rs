//! Deferred execution resources consume saved graphs, suspension destruction
//! outcomes and finite frame layouts. No ownership validation is repeated here.
use super::*;
impl Lowerer<'_> {
    pub(super) fn deferred_function(
        &self,
        types: &BTreeMap<SlotId, TypeId>,
        blocks: &[Block],
    ) -> Result<DeferredFunction, Error> {
        use crate::ast::Identified;
        let frame = self
            .plan
            .frame
            .as_ref()
            .ok_or_else(|| self.gap("missing persistent frame"))?;
        let (future_type, layout) = self
            .program
            .types()
            .iter()
            .find_map(|(ty, value)| match value {
                Type::Future(future)
                    if future.declaration == self.body.effects.key.declaration
                        && future.arguments == self.body.effects.key.arguments =>
                {
                    self.program
                        .memory()
                        .unwrap()
                        .layouts
                        .get(ty)
                        .map(|layout| (ty, layout))
                }
                _ => None,
            })
            .ok_or_else(|| self.gap("missing concrete deferred descriptor layout"))?;
        let captures = layout
            .fields
            .values()
            .map(|f| self.cell(f))
            .collect::<Result<Vec<_>, _>>()?;
        let mut checkpoints = BTreeMap::new();
        for (bi, block) in self.body.effects.graph.blocks.iter().enumerate() {
            for (index, loc) in block.instructions.iter().enumerate() {
                if !matches!(loc.instruction, F::Suspend) {
                    continue;
                }
                let point = (BlockId(bi), Some(index));
                let suspensions: Vec<_> = self
                    .body
                    .proof
                    .suspensions
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.node == loc.node)
                    .collect();
                let rows = suspensions.iter().flat_map(|(_, s)| {
                    s.destruction
                        .iter()
                        .map(|(_, actions)| (&s.state, actions.iter().collect()))
                });
                let mut instructions = self.cleanup_boundaries(point, types, rows)?;
                for (suspension, _) in &suspensions {
                    for cancellation in self
                        .plan
                        .cancellations
                        .iter()
                        .filter(|c| c.suspension == *suspension)
                    {
                        for event in &cancellation.events {
                            let MemoryEvent::Release(id) = event else {
                                continue;
                            };
                            let record = &self.plan.reservations[id.0];
                            if self.unit_resource(id.0) {
                                continue;
                            }
                            if let crate::memory::StorageBase::Reservation(root) = record.place.base
                            {
                                let release = Instruction::Release(self.resource(root.0));
                                if !instructions.contains(&release) {
                                    instructions.push(release);
                                }
                            }
                        }
                    }
                }
                checkpoints.insert(loc.node, instructions);
            }
        }
        let mut snapshots = BTreeMap::new();
        for instruction in blocks.iter().flat_map(|b| &b.instructions) {
            let Instruction::Snapshot {
                register,
                index,
                source,
                ..
            } = &instruction.instruction
            else {
                continue;
            };
            let any = self
                .program
                .node(*register)
                .ok_or_else(|| self.gap("missing operator provenance"))?
                .as_any();
            let operand = if let Some(binary) = any.downcast_ref::<ast::BinaryExpression>() {
                if *index == 0 {
                    binary.left.node_id()
                } else {
                    binary.right.node_id()
                }
            } else if let Some(unary) = any.downcast_ref::<ast::UnaryExpression>() {
                unary.operand.node_id()
            } else {
                None
            };
            let Some(field) = operand.and_then(|id| frame.fields.get(&id)) else {
                continue;
            };
            let ty = source
                .fields
                .last()
                .map(|f| f.ty)
                .unwrap_or(types[&source.slot]);
            if field.ty != ty {
                return Err(self.gap("persistent operand layout differs from saved operand type"));
            }
            snapshots.insert((*register, *index), self.cell(field)?);
        }
        Ok(DeferredFunction {
            is_send: self
                .program
                .send_types()
                .status(future_type)
                .map(|status| matches!(status, crate::types::SendStatus::Send))
                .ok_or_else(|| self.gap("missing concrete future send fact"))?,
            return_type: self.body.effects.return_type,
            frame: frame.layout,
            captures,
            checkpoints,
            snapshots,
        })
    }
}
