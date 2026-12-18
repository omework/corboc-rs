//! Physical output reservations for deferred activations. These are compiler
//! resources: reserving output bytes never creates an initialized value/owner.
use super::*;

pub(super) fn reserve_results(
    program: &Program,
    layouts: &LayoutTable,
    bodies: &mut HashMap<BodyKey, BodyMemoryPlan>,
) -> Result<(), MemoryErrorKind> {
    for plan in bodies.values_mut() {
        let captures = capture_inventory(program, plan);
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
        for state in &plan.storage_states {
            for (&child, &(parent, _)) in &state.parents {
                if family.contains(&parent) {
                    family.insert(child);
                }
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
    bodies: &mut HashMap<BodyKey, BodyMemoryPlan>,
) -> Result<(), MemoryErrorKind> {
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
            if deferred.outputs.is_empty() {
                continue;
            }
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
            let held = |s: &StorageState| {
                s.live
                    .iter()
                    .any(|a| deferred.descriptors.contains(a) || family.contains(a))
            };
            let scopes: Vec<_> = plan.storage_states.iter().filter(|s| held(s)).collect();
            let mut common = scopes.first().map(|s| s.scopes.clone()).unwrap_or_default();
            for s in scopes {
                let n = common
                    .iter()
                    .zip(&s.scopes)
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
                && plan.storage_states.iter().any(|s| {
                    family.iter().any(|a| s.live.contains(a))
                        && !deferred.descriptors.iter().any(|a| s.live.contains(a))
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
                    if step.before.scopes.contains(&scope) && !step.after.scopes.contains(&scope) {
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
            let creator = deferred
                .descriptors
                .iter()
                .find_map(|a| plan.origins.get(a))
                .ok_or_else(|| {
                    MemoryErrorKind::MissingEvidence("missing deferred creation origin".into())
                })?;
            let prefix: Vec<_> = creator
                .calls
                .iter()
                .copied()
                .chain(std::iter::once(creator.site.node))
                .collect();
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
                let expected = schemas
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
                    .map(|(_, place)| place);
                let target = match expected {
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
                                        | ReservationKind::Returned { source } => source.as_ref(),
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
                };
                if let (Some(target), Some(old)) = (target, plan.addresses.get(&output)) {
                    routes.push((output, old.clone(), target));
                }
            }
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
    pointer_size: u64,
    bodies: &mut HashMap<BodyKey, BodyMemoryPlan>,
) -> Result<(), MemoryErrorKind> {
    for plan in bodies.values_mut() {
        let captures = capture_inventory(program, plan);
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
            });
        }
    }
    Ok(())
}

fn capture_inventory(
    program: &Program,
    plan: &BodyMemoryPlan,
) -> BTreeMap<AddressId, BTreeMap<usize, BTreeSet<AddressId>>> {
    fn visit(
        tree: &crate::ownership::OwnershipTree,
        inventory: &mut BTreeMap<AddressId, BTreeMap<usize, BTreeSet<AddressId>>>,
    ) {
        for (&component, child) in tree.children() {
            if let Component::Index(index) = component {
                inventory
                    .entry(tree.address())
                    .or_default()
                    .entry(index as usize)
                    .or_default()
                    .insert(child.address());
            }
            visit(child, inventory);
        }
    }
    let mut inventory = BTreeMap::new();
    if let Some(body) = program.ownership().unwrap().body(&plan.key) {
        // A physical snapshot has one placement parent per address and can omit
        // a descriptor edge when the predecessor retains a suspended mirror.
        // Read each descriptor's saved ownership tree once per body inventory.
        for step in &body.proof.steps {
            for frame in step.after.path.scopes() {
                for stack in frame.ownership().owners().values() {
                    if let Some(owner) = stack.active() {
                        visit(owner.tree(), &mut inventory);
                    }
                }
            }
        }
    }
    inventory
}
