//! Translate a result's logical component into the storage already supplied
//! by this invocation. Keep ambiguous choices as dynamic projections.
use super::*;
use crate::ownership::{
    BoundValue, InputRegion, OutputOrigin, OutputRegionBinding, ResolvedCallProofBinding,
};

impl Pass<'_> {
    /// Follow a forwarded component through the saved invocation that
    /// produced it. A wrapper can return another constructor's result without
    /// naming the physical field in its own signature. Only an unambiguous
    /// chain of actual storage identities proves the caller's destination.
    fn forwarded_input(
        &self,
        link: &ResolvedCallProofBinding,
        row: &OutputRegionBinding,
        visiting: &mut BTreeSet<AddressId>,
    ) -> Option<InputRegion> {
        match &row.origin {
            OutputOrigin::Input(input) => Some(input.clone()),
            OutputOrigin::Constructed { .. } => None,
            OutputOrigin::CallResult { invocation, path } => {
                let BoundValue::Owned { storage, .. } = row.formal.value else {
                    return None;
                };
                if !visiting.insert(storage) {
                    return None;
                }
                let nested = self.info.call_bindings().find(|candidate| {
                    candidate.call.caller == link.call.callee
                        && candidate.call.invocation == *invocation
                })?;
                let body = self.info.body(&link.call.callee)?;
                let mut unique = None;
                for child in nested.output_regions.iter().filter(|child| {
                    !child.resource_membership && child.path == *path &&
                    child.logical_components.iter().any(|(_, logical)|
                        matches!(logical.value, BoundValue::Owned { storage: id, .. } if id == storage))
                }) {
                    let source = self.forwarded_input(nested, child, visiting)?;
                    let region = nested.input_regions.iter().find(|r| r.input == source)?;
                    if region.actuals.is_empty() { return None; }
                    for value in &region.actuals {
                        let BoundValue::Owned { storage, .. } = value.value else { return None };
                        let input = body.proof.entry.origins.get(&storage)?;
                        if unique.as_ref().is_some_and(|prior| prior != input) { return None; }
                        unique = Some(input.clone());
                    }
                }
                visiting.remove(&storage);
                unique
            }
        }
    }

    pub(super) fn component_sources(
        &mut self,
        places: &BTreeMap<AddressId, StoragePlace>,
    ) -> BTreeMap<AddressId, AddressId> {
        let mut choices = BTreeMap::<AddressId, BTreeSet<Option<(AddressId, bool)>>>::new();
        for link in self
            .info
            .call_bindings()
            .filter(|l| l.call.caller == self.body.effects.key)
        {
            let Some(effect) = self.info.effects().get(&link.call.callee) else {
                continue;
            };
            for row in &link.output_regions {
                if row.resource_membership || row.path.is_empty() {
                    continue;
                }
                for (_, component) in &row.logical_components {
                    let BoundValue::Owned { storage, .. } = component.value else {
                        continue;
                    };
                    if !matches!(
                        places.get(&storage).map(|p| &p.base),
                        Some(StorageBase::Projection(..))
                    ) {
                        continue;
                    }
                    // A later wrapper may carry an already constructed
                    // component. Its input alternatives describe transport,
                    // not competing origins of that earlier construction.
                    // Keep every outcome of the producing activation.
                    if let Some((birth, _)) = self.body.proof.resources.birth_coordinate(storage)
                        && birth.instruction.is_none()
                        && !birth.calls.is_empty()
                        && birth.activation != link.call.activation
                    {
                        continue;
                    }
                    let options = choices.entry(storage).or_default();
                    let Some(input) = self.forwarded_input(link, row, &mut BTreeSet::new()) else {
                        options.insert(None);
                        continue;
                    };
                    let retained_root =
                        input.path.is_empty() && effect.parameters[input.parameter].contract.retain;
                    let actuals = if matches!(row.origin, OutputOrigin::Input(_)) {
                        row.actuals
                            .iter()
                            .map(|(_, actual)| actual)
                            .collect::<Vec<_>>()
                    } else {
                        link.input_regions
                            .iter()
                            .filter(|region| region.input == input)
                            .flat_map(|region| &region.actuals)
                            .collect()
                    };
                    if actuals.is_empty() {
                        options.insert(None);
                    }
                    for actual in actuals {
                        options.insert(match actual.value {
                            BoundValue::Owned {
                                storage: source, ..
                            } if source != storage && places.contains_key(&source) => {
                                Some((source, retained_root))
                            }
                            _ => None,
                        });
                    }
                }
            }
        }
        let mut sources = BTreeMap::new();
        for (logical, options) in choices {
            if options.len() != 1 {
                continue;
            }
            let Some((source, retained)) = options.into_iter().next().flatten() else {
                continue;
            };
            let StorageBase::Projection(parent, component) = places[&logical].base else {
                continue;
            };
            let identities = self.info.identities();
            if identities.address(logical).map(|a| a.ty) != identities.address(source).map(|a| a.ty)
                || self.contains_address(source, parent)
            {
                continue;
            }
            // Only definitive input roots can supply new inline destinations.
            // Temporary components keep their input's original location.
            if retained && self.births.contains_key(&source) && self.births.contains_key(&parent) {
                let parent = canonical_address(parent, &self.proof_aliases);
                self.parents
                    .entry(source)
                    .or_default()
                    .insert((parent, component));
            }
            sources.insert(logical, source);
        }
        sources
    }
}

pub(super) fn resolve_components(
    places: &mut BTreeMap<AddressId, StoragePlace>,
    sources: &BTreeMap<AddressId, AddressId>,
) -> Result<(), MemoryErrorKind> {
    for (&logical, &source) in sources {
        let mut root = source;
        let mut seen = BTreeSet::new();
        while let Some(&next) = sources.get(&root) {
            if !seen.insert(root) {
                return Err(MemoryErrorKind::IncompatiblePlacement(
                    "cyclic result component binding".into(),
                ));
            }
            root = next;
        }
        places.insert(logical, places[&root].clone());
    }
    Ok(())
}
