//! Executable sequence operations consume saved typing, selected identities and
//! cell-placement witnesses. No ownership decision or payload placement is redone.
use super::*;
use crate::ownership::{Component, SelectionRegion};

impl Lowerer<'_> {
    pub(super) fn prepare_sequence_slots(
        &self,
        types: &mut BTreeMap<SlotId, TypeId>,
    ) -> Result<(), Error> {
        let mut next = types.keys().next_back().map(|s| s.0 + 1).unwrap_or(0);
        for block in &self.body.effects.graph.blocks {
            for loc in &block.instructions {
                let (node, source, element) = match &loc.instruction {
                    F::SequenceIndex {
                        selection,
                        source,
                        shape,
                        ..
                    } => (*selection, source, shape.ty),
                    F::AppendSequence {
                        selection,
                        sequence,
                        ..
                    } => {
                        let Type::Sequence(element) = self
                            .program
                            .types()
                            .get(self.place_type(sequence, types)?)
                            .unwrap()
                        else {
                            return Err(self.gap("missing saved append sequence type"));
                        };
                        (*selection, sequence, *element)
                    }
                    _ => continue,
                };
                if self.sequence_slots.borrow().contains_key(&node) {
                    continue;
                }
                let receiver = self.place_type(source, types)?;
                let slots = (SlotId(next), SlotId(next + 1));
                types.insert(slots.0, receiver);
                types.insert(slots.1, element);
                next += 2;
                self.sequence_slots.borrow_mut().insert(node, slots);
            }
        }
        Ok(())
    }

    pub(super) fn stored_sequence_slot(&self, component: Component) -> Option<SlotId> {
        let selection = match component {
            Component::Selected(s) | Component::Element(s) => s,
            _ => return None,
        };
        let node = self
            .program
            .ownership()?
            .identities()
            .selection_origin(selection)?;
        // A recursive/foreign invocation can share a source NodeId. Only a
        // selection produced by this activation's saved local transition can
        // name its local frozen slot; source spelling alone is not provenance.
        let local = self.body.proof.steps.iter().any(|row| {
            let produced_here = row.instruction.and_then(|index| self.body.effects.graph.blocks.get(row.block.0)?.instructions.get(index))
                .is_some_and(|loc| matches!(&loc.instruction, F::SequenceIndex { selection, .. } | F::AppendSequence { selection, .. } if *selection == node));
            produced_here && row.calls.is_empty()
                && row.source.body == self.body.effects.key
                && self.body.proof.regional_actions(row).iter().any(|(origin, action)| {
                    *origin == node
                        && matches!(
                            action.kind,
                            crate::ownership::ActionKind::SaveSelection
                                | crate::ownership::ActionKind::Move
                        )
                        && action.position.path.last() == Some(&component)
                })
        });
        if !local {
            return None;
        }
        self.sequence_slots.borrow().get(&node).map(|s| s.1)
    }

    pub(super) fn sequence_layout(
        &self,
        sequence: TypeId,
    ) -> Result<(TypeId, Layout, Layout, Option<ComponentLayout>), Error> {
        let Some(Type::Sequence(element)) = self.program.types().get(sequence) else {
            return Err(self.gap("missing saved sequence type"));
        };
        let layouts = &self.program.memory().unwrap().layouts;
        let layout = layouts
            .get(*element)
            .ok_or_else(|| self.gap("missing sequence item layout"))?
            .layout;
        let saved = layouts
            .sequence_cell(*element)
            .ok_or_else(|| self.gap("missing saved sequence-cell ABI"))?;
        let cell = saved.cell;
        let field = saved
            .field
            .as_ref()
            .map(|field| self.cell(field))
            .transpose()?;
        Ok((*element, layout, cell, field))
    }

    pub(super) fn sequence_component(
        &self,
        ty: TypeId,
        component: Component,
    ) -> Result<ComponentLayout, Error> {
        let index = match component {
            Component::Index(index) => index,
            Component::Selected(s) => match self
                .program
                .ownership()
                .unwrap()
                .identities()
                .selection_region(s)
            {
                Some(SelectionRegion::Element(Some(index))) => index,
                _ => {
                    return Err(self.unsupported(
                        self.body.effects.key.declaration,
                        "missing saved executable sequence selection",
                    ));
                }
            },
            _ => {
                return Err(self.unsupported(
                    self.body.effects.key.declaration,
                    "unresolved stored sequence element location",
                ));
            }
        };
        let (element, layout, cell, field) = self.sequence_layout(ty)?;
        let raw = field.is_none();
        let mut field = field.unwrap_or(ComponentLayout {
            sequence: None,
            ty: element,
            link_offset: 0,
            inline_offset: None,
            layout,
        });
        field.sequence = Some(SequenceComponent {
            index,
            stride: cell.size,
            alignment: cell.align,
            raw,
        });
        Ok(field)
    }

    pub(super) fn sequence_element(
        &self,
        source: &crate::ownership::Place,
        index: &crate::ownership::Place,
        node: NodeId,
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<Instruction, Error> {
        let (_, layout, cell, field) = self.sequence_layout(self.place_type(source, types)?)?;
        let (captured, target) = self.sequence_slots.borrow()[&node];
        Ok(Instruction::SequenceElement {
            source: Place::whole(captured),
            index: self.place(index, types)?,
            index_kind: self.value_kind(self.place_type(index, types)?)?,
            target,
            stride: cell.size,
            alignment: cell.align,
            cell: field,
            layout,
        })
    }

    pub(super) fn append_sequence(
        &self,
        sequence: &crate::ownership::Place,
        item: &crate::ownership::Place,
        node: NodeId,
        point: (BlockId, Option<usize>),
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<Instruction, Error> {
        let (_, layout, cell, field) = self.sequence_layout(self.place_type(sequence, types)?)?;
        let rows: Vec<_> = self
            .plan
            .sequence_insertions
            .iter()
            .filter(|r| {
                r.calls.is_empty()
                    && r.context == self.body.effects.key
                    && Some(r.point.1) == point.1
                    && r.point.0 == point.0
            })
            .collect();
        let first = rows
            .first()
            .ok_or_else(|| self.gap("missing saved sequence insertion placement"))?;
        let saved_field = first.field.as_ref().map(|f| self.cell(f)).transpose()?;
        if first.cell != cell
            || saved_field != field
            || rows
                .iter()
                .any(|r| r.cell != first.cell || r.field != first.field || r.copy != first.copy)
        {
            return Err(self.gap("inconsistent sequence insertion layout or copy witness"));
        }
        Ok(Instruction::AppendSequence {
            sequence: self.place(sequence, types)?,
            item: self.place(item, types)?,
            stored: self.sequence_slots.borrow()[&node].1,
            stride: cell.size,
            alignment: cell.align,
            cell: field,
            layout,
            copy: first
                .copy
                .then(|| self.value_kind(self.place_type(item, types)?))
                .transpose()?,
        })
    }
}
