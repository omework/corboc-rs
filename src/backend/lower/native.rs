//! Lower native blocks from saved operands and ownership witnesses.
use super::*;
impl Lowerer<'_> {
    pub(super) fn native_instruction(
        &self,
        node: NodeId,
        sources: &[crate::ownership::Place],
        point: (crate::ownership::BlockId, Option<usize>),
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<Instruction, Error> {
        let native = self
            .program
            .node(node)
            .and_then(|n| n.as_any().downcast_ref::<ast::NativeInstruction>())
            .ok_or_else(|| self.gap("missing saved native block"))?;
        if native.language != ast::NativeLanguage::Cpp {
            return Err(self.unsupported(node, "C/assembly emission is not yet available"));
        }
        let rows: Vec<_> = self
            .body
            .proof
            .steps
            .iter()
            .filter(|r| (r.block, r.instruction) == point && r.calls.is_empty())
            .collect();
        if rows.is_empty() {
            return Err(self.gap("missing native access witness"));
        }
        let mut operands = vec![];
        for source in sources {
            let mut read_only = false;
            for row in &rows {
                let saved = row
                    .native_access
                    .iter()
                    .find(|(p, _)| p == source)
                    .ok_or_else(|| self.gap("missing resolved native operand"))?;
                read_only |= *saved.1.as_ref().map_err(|why| self.gap(why.clone()))?;
            }
            let kind = self.value_kind(self.place_type(source, types)?)?;
            if matches!(
                kind,
                ValueKind::Unit | ValueKind::Aggregate | ValueKind::DirectCallable
            ) {
                return Err(self.unsupported(
                    node,
                    "native aggregate operands require the shared compiler-ABI exposure",
                ));
            }
            operands.push(NativeOperand {
                source: self.place(source, types)?,
                kind,
                read_only,
            });
        }
        let mut index = 0;
        let parts = native
            .parts
            .iter()
            .map(|p| match p {
                ast::NativePart::Text(t) => NativePart::Text(t.text.clone()),
                ast::NativePart::Operand(_) => {
                    let i = index;
                    index += 1;
                    NativePart::Operand(i)
                }
            })
            .collect();
        if index != operands.len() {
            return Err(self.gap("native operand count changed after typing"));
        }
        Ok(Instruction::NativeCpp {
            includes: native.includes.iter().map(|h| h.value.clone()).collect(),
            parts,
            operands,
        })
    }
}
