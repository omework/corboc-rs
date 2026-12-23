//! Responsible-stage publication of executable ownership metadata and cleanup
//! recipes. Relations stay conditional; no complete state is reconstructed.
use crate::ownership::*;
use std::collections::{BTreeMap, BTreeSet};
type MetadataFacts = BTreeMap<Place, Vec<SavedResourceValue<MetadataMode>>>;
fn declared_output(proof: &GuardedBodyProof, address: AddressId) -> bool {
    proof
        .resources
        .birth_coordinate(address)
        .is_some_and(|(source, _)| {
            source.instruction.is_none()
                && proof.calls.iter().any(|call| {
                    let mut prefix = call.source.calls.clone();
                    prefix.push(call.source.node);
                    call.declared_signature
                        && source.body == call.key
                        && source.node == call.source.node
                        && source.calls == prefix
                })
        })
}
fn gap(error: impl std::fmt::Debug) -> String {
    format!("invalid saved ownership recipe: {error:?}")
}
fn join(
    resources: &EvolvingResourceProof,
    left: &ResourceCondition,
    right: &ResourceCondition,
) -> Result<Option<ResourceCondition>, String> {
    let mut result = Some(left.clone());
    for &term in right.terms() {
        result = match result {
            Some(c) => c.and(&resources.guards, term).map_err(gap)?,
            None => return Ok(None),
        };
    }
    Ok(result)
}
fn record_metadata_position(
    proof: &GuardedBodyProof,
    values: &mut MetadataFacts,
    place: Place,
    position: OwnershipPosition,
    address: AddressId,
    condition: ResourceCondition,
    point: StoragePointId,
    when: GuardId,
    ids: &OwnershipIdentities,
    effects: &EffectTable,
    include_masked: bool,
) -> Result<(), String> {
    let r = &proof.resources;
    for (ready, ()) in r
        .initialized
        .at(&r.guards, &position, point, when)
        .map_err(gap)?
    {
        let Some(condition) = condition.and(&r.guards, ready).map_err(gap)? else {
            continue;
        };
        let active = if include_masked {
            vec![(r.guards.truth(), &())]
        } else {
            r.active
                .at(&r.guards, &position, point, when)
                .map_err(gap)?
        };
        for (active, ()) in active {
            let Some(condition) = condition.and(&r.guards, active).map_err(gap)? else {
                continue;
            };
            for (under, predecessor) in r
                .predecessor
                .at(&r.guards, &position, point, when)
                .map_err(gap)?
            {
                if let Some(condition) = condition.and(&r.guards, under).map_err(gap)? {
                    let mut mode = proof.entry.metadata_mode(
                        &MetadataValue {
                            place: place.clone(),
                            storage: address,
                            temporary: !matches!(predecessor, SavedPredecessor::Definitive),
                        },
                        ids,
                        effects,
                    );
                    if let Some(input) = proof
                        .entry
                        .origins
                        .get(&address)
                        .filter(|input| proof.entry.input_modes.contains_key(*input))
                    {
                        // A preserved formal tail carries its original mode;
                        // an additional acquisition above it is still temporary.
                        mode = if matches!(predecessor, SavedPredecessor::Owner(_)) {
                            MetadataMode::Definitive(false)
                        } else {
                            MetadataMode::Input(input.clone())
                        };
                    }
                    if declared_output(proof, address)
                        && matches!(predecessor, SavedPredecessor::Definitive)
                    {
                        mode = MetadataMode::Produced(address);
                    }
                    let fact = SavedResourceValue {
                        condition,
                        value: mode,
                    };
                    let column = values.entry(place.clone()).or_default();
                    if !column.contains(&fact) {
                        column.push(fact);
                    }
                }
            }
        }
    }
    Ok(())
}
fn metadata_facts(
    proof: &GuardedBodyProof,
    point: StoragePointId,
    ids: &OwnershipIdentities,
    effects: &EffectTable,
    include_masked: bool,
) -> Result<MetadataFacts, String> {
    let r = &proof.resources;
    let namespace = r.points[point.ordinal()].namespace;
    let when = r.points[point.ordinal()].source.when;
    let mut values = MetadataFacts::new();
    for slot in r.slots.position_slots(namespace, point) {
        for value in r
            .descendants_at(namespace, &Place::whole(slot), point, when)
            .map_err(gap)?
        {
            let (path, position, address) = value.value;
            let place = Place {
                slot,
                path: path.into_iter().map(Projection::Static).collect(),
            };
            record_metadata_position(
                proof,
                &mut values,
                place,
                position,
                address,
                value.condition,
                point,
                when,
                ids,
                effects,
                include_masked,
            )?;
        }
    }
    Ok(values)
}
fn metadata_after(
    proof: &GuardedBodyProof,
    step: &GuardedProofStep,
    ids: &OwnershipIdentities,
    effects: &EffectTable,
) -> Result<MetadataFacts, String> {
    let mut after = MetadataFacts::new();
    let mut returns_constant = false;
    for &(_, end) in &step.endings {
        for (place, values) in metadata_facts(proof, end, ids, effects, false)? {
            after.entry(place).or_default().extend(values);
        }
    }
    // Returning settles the callable namespace itself. Its final
    // output is no longer a named callee slot, but the backend's
    // original return operand still designates that same storage.
    // Project the saved returned positions onto that operand.
    if let Some(ProofOperation::Exit {
        value: Some(slot), ..
    }) = &step.operation
    {
        for &(_, point) in &step.endings {
            for event in proof.events.iter().filter(|event| event.point == point) {
                let GuardedWitness::Return {
                    when,
                    positions,
                    output,
                } = &event.witness
                else {
                    continue;
                };
                // A constant has no entry in the storage columns. An owned
                // alternative alone cannot justify overwriting the actual
                // returned descriptor's runtime disposition on both paths.
                returns_constant |= output
                    .iter()
                    .any(|(_, v)| matches!(v, Operand::Constant(_)));
                for (under, root) in positions {
                    for position in proof.resources.descendants.get(root).into_iter().flatten() {
                        for (stored, address) in proof
                            .resources
                            .storage
                            .at(&proof.resources.guards, position, point, *when)
                            .map_err(gap)?
                        {
                            let condition = proof
                                .resources
                                .point_condition(point, *under)
                                .map_err(gap)?;
                            let Some(condition) = condition
                                .and(&proof.resources.guards, stored)
                                .map_err(gap)?
                            else {
                                continue;
                            };
                            let place = Place {
                                slot: *slot,
                                path: position.path[root.path.len()..]
                                    .iter()
                                    .copied()
                                    .map(Projection::Static)
                                    .collect(),
                            };
                            record_metadata_position(
                                proof,
                                &mut after,
                                place,
                                position.clone(),
                                *address,
                                condition,
                                point,
                                *when,
                                ids,
                                effects,
                                false,
                            )?;
                        }
                    }
                }
            }
        }
    }
    // A closed activation has no incoming owner to restitute to. At its
    // successful exit the saved root predecessor proves the result definitive,
    // including the path on which a local acquisition has just been settled.
    // This says nothing about synthetic components or parameterized returns.
    if proof.entry.origins.is_empty()
        && !returns_constant
        && let Some(ProofOperation::Exit {
            value: Some(slot), ..
        }) = &step.operation
        && let Some(roots) = after.get_mut(&Place::whole(*slot))
    {
        for root in roots {
            if let MetadataMode::Produced(address) = root.value
                && proof
                    .resources
                    .birth_coordinate(address)
                    .is_some_and(|(_, path)| path.is_empty())
            {
                root.value = MetadataMode::Definitive(true);
            }
        }
    }
    Ok(after)
}

// Retentions can settle a produced root at exit. Keep the unmodified
// address-tagged modes for finding a matching runtime witness, so two
// unrelated produced values cannot become interchangeable.
fn apply_proved_retentions(
    proof: &GuardedBodyProof,
    step: &GuardedProofStep,
    facts: &mut MetadataFacts,
) -> Result<(), String> {
    let retentions = proof.regional_actions(step);
    for values in facts.values_mut() {
        for value in values {
            let MetadataMode::Produced(address) = value.value else {
                continue;
            };
            if !proof
                .resources
                .birth_coordinate(address)
                .is_some_and(|(_, path)| path.is_empty())
            {
                continue;
            }
            let proved = retentions
                .iter()
                .filter(|(_, action)| action.kind == ActionKind::Retain && action.region == address)
                .map(|(_, action)| action.when.terms().to_vec())
                .collect::<Vec<_>>();
            if proof
                .resources
                .guards
                .all_imply_any_terms(value.condition.terms(), &proved)
                .map_err(gap)?
            {
                // Transport does not cancel an intervening, proved retain.
                // The shared transition discharged this root's predecessor;
                // its runtime binding must now record definitive possession.
                // Synthetic component slots are not concrete root evidence.
                value.value = MetadataMode::Definitive(true);
            }
        }
    }
    Ok(())
}
fn same_modes(
    proof: &GuardedBodyProof,
    left: &[SavedResourceValue<MetadataMode>],
    right: &[SavedResourceValue<MetadataMode>],
) -> Result<bool, String> {
    let r = &proof.resources;
    fn equal_under(
        proof: &GuardedBodyProof,
        a: &MetadataMode,
        b: &MetadataMode,
        under: &ResourceCondition,
    ) -> Result<bool, String> {
        if a == b {
            return Ok(true);
        }
        let guards = &proof.resources.guards;
        let modes = &proof.entry.input_modes;
        let variable = |mode: &MetadataMode| match mode {
            MetadataMode::Input(input) => modes.get(input).copied(),
            _ => None,
        };
        let constant = |mode: &MetadataMode| match mode {
            MetadataMode::Definitive(value) => Some(*value),
            _ => None,
        };
        if let Some((variable, constant)) = variable(a)
            .zip(constant(b))
            .or_else(|| variable(b).zip(constant(a)))
        {
            return if constant {
                guards
                    .all_imply_any(under.terms(), &[variable])
                    .map_err(gap)
            } else {
                let mut terms = under.terms().to_vec();
                terms.push(variable);
                guards
                    .all_compatible(&terms)
                    .map(|possible| !possible)
                    .map_err(gap)
            };
        }
        if let Some((a, b)) = variable(a).zip(variable(b)) {
            let mut premise = under.terms().to_vec();
            premise.push(a);
            let first = guards.all_imply_any(&premise, &[b]).map_err(gap)?;
            premise.pop();
            premise.push(b);
            return Ok(first && guards.all_imply_any(&premise, &[a]).map_err(gap)?);
        }
        Ok(false)
    }
    // Compare the relational fields, not independent sets of possible modes.
    if left.is_empty() || right.is_empty() {
        return Ok(false);
    }
    for a in left {
        for b in right {
            if let Some(under) = join(r, &a.condition, &b.condition)? {
                if !equal_under(proof, &a.value, &b.value, &under)? {
                    return Ok(false);
                }
            }
        }
    }
    // A witness must exist wherever the target is present. Coverage by guarded
    // conjunctions is checked directly by the immutable decision graph.
    let conclusions: Vec<_> = right.iter().map(|v| v.condition.terms().to_vec()).collect();
    for a in left {
        if !r
            .guards
            .all_imply_any_terms(a.condition.terms(), &conclusions)
            .map_err(gap)?
        {
            return Ok(false);
        }
    }
    Ok(true)
}
// A static metadata recipe must be valid at every proved visit of its
// original instruction, including visits on which no update was required.
// These are candidate recipes, not ownership states or temporal choice bits.
struct MetadataCandidates {
    known: Option<MetadataMode>,
    witnesses: Option<BTreeSet<Place>>,
    transported: bool,
    needed: bool,
}
impl MetadataCandidates {
    fn intersect(&mut self, other: Self) {
        if self.known != other.known {
            self.known = None;
        }
        self.transported &= other.transported;
        self.needed |= other.needed;
    }
}
impl GuardedBodyProof {
    /// Intersect recipes across the visits of this one flow coordinate.
    pub(crate) fn bind_metadata(
        &mut self,
        visits: &[usize],
        ids: &OwnershipIdentities,
        types: &crate::types::TypeTable,
        effects: &EffectTable,
    ) {
        let mut metadata: BTreeMap<_, BTreeMap<Place, MetadataCandidates>> = BTreeMap::new();
        let mut callbacks: BTreeMap<_, Vec<_>> = BTreeMap::new();
        let mut errors: BTreeMap<_, String> = BTreeMap::new();
        for &index in visits {
            let step = &self.steps[index];
            if !step.calls.is_empty()
                || step.source.body != self.key
                || step.mode != EvolvingFlowMode::Running
            {
                continue;
            }
            let point = (step.block, step.instruction);
            let result = (|| -> Result<(), String> {
                let op = match &step.operation {
                    Some(ProofOperation::Instruction(loc)) => Some(&loc.instruction),
                    Some(ProofOperation::Call { instruction, .. }) => Some(instruction),
                    _ => None,
                };
                // Some instructions have no binding effect. A scalar
                // computation always produces its own definitive value.
                // Neither operation can change another slot's disposition.
                // Callbacks are planned separately even at these points.
                let direct = match op {
                    Some(
                        FlowInstruction::Access { .. }
                        | FlowInstruction::CheckTemporarySource(_)
                        | FlowInstruction::CaptureRegion { .. }
                        | FlowInstruction::EnterScope(_)
                        | FlowInstruction::Bind {
                            value: ValueInit::Constant(_),
                            ..
                        },
                    ) => Some(None),
                    Some(
                        FlowInstruction::Compute { output, .. }
                        | FlowInstruction::SequenceQuery { output, .. }
                        | FlowInstruction::AddressOf { output, .. }
                        | FlowInstruction::Bind {
                            slot: output,
                            value: ValueInit::Boolean(..) | ValueInit::Copy(_),
                            ..
                        },
                    ) => Some(Some(*output)),
                    _ => None,
                };
                if let Some(slot) = direct {
                    if let Some(slot) = slot {
                        metadata.entry(point).or_default().insert(
                            Place::whole(slot),
                            MetadataCandidates {
                                needed: true,
                                known: Some(MetadataMode::Definitive(true)),
                                transported: false,
                                witnesses: None,
                            },
                        );
                    }
                    let list = self.callback_plan(step, step.before, types, effects)?;
                    let combined = callbacks.entry(point).or_default();
                    for callback in list {
                        if !combined.contains(&callback) {
                            combined.push(callback);
                        }
                    }
                    return Ok(());
                }
                let before = metadata_facts(self, step.before, ids, effects, true)?;
                let mut after = metadata_after(self, step, ids, effects)?;
                apply_proved_retentions(self, step, &mut after)?;
                for (target, values) in &after {
                    // A descendant write cannot replace an ancestor binding.
                    // Still compare both guarded modes before omitting an update.
                    let overwritten = op.is_some_and(|op| match op {
                        FlowInstruction::Assign {
                            target: written, ..
                        }
                        | FlowInstruction::Replace {
                            target: written, ..
                        }
                        | FlowInstruction::Write {
                            target: written, ..
                        } => written.slot == target.slot && written.path.len() <= target.path.len(),
                        _ => op.overwrites_slot(target.slot),
                    });
                    // A content write to a descendant does not create a new
                    // carrier. Produced modes include storage identity, so an
                    // equal before/after mode proves the same transported
                    // evidence survives even when this slot contains a write.
                    let same_produced = values
                        .iter()
                        .all(|value| matches!(value.value, MetadataMode::Produced(_)));
                    let unchanged = same_produced
                        || (!overwritten
                            && before.get(target).is_some_and(|old| {
                                same_modes(self, values, old).unwrap_or(false)
                                    && same_modes(self, old, values).unwrap_or(false)
                            }));
                    let known = values
                        .first()
                        .filter(|first| {
                            !matches!(first.value, MetadataMode::Produced(_))
                                && values.iter().all(|v| v.value == first.value)
                        })
                        .map(|first| first.value.clone());
                    let candidates = MetadataCandidates {
                        known,
                        witnesses: None,
                        transported: op.is_some_and(|op| op.transports_slot(target.slot)),
                        needed: !unchanged,
                    };
                    match metadata.entry(point).or_default().entry(target.clone()) {
                        std::collections::btree_map::Entry::Vacant(entry) => {
                            entry.insert(candidates);
                        }
                        std::collections::btree_map::Entry::Occupied(mut entry) => {
                            entry.get_mut().intersect(candidates)
                        }
                    }
                }
                let list = self.callback_plan(step, step.before, types, effects)?;
                let combined = callbacks.entry(point).or_default();
                for callback in list {
                    if !combined.contains(&callback) {
                        combined.push(callback);
                    }
                }
                Ok(())
            })();
            if let Err(error) = result {
                errors.insert(point, error);
            }
        }
        // Known modes require no runtime source search. Resolve witnesses only
        // for genuinely path-dependent recipes, intersecting every original
        // visit. Retain coordinates, never per-instruction ownership maps.
        for &index in visits {
            let step = &self.steps[index];
            if !step.calls.is_empty()
                || step.source.body != self.key
                || step.mode != EvolvingFlowMode::Running
            {
                continue;
            }
            let point = (step.block, step.instruction);
            let Some(targets) = metadata.get_mut(&point) else {
                continue;
            };
            if !targets.values().any(|c| c.needed && c.known.is_none()) {
                continue;
            }
            let result = (|| -> Result<(), String> {
                let op = match &step.operation {
                    Some(ProofOperation::Instruction(loc)) => Some(&loc.instruction),
                    Some(ProofOperation::Call { instruction, .. }) => Some(instruction),
                    _ => None,
                };
                let before = metadata_facts(self, step.before, ids, effects, true)?;
                let after = metadata_after(self, step, ids, effects)?;
                for (target, values) in &after {
                    let Some(candidate) = targets
                        .get_mut(target)
                        .filter(|c| c.needed && c.known.is_none())
                    else {
                        continue;
                    };
                    let mut witnesses = BTreeSet::new();
                    for (source, old) in &before {
                        if !op.is_some_and(|op| op.overwrites_slot(source.slot))
                            && same_modes(self, values, old)?
                        {
                            witnesses.insert(source.clone());
                        }
                    }
                    if let Some(previous) = &mut candidate.witnesses {
                        previous.retain(|source| witnesses.contains(source));
                    } else {
                        candidate.witnesses = Some(witnesses);
                    }
                }
                Ok(())
            })();
            if let Err(error) = result {
                errors.insert(point, error);
            }
        }
        self.metadata
            .extend(metadata.into_iter().map(|(point, targets)| {
                (
                    point,
                    targets
                        .into_iter()
                        .filter_map(|(target, candidate)| {
                            candidate.needed.then(|| MetadataResource {
                                target,
                                selection: candidate
                                    .known
                                    .map(MetadataSelection::Known)
                                    .unwrap_or_else(|| MetadataSelection::Witness {
                                        candidates: candidate
                                            .witnesses
                                            .unwrap_or_default()
                                            .into_iter()
                                            .collect(),
                                        transported: candidate.transported,
                                    }),
                            })
                        })
                        .collect(),
                )
            }));
        let mut plans: BTreeMap<_, _> = callbacks
            .into_iter()
            .map(|(p, list)| (p, errors.remove(&p).map_or(Ok(list), Err)))
            .collect();
        plans.extend(errors.into_iter().map(|(p, e)| (p, Err(e))));
        self.callbacks.extend(plans);
    }

    pub(crate) fn bind_cancellation(
        &mut self,
        types: &crate::types::TypeTable,
        effects: &EffectTable,
    ) {
        for suspension in &self.suspensions {
            if suspension.source.body != self.key || !suspension.source.calls.is_empty() {
                continue;
            }
            let plan = (|| {
                let mut list = vec![];
                for step in &self.steps {
                    if step.source.body != self.key
                        || !step.calls.is_empty()
                        || step.mode != EvolvingFlowMode::Cancellation(suspension.source.node)
                    {
                        continue;
                    }
                    for callback in self.callback_plan(step, suspension.point, types, effects)? {
                        if !list.contains(&callback) {
                            list.push(callback);
                        }
                    }
                }
                Ok(list)
            })();
            self.cancellation_callbacks
                .insert(suspension.source.node, plan);
        }
    }
    fn callback_plan(
        &self,
        step: &GuardedProofStep,
        boundary: StoragePointId,
        types: &crate::types::TypeTable,
        effects: &EffectTable,
    ) -> CallbackPlan {
        let r = &self.resources;
        let namespace = r.points[boundary.ordinal()].namespace;
        let actions = self.regional_actions(step);
        let extracted: Vec<_> = self
            .actions(step)
            .filter(|action| action.kind == ActionKind::Move)
            .flat_map(|action| &action.related)
            .filter(|(_, from)| !from.path.is_empty())
            .collect();
        let mut deferred = vec![];
        'roots: for (_, action) in &actions {
            if action.kind != ActionKind::Destroy
                || !(matches!(
                    types.get(action.ty),
                    Some(crate::types::Type::Future(_) | crate::types::Type::Sequence(_))
                ) || declared_output(self, action.region))
            {
                continue;
            }
            // A whole-value callback traverses the pre-instruction contents.
            // After extraction that would also destroy the transferred child.
            // Keep the individual clean and remaining-child actions instead.
            let root = action.position;
            for &(under, from) in &extracted {
                if from.path.len() > root.path.len()
                    && from.is_within(root)
                    && action.when.and(&r.guards, *under).map_err(gap)?.is_some()
                {
                    continue 'roots;
                }
            }
            // Intact typed finalizers visit their live descendants once,
            // including sequence cells with separate logical holder actions.
            deferred.push(action);
        }
        let mut dropped = BTreeSet::new();
        let mut result = vec![];
        for (_, action) in &actions {
            let future = deferred
                .iter()
                .copied()
                .filter(|root| {
                    let contained = action.position.is_within(root.position)
                        || r.member_positions_at(root.position, boundary, step.when)
                            .is_ok_and(|members| {
                                let matching = members
                                    .iter()
                                    .filter(|member| action.position.is_within(&member.value))
                                    .map(|member| member.condition.terms().to_vec())
                                    .collect::<Vec<_>>();
                                r.guards
                                    .all_imply_any_terms(action.when.terms(), &matching)
                                    .unwrap_or(false)
                            });
                    // A held member also has an empty logical path, but no
                    // standalone executable slot. Finalize it through its
                    // containing value's typed runtime metadata. Path length
                    // alone cannot choose between these two kinds of root.
                    contained
                        && r.guards
                            .all_imply_any_terms(action.when.terms(), &[root.when.terms().to_vec()])
                            .unwrap_or(false)
                        && r.sources_at(root.position, boundary, step.when)
                            .is_ok_and(|sources| {
                                sources.iter().any(|source| {
                                    source.value.0 == namespace
                                        && r.guards
                                            .all_imply_any_terms(
                                                action.when.terms(),
                                                &[source.condition.terms().to_vec()],
                                            )
                                            .unwrap_or(false)
                                })
                            })
                })
                .min_by_key(|root| root.position.path.len());
            let action = future.unwrap_or(action);
            let (position, kind) = if let Some(root) = future {
                if matches!(
                    &step.operation,
                    Some(ProofOperation::Instruction(LocatedInstruction {
                        instruction: FlowInstruction::OpenCapture { .. },
                        ..
                    }))
                ) || !dropped.insert(root.position.clone())
                {
                    continue;
                }
                (root.position, CallbackKind::Finalize(root.ty))
            } else if matches!(
                action.kind,
                ActionKind::FinalizeElements | ActionKind::FinalizeRecursive
            ) {
                (action.position, CallbackKind::Finalize(action.ty))
            } else if action.kind == ActionKind::Clean {
                let Some(key) = effects.cleanup(action.ty) else {
                    continue;
                };
                (action.position, CallbackKind::Cleanup(key.clone()))
            } else {
                continue;
            };
            let sources = r.sources_at(position, boundary, step.when).map_err(gap)?;
            let mut candidates = vec![];
            for source in sources {
                if source.value.0 == namespace
                    && join(r, &source.condition, &action.when)?.is_some()
                {
                    candidates.push(source);
                }
            }
            if candidates.is_empty() {
                return Err(format!(
                    "finalization {kind:?} for {position:?} at {:?}/{:?} has no saved executable source",
                    step.block, step.instruction
                ));
            }
            // Every candidate is a saved alias of this same checked position.
            // Prefer a binding that exists for this entire operation relation.
            let source = candidates
                .iter()
                .find(|candidate| {
                    r.guards
                        .all_imply_any_terms(
                            action.when.terms(),
                            &[candidate.condition.terms().to_vec()],
                        )
                        .unwrap_or(false)
                })
                .ok_or("conditional finalization source lacks a covering executable binding")?;
            let source = source.value.1.clone();
            let mut guards = vec![];
            for (index, projection) in source.path.iter().enumerate() {
                if let Projection::Static(Component::Alternative(tag, _)) = projection {
                    guards.push((
                        Place {
                            slot: source.slot,
                            path: source.path[..index].to_vec(),
                        },
                        *tag,
                    ));
                }
            }
            let mut mode = CallbackMode::Runtime(source.clone());
            if let Some(assignment) = &step.assignment {
                if let Ok(predecessors) = &assignment.predecessors {
                    if let Some(predecessor) = predecessors.iter().find(|p| {
                        p.value.0 == namespace
                            && source.slot == p.value.1.slot
                            && source.path.starts_with(&p.value.1.path)
                    }) {
                        mode = CallbackMode::Selected {
                            base: Box::new(mode),
                            receipt: assignment.receipt.clone(),
                            candidate: predecessor.value.1.clone(),
                        };
                    }
                }
            }
            // The finalizer also carries ordered tag guards inherited from
            // enclosing enum positions; the selected source's path alone is
            // not a complete replacement for that saved primitive evidence.
            let mut covered = vec![];
            for (under, recorded) in action.guards {
                let Some(condition) = action.when.and(&r.guards, *under).map_err(gap)? else {
                    continue;
                };
                covered.push(*under);
                let mut ordered = vec![];
                for (position, tag) in recorded {
                    let aliases = r.sources_at(position, boundary, step.when).map_err(gap)?;
                    let alias = aliases
                        .iter()
                        .find(|alias| {
                            alias.value.0 == namespace
                                && r.guards
                                    .all_imply_any_terms(
                                        condition.terms(),
                                        &[alias.condition.terms().to_vec()],
                                    )
                                    .unwrap_or(false)
                        })
                        .ok_or("finalization guard lacks a covering saved source")?;
                    let guard = (alias.value.1.clone(), *tag);
                    if !ordered.contains(&guard) {
                        ordered.push(guard);
                    }
                }
                for guard in &guards {
                    if !ordered.contains(guard) {
                        ordered.push(guard.clone());
                    }
                }
                let callback = CallbackResource {
                    invocation: step.node,
                    kind: kind.clone(),
                    source: source.clone(),
                    mode: mode.clone(),
                    guards: ordered,
                };
                if !result.contains(&callback) {
                    result.push(callback);
                }
            }
            if !action.when.covered_by(&r.guards, &covered).map_err(gap)? {
                return Err("finalization action lacks complete saved guard evidence".into());
            }
        }
        Ok(result)
    }
}
