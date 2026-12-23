//! Match saved result regions by input identity or original construction
//! coordinate. No new payload, return, address alias or constructor is invented.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutputOrigin {
    Input(InputRegion),
    /// An output supplied by another declared invocation in this local proof.
    /// This is a dependency on that invocation's saved return witnesses, never
    /// a construction attributed to its synthetic signature coordinate.
    CallResult {
        invocation: usize,
        path: Vec<Component>,
    },
    Constructed {
        source: EvolvingFlowPoint,
        path: Vec<Component>,
    },
}

#[derive(Clone, Debug)]
pub struct OutputRegionBinding {
    pub callee_event: ProofEventRef,
    pub path: Vec<Component>,
    /// True for a carried resource with no asserted physical component path.
    /// Its exact location belongs to the referenced successful body witnesses.
    pub resource_membership: bool,
    pub formal: SavedResourceValue<BoundValue>,
    pub origin: OutputOrigin,
    /// Each row keeps its actual return event and caller guard conjunction.
    pub actuals: Vec<(ProofEventRef, SavedResourceValue<BoundValue>)>,
    /// Signature-created component slots corresponding to this concrete path.
    /// This is a dependency, not an assertion that their synthetic storage is
    /// the input's storage. Resource actuals above retain that separate link.
    pub logical_components: Vec<(ProofEventRef, SavedResourceValue<BoundValue>)>,
    /// Runtime contents need not have an individually materialized owner in
    /// the caller's abstract incoming prefix. This recipe names their existing
    /// containing binding and the exact callee-selected component path. It
    /// creates no caller storage identity and retains the original item witness.
    pub projections: Vec<OutputProjectionBinding>,
}

#[derive(Clone, Debug)]
pub struct OutputProjectionBinding {
    pub caller_event: ProofEventRef,
    pub formal_parent: AddressId,
    pub actual_parent: SavedResourceValue<BoundValue>,
    pub path: Vec<Component>,
}

fn regions(
    proof: &GuardedBodyProof,
    event: &ProofEventRef,
) -> Result<Vec<(Vec<Component>, bool, SavedResourceValue<BoundValue>)>, ValidationError> {
    let returned = proof
        .events
        .get(event.event)
        .filter(|returned| returned.point == event.point)
        .ok_or_else(|| gap("missing result region event"))?;
    let GuardedWitness::Return {
        when,
        positions,
        output,
    } = &returned.witness
    else {
        return Err(gap("result region event is not a return"));
    };
    let resources = &proof.resources;
    let context = resources
        .point_condition(event.point, *when)
        .map_err(|_| gap("invalid result region context"))?;
    let mut result = vec![];
    for (under, operand) in output {
        if let Operand::Constant(value) = operand {
            if let Some(condition) = context
                .and(&resources.guards, *under)
                .map_err(|_| gap("invalid constant result condition"))?
            {
                result.push((
                    vec![],
                    false,
                    SavedResourceValue {
                        condition,
                        value: BoundValue::Constant(*value),
                    },
                ));
            }
        }
    }
    for (under, root) in positions {
        let Some(context) = context
            .and(&resources.guards, *under)
            .map_err(|_| gap("invalid result position condition"))?
        else {
            continue;
        };
        let positions = std::iter::once(root).chain(
            resources
                .descendants
                .get(root)
                .into_iter()
                .flatten()
                .filter(|position| *position != root),
        );
        for position in positions {
            for (stored, &storage) in resources
                .storage
                .at(&resources.guards, position, event.point, *when)
                .map_err(|_| gap("invalid result region storage"))?
            {
                if let Some(condition) = context
                    .and(&resources.guards, stored)
                    .map_err(|_| gap("invalid result storage condition"))?
                {
                    result.push((
                        position.path[root.path.len()..].to_vec(),
                        false,
                        SavedResourceValue {
                            condition,
                            value: BoundValue::Owned {
                                position: position.clone(),
                                storage,
                            },
                        },
                    ));
                }
            }
        }
        for member in resources
            .member_positions_at(root, event.point, *when)
            .map_err(|_| gap("invalid saved result membership"))?
        {
            for (stored, &storage) in resources
                .storage
                .at(&resources.guards, &member.value, event.point, *when)
                .map_err(|_| gap("invalid held result storage"))?
            {
                let mut condition = context
                    .and(&resources.guards, stored)
                    .map_err(|_| gap("invalid held result guard"))?;
                for &term in member.condition.terms() {
                    condition = condition
                        .map(|c| c.and(&resources.guards, term))
                        .transpose()
                        .map_err(|_| gap("invalid held result membership guard"))?
                        .flatten();
                }
                if let Some(condition) = condition {
                    result.push((
                        vec![],
                        true,
                        SavedResourceValue {
                            condition,
                            value: BoundValue::Owned {
                                position: member.value.clone(),
                                storage,
                            },
                        },
                    ));
                }
            }
        }
    }
    Ok(result)
}

pub(super) fn resolve(
    call: &CallProofBinding,
    caller: &GuardedBodyProof,
    callee: &GuardedBodyProof,
    inputs: &[InputRegionBinding],
    identities: &OwnershipIdentities,
) -> Result<Vec<OutputRegionBinding>, ValidationError> {
    // A recursive call can have a returning declaration but no returning
    // continuation for these actual inputs. Its prefix and local exit
    // witnesses are still recorded on the binding. No output is installed.
    if let Some((reach, _)) = caller.calls[call.invocation].end
        && caller
            .resources
            .guards
            .is_false(reach)
            .map_err(|_| gap("invalid call reach"))?
    {
        if !call.results.is_empty() {
            return Err(gap("nonreturning invocation has output witnesses"));
        }
        return Ok(vec![]);
    }
    let actuals = call
        .results
        .iter()
        .map(|event| Ok((event.clone(), regions(caller, event)?)))
        .collect::<Result<Vec<_>, ValidationError>>()?;
    let mut result = vec![];
    let mut prefix = call.source.calls.clone();
    prefix.push(call.source.node);
    for &event in &callee.root_returns {
        let event = ProofEventRef {
            event,
            point: callee.events[event].point,
        };
        let formal_regions = regions(callee, &event)?;
        for (path, resource_membership, formal) in formal_regions.clone() {
            let BoundValue::Owned { storage, .. } = &formal.value else {
                // Constant output ownership is represented by its original
                // constant operand, not a stored-region/construction identity.
                continue;
            };
            let ty = identities
                .address(*storage)
                .ok_or_else(|| gap("missing result type"))?
                .ty;
            let origin = if let Some(input) = callee.entry.input_origin(identities, *storage) {
                OutputOrigin::Input(input)
            } else {
                let (source, path) = callee
                    .resources
                    .birth_coordinate(*storage)
                    .ok_or_else(|| gap("result has no saved construction origin"))?;
                if let Some((invocation, _)) =
                    callee.calls.iter().enumerate().find(|(_, nested)| {
                        let mut prefix = nested.source.calls.clone();
                        prefix.push(nested.source.node);
                        nested.declared_signature
                            && source.instruction.is_none()
                            && source.body == nested.key
                            && source.node == nested.source.node
                            && source.calls == prefix
                    })
                {
                    OutputOrigin::CallResult {
                        invocation,
                        path: path.to_vec(),
                    }
                } else {
                    OutputOrigin::Constructed {
                        source: source.clone(),
                        path: path.to_vec(),
                    }
                }
            };
            let mut matching = vec![];
            let logical_components = actuals
                .iter()
                .flat_map(|(event, values)| {
                    values
                        .iter()
                        .filter(|(candidate, member, _)| !*member && *candidate == path)
                        .map(|(_, _, value)| (event.clone(), value.clone()))
                })
                .collect();
            for (actual_event, values) in &actuals {
                for (actual_path, actual_member, value) in values {
                    if *actual_member
                        && !resource_membership
                        && !matches!(origin, OutputOrigin::Input(_))
                    {
                        continue;
                    }
                    // A membership on either side has no fixed component
                    // path. Require the exact input storage and intersect
                    // its entry and result guards below, even for a member.
                    if *actual_path != path
                        && !((*actual_member || resource_membership)
                            && matches!(origin, OutputOrigin::Input(_)))
                    {
                        continue;
                    }
                    let matches = match (&origin, &value.value) {
                        (OutputOrigin::Input(input), actual) => {
                            let region = inputs
                                .iter()
                                .find(|region| region.input == *input)
                                .ok_or_else(|| gap("returned input has no region binding"))?;
                            for input_value in &region.actuals {
                                let same = match (&input_value.value, actual) {
                                    (
                                        BoundValue::Owned { storage: a, .. },
                                        BoundValue::Owned { storage: b, .. },
                                    ) => a == b,
                                    (BoundValue::Constant(a), BoundValue::Constant(b)) => a == b,
                                    (
                                        BoundValue::Constant(constant),
                                        BoundValue::Owned { storage, .. },
                                    ) => {
                                        caller.materialized_constants.get(storage) == Some(constant)
                                            && caller
                                                .resources
                                                .birth_coordinate(*storage)
                                                .is_some_and(|(source, _)| {
                                                    source.body == call.callee
                                                        && source.calls == prefix
                                                        && source.activation == call.activation
                                                        && (source.node == call.source.node
                                                            || (source.instruction.is_none()
                                                                && source.node
                                                                    == call.callee.declaration))
                                                })
                                    }
                                    _ => false,
                                };
                                if !same {
                                    continue;
                                }
                                let mut condition = Some(value.condition.clone());
                                for &term in input_value.condition.terms() {
                                    condition = match condition {
                                        Some(condition) => {
                                            condition.and(&caller.resources.guards, term).map_err(
                                                |_| gap("invalid returned-input guard binding"),
                                            )?
                                        }
                                        None => break,
                                    };
                                }
                                if let Some(condition) = condition {
                                    matching.push((
                                        actual_event.clone(),
                                        SavedResourceValue {
                                            condition,
                                            value: value.value.clone(),
                                        },
                                    ));
                                }
                            }
                            // Input matches above retain the conjunction of
                            // entry membership and returned storage. Do not
                            // replace it by an independent union of identities.
                            false
                        }
                        (
                            OutputOrigin::Constructed { source, path },
                            BoundValue::Owned { storage, .. },
                        ) => {
                            if identities
                                .address(*storage)
                                .is_none_or(|address| address.ty != ty)
                            {
                                return Err(gap("caller result has a different stored type"));
                            }
                            caller.resources.birth_coordinate(*storage).is_some_and(
                                |(actual, actual_path)| {
                                    let boundary_binding = caller.calls[call.invocation]
                                        .declared_signature
                                        && actual.instruction.is_none()
                                        && actual.body == call.callee
                                        && actual.node == call.source.node
                                        && actual.calls == prefix;
                                    // A declaration-created entry is a logical
                                    // output binding. Preserve every concrete
                                    // callee birth in `origin`; do not relabel
                                    // the boundary entry as that construction.
                                    boundary_binding
                                        || (actual_path == path
                                            && actual.body == source.body
                                            && actual.block == source.block
                                            && actual.instruction == source.instruction
                                            && actual.node == source.node
                                            && actual.mode == source.mode
                                            && actual
                                                .calls
                                                .iter()
                                                .eq(prefix.iter().chain(&source.calls)))
                                },
                            )
                        }
                        (OutputOrigin::CallResult { .. }, BoundValue::Owned { storage, .. }) => {
                            identities
                                .address(*storage)
                                .is_some_and(|address| address.ty == ty)
                                && caller.calls[call.invocation].declared_signature
                                && caller.resources.birth_coordinate(*storage).is_some_and(
                                    |(source, _)| {
                                        source.instruction.is_none()
                                            && source.body == call.callee
                                            && source.node == call.source.node
                                            && source.calls == prefix
                                    },
                                )
                        }
                        _ => false,
                    };
                    if matches {
                        matching.push((actual_event.clone(), value.clone()));
                    }
                }
            }
            let absent_input = match &origin {
                OutputOrigin::Input(input) => inputs
                    .iter()
                    .any(|region| region.input == *input && region.actuals.is_empty()),
                OutputOrigin::Constructed { .. } | OutputOrigin::CallResult { .. } => false,
            };
            let mut projections = vec![];
            if matching.is_empty() && caller.calls[call.invocation].declared_signature {
                for (actual_event, values) in &actuals {
                    // Prefer the nearest saved sequence binding, never an
                    // enclosing byte span that fills holes or loses identity.
                    let mut parents = values
                        .iter()
                        .filter(|(parent, member, _)| {
                            !*member
                                && path.starts_with(parent)
                                && parent.len() < path.len()
                                && matches!(
                                    path[parent.len()],
                                    Component::Element(_)
                                        | Component::Index(_)
                                        | Component::Selected(_)
                                )
                        })
                        .collect::<Vec<_>>();
                    parents.sort_by_key(|(parent, _, _)| std::cmp::Reverse(parent.len()));
                    for (parent_path, _, actual_parent) in parents {
                        let BoundValue::Owned {
                            storage: actual_storage,
                            ..
                        } = actual_parent.value
                        else {
                            continue;
                        };
                        for (_, _, parent) in formal_regions
                            .iter()
                            .filter(|(p, member, _)| !*member && p == parent_path)
                        {
                            let BoundValue::Owned {
                                storage: formal_parent,
                                ..
                            } = parent.value
                            else {
                                continue;
                            };
                            if identities.address(actual_storage).map(|a| a.ty)
                                != identities.address(formal_parent).map(|a| a.ty)
                            {
                                continue;
                            }
                            projections.push(OutputProjectionBinding {
                                caller_event: actual_event.clone(),
                                formal_parent,
                                actual_parent: actual_parent.clone(),
                                path: path[parent_path.len()..].to_vec(),
                            });
                        }
                        if !projections.is_empty() {
                            break;
                        }
                    }
                }
            }
            if matching.is_empty() && projections.is_empty() && !absent_input {
                return Err(gap(&format!(
                    "result region {path:?} from {origin:?} lacks its original caller binding"
                )));
            }
            result.push(OutputRegionBinding {
                callee_event: event.clone(),
                path,
                resource_membership,
                formal,
                origin,
                actuals: matching,
                logical_components,
                projections,
            });
        }
    }
    Ok(result)
}
