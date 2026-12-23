//! Emit resolved ownership-metadata recipes. No ownership tree/checkpoint query
//! or enumeration of saved ownership cases belongs to executable lowering.
use super::*;
use crate::ownership::{MetadataMode, MetadataSelection};
impl Lowerer<'_> {
    fn stores_metadata(target: &Place) -> bool {
        !target
            .fields
            .last()
            .is_some_and(|field| field.sequence.as_ref().is_some_and(|s| s.raw))
    }
    pub(super) fn metadata_mode(&self, mode: &MetadataMode) -> Result<Disposition, Error> {
        match mode {
            MetadataMode::Definitive(value) => Ok(Disposition::Definitive(*value)),
            MetadataMode::Input(input) => self
                .ownership_inputs(&self.body.effects.key)
                .iter()
                .position(|p| p.parameter == input.parameter && p.path == input.path)
                .map(Disposition::Input)
                .ok_or_else(|| self.gap("missing saved input metadata interface")),
            MetadataMode::Produced(_) => Err(self.gap("a produced disposition requires its saved runtime witness")),
        }
    }
    pub(super) fn entry_metadata(
        &self,
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<Vec<Instruction>, Error> {
        let info = self.program.ownership().unwrap();
        let mut values = vec![];
        for value in &self.body.proof.entry.metadata {
            if !types.contains_key(&value.place.slot) {
                continue;
            }
            let Ok((target, guards)) = self.guarded_place(&value.place, types) else {
                continue;
            };
            if !Self::stores_metadata(&target) {
                continue;
            }
            let mode =
                self.body
                    .proof
                    .entry
                    .metadata_mode(value, info.identities(), info.effects());
            values.push((target, guards, self.metadata_mode(&mode)?));
        }
        Ok(if values.is_empty() {
            vec![]
        } else {
            vec![Instruction::Evidence { values }]
        })
    }
    pub(super) fn evidence(
        &self,
        point: (BlockId, Option<usize>),
        types: &BTreeMap<SlotId, TypeId>,
    ) -> Result<Vec<Instruction>, Error> {
        let mut values = vec![];
        for resource in self.body.proof.metadata.get(&point).into_iter().flatten() {
            if !types.contains_key(&resource.target.slot) {
                continue;
            }
            let Ok((target, guards)) = self.guarded_place(&resource.target, types) else {
                continue;
            };
            if !Self::stores_metadata(&target) {
                continue;
            }
            let mode = match &resource.selection {
                MetadataSelection::Known(mode) => self.metadata_mode(mode)?,
                MetadataSelection::Witness {
                    candidates,
                    transported,
                } => {
                    let witness = candidates.iter().find(|p| types.contains_key(&p.slot));
                    let Some(witness) = witness else {
                        if *transported {
                            continue;
                        }
                        return Err(self.gap(format!(
                            "path-dependent disposition for {:?} at {:?} lacks a saved runtime witness",
                            resource.target, point
                        )));
                    };
                    self.runtime_disposition(witness, &[], types)?
                }
            };
            values.push((target, guards, mode));
        }
        Ok(if values.is_empty() {
            vec![]
        } else {
            vec![Instruction::Evidence { values }]
        })
    }
}
