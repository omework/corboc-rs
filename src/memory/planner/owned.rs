//! Instantiate ordinary owner-attached requirements. This applies to every
//! stored auxiliary reservation; sequence regions do not have a second allocator.
use super::*;

/// The holder can itself be supplied by an enclosing caller. A forwarded
/// input has a binding and an invocation site but no local reservation.
struct Holder {
    witness: AddressId,
    place: StoragePlace,
    site: SiteId,
}

impl From<&Reservation> for Holder {
    fn from(r: &Reservation) -> Self {
        Self {
            witness: r.witness,
            place: r.place.clone(),
            site: r.site,
        }
    }
}

fn external_place(
    plan: &BodyMemoryPlan,
    info: &MemoryOwnership,
    place: &StoragePlace,
    visited: &mut BTreeSet<AddressId>,
) -> Option<StoragePlace> {
    let StorageBase::Projection(parent, component) = place.base else {
        return Some(place.clone());
    };
    if !visited.insert(parent) {
        return None;
    }
    let source = external_place(plan, info, plan.place(parent)?, visited)?;
    let ty = info.identities().address(parent)?.ty;
    Some(StoragePlace {
        base: StorageBase::Component(Box::new(source), ty, component),
        offset: place.offset,
    })
}

/// Every witness must designate the same place. An unknown alternative
/// cannot be discarded to obtain a singleton.
fn local_input<'a>(plan: &'a BodyMemoryPlan, call: &CallStorage, i: usize) -> Option<&'a StoragePlace> {
    let mut selected = None;
    for row in plan.calls.iter().filter(|c| c.point == call.point) {
        let inputs = row.inputs.get(i)?;
        if inputs.is_empty() || row.callee != call.callee {
            return None;
        }
        for &id in inputs {
            let place = plan.place(id)?;
            if selected.is_some_and(|other| other != place) {
                return None;
            }
            selected = Some(place);
        }
    }
    selected
}

pub(super) fn instantiate(
    program: &Program,
    ownership: &MemoryOwnership,
    policies: &AllocationPolicies,
    pointer_size: u64,
    bodies: &mut HashMap<BodyKey, BodyMemoryPlan>,
) -> Result<(), MemoryErrorKind> {
    let mut keys: Vec<_> = bodies.keys().cloned().collect();
    keys.sort_by(|a, b| {
        a.declaration
            .cmp(&b.declaration)
            .then(a.arguments.cmp(&b.arguments))
    });
    // Propagate requirements along finite stored-future schemas. Recursive schemas
    // must converge; an incomplete dependency expansion is never published.
    for round in 0..=keys.len() {
        super::deferred::resolve_transferred(program, ownership, pointer_size, bodies)?;
        super::deferred::route_outputs(ownership, bodies)?;
        let snapshot = bodies.clone();
        let mut required_inputs = HashMap::new();
        for (key, schema) in &snapshot {
            let inputs = schema.reservations.iter().filter_map(|r| {
                if r.place.base != StorageBase::Attached(r.id) {
                    return None;
                }
                match attachment_root(&schema.reservations, &r.place)? {
                    StorageBase::Input(i) => Some(i),
                    _ => None,
                }
            }).collect::<BTreeSet<_>>();
            if !inputs.is_empty() {
                required_inputs.insert(key, inputs);
            }
        }
        let mut changed = false;
        let mut requirement_count: usize = bodies.values().map(|b| b.owned_bindings.len()).sum();
        for key in &keys {
            let plan = bodies.get_mut(key).unwrap();
            let mut jobs = vec![];
            // Stored activations instantiate their schemas only at descriptor
            // creation. A later transfer forwards these existing resources.
            for output in plan.deferred_results.iter().filter(|r| r.created) {
                let holder = plan
                    .reservations
                    .iter()
                    .find(|r| {
                        r.kind == ReservationKind::Value
                            && r.site == output.site
                            && r.place == output.holder
                    })
                    .cloned()
                    .ok_or_else(|| {
                        MemoryErrorKind::MissingEvidence(
                            "missing deferred descriptor reservation".into(),
                        )
                    })?;
                let mut mapped = BTreeMap::from([(StorageBase::StateFrame, holder.place.clone())]);
                mapped.insert(StorageBase::Result, output.result.clone());
                let schema = snapshot.get(&output.body).ok_or_else(|| {
                    MemoryErrorKind::MissingEvidence("missing stored activation schema".into())
                })?;
                let mut lifetime_roots = mapped.clone();
                for (&index, values) in &output.inputs {
                    if !schema.reservations.iter().any(|r| {
                        matches!(r.place.base,StorageBase::Attached(id) if id==r.id)
                            && attachment_root(&schema.reservations, &r.place)
                                == Some(StorageBase::Input(index))
                    }) {
                        continue;
                    }
                    let places: BTreeSet<_> = values
                        .iter()
                        .map(|value| {
                            plan.place(*value).cloned().ok_or_else(|| {
                                MemoryErrorKind::MissingEvidence(
                                    "missing captured input storage".into(),
                                )
                            })
                        })
                        .collect::<Result<_, _>>()?;
                    let (place, lifetime) = if places.len() == 1 {
                        let place = places.into_iter().next().unwrap();
                        (place.clone(), place)
                    } else {
                        // A selected capture remains a runtime component binding.
                        // Its finite backing follows the common existing enclosing
                        // reservation, never the shorter-lived activation frame.
                        let roots = places
                            .iter()
                            .map(|p| lifetime_root(plan, p, &mut BTreeSet::new()))
                            .collect::<BTreeSet<_>>();
                        if roots.len() != 1 || roots.contains(&None) {
                            return Err(MemoryErrorKind::IncompatiblePlacement(
                                "captured inputs have no common finite reservation lifetime".into(),
                            ));
                        }
                        let lifetime = roots.into_iter().next().unwrap().unwrap();
                        (
                            StoragePlace {
                                base: StorageBase::Component(
                                    Box::new(holder.place.clone()),
                                    plan.sites[holder.site.0].key.ty,
                                    Component::Index(index as u64),
                                ),
                                offset: 0,
                            },
                            lifetime,
                        )
                    };
                    lifetime_roots.insert(StorageBase::Input(index), lifetime);
                    mapped.insert(StorageBase::Input(index), place);
                }

                let prefix: Vec<_> = holder
                    .calls
                    .iter()
                    .copied()
                    .chain(std::iter::once(plan.sites[holder.site.0].key.node))
                    .collect();
                jobs.push((
                    Holder::from(&holder),
                    output.body.clone(),
                    mapped,
                    lifetime_roots,
                    prefix,
                ));
            }
            changed |= super::calls::prepare(program, plan, &snapshot)?;
            let mut points = BTreeSet::new();
            for call in &plan.calls {
                if !points.insert(call.point) {
                    continue;
                }
                if program
                    .ownership()
                    .unwrap()
                    .effects()
                    .get(&call.callee)
                    .is_some_and(|e| e.is_async)
                {
                    continue;
                }
                // A callee can leave a newly constructed component in an
                // input even when the call returns unit. Charge such storage
                // to the existing owner, independently of the result slot.
                // Do not infer reuse across iterations or collapse alternative
                // owners into one slot. Both require their own physical proofs.
                let (block, _) = call.point;
                if let Some(inputs) = required_inputs.get(&call.callee) {
                    for &i in inputs {
                        let place = local_input(plan, call, i).ok_or_else(|| {
                            MemoryErrorKind::MissingEvidence(format!(
                                "no unique storage for input {i} at {:?}",
                                call.node
                            ))
                        })?;
                        let actual = *call.inputs[i].first().ok_or_else(|| {
                            MemoryErrorKind::MissingEvidence("missing actual input identity".into())
                        })?;
                        if plan.blocks[block.0].repeated {
                            return Err(MemoryErrorKind::RepeatedEscape(actual));
                        }
                        let (holder, actual) = if let Some(root) =
                            reservation_base(place, &plan.addresses, &mut BTreeSet::new())
                        {
                            (Holder::from(&plan.reservations[root.0]), place.clone())
                        } else {
                            let Some(place) =
                                external_place(plan, ownership, place, &mut BTreeSet::new())
                            else {
                                return Err(MemoryErrorKind::UnresolvedEscape(actual));
                            };
                            // Projected formals must be expressed relative to their ABI
                            // root. A body-local AddressId cannot be used in its caller.
                            let Some(root) = attachment_root(&plan.reservations, &place) else {
                                return Err(MemoryErrorKind::UnresolvedEscape(actual));
                            };
                            if !matches!(
                                root,
                                StorageBase::Input(_)
                                    | StorageBase::StateFrame
                                    | StorageBase::Result
                            ) {
                                return Err(MemoryErrorKind::UnresolvedEscape(actual));
                            }
                            let site = plan
                                .sites
                                .iter()
                                .find(|site| {
                                    site.key.body == plan.key
                                        && site.key.point == Some(call.point)
                                        && matches!(
                                            site.key.kind,
                                            AllocationKind::CallResult
                                                | AllocationKind::CallDestination
                                        )
                                })
                                .ok_or(MemoryErrorKind::UnresolvedEscape(actual))?;
                            (
                                Holder {
                                    witness: actual,
                                    place: place.clone(),
                                    site: site.id,
                                },
                                place,
                            )
                        };
                        let mapped = BTreeMap::from([(StorageBase::Input(i), actual)]);
                        jobs.push((
                            holder,
                            call.callee.clone(),
                            mapped.clone(),
                            mapped,
                            vec![call.node],
                        ));
                    }
                }
                let Some(destination) = &call.destination else {
                    continue;
                };
                let holder = plan
                    .reservations
                    .iter()
                    .find(|r| {
                        r.place == *destination
                            && matches!(
                                r.kind,
                                ReservationKind::Value
                                    | ReservationKind::Returned { .. }
                                    | ReservationKind::CallDestination
                            )
                    })
                    .cloned()
                    .ok_or_else(|| {
                        MemoryErrorKind::MissingEvidence(
                            "missing call destination reservation".into(),
                        )
                    })?;
                jobs.push((
                    Holder::from(&holder),
                    call.callee.clone(),
                    BTreeMap::from([(StorageBase::Result, destination.clone())]),
                    BTreeMap::from([(StorageBase::Result, destination.clone())]),
                    vec![call.node],
                ));
            }
            for (holder, target, mut mapped, lifetime_roots, prefix) in jobs {
                let Some(callee) = snapshot.get(&target) else {
                    return Err(MemoryErrorKind::MissingEvidence(
                        "invocation is missing its saved allocation schema".into(),
                    ));
                };
                let mut pending: Vec<_> = callee
                    .reservations
                    .iter()
                    .filter(|r| {
                        matches!(r.place.base, StorageBase::Attached(id) if id == r.id)
                            && r.place.offset == 0
                            && attachment_root(&callee.reservations, &r.place)
                                .is_some_and(|root| mapped.contains_key(&root))
                    })
                    .collect();
                while !pending.is_empty() {
                    let before = pending.len();
                    for requirement in pending.clone() {
                        let source_holder = requirement.holder.as_ref().ok_or_else(|| {
                            MemoryErrorKind::MissingEvidence(
                                "missing attached reservation holder".into(),
                            )
                        })?;
                        let descriptor_place = match remap_storage(source_holder, &mapped) {
                            Ok(place) => place,
                            Err(AddressError::Unbound) => continue,
                            Err(_) => return Err(MemoryErrorKind::Overflow),
                        };
                        if matches!(
                            requirement.kind,
                            ReservationKind::Value | ReservationKind::Returned { .. }
                        ) && callee
                            .returned
                            .values()
                            .any(|place| place == &requirement.place)
                        {
                            if let Some(existing) = plan
                                .reservations
                                .iter()
                                .find(|r| {
                                    matches!(
                                        r.kind,
                                        ReservationKind::Value | ReservationKind::Returned { .. }
                                    ) && super::calls::origin_matches(
                                        plan,
                                        r,
                                        callee,
                                        requirement,
                                        &prefix,
                                    )
                                })
                                .cloned()
                            {
                                if let Some(default) = mapped.get(&StorageBase::Result) {
                                    changed |= super::calls::separate(plan, &existing, default)?;
                                }
                                let existing = plan.reservations[existing.id.0].clone();
                                let source = match &requirement.kind {
                                    ReservationKind::Returned { source } => source.clone(),
                                    _ => Box::new(callee.sites[requirement.site.0].key.clone()),
                                };
                                let saved = &mut plan.reservations[existing.id.0];
                                let calls =
                                    prefix.iter().chain(&requirement.calls).copied().collect();
                                if saved.kind
                                    != (ReservationKind::Returned {
                                        source: source.clone(),
                                    })
                                    || saved.calls != calls
                                {
                                    saved.kind = ReservationKind::Returned { source };
                                    saved.calls = calls;
                                    changed = true;
                                }
                                let links = plan.supplied_bindings.entry(existing.id).or_default();
                                if !links.contains(&descriptor_place) {
                                    links.push(descriptor_place.clone());
                                    changed = true;
                                }
                                mapped
                                    .insert(requirement.place.base.clone(), existing.place.clone());
                                if !plan.owned_bindings.iter().any(|b| {
                                    b.owner == holder.witness
                                        && b.body == target
                                        && b.requirement == requirement.id
                                }) {
                                    plan.owned_bindings.push(OwnedReservationBinding {
                                        owner: holder.witness,
                                        holder: holder.place.clone(),
                                        body: target.clone(),
                                        requirement: requirement.id,
                                        reservation: existing.id,
                                    });
                                }
                                pending.retain(|r| r.id != requirement.id);
                                continue;
                            }
                        }
                        // This draft connection is keyed by the callee's saved
                        // requirement identity. Propagating a more precise nested
                        // origin must update that same virtual reservation, not
                        // allocate a second connection for the same requirement.
                        if let Some(binding) = plan.owned_bindings.iter().find(|binding|
                            binding.owner == holder.witness && binding.body == target
                            && plan.reservations[binding.reservation.0].calls.starts_with(&prefix)
                            && binding.requirement == requirement.id) {
                            let id = binding.reservation;
                            if matches!(plan.reservations[id.0].kind, ReservationKind::Linked { .. }) {
                                let source = match &requirement.kind {
                                    ReservationKind::Linked { source } | ReservationKind::Returned { source } => Some(source.clone()),
                                    ReservationKind::Value => Some(Box::new(callee.sites[requirement.site.0].key.clone())),
                                    _ => None,
                                };
                                if let Some(source) = source {
                                    let saved = &mut plan.reservations[id.0];
                                    if saved.size.fixed() != requirement.size.fixed()
                                        || saved.alignment != requirement.alignment
                                        || saved.forbidden_tail != requirement.forbidden_tail {
                                        return Err(MemoryErrorKind::IncompatiblePlacement(
                                            "a saved reservation requirement changed its physical contract".into()));
                                    }
                                    let kind = ReservationKind::Linked { source };
                                    let calls = prefix.iter().chain(&requirement.calls).copied().collect::<Vec<_>>();
                                    if saved.kind != kind || saved.calls != calls {
                                        saved.kind = kind;
                                        saved.calls = calls;
                                        changed = true;
                                    }
                                }
                            }
                        }
                        let deferred = matches!(
                            requirement.kind,
                            ReservationKind::DeferredResult { .. }
                        ) || matches!(&requirement.kind,ReservationKind::Linked{source} if source.kind==AllocationKind::DeferredResult);
                        if let Some(existing) = plan
                            .reservations
                            .iter()
                            .find(|r| {
                                (r.holder.as_ref() == Some(&descriptor_place) || deferred)
                                    && same_requirement(plan, r, callee, requirement, &prefix)
                            })
                            .cloned()
                        {
                            if deferred && existing.holder.as_ref() != Some(&descriptor_place) {
                                let root =
                                    attachment_root(&callee.reservations, &requirement.place)
                                        .and_then(|r| {
                                            lifetime_roots.get(&r).or_else(|| mapped.get(&r))
                                        })
                                        .ok_or_else(|| {
                                            MemoryErrorKind::MissingEvidence(
                                                "missing output requirement root".into(),
                                            )
                                        })?;
                                let anchor =
                                    reservation_base(root, &plan.addresses, &mut BTreeSet::new());
                                plan.reservations[existing.id.0].holder =
                                    Some(descriptor_place.clone());
                                if let Some(anchor) = anchor {
                                    plan.reservation_dependencies.insert(existing.id, anchor);
                                } else {
                                    plan.reservation_dependencies.remove(&existing.id);
                                }
                                changed = true;
                            }
                            mapped.insert(requirement.place.base.clone(), existing.place.clone());
                            if !plan.owned_bindings.iter().any(|b| {
                                b.owner == holder.witness
                                    && b.body == target
                                    && b.reservation == existing.id
                                    && b.requirement == requirement.id
                            }) {
                                plan.owned_bindings.push(OwnedReservationBinding {
                                    owner: holder.witness,
                                    holder: holder.place.clone(),
                                    body: target.clone(),
                                    requirement: requirement.id,
                                    reservation: existing.id,
                                });
                            }
                            pending.retain(|r| r.id != requirement.id);
                            continue;
                        }
                        let metadata = callee
                            .regions
                            .iter()
                            .find(|r| r.reservation == requirement.id);
                        let anchor_place =
                            attachment_root(&callee.reservations, &requirement.place)
                                .and_then(|root| {
                                    lifetime_roots.get(&root).or_else(|| mapped.get(&root))
                                })
                                .unwrap_or(&holder.place);
                        let anchor =
                            reservation_base(anchor_place, &plan.addresses, &mut BTreeSet::new());
                        let id = ReservationId(plan.reservations.len());
                        let node = plan.sites[holder.site.0].key.node;
                        let mut size = requirement.size.clone();
                        if let AddressSize::Capacity(RegionCapacity::Inherited { fallback }) =
                            &requirement.size
                        {
                            let selected = plan
                                .allocation_contexts
                                .get(&holder.witness)
                                .copied()
                                .or_else(|| policies.block_at(program, node));
                            size = if let Some(setting) = selected {
                                AddressSize::Capacity(RegionCapacity::Fixed(setting))
                            } else if anchor.is_none() {
                                // A reusable state/result schema has no
                                // physical creation scope yet. Preserve its
                                // fallback until its owner is instantiated;
                                // otherwise an intermediate global default
                                // hides the actual caller's block policy.
                                AddressSize::Capacity(RegionCapacity::Inherited { fallback: *fallback })
                            } else if let Some(setting) = policies.at(program, node).or(*fallback) {
                                AddressSize::Capacity(RegionCapacity::Fixed(setting))
                            } else {
                                return Err(MemoryErrorKind::RegionCapacityRequired(node));
                            };
                        }
                        let (place, scope, point) = if let Some(anchor) = anchor {
                            let allocation = &plan.reservations[anchor.0];
                            (
                                StoragePlace {
                                    base: StorageBase::Reservation(id),
                                    offset: 0,
                                },
                                allocation.scope,
                                allocation.point.clone(),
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
                        if requirement_count >= 16384 {
                            return Err(MemoryErrorKind::IncompatiblePlacement(
                                "owned reservation schema exceeds the planning resource limit"
                                    .into(),
                            ));
                        }
                        requirement_count += 1;
                        let layout = super::backing::guarded_layout(
                            &size,
                            requirement.alignment,
                            requirement.forbidden_tail,
                        )?;
                        if deferred {
                            if let Some(anchor) = anchor {
                                plan.reservation_dependencies.insert(id, anchor);
                            }
                        }
                        plan.reservations.push(Reservation {
                            id,
                            site: holder.site,
                            witness: holder.witness,
                            address: MemoryAddressId(id.0),
                            calls: prefix.iter().chain(&requirement.calls).copied().collect(),
                            kind: match &requirement.kind {
                                ReservationKind::Backing { .. } => ReservationKind::Backing {
                                    descriptor: holder.witness,
                                },
                                ReservationKind::Linked { source } => ReservationKind::Linked {
                                    source: source.clone(),
                                },
                                ReservationKind::Returned { source } => ReservationKind::Linked {
                                    source: source.clone(),
                                },
                                ReservationKind::Value
                                | ReservationKind::CallDestination
                                | ReservationKind::DeferredResult { .. } => {
                                    ReservationKind::Linked {
                                        source: Box::new(
                                            callee.sites[requirement.site.0].key.clone(),
                                        ),
                                    }
                                }
                            },
                            layout,
                            size,
                            alignment: requirement.alignment,
                            forbidden_tail: requirement.forbidden_tail,
                            owner: if deferred { None } else { anchor },
                            holder: Some(descriptor_place.clone()),
                            retainer: requirement
                                .retainer
                                .as_ref()
                                .map(|p| {
                                    remap_storage(p, &lifetime_roots)
                                        .or_else(|_| remap_storage(p, &mapped))
                                })
                                .transpose()
                                .map_err(|_| {
                                    MemoryErrorKind::MissingEvidence(
                                        "missing requirement lifetime holder".into(),
                                    )
                                })?
                                .or_else(|| {
                                    attachment_root(&callee.reservations, &requirement.place)
                                        .and_then(|root| {
                                            let lifetime = lifetime_roots.get(&root)?;
                                            (mapped.get(&root) != Some(lifetime))
                                                .then(|| lifetime.clone())
                                        })
                                }),
                            scope,
                            place,
                            point,
                            direct: false,
                        });
                        mapped.insert(
                            requirement.place.base.clone(),
                            plan.reservations[id.0].place.clone(),
                        );
                        pending.retain(|r| r.id != requirement.id);
                        if let Some(metadata) = metadata {
                            plan.regions.push(BackingRegion {
                                reservation: id,
                                site: holder.site,
                                descriptors: vec![holder.witness],
                                descriptor: descriptor_place,
                                element: metadata.element,
                                element_cell: metadata.element_cell,
                            });
                        }
                        {
                            plan.owned_bindings.push(OwnedReservationBinding {
                                owner: holder.witness,
                                holder: holder.place.clone(),
                                body: target.clone(),
                                requirement: requirement.id,
                                reservation: id,
                            });
                        }
                        changed = true;
                    }
                    if pending.len() == before {
                        return Err(MemoryErrorKind::MissingEvidence(
                            "unresolved attached reservation dependency".into(),
                        ));
                    }
                }
            }
        }
        if !changed {
            // A stable schema must account for every fresh output. A logical
            // result never licenses choosing the first of several live slots.
            for parent in bodies.values() {
                for deferred in &parent.deferred_results {
                    if deferred.reservation.is_none() {
                        continue;
                    }
                    let callee = &snapshot[&deferred.body];
                    for (id, place) in &callee.returned {
                        if matches!(place.base, StorageBase::Result | StorageBase::Attached(_))
                            && !deferred.supplied_returns.contains_key(id)
                        {
                            return Err(MemoryErrorKind::MissingEvidence(format!(
                                "missing deferred return storage for {id:?}"
                            )));
                        }
                    }
                }
            }
            // Rebuild dependency events once from the value-only witness stream,
            // so iterative expansion cannot duplicate a reservation instruction.
            for plan in bodies.values_mut() {
                for &id in plan.reservation_dependencies.keys() {
                    let r = &mut plan.reservations[id.0];
                    if let Some(scope) = r.scope {
                        r.point = ReservationPoint::ScopeEntry(scope.scope);
                    }
                }
                let values: HashSet<_> = plan
                    .reservations
                    .iter()
                    .filter(|r| {
                        r.owner.is_none()
                            && r.place.base == StorageBase::Reservation(r.id)
                            && !plan.reservation_dependencies.contains_key(&r.id)
                    })
                    .map(|r| r.id)
                    .collect();
                let independent: HashSet<_> = plan
                    .reservations
                    .iter()
                    .filter(|r| r.owner.is_none() && r.place.base == StorageBase::Reservation(r.id))
                    .map(|r| r.id)
                    .collect();
                let releases: Vec<_> = plan
                    .reservations
                    .iter()
                    .filter(|r| {
                        plan.reservation_dependencies.contains_key(&r.id)
                            || r.kind == ReservationKind::CallDestination
                            || (matches!(r.kind, ReservationKind::Returned { .. })
                                && r.place.base == StorageBase::Reservation(r.id))
                    })
                    .map(|r| r.id)
                    .collect();
                for &id in &releases {
                    if let Some(scope) = plan.reservations[id.0].scope {
                        plan.reservations[id.0].point = ReservationPoint::ScopeEntry(scope.scope);
                    }
                }
                let clean = |events: &mut Vec<MemoryEvent>| {
                    events.retain(|e| match e {
                        MemoryEvent::Reserve(id) => {
                            values.contains(id)
                                && !matches!(
                                    plan.reservations[id.0].kind,
                                    ReservationKind::Returned { .. }
                                        | ReservationKind::CallDestination
                                )
                        }
                        MemoryEvent::Release(id) => {
                            independent.contains(id)
                                && !matches!(
                                    plan.reservations[id.0].kind,
                                    ReservationKind::Returned { .. }
                                        | ReservationKind::CallDestination
                                )
                        }
                        _ => true,
                    })
                };
                let finish = |events: &mut Vec<MemoryEvent>| {
                    let mut out = vec![];
                    for mut e in events.drain(..) {
                        if let MemoryEvent::Enter(scope) = &e {
                            out.push(e.clone());
                            for &id in &releases {
                                if plan.reservations[id.0].scope == Some(*scope) {
                                    out.push(MemoryEvent::Reserve(id));
                                }
                            }
                            continue;
                        }
                        if let MemoryEvent::Reset { scope, dead } = &mut e {
                            for &id in releases.iter().rev() {
                                if plan.reservations[id.0].scope == Some(*scope) {
                                    out.push(MemoryEvent::Release(id));
                                    if !dead.contains(&id) {
                                        dead.push(id);
                                    }
                                }
                            }
                        }
                        out.push(e);
                    }
                    *events = out;
                };
                clean(&mut plan.entry);
                finish(&mut plan.entry);
                super::backing::expand_owned_events(&mut plan.entry, &plan.reservations);
                for step in &mut plan.steps {
                    clean(&mut step.events);
                    finish(&mut step.events);
                    super::backing::expand_owned_events(&mut step.events, &plan.reservations);
                }
                for cancellation in &mut plan.cancellations {
                    clean(&mut cancellation.events);
                    finish(&mut cancellation.events);
                    super::backing::expand_owned_events(
                        &mut cancellation.events,
                        &plan.reservations,
                    );
                }
            }
            return Ok(());
        }
        if round == keys.len() {
            return Err(MemoryErrorKind::IncompatiblePlacement(
                "owned storage requirements do not have a finite schema".into(),
            ));
        }
    }
    unreachable!()
}

// Follow saved physical holder/lifetime links; no ownership transition is rerun.
fn lifetime_root(
    plan: &BodyMemoryPlan,
    place: &StoragePlace,
    seen: &mut BTreeSet<StorageBase>,
) -> Option<StoragePlace> {
    if !seen.insert(place.base.clone()) {
        return None;
    }
    match place.base {
        StorageBase::Attached(id) => {
            let r = plan.reservations.get(id.0)?;
            lifetime_root(plan, r.retainer.as_ref().or(r.holder.as_ref())?, seen)
        }
        StorageBase::Projection(parent, _) => lifetime_root(plan, plan.place(parent)?, seen),
        StorageBase::Component(ref parent, ..) => lifetime_root(plan, parent, seen),
        StorageBase::Reservation(id) => {
            let r = plan.reservations.get(id.0)?;
            if let Some(owner) = r.owner {
                lifetime_root(plan, &plan.reservations[owner.0].place, seen)
            } else {
                Some(StoragePlace {
                    base: place.base.clone(),
                    offset: 0,
                })
            }
        }
        StorageBase::Vacant => None,
        _ => Some(StoragePlace {
            base: place.base.clone(),
            offset: 0,
        }),
    }
}
