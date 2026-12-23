//! Resolved native ownership-metadata effects. Consumers transport these saved
//! recipes; they do not inspect ownership trees or reconstruct earlier states.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MetadataValue {
    pub place: Place,
    pub storage: AddressId,
    pub temporary: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MetadataMode {
    Definitive(bool),
    Input(InputRegion),
    /// A declaration-created logical result does not predict the concrete
    /// callee's stored dispositions. Transport its existing runtime evidence.
    Produced(AddressId),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MetadataSelection {
    Known(MetadataMode),
    /// Ordered alternatives for one runtime witness, not complete states.
    Witness {
        candidates: Vec<Place>,
        transported: bool,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetadataResource {
    pub target: Place,
    pub selection: MetadataSelection,
}

#[cfg(test)]
pub(super) fn metadata_values(state: &CurrentOwnership) -> Vec<MetadataValue> {
    fn walk(tree: &OwnershipTree, place: Place, out: &mut Vec<MetadataValue>) {
        if tree.initialization() != Initialization::Initialized
            || tree.availability() == Availability::Transferred
        {
            return;
        }
        out.push(MetadataValue {
            place: place.clone(),
            storage: tree.address(),
            temporary: matches!(tree.possession(), Possession::Temporary(_)),
        });
        for (&component, child) in tree.children() {
            walk(child, place.component(component), out);
        }
    }
    let mut result = vec![];
    for (&slot, &label) in &state.bindings {
        if let Some(owner) = state
            .path
            .lookup(label)
            .and_then(|v| v.owners)
            .and_then(|v| v.stack.active())
            .filter(|o| o.label() == label)
        {
            walk(owner.tree(), Place::whole(slot), &mut result);
        }
    }
    result
}

impl EntryResources {
    pub fn metadata_mode(
        &self,
        value: &MetadataValue,
        ids: &OwnershipIdentities,
        effects: &EffectTable,
    ) -> MetadataMode {
        if !value.temporary {
            if let Some(input) = self.origins.get(&value.storage)
                .filter(|input| self.input_modes.contains_key(*input)) {
                return MetadataMode::Input(input.clone());
            }
        }
        if value.temporary {
            return MetadataMode::Definitive(false);
        }
        let ty = ids.address(value.storage).map(|a| a.ty);
        let parametric = self.structural_inputs.contains(&value.storage)
            || ty.is_some_and(|ty| {
                effects.cleanup(ty).is_some()
                    || effects.finalizer(ty).is_some_and(|f| f.element.is_some())
            });
        if parametric {
            if let Some(input) = self.origins.get(&value.storage) {
                return MetadataMode::Input(input.clone());
            }
        }
        MetadataMode::Definitive(true)
    }
}

impl FlowInstruction {
    pub fn overwrites_slot(&self, slot: SlotId) -> bool {
        match self {
            Self::Bind { slot: s, .. }
            | Self::Rebind { slot: s, .. }
            | Self::Reserve { slot: s, .. } => *s == slot,
            Self::Capture { output, .. }
            | Self::Invoke { output, .. }
            | Self::ByteRange { output, .. } => *output == slot,
            Self::Assign { target, .. }
            | Self::Replace { target, .. }
            | Self::Write { target, .. } => target.slot == slot,
            Self::Unpack { components, .. } => components.iter().any(|(_, s, _)| *s == slot),
            Self::OpenCapture { outputs, .. } => outputs.contains(&slot),
            _ => false,
        }
    }
    pub fn transports_slot(&self, slot: SlotId) -> bool {
        match self {
            Self::Invoke { output, .. } | Self::Capture { output, .. } => *output == slot,
            Self::Bind {
                slot: s,
                value: ValueInit::Move(_) | ValueInit::Acquire { .. } | ValueInit::Aggregate { .. },
                ..
            }
            | Self::Rebind {
                slot: s,
                value: ValueInit::Move(_) | ValueInit::Acquire { .. } | ValueInit::Aggregate { .. },
                ..
            } => *s == slot,
            Self::Unpack { components, .. } => components.iter().any(|(_, s, _)| *s == slot),
            Self::OpenCapture { outputs, .. } => outputs.contains(&slot),
            Self::Assign { target, .. } | Self::Replace { target, .. } => {
                target.slot == slot && target.path.is_empty()
            }
            _ => false,
        }
    }
}

#[cfg(test)]
impl FlowResult {
    /// Resolve sparse metadata changes from resource columns emitted at the
    /// primitive boundary. No previous ownership environment is requested.
    pub(super) fn resolve_metadata(
        &mut self,
        code: &CallableEffects,
        ids: &OwnershipIdentities,
        effects: &EffectTable,
    ) {
        let mut groups: BTreeMap<_, Vec<&FlowStep>> = BTreeMap::new();
        for row in &self.steps {
            if row.calls.is_empty() && row.context.as_ref().is_none_or(|key| key == &code.key) {
                groups
                    .entry((row.block, row.instruction))
                    .or_default()
                    .push(row);
            }
        }
        let classify = |value: &MetadataValue| self.entry.metadata_mode(value, ids, effects);
        let resources = self.stream.0.borrow();
        let values = |point: StoragePointId| {
            resources
                .metadata
                .at(point)
                .map(|(place, value)| (place.clone(), classify(value)))
                .collect::<BTreeMap<_, _>>()
        };
        let mut updates = BTreeMap::new();
        for (point, rows) in groups {
            let before: Vec<_> = rows
                .iter()
                .map(|r| values(r.resources.storage.unwrap().before))
                .collect();
            let after: Vec<_> = rows
                .iter()
                .map(|r| values(r.resources.storage.unwrap().after))
                .collect();
            let op = point
                .1
                .and_then(|i| code.graph.blocks.get(point.0.0)?.instructions.get(i))
                .map(|l| &l.instruction);
            let overwritten = |slot| op.is_some_and(|op| op.overwrites_slot(slot));
            let transported = |slot| op.is_some_and(|op| op.transports_slot(slot));
            let mut list = vec![];
            for (target, mode) in &after[0] {
                let modes: Option<Vec<_>> = after.iter().map(|a| a.get(target)).collect();
                let Some(modes) = modes else { continue };
                if !overwritten(target.slot)
                    && before
                        .iter()
                        .zip(&modes)
                        .all(|(b, m)| b.get(target) == Some(*m))
                {
                    continue;
                }
                let selection = if modes.iter().all(|m| *m == mode) {
                    MetadataSelection::Known(mode.clone())
                } else {
                    // Candidate root modes are resolved here. Later consumers
                    // only select a representable saved place; no state query.
                    let mut candidates = vec![];
                    for (&slot, _) in resources
                        .roots
                        .at(rows[0].resources.storage.unwrap().before)
                    {
                        if overwritten(slot) {
                            continue;
                        }
                        let matches = rows.iter().zip(&modes).all(|(r, m)| {
                            resources
                                .roots
                                .get(&slot, r.resources.storage.unwrap().before)
                                .is_some_and(|value| classify(value) == **m)
                        });
                        if matches {
                            candidates.push(Place::whole(slot));
                        }
                    }
                    MetadataSelection::Witness {
                        candidates,
                        transported: transported(target.slot),
                    }
                };
                list.push(MetadataResource {
                    target: target.clone(),
                    selection,
                });
            }
            if !list.is_empty() {
                updates.insert(point, list);
            }
        }
        self.metadata = updates;
    }
}
