//! Resolve declared formal regions at one saved call entry. This is a saved
//! proof connection, not a transfer, body traversal or ownership-state snapshot.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BoundValue {
    Owned {
        position: OwnershipPosition,
        storage: AddressId,
    },
    Constant(ConstantValue),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputRegionBinding {
    pub input: InputRegion,
    pub formal_storage: AddressId,
    /// Conditions remain in the caller's saved guard domain. Optional fields
    /// are absent on their actual guards, not invented as unconditional roots.
    pub actuals: Vec<SavedResourceValue<BoundValue>>,
}

pub(super) fn resolve(
    call: &CallProofBinding,
    caller: &GuardedBodyProof,
    callee: &GuardedBodyProof,
    declaration: &CallableEffects,
    identities: &OwnershipIdentities,
) -> Result<Vec<InputRegionBinding>, ValidationError> {
    let resources = &caller.resources;
    let guards = &resources.guards;
    let mut formal_regions = callee.entry.origins.iter().collect::<Vec<_>>();
    formal_regions.sort_by(|(a, input_a), (b, input_b)| input_a.cmp(input_b).then(a.cmp(b)));
    let mut bindings = Vec::with_capacity(formal_regions.len());
    let mut seen = std::collections::BTreeSet::new();
    for (&formal_storage, input) in formal_regions {
        if !seen.insert(input.clone()) {
            return Err(gap("duplicate formal region origin"));
        }
        let parameter = declaration
            .parameters
            .get(input.parameter)
            .ok_or_else(|| gap("formal region lies outside parameter interface"))?;
        let formal = identities
            .address(formal_storage)
            .filter(|_| formal_storage.namespace() == callee.identity_namespace)
            .ok_or_else(|| gap("missing formal region identity"))?;
        // Creation-time projections are immutable schema identities. A saved
        // origin cannot silently relabel one field as its same-typed sibling.
        let mut ancestor = formal_storage;
        for component in input.path.iter().rev() {
            let (parent, actual_component) = identities
                .address(ancestor)
                .and_then(|address| address.parent)
                .ok_or_else(|| gap("formal field has no schema parent"))?;
            if actual_component != *component {
                return Err(gap("formal field origin differs from its schema path"));
            }
            ancestor = parent;
        }
        if callee.entry.roots.get(input.parameter) != Some(&ancestor) {
            return Err(gap("formal field origin differs from its schema root"));
        }
        let place = Place {
            slot: parameter.slot,
            path: input.path.iter().copied().map(Projection::Static).collect(),
        };
        let values = resources
            .place_at(call.activation, &place, call.entry.point, call.source.when)
            .map_err(|_| gap("invalid saved input region"))?;
        let mut actuals = vec![];
        for value in values {
            match value.value {
                SavedSlotValue::Constant(constant) => {
                    if !input.path.is_empty() || constant.ty != formal.ty {
                        return Err(gap("constant differs from formal region type"));
                    }
                    actuals.push(SavedResourceValue {
                        condition: value.condition,
                        value: BoundValue::Constant(constant),
                    });
                }
                SavedSlotValue::Owned(position) => {
                    let mut covering = vec![];
                    for (under, &storage) in resources
                        .storage
                        .at(guards, &position, call.entry.point, call.source.when)
                        .map_err(|_| gap("invalid input region storage"))?
                    {
                        let Some(condition) = value
                            .condition
                            .and(guards, under)
                            .map_err(|_| gap("invalid input storage guard"))?
                        else {
                            continue;
                        };
                        if identities
                            .address(storage)
                            .is_none_or(|address| address.ty != formal.ty)
                            || storage.namespace() != caller.identity_namespace
                        {
                            return Err(gap("input storage differs from formal region type"));
                        }
                        covering.push(under);
                        actuals.push(SavedResourceValue {
                            condition,
                            value: BoundValue::Owned {
                                position: position.clone(),
                                storage,
                            },
                        });
                    }
                    // A schema contains every enum payload, including absent
                    // alternatives. The successful argument proof already
                    // establishes completeness; storage membership selects the
                    // actually represented fields. Only the formal root must
                    // be stored on every present argument path.
                    if input.path.is_empty()
                        && !value
                            .condition
                            .covered_by(guards, &covering)
                            .map_err(|_| gap("invalid input storage coverage"))?
                    {
                        return Err(gap("input region has no storage on a present path"));
                    }
                }
            }
        }
        bindings.push(InputRegionBinding {
            input: input.clone(),
            formal_storage,
            actuals,
        });
    }
    Ok(bindings)
}
