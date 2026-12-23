//! Physical output reservations for deferred activations. These are compiler
//! resources: reserving output bytes never creates an initialized value/owner.
use super::*;
use crate::ownership::BoundValue;

pub(super) fn reserve_results(
    program: &Program,
    ownership: &MemoryOwnership,
    layouts: &LayoutTable,
    bodies: &mut HashMap<BodyKey, BodyMemoryPlan>,
) -> Result<(), MemoryErrorKind> {
    for plan in bodies.values_mut() {
        let captures = capture_inventory(ownership, plan);
        let values: Vec<_> = plan
            .reservations
            .iter()
            .filter(|r| {
                matches!(
                    r.kind,
                    ReservationKind::Value | ReservationKind::Returned { .. }
                )
            })
            .cloned()
            .collect();
        for holder in values {
            let Some(origin) = plan.origins.get(&holder.witness) else {
                continue;
            };
            // Construct a reservation only where the deferred descriptor is
            // actually created. Returned or acquired descriptors keep the
            // creator's already reserved storage through ordinary ABI bindings.
            if origin.site.body != plan.key
                || !origin.calls.is_empty()
                || origin.site.kind != AllocationKind::Create
            {
                continue;
            }
            let Some(crate::types::Type::Future(future)) =
                program.types().get(plan.sites[holder.site.0].key.ty)
            else {
                continue;
            };
            let captured = captures.get(&holder.witness).cloned().unwrap_or_default();
            if let Some(existing) = plan
                .deferred_results
                .iter_mut()
                .find(|r| r.holder == holder.place && r.site == holder.site)
            {
                for (index, values) in captured {
                    existing.inputs.entry(index).or_default().extend(values);
                }
                if !existing.descriptors.contains(&holder.witness) {
                    existing.descriptors.push(holder.witness);
                }
                continue;
            }
            let body = BodyKey {
                declaration: future.declaration,
                arguments: future.arguments.clone(),
            };
            let code = program
                .ownership()
                .unwrap()
                .effects()
                .get(&body)
                .ok_or_else(|| {
                    MemoryErrorKind::MissingEvidence("missing deferred result signature".into())
                })?;
            let output = code.return_type;
            if matches!(program.types().get(output), Some(crate::types::Type::Unit)) {
                plan.deferred_results.push(DeferredResult {
                    inputs: captures.get(&holder.witness).cloned().unwrap_or_default(),
                    created: true,
                    site: holder.site,
                    descriptors: vec![holder.witness],
                    holder: holder.place.clone(),
                    body,
                    output,
                    reservation: None,
                    result: StoragePlace {
                        base: StorageBase::Vacant,
                        offset: 0,
                    },
                    outputs: BTreeSet::new(),
                    supplied_returns: BTreeMap::new(),
                });
                continue;
            }
            let layout = layouts
                .get(output)
                .ok_or(MemoryErrorKind::MissingLayout(output))?
                .layout;
            let id = ReservationId(plan.reservations.len());
            let anchor = reservation_base(&holder.place, &plan.addresses, &mut BTreeSet::new());
            let source_site = &plan.sites[holder.site.0];
            let mut site = source_site.clone();
            site.id = SiteId(plan.sites.len());
            site.key.kind = AllocationKind::DeferredResult;
            site.key.ty = output;
            site.key.slot = None;
            site.layout = layout;
            let mut link = holder.place.clone();
            link.offset = link
                .offset
                .checked_add(layouts.abi.pointer_size)
                .ok_or(MemoryErrorKind::Overflow)?;
            let (place, scope, point) = if let Some(anchor) = anchor {
                let root = &plan.reservations[anchor.0];
                (
                    StoragePlace {
                        base: StorageBase::Reservation(id),
                        offset: 0,
                    },
                    root.scope,
                    root.point.clone(),
                )
            } else {
                (
                    StoragePlace {
                        base: StorageBase::Attached(id),
                        offset: 0,
                    },
                    None,
                    ReservationPoint::CallerResult,
                )
            };
            site.reservation = point.clone();
            site.placements = if let Some(scope) = scope {
                vec![SitePlacement::Datastack {
                    scope: scope.scope,
                    point: point.clone(),
                }]
            } else {
                vec![SitePlacement::Attached { requirement: id }]
            };
            plan.reservations.push(Reservation {
                id,
                site: site.id,
                witness: holder.witness,
                address: MemoryAddressId(id.0),
                kind: ReservationKind::DeferredResult {
                    descriptor: holder.witness,
                },
                calls: holder.calls.clone(),
                layout: Some(layout),
                size: AddressSize::Known(layout.size),
                alignment: layout.align,
                forbidden_tail: 0,
                owner: None,
                holder: Some(link),
                retainer: None,
                scope,
                place: place.clone(),
                point,
                direct: false,
            });
            if let Some(anchor) = anchor {
                plan.reservation_dependencies.insert(id, anchor);
            }
            plan.sites.push(site);
            plan.deferred_results.push(DeferredResult {
                inputs: captures.get(&holder.witness).cloned().unwrap_or_default(),
                created: true,
                site: holder.site,
                descriptors: vec![holder.witness],
                holder: holder.place,
                body,
                output,
                reservation: Some(id),
                result: place,
                outputs: BTreeSet::new(),
                supplied_returns: BTreeMap::new(),
            });
        }
    }
    Ok(())
}

/// Bind completed fresh values to their creator's reserved output bytes. The
/// holder may change; the reservation's identity and initialized payload never
/// move. Acquired results deliberately retain their previous storage.
fn extend_children(plan: &BodyMemoryPlan, family: &mut BTreeSet<AddressId>) {
    loop {
        let before = family.len();
        for (child, parent, _) in plan.storage.parent_relations() {
            if family.contains(&parent) {
                family.insert(child);
            }
        }
        if before == family.len() {
            break;
        }
    }
}
fn origin_family(plan: &BodyMemoryPlan, root: AddressId) -> BTreeSet<AddressId> {
    let mut family = BTreeSet::from([root]);
    if let Some(origin) = plan.origins.get(&root) {
        family.extend(
            plan.origins
                .iter()
                .filter_map(|(&a, o)| (o == origin).then_some(a)),
        );
    }
    extend_children(plan, &mut family);
    family
}

pub(super) fn route_outputs(
    ownership: &MemoryOwnership,
    bodies: &mut HashMap<BodyKey, BodyMemoryPlan>,
) -> Result<(), MemoryErrorKind> {
    let returned: HashMap<_, _> = bodies
        .iter()
        .map(|(key, plan)| (key.clone(), plan.returned.clone()))
        .collect();
    let schemas: HashMap<_, Vec<_>> = bodies
        .iter()
        .map(|(key, plan)| {
            (
                key.clone(),
                plan.returned
                    .iter()
                    .filter_map(|(a, p)| plan.origins.get(a).cloned().map(|o| (o, p.clone())))
                    .collect(),
            )
        })
        .collect();
    let requirements: HashMap<_, BTreeMap<_, _>> = bodies
        .iter()
        .map(|(key, plan)| {
            (
                key.clone(),
                plan.reservations
                    .iter()
                    .filter(|r| r.place.base == StorageBase::Attached(r.id))
                    .map(|r| {
                        let source = match &r.kind {
                            ReservationKind::Linked { source }
                            | ReservationKind::Returned { source } => (**source).clone(),
                            _ => plan.sites[r.site.0].key.clone(),
                        };
                        (r.id, (source, r.calls.clone()))
                    })
                    .collect(),
            )
        })
        .collect();
    for plan in bodies.values_mut() {
        let invocations = plan.deferred_invocations.clone();
        let mut selected = BTreeMap::new();
        for invocation in invocations.iter().filter(|i| i.fresh) {
            if selected
                .get(&invocation.output)
                .is_none_or(|old: &&DeferredInvocation| old.calls.len() < invocation.calls.len())
            {
                selected.insert(invocation.output, invocation);
            }
        }
        // A result forwarded by an outer activation retains the innermost
        // producing activation's bytes instead of using both result buffers.
        for deferred_index in 0..plan.deferred_results.len() {
            let mut deferred = plan.deferred_results[deferred_index].clone();
            deferred.outputs.extend(
                selected
                    .values()
                    .filter(|i| deferred.descriptors.contains(&i.descriptor))
                    .map(|i| i.output),
            );
            let Some(id) = deferred.reservation else {
                continue;
            };
            let mut families = BTreeMap::new();
            let precise: BTreeMap<_, _> = deferred
                .outputs
                .iter()
                .map(|&a| (a, origin_family(plan, a)))
                .collect();
            for &output in &deferred.outputs {
                let mut family = precise[&output].clone();
                // Prefix witnesses can share a caller's old destination, but
                // never absorb a different concrete returned construction.
                if let Some(record) = plan.reservations.iter().find(|r| {
                    r.witness == output
                        && matches!(
                            r.kind,
                            ReservationKind::Value | ReservationKind::Returned { .. }
                        )
                }) {
                    for alias in &plan.reservations {
                        if matches!(
                            alias.kind,
                            ReservationKind::Value | ReservationKind::Returned { .. }
                        ) && alias.site == record.site
                            && alias.calls == record.calls
                            && alias.place == record.place
                        {
                            family.insert(alias.witness);
                        }
                    }
                }
                extend_children(plan, &mut family);
                for (&other, excluded) in &precise {
                    if other != output && plan.origins.get(&other) != plan.origins.get(&output) {
                        family = family.difference(excluded).copied().collect();
                    }
                }
                families.insert(output, family);
            }
            let family: BTreeSet<_> = families.values().flatten().copied().collect();
            // A saved outgoing place supplies the physical requirement at the
            // result boundary. Its link is compiler metadata, not an initialized
            // value in the output reservation.
            let escaping = family
                .iter()
                .filter_map(|a| plan.returned.get(a))
                .find(|p| p.base == StorageBase::Result)
                .cloned();
            let held = |point| {
                deferred
                    .descriptors
                    .iter()
                    .chain(&family)
                    .any(|&a| plan.storage.is_live(point, a))
            };
            let mut scopes = plan
                .storage
                .points()
                .filter(|&p| held(p))
                .map(|p| plan.storage.scopes(p));
            let mut common = scopes.next().unwrap_or_default();
            for scopes in scopes {
                let n = common
                    .iter()
                    .zip(&scopes)
                    .take_while(|(a, b)| a == b)
                    .count();
                common.truncate(n);
            }
            let reservation = &mut plan.reservations[id.0];
            if let Some(holder) = escaping {
                reservation.owner = None;
                reservation.scope = None;
                reservation.retainer = Some(holder);
                plan.reservation_dependencies.remove(&id);
                reservation.place = StoragePlace {
                    base: StorageBase::Attached(id),
                    offset: 0,
                };
                reservation.point = ReservationPoint::CallerResult;
            } else if plan.reservation_dependencies.contains_key(&id)
                && plan.storage.points().any(|point| {
                    family.iter().any(|&a| plan.storage.is_live(point, a))
                        && !deferred
                            .descriptors
                            .iter()
                            .any(|&a| plan.storage.is_live(point, a))
                })
            {
                let scope = common
                    .last()
                    .copied()
                    .ok_or(MemoryErrorKind::UnresolvedEscape(reservation.witness))?;
                if plan.sites[deferred.site.0].repeated {
                    return Err(MemoryErrorKind::RepeatedEscape(reservation.witness));
                }
                reservation.owner = None;
                reservation.scope = Some(scope);
                reservation.point = ReservationPoint::ScopeEntry(scope.scope);
                // The independent reservation starts before this scope can
                // acquire the descriptor. Only its virtual bytes are reserved.
                let insert = |events: &mut Vec<MemoryEvent>| {
                    let mut out = vec![];
                    for e in events.drain(..) {
                        let enter = matches!(&e,MemoryEvent::Enter(s) if *s==scope);
                        out.push(e);
                        if enter {
                            out.push(MemoryEvent::Reserve(id));
                        }
                    }
                    *events = out;
                };
                plan.reservation_dependencies.remove(&id);
                insert(&mut plan.entry);
                for step in &mut plan.steps {
                    insert(&mut step.events);
                    if plan.storage.has_scope(step.before, scope)
                        && !plan.storage.has_scope(step.after, scope)
                    {
                        let at = step
                            .events
                            .iter()
                            .position(|e| matches!(e,MemoryEvent::Reset{scope:s,..} if *s==scope))
                            .unwrap_or(step.events.len());
                        step.events.insert(at, MemoryEvent::Release(id));
                        for event in &mut step.events {
                            if let MemoryEvent::Reset { scope: s, dead } = event {
                                if *s == scope && !dead.contains(&id) {
                                    dead.push(id);
                                }
                            }
                        }
                    }
                }
            }
            deferred.result = reservation.place.clone();
            let prefix = deferred.producer_path(plan).ok_or_else(|| {
                MemoryErrorKind::MissingEvidence("missing deferred creation origin".into())
            })?;
            let supply =
                |expected: Option<&StoragePlace>| -> Result<Option<StoragePlace>, MemoryErrorKind> {
                    Ok(match expected {
                        Some(StoragePlace {
                            base: StorageBase::Result,
                            offset,
                        }) => Some(StoragePlace {
                            base: deferred.result.base.clone(),
                            offset: deferred
                                .result
                                .offset
                                .checked_add(*offset)
                                .ok_or(MemoryErrorKind::Overflow)?,
                        }),
                        Some(StoragePlace {
                            base: StorageBase::Attached(required),
                            offset,
                        }) => {
                            let record = plan
                                .owned_bindings
                                .iter()
                                .find(|b| {
                                    deferred.descriptors.contains(&b.owner)
                                        && b.body == deferred.body
                                        && b.requirement == *required
                                })
                                .map(|b| &plan.reservations[b.reservation.0]);
                            let supplied = if let Some(record) = record {
                                Some(record.place.clone())
                            } else if let Some((source, calls)) = requirements
                                .get(&deferred.body)
                                .and_then(|r| r.get(required))
                            {
                                let places: BTreeSet<_> = plan
                                    .reservations
                                    .iter()
                                    .filter(|r| {
                                        let actual = match &r.kind {
                                            ReservationKind::Linked { source }
                                            | ReservationKind::Returned { source } => {
                                                source.as_ref()
                                            }
                                            _ => &plan.sites[r.site.0].key,
                                        };
                                        actual == source
                                            && r.calls
                                                .iter()
                                                .copied()
                                                .eq(prefix.iter().chain(calls).copied())
                                    })
                                    .map(|r| r.place.clone())
                                    .collect();
                                if places.len() > 1 {
                                    return Err(MemoryErrorKind::MissingEvidence(
                                        "ambiguous transferred output requirement".into(),
                                    ));
                                }
                                places.into_iter().next()
                            } else {
                                None
                            };
                            supplied
                                .map(|p| {
                                    Ok(StoragePlace {
                                        base: p.base,
                                        offset: p
                                            .offset
                                            .checked_add(*offset)
                                            .ok_or(MemoryErrorKind::Overflow)?,
                                    })
                                })
                                .transpose()?
                        }
                        _ => None,
                    })
                };
            let mut supplied_returns = BTreeMap::new();
            let producer = returned.get(&deferred.body).ok_or_else(|| {
                MemoryErrorKind::MissingEvidence("missing deferred result schema".into())
            })?;
            for (&witness, place) in producer {
                if let Some(slot) = supply(Some(place))? {
                    supplied_returns.insert(witness, slot);
                }
            }
            let mut routes = vec![];
            for &output in &deferred.outputs {
                let Some(origin) = plan.origins.get(&output) else {
                    continue;
                };
                let invocation = selected.get(&output).ok_or_else(|| {
                    MemoryErrorKind::MissingEvidence("missing deferred invocation origin".into())
                })?;
                let output_prefix: Vec<_> = invocation
                    .calls
                    .iter()
                    .copied()
                    .chain(std::iter::once(invocation.node))
                    .collect();
                // A main-first proof records this invocation explicitly; its
                // logical result birth is not the callee's construction site.
                // Consult all saved root return bindings instead of comparing
                // those different coordinates as if the callee were inlined.
                // Only an identical place on every candidate is a static route.
                let declared_places = ownership.call_bindings().filter(|binding| {
                    binding.call.caller == plan.key
                        && binding.call.callee == deferred.body
                        && binding.call.source.node == invocation.node
                        && binding.call.source.calls == invocation.calls
                }).flat_map(|binding| &binding.output_regions).filter(|region| {
                    region.path.is_empty() && !region.resource_membership
                        && region.logical_components.iter().any(|(_, value)|
                            matches!(value.value, BoundValue::Owned { storage, .. } if storage == output))
                }).filter_map(|region| {
                    let BoundValue::Owned { storage, .. } = region.formal.value else { return None; };
                    returned.get(&deferred.body)?.get(&storage).cloned()
                }).collect::<BTreeSet<_>>();
                let declared_place = (declared_places.len() == 1)
                    .then(|| declared_places.into_iter().next().unwrap());
                let expected = declared_place.as_ref().or_else(|| {
                    schemas
                        .get(&deferred.body)
                        .into_iter()
                        .flatten()
                        .find(|(candidate, _)| {
                            candidate.site == origin.site
                                && origin
                                    .calls
                                    .iter()
                                    .copied()
                                    .eq(output_prefix.iter().chain(&candidate.calls).copied())
                        })
                        .map(|(_, place)| place)
                });
                let target = supply(expected)?;
                if let (Some(target), Some(old)) = (target, plan.addresses.get(&output)) {
                    routes.push((output, old.clone(), target));
                }
            }
            deferred.supplied_returns = supplied_returns;
            for a in &family {
                let Some(place) = plan.addresses.get(a).cloned() else {
                    continue;
                };
                let targets: BTreeSet<_> = routes
                    .iter()
                    .filter(|(output, old, _)| {
                        families[output].contains(a)
                            && old.base == place.base
                            && old.offset <= place.offset
                    })
                    .map(|(_, old, new)| {
                        new.offset
                            .checked_add(place.offset - old.offset)
                            .map(|offset| StoragePlace {
                                base: new.base.clone(),
                                offset,
                            })
                            .ok_or(MemoryErrorKind::Overflow)
                    })
                    .collect::<Result<_, _>>()?;
                if targets.len() > 1 {
                    return Err(MemoryErrorKind::MissingEvidence(
                        "ambiguous deferred output ancestry".into(),
                    ));
                }
                let Some(target) = targets.into_iter().next() else {
                    continue;
                };
                plan.addresses.insert(*a, target.clone());
                if let Some(returned) = plan.returned.get_mut(a) {
                    *returned = target.clone();
                }
                for r in &mut plan.reservations {
                    if matches!(
                        r.kind,
                        ReservationKind::Value | ReservationKind::Returned { .. }
                    ) && r.witness == *a
                    {
                        r.place = target.clone();
                    }
                }
            }
            plan.deferred_results[deferred_index] = deferred.clone();
            // A witness site is not another physical allocation after routing.
            // Preserve its resolved destination for executable construction.
            let sites: Vec<_> = plan
                .reservations
                .iter()
                .filter(|r| r.kind == ReservationKind::Value && family.contains(&r.witness))
                .map(|r| r.site)
                .collect();
            for site in sites {
                let r = plan
                    .reservations
                    .iter()
                    .find(|r| r.site == site && r.kind == ReservationKind::Value)
                    .unwrap();
                plan.sites[site.0].placements = vec![match r.place.base {
                    StorageBase::Attached(requirement) => SitePlacement::Attached { requirement },
                    StorageBase::Reservation(root) => SitePlacement::Inline {
                        container: plan.reservations[root.0].site,
                        offset: r.place.offset,
                    },
                    _ => continue,
                }];
            }
            let site = &mut plan.sites[plan.reservations[id.0].site.0];
            if site.key.kind != AllocationKind::DeferredResult {
                continue;
            }
            site.reservation = plan.reservations[id.0].point.clone();
            site.placements = if let Some(scope) = plan.reservations[id.0].scope {
                vec![SitePlacement::Datastack {
                    scope: scope.scope,
                    point: site.reservation.clone(),
                }]
            } else {
                vec![SitePlacement::Attached { requirement: id }]
            };
        }
    }
    Ok(())
}

/// Resolve already supplied output requirements of transferred descriptors. This
/// publishes a binding; it never creates another output reservation.
pub(super) fn resolve_transferred(
    program: &Program,
    ownership: &MemoryOwnership,
    pointer_size: u64,
    bodies: &mut HashMap<BodyKey, BodyMemoryPlan>,
) -> Result<(), MemoryErrorKind> {
    for plan in bodies.values_mut() {
        let captures = capture_inventory(ownership, plan);
        for holder in plan.reservations.iter().filter(|r| {
            matches!(
                r.kind,
                ReservationKind::Value | ReservationKind::Returned { .. }
            )
        }) {
            let Some(crate::types::Type::Future(future)) =
                program.types().get(plan.sites[holder.site.0].key.ty)
            else {
                continue;
            };
            if let Some(record) = plan
                .deferred_results
                .iter_mut()
                .find(|r| r.holder == holder.place && r.site == holder.site)
            {
                if !record.descriptors.contains(&holder.witness) {
                    record.descriptors.push(holder.witness);
                }
                continue;
            }
            let mut link = holder.place.clone();
            link.offset = link
                .offset
                .checked_add(pointer_size)
                .ok_or(MemoryErrorKind::Overflow)?;
            // Source provenance distinguishes output storage from any other
            // requirement using a nearby descriptor field.
            let mut matches=plan.reservations.iter().filter(|r|r.holder.as_ref()==Some(&link) && matches!(&r.kind,ReservationKind::Linked{source} if source.kind==AllocationKind::DeferredResult));
            let Some(reservation) = matches.next() else {
                continue;
            };
            if matches.next().is_some() {
                return Err(MemoryErrorKind::MissingEvidence(
                    "ambiguous transferred output storage".into(),
                ));
            }
            let body = BodyKey {
                declaration: future.declaration,
                arguments: future.arguments.clone(),
            };
            let output = program
                .ownership()
                .unwrap()
                .effects()
                .get(&body)
                .ok_or_else(|| {
                    MemoryErrorKind::MissingEvidence(
                        "missing transferred activation signature".into(),
                    )
                })?
                .return_type;
            plan.deferred_results.push(DeferredResult {
                inputs: captures.get(&holder.witness).cloned().unwrap_or_default(),
                created: false,
                site: holder.site,
                descriptors: vec![holder.witness],
                holder: holder.place.clone(),
                body,
                output,
                reservation: Some(reservation.id),
                result: reservation.place.clone(),
                outputs: BTreeSet::new(),
                supplied_returns: BTreeMap::new(),
            });
        }
    }
    Ok(())
}

fn capture_inventory(
    ownership: &MemoryOwnership,
    plan: &BodyMemoryPlan,
) -> BTreeMap<AddressId, BTreeMap<usize, BTreeSet<AddressId>>> {
    ownership
        .body(&plan.key)
        .map(|body| body.proof.storage.indexed_children.clone())
        .unwrap_or_default()
}
