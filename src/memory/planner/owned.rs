//! Instantiate ordinary owner-attached requirements. This applies to every
//! stored auxiliary reservation; sequence regions do not have a second allocator.
use super::*;

pub(super) fn instantiate(
    program: &Program,
    policies: &AllocationPolicies,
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
        let snapshot = bodies.clone();
        let mut changed = false;
        let mut requirement_count: usize = bodies.values().map(|b| b.owned_bindings.len()).sum();
        for key in &keys {
            let plan = bodies.get_mut(key).unwrap();
            let holders: Vec<_> = plan
                .reservations
                .iter()
                .filter(|r| r.kind == ReservationKind::Value)
                .cloned()
                .collect();
            for holder in holders {
                let Some(crate::types::Type::Future(future)) =
                    program.types().get(plan.sites[holder.site.0].key.ty)
                else {
                    continue;
                };
                let target = BodyKey {
                    declaration: future.declaration,
                    arguments: future.arguments.clone(),
                };
                let Some(callee) = snapshot.get(&target) else {
                    return Err(MemoryErrorKind::MissingEvidence(
                        "stored future is missing its saved allocation schema".into(),
                    ));
                };
                for requirement in &callee.reservations {
                    let StorageBase::Attached(descriptor) = &requirement.place.base else {
                        continue;
                    };
                    if descriptor.base != StorageBase::StateFrame {
                        continue;
                    }
                    if plan.owned_bindings.iter().any(|b| {
                        b.holder == holder.place
                            && b.body == target
                            && b.requirement == requirement.id
                    }) {
                        continue;
                    }
                    let Some(metadata) = callee
                        .regions
                        .iter()
                        .find(|r| r.reservation == requirement.id)
                    else {
                        return Err(MemoryErrorKind::MissingEvidence(
                            "missing owned-reservation relationship".into(),
                        ));
                    };
                    let mut descriptor_place = holder.place.clone();
                    descriptor_place.offset = descriptor_place
                        .offset
                        .checked_add(descriptor.offset)
                        .ok_or(MemoryErrorKind::Overflow)?;
                    let anchor =
                        reservation_base(&holder.place, &plan.addresses, &mut BTreeSet::new());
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
                            .or_else(|| policies.at(program, node))
                            .or(*fallback);
                        size = if let Some(setting) = selected {
                            AddressSize::Capacity(RegionCapacity::Fixed(setting))
                        } else if anchor.is_none() {
                            AddressSize::Capacity(RegionCapacity::Inherited { fallback: None })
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
                                base: StorageBase::Attached(Box::new(descriptor_place.clone())),
                                offset: 0,
                            },
                            None,
                            ReservationPoint::CallerResult,
                        )
                    };
                    if requirement_count >= 16384 {
                        return Err(MemoryErrorKind::IncompatiblePlacement(
                            "owned reservation schema exceeds the planning resource limit".into(),
                        ));
                    }
                    requirement_count += 1;
                    let layout = super::backing::guarded_layout(
                        &size,
                        requirement.alignment,
                        requirement.forbidden_tail,
                    )?;
                    plan.reservations.push(Reservation {
                        id,
                        site: holder.site,
                        witness: holder.witness,
                        address: MemoryAddressId(id.0),
                        kind: ReservationKind::Backing {
                            descriptor: holder.witness,
                        },
                        layout,
                        size,
                        alignment: requirement.alignment,
                        forbidden_tail: requirement.forbidden_tail,
                        owner: anchor,
                        holder: Some(descriptor_place.clone()),
                        scope,
                        place,
                        point,
                        direct: false,
                    });
                    plan.regions.push(BackingRegion {
                        reservation: id,
                        site: holder.site,
                        descriptors: vec![holder.witness],
                        descriptor: descriptor_place,
                        element: metadata.element,
                        element_cell: metadata.element_cell,
                    });
                    plan.owned_bindings.push(OwnedReservationBinding {
                        owner: holder.witness,
                        holder: holder.place.clone(),
                        body: target.clone(),
                        requirement: requirement.id,
                        reservation: id,
                    });
                    changed = true;
                }
            }
        }
        if !changed {
            // Rebuild dependency events once from the value-only witness stream,
            // so iterative expansion cannot duplicate a reservation instruction.
            for plan in bodies.values_mut() {
                let values: HashSet<_> = plan
                    .reservations
                    .iter()
                    .filter(|r| r.kind == ReservationKind::Value)
                    .map(|r| r.id)
                    .collect();
                let clean = |events: &mut Vec<MemoryEvent>| {
                    events.retain(|e| match e {
                        MemoryEvent::Reserve(id) | MemoryEvent::Release(id) => values.contains(id),
                        _ => true,
                    })
                };
                clean(&mut plan.entry);
                super::backing::expand_owned_events(&mut plan.entry, &plan.reservations);
                for step in &mut plan.steps {
                    clean(&mut step.events);
                    super::backing::expand_owned_events(&mut step.events, &plan.reservations);
                }
                for cancellation in &mut plan.cancellations {
                    clean(&mut cancellation.events);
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
