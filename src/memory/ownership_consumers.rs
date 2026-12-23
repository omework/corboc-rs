//! Consumer preparation from immutable successful ownership evolution.
//! No AST traversal, ownership transition or earlier pass runs here.
use crate::body_typer::BodyKey;
use crate::ownership::*;
use crate::types::TypeTable;
use std::{collections::HashMap, ops::Deref, sync::Arc};

/// Memory-owned views retain the exact semantic proof as their prerequisite.
/// The identity allocator and validated contract/certificate graphs are shared.
#[derive(Debug)]
pub struct MemoryOwnership {
    source: Arc<OwnershipInfo>,
    bodies: HashMap<BodyKey, BodyOwnership>,
}
impl Deref for MemoryOwnership {
    type Target = OwnershipInfo;
    fn deref(&self) -> &OwnershipInfo {
        &self.source
    }
}
impl MemoryOwnership {
    pub(crate) fn prepare(source: Arc<OwnershipInfo>, types: &TypeTable) -> Self {
        let _span = crate::timing::Span::new("memory.ownership_consumers");
        let mut bodies = HashMap::new();
        let mut ordered: Vec<_> = source.bodies().collect();
        ordered.sort_by(|a, b| {
            a.effects
                .key
                .declaration
                .cmp(&b.effects.key.declaration)
                .then(a.effects.key.arguments.cmp(&b.effects.key.arguments))
        });
        for body in ordered {
            let proof = prepare_proof(
                &body.proof,
                &body.effects,
                source.identities(),
                types,
                source.effects(),
            );
            bodies.insert(
                body.effects.key.clone(),
                BodyOwnership {
                    effects: body.effects.clone(),
                    proof: Arc::new(proof),
                },
            );
        }
        Self { source, bodies }
    }
    pub fn body(&self, key: &BodyKey) -> Option<&BodyOwnership> {
        self.bodies.get(key)
    }
    pub fn bodies(&self) -> impl ExactSizeIterator<Item = &BodyOwnership> {
        self.bodies.values()
    }
}

pub(crate) fn prepare_proof(
    source: &GuardedBodyProof,
    code: &CallableEffects,
    ids: &OwnershipIdentities,
    types: &TypeTable,
    effects: &EffectTable,
) -> GuardedBodyProof {
    let mut proof = source.clone();
    let resources = proof.resources.clone();
    proof.entry.metadata = prepare_entry_metadata(&proof.entry, code);
    for step in &mut proof.steps {
        step.save_operands(
            &resources,
            &proof.calls,
            &proof.descriptors,
            &proof.events,
            ids,
            types,
        );
    }
    for step in &mut proof.steps {
        let Some(ProofOperation::Instruction(LocatedInstruction {
            instruction:
                FlowInstruction::Assign {
                    target,
                    acquired: true,
                    ..
                },
            ..
        })) = &step.operation
        else {
            continue;
        };
        let namespace = resources.points[step.before.ordinal()].namespace;
        let predecessors =
            (|| -> Result<Vec<SavedResourceValue<(ActivationId, Place)>>, String> {
                let mut candidates = vec![];
                for receipt in resources
                    .place_at(namespace, target, step.before, step.when)
                    .map_err(|error| format!("invalid assignment receipt evidence: {error:?}"))?
                {
                    let SavedSlotValue::Owned(position) = receipt.value else {
                        return Err("assignment receipt is not owned".into());
                    };
                    for (under, predecessor) in resources
                        .predecessor
                        .at(&resources.guards, &position, step.before, step.when)
                        .map_err(|error| {
                            format!("invalid assignment predecessor evidence: {error:?}")
                        })?
                    {
                        let Some(condition) = receipt
                            .condition
                            .and(&resources.guards, under)
                            .map_err(|error| format!("invalid assignment condition: {error:?}"))?
                        else {
                            continue;
                        };
                        let SavedPredecessor::Owner(predecessor) = predecessor else {
                            return Err("assignment predecessor is not a callable position".into());
                        };
                        let sources = resources
                            .sources_at(predecessor, step.before, step.when)
                            .map_err(|error| {
                                format!("invalid assignment source evidence: {error:?}")
                            })?;
                        if sources.is_empty() {
                            return Err("assignment predecessor has no executable binding".into());
                        }
                        for source in sources {
                            let mut joint = Some(condition.clone());
                            for &term in source.condition.terms() {
                                joint = match joint {
                                    Some(condition) => {
                                        condition.and(&resources.guards, term).map_err(|error| {
                                            format!(
                                                "invalid assignment source condition: {error:?}"
                                            )
                                        })?
                                    }
                                    None => None,
                                };
                            }
                            if let Some(condition) = joint {
                                candidates.push(SavedResourceValue {
                                    condition,
                                    value: source.value,
                                });
                            }
                        }
                    }
                }
                if candidates.is_empty() {
                    return Err("assignment has no saved predecessor source".into());
                }
                Ok(candidates)
            })();
        step.assignment = Some(GuardedAssignmentResource {
            receipt: target.clone(),
            predecessors,
        });
    }
    for cleanup in &mut proof.cleanups {
        cleanup.operands = resources
            .sources_at(&cleanup.source, cleanup.entered, cleanup.when)
            .map_err(|error| format!("invalid saved cleanup source: {error:?}"))
            .and_then(|sources| {
                if sources.is_empty() {
                    Err("cleanup has no saved executable operand".into())
                } else {
                    Ok(sources)
                }
            });
    }
    proof.storage = GuardedStorage::new(
        resources,
        proof.descriptors.clone(),
        &proof.events,
        &proof.root_returns,
        &proof.suspensions,
        ids,
    );
    proof.save_backend_resources(ids, types, effects);
    proof
}

/// Executable entry metadata is derived from saved logical input identities.
pub(crate) fn prepare_entry_metadata(
    entry: &EntryResources,
    code: &CallableEffects,
) -> Vec<MetadataValue> {
    let mut values: Vec<_> = entry
        .origins
        .iter()
        .map(|(storage, origin)| {
            let parameter = &code.parameters[origin.parameter];
            let mut place = Place::whole(parameter.slot);
            for &component in &origin.path {
                place = place.component(component);
            }
            MetadataValue {
                place,
                storage: *storage,
                temporary: origin.path.is_empty() && !parameter.contract.retain,
            }
        })
        .collect();
    values.sort_by(|a, b| a.place.cmp(&b.place));
    values
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::MemoryPlanner;

    #[test]
    fn only_intact_call_results_use_whole_wrapper_finalization() {
        let p = crate::memory::tests::planned(concat!(
            "struct Item{new(){}fn clean(self){}}",
            "fn pair()(Item,Item){return (Item::new(),Item::new());}",
            "fn main(){{let both=pair();}let (first,second)=pair();}"
        ));
        let saved = p.memory().unwrap().prepared_ownership();
        let (proof, extraction) = saved
            .bodies()
            .find_map(|body| {
                body.proof.steps.iter().find_map(|step| {
                    let Some(ProofOperation::Instruction(LocatedInstruction {
                        instruction: FlowInstruction::Unpack { .. },
                        ..
                    })) = &step.operation
                    else {
                        return None;
                    };
                    Some((&body.proof, (step.block, step.instruction)))
                })
            })
            .expect("pair extraction");
        let mut whole_pairs = 0;
        for (point, callbacks) in &proof.callbacks {
            for callback in callbacks.as_ref().unwrap() {
                if let CallbackKind::Finalize(ty) = callback.kind
                    && matches!(p.types().get(ty), Some(crate::types::Type::Tuple(_)))
                {
                    assert_ne!(
                        *point, extraction,
                        "the extracted pair no longer owns its children"
                    );
                    whole_pairs += 1;
                }
            }
        }
        assert_eq!(whole_pairs, 1, "only the undivided pair ends as a whole");
    }

    #[test]
    fn ownership_stays_semantic_and_memory_prepares_its_own_consumer_views() {
        let mut p = crate::memory::tests::typed(concat!(
            "fn inspect(value:read i64){unchecked{@c++{(void)${value};}}}",
            "fn update(value:i64){value+=1;}",
            "fn main()i64{let value=1;inspect(value);update(value);return value;}"
        ));
        let semantic = p.ownership_resource().unwrap();
        assert!(semantic.is_complete());
        for body in semantic.bodies() {
            assert!(body.proof.entry.metadata.is_empty());
            assert!(body.proof.metadata.is_empty());
            assert!(body.proof.callbacks.is_empty());
            assert!(body.proof.cancellation_callbacks.is_empty());
            assert!(body.proof.storage.exits.is_empty());
            assert!(body.proof.storage.suspensions.is_empty());
            assert!(body.proof.storage.indexed_children.is_empty());
            for step in &body.proof.steps {
                assert!(step.assignment.is_none());
                assert!(step.invocation.is_none());
                assert!(step.view.is_none());
                assert!(step.insertions.is_none());
            }
        }
        // A native access requirement remains semantic: ownership uses it to
        // reject inherited read violations before memory planning is possible.
        assert!(semantic.bodies().any(|body| {
            body.proof
                .steps
                .iter()
                .any(|step| !step.native_access.is_empty())
        }));
        MemoryPlanner::new().plan(&mut p).unwrap();
        assert!(std::ptr::eq(p.ownership().unwrap(), semantic.as_ref()));
        assert!(semantic.is_complete());
        let prepared = p.memory().unwrap().prepared_ownership();
        assert!(std::ptr::eq(prepared.source.as_ref(), semantic.as_ref()));
        assert!(
            prepared
                .bodies()
                .any(|body| !body.proof.entry.metadata.is_empty())
        );
        assert!(prepared.bodies().any(|body| {
            body.proof
                .steps
                .iter()
                .any(|step| !step.native_access.is_empty())
        }));
        assert!(
            prepared
                .bodies()
                .any(|body| !body.proof.storage.exits.is_empty())
        );
        for body in prepared.bodies() {
            let original = semantic.body(&body.effects.key).unwrap();
            assert!(Arc::ptr_eq(
                &body.proof.resources,
                &original.proof.resources
            ));
            assert_eq!(body.proof.events.len(), original.proof.events.len());
            assert_eq!(body.proof.calls.len(), original.proof.calls.len());
            assert_eq!(
                body.proof.loop_closures.len(),
                original.proof.loop_closures.len()
            );
            assert!(original.proof.entry.metadata.is_empty());
            assert!(original.proof.metadata.is_empty());
            let contract = semantic.effects().contract(&body.effects.key).unwrap();
            assert!(Arc::ptr_eq(
                contract.guarded_model.as_ref().unwrap(),
                &original.proof
            ));
        }
    }
}
