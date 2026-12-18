//! Transport saved active-position dispositions into native component metadata.
//! All correlations below are checked across the saved exhaustive proof rows;
//! no ownership transition, alias analysis or source rule is rerun here.
use super::*;
impl Lowerer<'_> {
    pub(super) fn evidence(
        &self,
        point: (BlockId, Option<usize>),
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<Vec<Instruction>, Error> {
        let rows: Vec<_> = self
            .body
            .proof
            .steps
            .iter()
            .filter(|row| {
                (row.block, row.instruction) == point
                    && row.calls.is_empty()
                    && row
                        .context
                        .as_ref()
                        .is_none_or(|k| k == &self.body.effects.key)
            })
            .collect();
        let mut variants = vec![];
        for row in &rows {
            let mut list = vec![];
            for (&slot, &label) in &row.after.bindings {
                if !types.contains_key(&slot) {
                    continue;
                }
                let Some(owner) = row
                    .after
                    .path
                    .lookup(label)
                    .and_then(|v| v.owners)
                    .and_then(|o| o.stack.active())
                    .filter(|o| o.label() == label)
                else {
                    continue;
                };
                self.tree_evidence(
                    &row.after,
                    owner.tree(),
                    &crate::ownership::Place::whole(slot),
                    types,
                    &mut list,
                )?;
            }
            variants.push(list);
        }
        let Some(first) = variants.first() else {
            return Ok(vec![]);
        };
        let mut result = vec![];
        for (target, guards, mode) in first {
            let modes: Option<Vec<_>> = variants
                .iter()
                .map(|list| {
                    list.iter()
                        .find(|(p, g, _)| p == target && g == guards)
                        .map(|(_, _, d)| d)
                })
                .collect();
            // Variant-only fields are populated on their original selected edge;
            // never read an inactive field just to publish common metadata.
            let Some(modes) = modes else {
                continue;
            };
            let disposition = if modes.iter().all(|d| *d == mode) {
                mode.clone()
            } else {
                // Unchanged native metadata already distinguishes the paths.
                // In particular, do not flatten a callee's selected result at
                // each following access or scope bookkeeping instruction.
                if !self.overwritten(point, target.slot)
                    && rows.iter().zip(&modes).all(|(row, expected)| {
                        let mut before = vec![];
                        for (&slot, &label) in &row.before.bindings {
                            let Some(owner) = row
                                .before
                                .path
                                .lookup(label)
                                .and_then(|v| v.owners)
                                .and_then(|o| o.stack.active())
                                .filter(|o| o.label() == label)
                            else {
                                continue;
                            };
                            if self
                                .tree_evidence(
                                    &row.before,
                                    owner.tree(),
                                    &crate::ownership::Place::whole(slot),
                                    types,
                                    &mut before,
                                )
                                .is_err()
                            {
                                return false;
                            }
                        }
                        before
                            .iter()
                            .any(|(p, g, d)| p == target && g == guards && d == *expected)
                    })
                {
                    continue;
                }
                // Scope exit may rebase a contained temporary possession onto an
                // owned or borrowed local. Preserve its actual runtime bit using
                // an existing before-state value whose saved facts agree on
                // every path. No payload read or storage movement is involved.
                let witness = rows[0].before.bindings.keys().copied().find(|slot| {
                    if !types.contains_key(slot) || self.overwritten(point, *slot) {
                        return false;
                    }
                    rows.iter().zip(&modes).all(|(row, expected)| {
                        self.root_disposition(&row.before, *slot)
                            .is_some_and(|d| &d == *expected)
                    })
                });
                let Some(witness) = witness else {
                    // Calls/aliases/composition already transport the selected
                    // value's metadata. A callee result can depend on paths
                    // internal to that callee, absent from the caller's inputs.
                    if self.transports(point, target.slot) {
                        continue;
                    }
                    return Err(self.gap(format!(
                        "path-dependent disposition for {target:?} lacks a saved runtime witness"
                    )));
                };
                Disposition::Value {
                    source: Place::whole(witness),
                    guards: vec![],
                }
            };
            result.push((target.clone(), guards.clone(), disposition));
        }
        Ok(if result.is_empty() {
            vec![]
        } else {
            vec![Instruction::Evidence { values: result }]
        })
    }
    fn root_disposition(
        &self,
        state: &crate::ownership::FlowState,
        slot: SlotId,
    ) -> Option<Disposition> {
        let label = *state.bindings.get(&slot)?;
        let owner = state
            .path
            .lookup(label)?
            .owners?
            .stack
            .entries()
            .iter()
            .find(|o| o.label() == label)?;
        if owner.tree().initialization() != crate::ownership::Initialization::Initialized {
            return None;
        }
        self.disposition(state, owner.tree()).ok()
    }
    fn overwritten(&self, point: (BlockId, Option<usize>), slot: SlotId) -> bool {
        let Some(index) = point.1 else {
            return false;
        };
        match &self.body.effects.graph.blocks[point.0.0].instructions[index].instruction {
            F::Bind { slot: s, .. } | F::Rebind { slot: s, .. } | F::Reserve { slot: s, .. } => {
                *s == slot
            }
            F::Capture { output, .. } | F::Invoke { output, .. } | F::ByteRange { output, .. } => {
                *output == slot
            }
            F::Assign { target, .. } | F::Replace { target, .. } | F::Write { target, .. } => {
                target.slot == slot
            }
            F::Unpack { components, .. } => components.iter().any(|(_, s, _)| *s == slot),
            F::OpenCapture { outputs, .. } => outputs.contains(&slot),
            _ => false,
        }
    }
    fn transports(&self, point: (BlockId, Option<usize>), slot: SlotId) -> bool {
        let Some(index) = point.1 else {
            return false;
        };
        match &self.body.effects.graph.blocks[point.0.0].instructions[index].instruction {
            F::Invoke { output, .. } | F::Capture { output, .. } => *output == slot,
            F::Bind {
                slot: s,
                value: V::Move(_) | V::Acquire { .. } | V::Aggregate { .. },
                ..
            }
            | F::Rebind {
                slot: s,
                value: V::Move(_) | V::Acquire { .. } | V::Aggregate { .. },
                ..
            } => *s == slot,
            F::Unpack { components, .. } => components.iter().any(|(_, s, _)| *s == slot),
            F::OpenCapture { outputs, .. } => outputs.contains(&slot),
            F::Assign { target, .. } | F::Replace { target, .. } => {
                target.slot == slot && target.path.is_empty()
            }
            _ => false,
        }
    }
    fn tree_evidence(
        &self,
        state: &crate::ownership::FlowState,
        tree: &crate::ownership::OwnershipTree,
        source: &crate::ownership::Place,
        types: &BTreeMap<SlotId, TypeId>,
        out: &mut Vec<(Place, Vec<(Place, Discriminant)>, Disposition)>,
    ) -> Result<(), Error> {
        if tree.initialization() != crate::ownership::Initialization::Initialized
            || tree.availability() == crate::ownership::Availability::Transferred
        {
            return Ok(());
        }
        let Ok((place, guards)) = self.guarded_place(source, types) else {
            return Ok(());
        };
        out.push((place, guards, self.disposition(state, tree)?));
        for (component, child) in tree.children() {
            self.tree_evidence(state, child, &source.component(*component), types, out)?;
        }
        Ok(())
    }
}
