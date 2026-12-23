//! Resolved finalization boundaries. Callback sources, modes, guards and order
//! are saved by ownership; executable lowering only adapts the checked ABI.
use super::*;
use crate::{
    body_typer::BodyKey,
    symbol::SymbolId,
    types::{Type, TypeTable},
};
use std::collections::{BTreeMap, BTreeSet, HashSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallbackKind {
    Cleanup(BodyKey),
    Finalize(TypeId),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallbackMode {
    Known(MetadataMode),
    Runtime(Place),
    Selected {
        base: Box<CallbackMode>,
        receipt: Place,
        candidate: Place,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallbackResource {
    /// Original saved invocation coordinate used for linked storage provenance.
    pub invocation: crate::ast::NodeId,
    pub kind: CallbackKind,
    pub source: Place,
    pub mode: CallbackMode,
    pub guards: Vec<(Place, SymbolId)>,
}
pub type CallbackPlan = Result<Vec<CallbackResource>, String>;

impl OwnershipPosition {
    /// Structural containment for cleanup. A shared physical address alone
    /// cannot identify which holder's subtree is ending.
    pub(crate) fn is_within(&self, parent: &Self) -> bool {
        self.address == parent.address
            && self.owner == parent.owner
            && self.scope == parent.scope
            && self.path.starts_with(&parent.path)
    }
}
#[cfg(test)]
pub(super) fn collect(
    resources: &super::proof_stream::ProofResources,
    point: StoragePointId,
    activated: Option<AddressId>,
    actions: &[&Action],
    entry: &EntryResources,
    ids: &OwnershipIdentities,
    effects: &EffectTable,
    types: &TypeTable,
) -> CallbackPlan {
    let source = |p: &OwnershipPosition| resources.source_at(p, point);
    let mode = |source: &Place| -> Result<CallbackMode, String> {
        let saved = resources
            .eligibility
            .get(source, point)
            .ok_or("missing finalization disposition")?;
        Ok(CallbackMode::Known(entry.metadata_mode(
            &MetadataValue {
                place: source.clone(),
                storage: saved.storage,
                temporary: saved.temporary,
            },
            ids,
            effects,
        )))
    };
    let guards = |action: &Action| -> Result<Vec<_>, String> {
        action
            .guards
            .iter()
            .map(|(p, tag)| {
                source(p)
                    .map(|p| (p, *tag))
                    .ok_or_else(|| "missing finalization guard source".into())
            })
            .collect()
    };
    let deferred: Vec<_> = actions
        .iter()
        .copied()
        .filter(|a| {
            a.kind == ActionKind::Destroy
                && matches!(types.get(a.ty), Some(Type::Future(_)))
                && source(&a.position).is_some()
        })
        .collect();
    let mut dropped = HashSet::new();
    let mut list = vec![];
    for action in actions {
        if let Some(root) = deferred
            .iter()
            .filter(|root| action.position.is_within(&root.position))
            .min_by_key(|r| r.position.path.len())
        {
            if activated == Some(root.region) {
                continue;
            }
            if dropped.insert(root.position.clone()) {
                let p = source(&root.position).ok_or("missing deferred finalization source")?;
                list.push(CallbackResource {
                    invocation: crate::ast::NodeId::new(0),
                    kind: CallbackKind::Finalize(root.ty),
                    mode: mode(&p)?,
                    source: p,
                    guards: guards(root)?,
                });
            }
            continue;
        }
        if matches!(
            action.kind,
            ActionKind::FinalizeRecursive | ActionKind::FinalizeElements
        ) {
            if let Some(p) = source(&action.position)
                && resources.eligibility.get(&p, point).is_some()
            {
                list.push(CallbackResource {
                    invocation: crate::ast::NodeId::new(0),
                    kind: CallbackKind::Finalize(action.ty),
                    mode: mode(&p)?,
                    source: p,
                    guards: guards(action)?,
                });
            }
            continue;
        }
        if action.kind != ActionKind::Clean {
            continue;
        }
        let Some(key) = effects.cleanup(action.ty) else {
            continue;
        };
        if !resources
            .storage
            .frames(point)
            .iter()
            .any(|(scope, _)| *scope == action.position.scope)
        {
            continue;
        }
        if let Some(p) = source(&action.position) {
            list.push(CallbackResource {
                invocation: key.declaration,
                kind: CallbackKind::Cleanup(key.clone()),
                mode: mode(&p)?,
                source: p,
                guards: guards(action)?,
            });
        }
    }
    Ok(list)
}

#[cfg(test)]
fn merge(
    rows: &[(
        StoragePointId,
        Option<AssignmentResource>,
        Vec<CallbackResource>,
    )],
    resources: &super::proof_stream::ProofResources,
    op: Option<&FlowInstruction>,
) -> CallbackPlan {
    let mut variants: Vec<_> = rows.iter().map(|(_, _, list)| list.clone()).collect();
    let mut nodes = vec![];
    for list in &variants {
        for value in list {
            if !nodes.contains(value) {
                nodes.push(value.clone());
            }
        }
    }
    let originals = nodes.clone();
    for (index, node) in originals.iter().enumerate() {
        let selected = if let Some(FlowInstruction::Assign {
            target,
            acquired: true,
            ..
        }) = op
        {
            let mut candidate = None;
            let mut valid = true;
            for ((_, assignment, _), list) in rows.iter().zip(&variants) {
                let selected = assignment
                    .as_ref()
                    .filter(|a| a.receipt == *target)
                    .and_then(|a| a.predecessor.clone());
                let Some(selected) = selected else {
                    valid = false;
                    break;
                };
                let contains = node.source.slot == selected.slot
                    && node.source.path.starts_with(&selected.path);
                if list.contains(node) != contains {
                    valid = false;
                    break;
                }
                if contains {
                    candidate = Some(selected);
                }
            }
            if valid {
                candidate.map(|candidate| (target.clone(), candidate))
            } else {
                None
            }
        } else {
            None
        };
        if let Some((receipt, candidate)) = selected {
            nodes[index].mode = CallbackMode::Selected {
                base: Box::new(node.mode.clone()),
                receipt,
                candidate,
            };
            continue;
        }
        let mut dynamic = false;
        for ((point, _, _), list) in rows.iter().zip(&variants) {
            if list.contains(node) {
                continue;
            }
            if list.iter().any(|other| {
                other.kind == node.kind
                    && other.source == node.source
                    && other.guards == node.guards
            }) {
                dynamic = true;
                continue;
            }
            if node.guards.iter().any(|(place, tag)| {
                resources
                    .eligibility
                    .get(place, *point)
                    .and_then(|e| e.alternatives.as_ref())
                    .is_some_and(|tags| !tags.contains(tag))
            }) {
                continue;
            }
            let eligibility = resources
                .eligibility
                .get(&node.source, *point)
                .ok_or("path-dependent cleanup source")?;
            if eligibility.excluded || eligibility.ancestor_temporary {
                dynamic = true;
                continue;
            }
            if !node.guards.is_empty() {
                continue;
            }
            return Err(
                "cleanup presence has no saved runtime disposition or variant witness".into(),
            );
        }
        if dynamic {
            nodes[index].mode = CallbackMode::Runtime(node.source.clone());
        }
    }
    for list in &mut variants {
        for value in list.iter_mut() {
            *value = nodes[originals.iter().position(|v| v == value).unwrap()].clone();
        }
        list.dedup();
    }
    let mut unique = vec![];
    for node in nodes {
        if !unique.contains(&node) {
            unique.push(node);
        }
    }
    let mut edges = BTreeSet::new();
    for list in variants {
        for pair in list.windows(2) {
            edges.insert((
                unique.iter().position(|v| v == &pair[0]).unwrap(),
                unique.iter().position(|v| v == &pair[1]).unwrap(),
            ));
        }
    }
    let mut done = BTreeSet::new();
    let mut result = vec![];
    while done.len() < unique.len() {
        let next = (0..unique.len())
            .find(|i| !done.contains(i) && edges.iter().all(|(a, b)| b != i || done.contains(a)))
            .ok_or("inconsistent cleanup order")?;
        done.insert(next);
        result.push(unique[next].clone());
    }
    Ok(result)
}

#[cfg(test)]
impl FlowResult {
    pub(super) fn resolve_callbacks(
        &mut self,
        code: &CallableEffects,
        ids: &OwnershipIdentities,
        effects: &EffectTable,
        types: &TypeTable,
    ) {
        let op = |point: (BlockId, Option<usize>)| {
            point
                .1
                .and_then(|i| code.graph.blocks.get(point.0.0)?.instructions.get(i))
                .map(|l| &l.instruction)
        };
        let mut groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
        {
            let resources = self.stream.0.borrow();
            for row in &self.steps {
                if row.calls.is_empty() && row.context.as_ref().is_none_or(|key| key == &code.key) {
                    let point = row
                        .resources
                        .storage
                        .expect("streamed callback point")
                        .before;
                    groups
                        .entry((row.block, row.instruction))
                        .or_default()
                        .push((
                            point,
                            row.resources.assignment.clone(),
                            row.resources
                                .callbacks
                                .clone()
                                .unwrap_or_else(|| Err("missing callback observation".into())),
                        ));
                }
            }
            self.callbacks = groups
                .into_iter()
                .map(|(point, rows)| {
                    let rows = rows
                        .into_iter()
                        .map(|(p, a, list)| Ok((p, a, list?)))
                        .collect::<Result<Vec<_>, String>>();
                    (
                        point,
                        rows.and_then(|rows| merge(&rows, &resources, op(point))),
                    )
                })
                .collect();
        }
        // A suspension is a saved scope-entry/resumption context, not an
        // instruction checkpoint. Emit its finalizer resources once here.
        let mut suspensions: BTreeMap<_, Vec<_>> = BTreeMap::new();
        let mut resources = self.stream.0.borrow_mut();
        for suspension in &self.suspensions {
            let point = resources.observe(&suspension.state, ids, types);
            for (_, actions) in &suspension.destruction {
                let actions: Vec<_> = actions.iter().collect();
                let callbacks = collect(
                    &resources,
                    point,
                    None,
                    &actions,
                    &self.entry,
                    ids,
                    effects,
                    types,
                );
                suspensions
                    .entry(suspension.node)
                    .or_default()
                    .push((point, None, callbacks));
            }
        }
        self.cancellation_callbacks = suspensions
            .into_iter()
            .map(|(node, rows)| {
                let rows = rows
                    .into_iter()
                    .map(|(p, a, list)| Ok((p, a, list?)))
                    .collect::<Result<Vec<_>, String>>();
                (node, rows.and_then(|rows| merge(&rows, &resources, None)))
            })
            .collect();
    }
}
