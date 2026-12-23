//! Translate a result's logical component into the storage already supplied
//! by this invocation. Keep ambiguous choices as dynamic projections.
use super::*;
use crate::ownership::{BoundValue, OutputOrigin};

impl Pass<'_> {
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
                    let options = choices.entry(storage).or_default();
                    let OutputOrigin::Input(input) = &row.origin else {
                        options.insert(None);
                        continue;
                    };
                    let retained_root =
                        input.path.is_empty() && effect.parameters[input.parameter].contract.retain;
                    if row.actuals.is_empty() {
                        options.insert(None);
                    }
                    for (_, actual) in &row.actuals {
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
