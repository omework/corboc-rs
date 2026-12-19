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
                match row
                    .before
                    .operand(source)
                    .map_err(|e| self.gap(e.to_string()))?
                {
                    crate::ownership::Operand::Constant(_) => read_only = true,
                    crate::ownership::Operand::Owned(region) => {
                        let owner = row
                            .before
                            .path
                            .lookup(region.label)
                            .and_then(|v| v.owners)
                            .and_then(|v| v.stack.active())
                            .ok_or_else(|| self.gap("missing native operand owner"))?;
                        for length in 0..=region.path.len() {
                            let tree = owner
                                .tree()
                                .at(&region.path[..length])
                                .ok_or_else(|| self.gap("missing native operand path"))?;
                            let ty = self
                                .program
                                .ownership()
                                .unwrap()
                                .identities()
                                .address(tree.address())
                                .ok_or_else(|| self.gap("missing native operand identity"))?
                                .ty;
                            read_only |= tree.is_read() || self.program.types().is_read(ty);
                        }
                    }
                }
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
