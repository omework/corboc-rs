//! Enum tags and scalar tests from immutable predecessor resources.
use super::*;

impl Lowerer<'_> {
    pub(super) fn discriminant(
        &self,
        ty: TypeId,
        variant: crate::symbol::SymbolId,
    ) -> Result<Discriminant, Error> {
        let layout = self
            .program
            .memory()
            .unwrap()
            .layouts
            .get(ty)
            .and_then(|l| l.enumeration.as_ref())
            .ok_or_else(|| self.gap("missing enum tag layout"))?;
        Ok(Discriminant {
            offset: layout.tag_offset,
            value: *layout
                .variants
                .get(&variant)
                .ok_or_else(|| self.gap("variant not in enum layout"))?,
        })
    }
    pub(super) fn creation_tag(
        &self,
        block: &crate::ownership::FlowBlock,
        index: usize,
        slot: SlotId,
        ty: TypeId,
    ) -> Result<Discriminant, Error> {
        // Only original creation constraints supply tag writes. Edge constraints
        // in proof witnesses are observations and must never mutate a value.
        let variant = block.instructions[index + 1..]
            .iter()
            .find_map(|i| {
                if let F::RestrictAlternatives { source, allowed } = &i.instruction {
                    if source == &crate::ownership::Place::whole(slot) && allowed.len() == 1 {
                        return allowed.first().copied();
                    }
                }
                None
            })
            .ok_or_else(|| self.gap("enum creation has no saved variant"))?;
        self.discriminant(ty, variant)
    }
    pub(super) fn pattern_bits(&self, operand: NodeId, negative: bool) -> Result<u64, Error> {
        if let Some(value) = self.numeric(operand) {
            return Ok(match (value.literal, negative) {
                (NumericLiteralValue::Integer(v), true) => (-(v as i128)) as u64,
                (NumericLiteralValue::Integer(v), false) => v,
                (NumericLiteralValue::F32(v), sign) => {
                    u64::from(v ^ if sign { 1 << 31 } else { 0 })
                }
                (NumericLiteralValue::F64(v), sign) => v ^ if sign { 1 << 63 } else { 0 },
            });
        }
        if let Some(c) = self
            .program
            .node(operand)
            .and_then(|n| n.as_any().downcast_ref::<ast::CharacterLiteral>())
        {
            return Ok(c.value as u64);
        }
        Err(self.unsupported(operand, "pattern requires supported saved scalar data"))
    }
}
