//! Publish append placement witnesses from saved primitive transitions. Physical
//! lifetimes use the common reservation/retention proof, not another validator.
use super::*;

fn tree_at<'a>(state: &'a FlowState, place: &crate::ownership::Place) -> Option<&'a OwnershipTree> {
    let region = state.region(place).ok()?;
    state
        .path
        .lookup(region.label)?
        .owners?
        .stack
        .entries()
        .iter()
        .find(|owner| owner.label() == region.label)?
        .tree()
        .at(&region.path)
}

impl Pass<'_> {
    pub(super) fn plan_insertions(
        &self,
        addresses: &BTreeMap<AddressId, StoragePlace>,
    ) -> Result<Vec<SequenceInsertion>, MemoryErrorKind> {
        let gap = |message: &str| MemoryErrorKind::MissingEvidence(message.into());
        let mut result = vec![];
        for (proof_step, row) in self.body.proof.steps.iter().enumerate() {
            let Some(TraceStep::Instruction(loc)) = row.after.trace.steps.last() else {
                continue;
            };
            let FlowInstruction::AppendSequence {
                sequence: sequence_place,
                item,
                ..
            } = &loc.instruction
            else {
                continue;
            };
            let sequence = tree_at(&row.before, sequence_place)
                .ok_or_else(|| gap("append has no saved sequence position"))?;
            let source = tree_at(&row.before, item)
                .ok_or_else(|| gap("append has no saved item position"))?;
            let ty = self
                .info
                .identities()
                .address(sequence.address())
                .ok_or_else(|| gap("append has no saved sequence type"))?
                .ty;
            let Some(crate::types::Type::Sequence(element)) = self.program.types().get(ty) else {
                return Err(gap("append position is not sequence storage"));
            };
            let after = tree_at(&row.after, sequence_place)
                .filter(|t| t.address() == sequence.address())
                .ok_or_else(|| gap("append lost its sequence identity"))?;
            let inserted = after
                .sequence_contents()
                .and_then(|contents| contents.inserted().last())
                .ok_or_else(|| gap("append has no saved stored-item witness"))?;
            let item = after
                .children()
                .get(&inserted.component)
                .ok_or_else(|| gap("append has no stored child"))?;
            let copy = row.actions.iter().any(|(_, action)| {
                action.kind == ActionKind::Copy
                    && action.region == item.address()
                    && action
                        .related
                        .as_ref()
                        .is_some_and(|p| p.address == source.address())
            });
            if !copy && item.address() != source.address() {
                return Err(gap("append changed the retained storage identity"));
            }
            for address in [sequence.address(), source.address(), item.address()] {
                if addresses
                    .get(&address)
                    .is_none_or(|p| p.base == StorageBase::Vacant)
                {
                    return Err(gap("append has no stable physical storage binding"));
                }
            }
            let layout = self.layout(*element)?;
            let cell = regions::sequence_cell_layout(*element, self.layouts, self.program.types())?;
            let raw = matches!(
                self.program.types().get(*element),
                Some(crate::types::Type::Builtin(crate::ast::BuiltinTypeKind::U8))
            );
            if raw && !copy {
                return Err(gap("raw byte initialization has no saved scalar copy"));
            }
            let inline_offset = Layout::align_up(self.layouts.abi.pointer_size, layout.align)?;
            let field = (!raw).then(|| FieldLayout {
                ty: *element,
                link_offset: 0,
                inline_offset: Some(inline_offset),
                inline_layout: Some(layout),
            });
            let context = row
                .context
                .clone()
                .unwrap_or_else(|| self.body.effects.key.clone());
            result.push(SequenceInsertion {
                proof_step,
                point: self.source_point(&context, loc.node, &loc.instruction)?,
                context,
                calls: row.calls.clone(),
                node: loc.node,
                sequence: sequence.address(),
                source: source.address(),
                item: item.address(),
                copy,
                component: inserted.component,
                cell,
                field,
            });
        }
        Ok(result)
    }
}
