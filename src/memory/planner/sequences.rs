//! Publish append placement witnesses from saved primitive transitions. Physical
//! lifetimes use the common reservation/retention proof, not another validator.
use super::*;

impl Pass<'_> {
    pub(super) fn plan_insertions(
        &self,
        addresses: &BTreeMap<AddressId, StoragePlace>,
        locations: &[MemoryLocation],
    ) -> Result<Vec<SequenceInsertion>, MemoryErrorKind> {
        let gap = |message: &str| MemoryErrorKind::MissingEvidence(message.into());
        let mut result = vec![];
        for (row, location) in self.body.state.steps.iter().zip(locations) {
            let Some(loc) = row.operation.as_ref() else {
                continue;
            };
            let FlowInstruction::AppendSequence { .. } = &loc.instruction else {
                continue;
            };
            let insertions = row
                .insertions
                .as_ref()
                .ok_or_else(|| gap("append has no saved insertion resource"))?
                .as_ref()
                .map_err(|why| gap(why))?;
            state::source_point(self.info.effects(), &row.source, loc.node, &loc.instruction)?;
            for saved_insertion in insertions {
                let inserted = &saved_insertion.value;
                let ty = self
                    .info
                    .identities()
                    .address(inserted.sequence)
                    .ok_or_else(|| gap("append has no saved sequence type"))?
                    .ty;
                let Some(crate::types::Type::Sequence(element)) = self.program.types().get(ty)
                else {
                    return Err(gap("append position is not sequence storage"));
                };
                let copy = inserted.copy;
                if !copy && inserted.item != inserted.source {
                    return Err(gap("append changed the retained storage identity"));
                }
                let local = row.calls.is_empty() && row.source.body == self.body.effects.key;
                // A scalar copy's old source can belong solely to the callee's
                // workspace. Its copy/access witness is still saved here, while
                // that body's own plan proves its source binding. The destination
                // and sequence must remain represented in this plan in all cases.
                let required = std::iter::once(inserted.sequence)
                    .chain(std::iter::once(inserted.item))
                    .chain((local || !copy).then_some(inserted.source));
                for address in required {
                    if addresses
                        .get(&address)
                        .is_none_or(|p| p.base == StorageBase::Vacant)
                    {
                        return Err(gap(&format!(
                            "append has no stable physical storage binding for {address:?} (sequence {:?}, item {:?}, source {:?})",
                            inserted.sequence, inserted.item, inserted.source
                        )));
                    }
                }
                let saved = self
                    .layouts
                    .sequence_cell(*element)
                    .ok_or(MemoryErrorKind::MissingLayout(*element))?;
                let cell = saved.cell;
                let field = saved.field.clone();
                if field.is_none() && !copy {
                    return Err(gap("raw byte initialization has no saved scalar copy"));
                }
                result.push(SequenceInsertion {
                    condition: saved_insertion.condition.clone(),
                    location: location.clone(),
                    node: loc.node,
                    sequence: inserted.sequence,
                    source: inserted.source,
                    item: inserted.item,
                    copy,
                    component: inserted.component,
                    cell,
                    field,
                });
            }
        }
        Ok(result)
    }
}
