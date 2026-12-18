//! Materialize the link-only partial descriptors already proved and placed.
use super::*;
impl Lowerer<'_> {
    pub(super) fn view(
        &self,
        target: SlotId,
        source: &crate::ownership::Place,
        shape: &crate::ownership::ValueShape,
        point: (BlockId, Option<usize>),
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<Instruction, Error> {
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
                .after
                .region(&crate::ownership::Place::whole(target))
                .map_err(|e| self.gap(e.to_string()))?;
            let owner = row
                .after
                .path
                .lookup(region.label)
                .and_then(|v| v.owners)
                .and_then(|o| o.stack.active())
                .ok_or_else(|| self.gap("missing partial owner"))?;
            let mut parts = vec![];
            let root = self.view_part(owner.tree(), shape, source, types, &mut parts)?;
            let instruction = Instruction::View {
                target,
                root,
                parts,
            };
            if selected.as_ref().is_some_and(|s| *s != instruction) {
                return Err(self.gap("partial descriptor placement depends on path"));
            }
            selected = Some(instruction);
        }
        selected.ok_or_else(|| self.gap("missing partial construction proof"))
    }
    fn view_part(
        &self,
        tree: &crate::ownership::OwnershipTree,
        shape: &crate::ownership::ValueShape,
        source: &crate::ownership::Place,
        types: &BTreeMap<SlotId, TypeId>,
        parts: &mut Vec<ViewPart>,
    ) -> Result<Location, Error> {
        let layout = self
            .program
            .memory()
            .unwrap()
            .layouts
            .get(shape.ty)
            .ok_or_else(|| self.gap("missing partial layout"))?;
        let place = self
            .plan
            .place(tree.address())
            .ok_or_else(|| self.gap("missing partial descriptor storage"))?;
        let destination = self.location(place, layout.layout)?;
        let mut fields = vec![];
        for (component, child) in &shape.children {
            let selected = source.component(*component);
            let value = if matches!(
                self.program.types().get(child.ty),
                Some(Type::Partial { .. })
            ) {
                ViewSource::Descriptor(
                    self.view_part(
                        tree.children()
                            .get(component)
                            .ok_or_else(|| self.gap("missing partial child proof"))?,
                        child,
                        &selected,
                        types,
                        parts,
                    )?,
                )
            } else {
                ViewSource::Value(self.place(&selected, types)?)
            };
            fields.push((self.cell(&layout.fields[component])?, value));
        }
        parts.push(ViewPart {
            destination: destination.clone(),
            fields,
        });
        Ok(destination)
    }
}
