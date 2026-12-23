//! Supply destinations separately from the value selected by a return.
//! All correspondence uses saved creation origins and lexical invocation paths.
use super::*;

pub(super) fn origin_matches(
    caller: &BodyMemoryPlan,
    supplied: &Reservation,
    callee: &BodyMemoryPlan,
    required: &Reservation,
    prefix: &[NodeId],
) -> bool {
    let (Some(actual), Some(expected)) = (
        caller.origins.get(&supplied.witness),
        callee.origins.get(&required.witness),
    ) else {
        return false;
    };
    actual.site == expected.site
        && actual
            .calls
            .iter()
            .copied()
            .eq(prefix.iter().chain(&expected.calls).copied())
}

pub(super) fn prepare(
    program: &Program,
    plan: &mut BodyMemoryPlan,
    bodies: &HashMap<BodyKey, BodyMemoryPlan>,
) -> Result<bool, MemoryErrorKind> {
    let mut changed = false;
    let mut points = BTreeSet::new();
    for call in plan.calls.clone() {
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
        let callee = bodies.get(&call.callee).ok_or_else(|| {
            MemoryErrorKind::MissingEvidence("missing call storage schema".into())
        })?;
        let Some(default) = callee.reservations.iter().find(|r| {
            matches!(
                r.kind,
                ReservationKind::Value | ReservationKind::Returned { .. }
            ) && r.place.base == StorageBase::Result
                && r.place.offset == 0
        }) else {
            continue;
        };
        let prefix = [call.node];
        let declared_binding = program.ownership().and_then(|info| info.body(&plan.key))
            .is_some_and(|body| body.proof.calls.iter().any(|saved| {
                saved.declared_signature && saved.key == call.callee
                    && saved.source.body == plan.key && saved.source.calls.is_empty()
                    && saved.source.block == call.point.0
                    && saved.source.instruction == Some(call.point.1)
            }));
        // A declaration-first call already has an explicit caller result
        // binding. It names the supplied ABI slot, not a purported inlined
        // callee construction. Keep that destination; the callee's additional
        // co-live requirements are still instantiated separately below.
        let existing = declared_binding.then(|| call.destination.clone()).flatten().or_else(|| plan
            .reservations
            .iter()
            .find(|r| {
                matches!(
                    r.kind,
                    ReservationKind::Value | ReservationKind::Returned { .. }
                ) && origin_matches(plan, r, callee, default, &prefix)
            })
            .map(|r| r.place.clone()))
            .or_else(|| {
                plan.reservations
                    .iter()
                    .find(|r| {
                        r.kind == ReservationKind::CallDestination
                            && plan.sites[r.site.0].key.point == Some(call.point)
                    })
                    .map(|r| r.place.clone())
            });
        let destination = if let Some(place) = existing {
            place
        } else {
            // No returned value uses the default slot on this proven path. The
            // callee can still construct there before selecting another value.
            // Reserve uninitialized bytes without inventing an ownership node.
            let scope = *call.scopes.last().ok_or_else(|| {
                MemoryErrorKind::MissingEvidence("call has no active reservation scope".into())
            })?;
            let mut site = callee.sites[default.site.0].clone();
            site.id = SiteId(plan.sites.len());
            site.key.body = plan.key.clone();
            site.key.node = call.node;
            site.key.kind = AllocationKind::CallDestination;
            site.key.point = Some(call.point);
            site.key.slot = None;
            site.key.path.clear();
            site.reservation = ReservationPoint::ScopeEntry(scope.scope);
            site.placements = vec![SitePlacement::Datastack {
                scope: scope.scope,
                point: site.reservation.clone(),
            }];
            let id = ReservationId(plan.reservations.len());
            let place = StoragePlace {
                base: StorageBase::Reservation(id),
                offset: 0,
            };
            plan.reservations.push(Reservation {
                id,
                site: site.id,
                witness: call.output.unwrap_or(default.witness),
                address: MemoryAddressId(id.0),
                kind: ReservationKind::CallDestination,
                calls: vec![],
                layout: default.layout,
                size: default.size.clone(),
                alignment: default.alignment,
                forbidden_tail: default.forbidden_tail,
                owner: None,
                holder: None,
                retainer: None,
                scope: Some(scope),
                place: place.clone(),
                point: site.reservation.clone(),
                direct: false,
            });
            plan.sites.push(site);
            changed = true;
            place
        };
        for saved in plan.calls.iter_mut().filter(|c| c.point == call.point) {
            if saved.destination.as_ref() != Some(&destination) {
                saved.destination = Some(destination.clone());
                changed = true;
            }
        }
    }
    Ok(changed)
}

/// Proof alternatives may have shared a destination in the caller, while the
/// callee proves that their constructions coexist. Split that physical alias
/// before supplying the independently required slot. No initialized bytes move.
pub(super) fn separate(
    plan: &mut BodyMemoryPlan,
    supplied: &Reservation,
    default: &StoragePlace,
) -> Result<bool, MemoryErrorKind> {
    if supplied.place.base != default.base {
        return Ok(false);
    }
    let size = supplied
        .size
        .fixed()
        .ok_or(MemoryErrorKind::Overflow)?
        .max(1);
    if supplied.place.offset >= default.offset.saturating_add(size)
        || default.offset >= supplied.place.offset.saturating_add(size)
    {
        return Ok(false);
    }
    let mut family = BTreeSet::from([supplied.witness]);
    let origin = plan.origins.get(&supplied.witness).cloned();
    for (&a, o) in &plan.origins {
        if Some(o) == origin.as_ref() {
            family.insert(a);
        }
    }
    loop {
        let count = family.len();
        for (a, parent, _) in plan.storage.parent_relations() {
            if family.contains(&parent) {
                family.insert(a);
            }
        }
        if count == family.len() {
            break;
        }
    }
    let old = supplied.place.clone();
    let anchor = reservation_base(&old, &plan.addresses, &mut BTreeSet::new());
    let (new, scope, point, owner) = if let Some(root) = anchor {
        let r = &plan.reservations[root.0];
        (
            StoragePlace {
                base: StorageBase::Reservation(supplied.id),
                offset: 0,
            },
            r.scope,
            r.point.clone(),
            if root == supplied.id {
                r.owner
            } else if r.size == supplied.size && old.offset == 0 {
                r.owner
            } else {
                Some(root)
            },
        )
    } else {
        (
            StoragePlace {
                base: StorageBase::Attached(supplied.id),
                offset: 0,
            },
            None,
            ReservationPoint::CallerResult,
            None,
        )
    };
    if new == old {
        return Err(MemoryErrorKind::MissingEvidence(
            "independent result slot still overlaps its supplied default".into(),
        ));
    }
    for a in &family {
        if let Some(p) = plan.addresses.get_mut(a) {
            if p.base == old.base
                && p.offset >= old.offset
                && p.offset < old.offset.saturating_add(size)
            {
                p.base = new.base.clone();
                p.offset = p.offset - old.offset + new.offset;
            }
        }
        if let Some(p) = plan.returned.get_mut(a) {
            if let Some(actual) = plan.addresses.get(a) {
                *p = actual.clone();
            }
        }
    }
    for r in &mut plan.reservations {
        if family.contains(&r.witness)
            && matches!(
                r.kind,
                ReservationKind::Value | ReservationKind::Returned { .. }
            )
        {
            if let Some(p) = plan.addresses.get(&r.witness) {
                r.place = p.clone();
            }
        }
    }
    let r = &mut plan.reservations[supplied.id.0];
    r.place = new;
    r.scope = scope;
    r.point = point;
    r.owner = owner;
    if r.place.base == StorageBase::Attached(r.id) {
        r.holder = Some(old.clone());
        r.retainer = Some(old);
    }
    Ok(true)
}
