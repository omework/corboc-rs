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
        let bindings = self
            .program
            .bindings(&self.body.effects.key)
            .ok_or_else(|| self.gap("missing body address table"))?;
        let mut visits = std::collections::HashMap::new();
        for row in &self.body.proof.steps {
            if (row.block, row.instruction) != point
                || !row.calls.is_empty()
                || row.source.body != self.body.effects.key
            {
                continue;
            }
            let view = row
                .view
                .as_ref()
                .filter(|v| v.target == target)
                .ok_or_else(|| self.gap("missing resolved partial descriptor"))?;
            let descriptors = view
                .descriptors
                .as_ref()
                .map_err(|why| self.gap(why.clone()))?;
            let location = crate::memory::MemoryLocation::visit(&row.source, &mut visits);
            let check = |path: &[crate::ownership::Component]| {
                let field = path
                    .iter()
                    .fold(crate::ownership::Place::whole(target), |p, &c| {
                        p.component(c)
                    });
                bindings
                    .resolve(&location, crate::memory::BindingSide::After, &field)
                    .map(|_| ())
                    .map_err(|why| {
                        self.gap(format!("missing bounded partial field {path:?}: {why:?}"))
                    })
            };
            let mut parts = vec![];
            let root = self.view_part(
                descriptors,
                shape,
                source,
                types,
                &mut parts,
                &check,
                &mut vec![],
            )?;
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
        descriptors: &BTreeMap<
            Vec<crate::ownership::Component>,
            Vec<crate::ownership::SavedResourceValue<crate::ownership::AddressId>>,
        >,
        shape: &crate::ownership::ValueShape,
        source: &crate::ownership::Place,
        types: &BTreeMap<SlotId, TypeId>,
        parts: &mut Vec<ViewPart>,
        check: &dyn Fn(&[crate::ownership::Component]) -> Result<(), Error>,
        path: &mut Vec<crate::ownership::Component>,
    ) -> Result<Location, Error> {
        let layout = self
            .program
            .memory()
            .unwrap()
            .layouts
            .get(shape.ty)
            .ok_or_else(|| self.gap("missing partial layout"))?;
        let candidates = descriptors
            .get(path)
            .ok_or_else(|| self.gap("missing partial descriptor identity"))?;
        let places = candidates
            .iter()
            .map(|candidate| {
                self.plan
                    .place(candidate.value)
                    .ok_or_else(|| self.gap("missing partial descriptor storage"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let place = places
            .first()
            .ok_or_else(|| self.gap("empty partial descriptor identity"))?;
        if places.iter().any(|other| other != place) {
            return Err(
                self.gap("conditional partial descriptors need a common executable destination")
            );
        }
        let destination = self.location(place, layout.layout)?;
        let mut fields = vec![];
        for (component, child) in &shape.children {
            path.push(*component);
            let selected = source.component(*component);
            let value = if matches!(
                self.program.types().get(child.ty),
                Some(Type::Partial { .. })
            ) {
                ViewSource::Descriptor(self.view_part(
                    descriptors,
                    child,
                    &selected,
                    types,
                    parts,
                    check,
                    path,
                )?)
            } else {
                check(path)?;
                ViewSource::Value(self.place(&selected, types)?)
            };
            fields.push((self.cell(&layout.fields[component])?, value));
            path.pop();
        }
        parts.push(ViewPart {
            destination: destination.clone(),
            fields,
        });
        Ok(destination)
    }
}
