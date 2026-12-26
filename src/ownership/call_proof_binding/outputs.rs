//! Match saved result regions by input identity or original construction
//! coordinate. No new payload, return, address alias or constructor is invented.
use super::*;

/// A selection is made after parameter entry. Its formal parent has an
/// entry binding, while the element itself has a body-local coordinate.
fn element(ids: &OwnershipIdentities, path: &[Component]) -> Option<Option<u64>> {
    match path {
        [Component::Index(i)] => Some(Some(*i)),
        [Component::Selected(s)] => match ids.selection_region(*s)? {
            SelectionRegion::Element(index) => Some(index),
            _ => None,
        },
        _ => None,
    }
}


/// Inserted items keep their original address, which need not have a
/// creation-time parent. Match the exact guarded projection at this call.
fn selection_conditions(
    caller: &GuardedBodyProof,
    call: &CallProofBinding,
    identities: &OwnershipIdentities,
    parent: &OwnershipPosition,
    storage: AddressId,
    expected: Option<u64>,
    input: &ResourceCondition,
    output: &ResourceCondition,
) -> Result<Vec<ResourceCondition>, ValidationError> {
    let mut result = vec![];
    for &event in &caller.calls[call.invocation].selections {
        let GuardedWitness::Action(action) = &caller.events[event].witness else {
            return Err(gap("missing selection witness"));
        };
        for (present, child) in &action.position {
            if child.owner != parent.owner || child.address != parent.address {
                continue;
            }
            let Some(path) = child.path.strip_prefix(parent.path.as_slice()) else {
                continue;
            };
            let Some(index) = element(identities, path) else {
                continue;
            };
            if expected.is_some() && index.is_some() && expected != index {
                continue;
            }
            for (stored, address) in &action.region {
                if *address != storage {
                    continue;
                }
                let mut condition = Some(output.clone());
                for term in input
                    .terms()
                    .iter()
                    .copied()
                    .chain([action.when, *present, *stored])
                {
                    let Some(c) = condition else {
                        break;
                    };
                    condition = c
                        .and(&caller.resources.guards, term)
                        .map_err(|_| gap("invalid selection binding"))?;
                }
                if let Some(condition) = condition {
                    result.push(condition);
                }
            }
        }
    }
    Ok(result)
}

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
    /// Empty only for abstract membership, whose exact holder and
    /// return event replace a physical field coordinate.
    pub path: Vec<Component>,
}

fn regions(
    proof: &GuardedBodyProof,
    event: &ProofEventRef,
) -> Result<
    Vec<(
        Vec<Component>,
        Option<OwnershipPosition>,
        SavedResourceValue<BoundValue>,
    )>,
    ValidationError,
> {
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
                    None,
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
                        None,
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
                        Some(root.clone()),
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
    let mut result: Vec<OutputRegionBinding> = vec![];
    let mut prefix = call.source.calls.clone();
    prefix.push(call.source.node);
    for &event in &callee.root_returns {
        let event = ProofEventRef {
            event,
            point: callee.events[event].point,
        };
        let formal_regions = regions(callee, &event)?;
        for (path, holder_position, formal) in formal_regions.clone() {
            let resource_membership = holder_position.is_some();
            let BoundValue::Owned { storage, .. } = &formal.value else {
                // A constant has no storage. Keep its exact operand on the
                // saved exit and require it on the receiving edge as well.
                if !actuals
                    .iter()
                    .any(|(_, values)| values.iter().any(|(_, _, v)| v.value == formal.value))
                {
                    return Err(gap("constant return lacks its original caller operand"));
                }
                continue;
            };
            let ty = identities
                .address(*storage)
                .ok_or_else(|| gap("missing result type"))?
                .ty;
            let origin =
                if let Some(input) = callee.entry.physical_input_origin(identities, *storage) {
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
            let input_binding = match &origin {
                OutputOrigin::Input(input) => Some(
                    inputs
                        .iter()
                        .filter(|region| {
                            region.input.parameter == input.parameter
                                && input.path.starts_with(&region.input.path)
                                && (element(identities, &input.path[region.input.path.len()..])
                                    .is_some()
                                    || super::super::return_contract::only_byte_selections(
                                        &input.path[region.input.path.len()..],
                                        identities,
                                    ))
                        })
                        .max_by_key(|region| region.input.path.len())
                        .ok_or_else(|| gap("returned input has no region binding"))?,
                ),
                _ => None,
            };
            let mut matching = vec![];
            let logical_components = actuals
                .iter()
                .flat_map(|(event, values)| {
                    values
                        .iter()
                        .filter(|(candidate, member, _)| member.is_none() && *candidate == path)
                        .map(|(_, _, value)| (event.clone(), value.clone()))
                })
                .collect();
            for (actual_event, values) in &actuals {
                for (actual_path, actual_member, value) in values {
                    // An abstract member has no component coordinate. Only
                    // input identity can match it directly. Locally supplied
                    // members travel with their already bound holder below.
                    if (resource_membership || actual_member.is_some())
                        && !matches!(origin, OutputOrigin::Input(_))
                    {
                        continue;
                    }
                    // A membership on either side has no fixed component
                    // path. Require the exact input storage and intersect
                    // its entry and result guards below, even for a member.
                    if *actual_path != path
                        && !((actual_member.is_some() || resource_membership)
                            && matches!(origin, OutputOrigin::Input(_)))
                    {
                        continue;
                    }
                    let matches = match (&origin, &value.value) {
                        (OutputOrigin::Input(input), actual) => {
                            let region = input_binding
                                .ok_or_else(|| gap("returned input has no region binding"))?;
                            for input_value in &region.actuals {
                                let same = match (&input_value.value, actual) {
                                    (
                                        BoundValue::Owned {
                                            storage: a,
                                            position,
                                        },
                                        BoundValue::Owned { storage: b, .. },
                                    ) => {
                                        let suffix = &input.path[region.input.path.len()..];
                                        if let Some(expected) = element(identities, suffix) {
                                            for condition in selection_conditions(
                                                caller,
                                                call,
                                                identities,
                                                position,
                                                *b,
                                                expected,
                                                &input_value.condition,
                                                &value.condition,
                                            )? {
                                                matching.push((
                                                    actual_event.clone(),
                                                    SavedResourceValue {
                                                        condition,
                                                        value: value.value.clone(),
                                                    },
                                                ));
                                            }
                                            continue;
                                        }
                                        a == b
                                    }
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
            let absent_input = input_binding.is_some_and(|region| region.actuals.is_empty());
            let mut projections = vec![];
            if resource_membership
                && !matches!(origin, OutputOrigin::Input(_))
                && caller.calls[call.invocation].declared_signature
            {
                // regions() emits the holder before its members. Bind the
                // actual holder of this exact guarded membership. An empty
                // relative path means no physical field has been asserted;
                // the member's own storage and birth remain in formal/origin.
                for holder in result.iter().filter(|row| {
                    row.callee_event == event && !row.resource_membership && row.path.is_empty()
                }) {
                    let BoundValue::Owned { position, storage } = &holder.formal.value else {
                        continue;
                    };
                    if Some(position) != holder_position.as_ref()
                        || !callee
                            .resources
                            .guards
                            .all_imply_any_terms(
                                formal.condition.terms(),
                                &[holder.formal.condition.terms().to_vec()],
                            )
                            .map_err(|_| gap("invalid output holder coverage"))?
                    {
                        continue;
                    }
                    for (caller_event, actual_parent) in &holder.actuals {
                        projections.push(OutputProjectionBinding {
                            caller_event: caller_event.clone(),
                            formal_parent: *storage,
                            actual_parent: actual_parent.clone(),
                            path: vec![],
                        });
                    }
                }
            }
            if matching.is_empty()
                && !resource_membership
                && caller.calls[call.invocation].declared_signature
            {
                for (actual_event, values) in &actuals {
                    // Prefer the nearest saved sequence binding, never an
                    // enclosing byte span that fills holes or loses identity.
                    let mut parents = values
                        .iter()
                        .filter(|(parent, member, _)| {
                            member.is_none()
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
                            .filter(|(p, member, _)| member.is_none() && p == parent_path)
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
