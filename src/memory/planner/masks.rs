//! Only a use of a masked operand needs a route back to its source. Keep
//! one current answer per position in the walking frame, never a new slot.
use super::*;
use crate::ownership::{
    BindingState, GuardId, GuardedResourceError, OwnershipPosition, Place, SavedResourceValue,
};

pub(super) struct MaskOrigins<'a> {
    bindings: &'a BindingState<'static>,
    by_masker: HashMap<OwnershipPosition, Mapping>,
}

struct Mapping {
    revision: usize,
    // Traversal through a field can depend on a different owner. Reuse
    // such a result only at this exact visit, even on a backward seek.
    component_point: Option<StoragePointId>,
    sources: Vec<(GuardId, OwnershipPosition)>,
    // A selected field, a range, or a replacement may have a different
    // storage address from the enclosing variable. Never widen that view.
    projection: Option<Vec<(GuardId, AddressId)>>,
}

impl<'a> MaskOrigins<'a> {
    pub(super) fn new(bindings: &'a BindingState<'static>) -> Self {
        Self {
            bindings,
            by_masker: HashMap::with_capacity(bindings.storage.resource_count()),
        }
    }

    pub(super) fn resolve(
        &mut self,
        masker: &OwnershipPosition,
        at: StoragePointId,
        when: GuardId,
    ) -> Result<Vec<(GuardId, AddressId)>, GuardedResourceError> {
        use std::collections::hash_map::Entry;
        let bindings = self.bindings;
        let revision = bindings.storage.binding_revision(masker, at);
        if let Some(hit) = self.by_masker.get(masker)
            && hit.revision == revision
            && hit.component_point.is_none_or(|point| point == at)
        {
            return hit.read(&bindings.guards, when);
        }

        let storage = bindings
            .storage
            .at(&bindings.guards, masker, at, bindings.guards.truth())?
            .into_iter()
            .map(|(guard, address)| (guard, *address))
            .collect::<Vec<_>>();
        let sources = bindings.storage.mask_origins(masker, at)?;
        if sources.is_empty() {
            self.by_masker.remove(masker);
            return filtered(&bindings.guards, when, storage.into_iter());
        }

        // Ordinary acquisitions read the original variable directly. Retain
        // the evaluated storage rows only when the exact guards or address
        // differ, e.g. a field of an aggregate or a replacement payload.
        let direct = sources
            .iter()
            .map(|(g, p)| (*g, p.address))
            .eq(storage.iter().copied());
        let next = Mapping {
            revision,
            component_point: sources
                .iter()
                .any(|(_, p)| !p.path.is_empty())
                .then_some(at),
            sources,
            projection: (!direct).then_some(storage),
        };
        let row = match self.by_masker.entry(masker.clone()) {
            Entry::Vacant(slot) => slot.insert(next),
            Entry::Occupied(mut slot) => {
                slot.insert(next);
                slot.into_mut()
            }
        };
        row.read(&bindings.guards, when)
    }

    pub(super) fn storage_at(
        &mut self,
        namespace: crate::ownership::ActivationId,
        place: &Place,
        at: StoragePointId,
        when: GuardId,
    ) -> Result<Vec<SavedResourceValue<AddressId>>, GuardedResourceError> {
        let bindings = self.bindings;
        let result = bindings.storage_at_with(namespace, place, at, when, |position| {
            self.resolve(position, at, when)
        })?;
        #[cfg(test)]
        assert_eq!(result, bindings.storage_at(namespace, place, at, when)?);
        Ok(result)
    }
}

impl Mapping {
    fn read(
        &self,
        guards: &crate::ownership::GuardProof,
        when: GuardId,
    ) -> Result<Vec<(GuardId, AddressId)>, GuardedResourceError> {
        match &self.projection {
            Some(rows) => filtered(guards, when, rows.iter().copied()),
            None => filtered(
                guards,
                when,
                self.sources.iter().map(|(g, p)| (*g, p.address)),
            ),
        }
    }
}

fn filtered(
    guards: &crate::ownership::GuardProof,
    when: GuardId,
    rows: impl Iterator<Item = (GuardId, AddressId)>,
) -> Result<Vec<(GuardId, AddressId)>, GuardedResourceError> {
    let mut result = vec![];
    for (guard, address) in rows {
        if guards.compatible(when, guard)? {
            result.push((guard, address));
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::tests::planned;

    #[test]
    fn only_a_used_masker_gets_a_route_and_repeated_reads_keep_the_original() {
        let p = planned(
            "fn see(v:read i64){} fn run(a:i64){{let unused:=a;}{let b:=a;{let c:=b;see(c);see(c);}}see(a);}",
        );
        let execution = p.execution_flow().unwrap();
        let body = execution
            .bodies
            .values()
            .find(|f| f.updates.visits.iter().any(|v| v.call.is_some()))
            .unwrap();
        let bindings = &body.bindings;
        let mut map = MaskOrigins::new(bindings);
        let capacity = map.by_masker.capacity();
        assert!(capacity >= bindings.storage.resource_count());
        let reads = body
            .updates
            .visits
            .iter()
            .filter(|v| v.call.is_some())
            .collect::<Vec<_>>();
        assert_eq!(reads.len(), 3);
        let operand = |index: usize| {
            let at = reads[index].before;
            let source = &reads[index].source;
            let FlowInstruction::Invoke { arguments, .. } = &body.effects.graph.blocks
                [source.block.0]
                .instructions[source.instruction.unwrap()]
            .instruction
            else {
                panic!()
            };
            let ns = bindings.points[at.ordinal()].namespace;
            let args = bindings
                .place_at(ns, &arguments[0], at, source.when)
                .unwrap();
            let crate::ownership::SavedSlotValue::Owned(position) = &args[0].value else {
                panic!()
            };
            (position.clone(), ns, &arguments[0])
        };
        // Each call has a temporary operand, including see(a) after
        // restitution. All of them lead to the same named parameter.
        let original = bindings
            .named_positions
            .iter()
            .find(|(symbol, _)| p.symbols().symbol(**symbol).unwrap().name == "a")
            .unwrap()
            .1
            .first()
            .unwrap()
            .clone();
        let mut used = HashSet::new();
        let masker = operand(0).0;
        assert!(map.by_masker.is_empty());
        for i in [0, 0, 1, 2, 0] {
            let at = reads[i].before;
            let (argument, ns, arg) = operand(i);
            let rows = map.storage_at(ns, arg, at, reads[i].source.when).unwrap();
            assert_eq!(rows.len(), 1, "read {i}");
            assert_eq!(rows[0].value, original.address);
            used.insert(argument.clone());
            assert_eq!(map.by_masker.len(), used.len());
            let route = &map.by_masker[&argument];
            assert_eq!(
                route.sources,
                vec![(bindings.guards.truth(), original.clone())]
            );
            assert!(route.projection.is_none());
            assert_eq!(capacity, map.by_masker.capacity());
        }
        let end = reads[2].before;
        assert!(
            map.resolve(&masker, end, bindings.guards.truth())
                .unwrap()
                .is_empty()
        );
        assert!(!map.by_masker.contains_key(&masker));
    }
}
