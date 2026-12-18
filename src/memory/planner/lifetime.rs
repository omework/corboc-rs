//! Normalize path-dependent physical releases to a proven lexical lifetime.
//! Destruction/restitution remain at their original validated boundaries.
use super::*;

pub(super) fn normalize(
    plan: &mut BodyMemoryPlan,
    body: &BodyOwnership,
) -> Result<(), MemoryErrorKind> {
    let mut at: BTreeMap<(_, Option<usize>), Vec<BTreeSet<(bool, ReservationId)>>> =
        BTreeMap::new();
    for row in &plan.steps {
        let proof = &body.proof.steps[row.proof_step];
        if !proof.calls.is_empty() || proof.context.as_ref().is_some_and(|k| k != &plan.key) {
            continue;
        }
        let mut schedule = BTreeSet::new();
        for event in &row.events {
            let (reserve, id) = match event {
                MemoryEvent::Reserve(id) => (true, *id),
                MemoryEvent::Release(id) => (false, *id),
                _ => continue,
            };
            let r = &plan.reservations[id.0];
            if r.place.base == StorageBase::Reservation(r.id) && r.scope.is_some() {
                schedule.insert((reserve, id));
            }
        }
        at.entry((proof.block, proof.instruction))
            .or_default()
            .push(schedule);
    }
    let mut selected = BTreeSet::new();
    for alternatives in at.values() {
        let Some(first) = alternatives.first() else {
            continue;
        };
        for alternative in alternatives.iter().skip(1) {
            for (_, mut id) in first.symmetric_difference(alternative).copied() {
                let mut seen = BTreeSet::new();
                while let Some(parent) = plan.reservations[id.0].owner {
                    if !seen.insert(id) {
                        return Err(MemoryErrorKind::MissingEvidence(
                            "cyclic reservation lifetime".into(),
                        ));
                    }
                    id = parent;
                }
                if plan.reservations[id.0].scope.is_some() {
                    selected.insert(id);
                }
            }
        }
    }
    if selected.is_empty() {
        return Ok(());
    }
    let mut normalized = selected.clone();
    loop {
        let before = normalized.len();
        for r in &plan.reservations {
            if r.owner.is_some_and(|id| normalized.contains(&id)) {
                normalized.insert(r.id);
            }
        }
        if before == normalized.len() {
            break;
        }
    }
    for &id in &normalized {
        let r = &mut plan.reservations[id.0];
        let scope = r
            .scope
            .ok_or(MemoryErrorKind::UnresolvedEscape(r.witness))?;
        r.point = ReservationPoint::ScopeEntry(scope.scope);
    }
    let rewrite = |events: &mut Vec<MemoryEvent>| {
        let mut out = vec![];
        for mut event in events.drain(..) {
            if matches!(&event,MemoryEvent::Reserve(id)|MemoryEvent::Release(id) if normalized.contains(id))
            {
                continue;
            }
            if let MemoryEvent::Reset { scope, dead } = &mut event {
                for &id in selected.iter().rev() {
                    if plan.reservations[id.0].scope == Some(*scope) {
                        let mut release = vec![MemoryEvent::Release(id)];
                        super::backing::expand_owned_events(&mut release, &plan.reservations);
                        out.extend(release);
                    }
                }
                for &id in &normalized {
                    if plan.reservations[id.0].scope == Some(*scope) && !dead.contains(&id) {
                        dead.push(id);
                    }
                }
            }
            let enter = if let MemoryEvent::Enter(scope) = event {
                Some(scope)
            } else {
                None
            };
            out.push(event);
            if let Some(scope) = enter {
                for &id in &selected {
                    if plan.reservations[id.0].scope == Some(scope) {
                        let mut reserve = vec![MemoryEvent::Reserve(id)];
                        super::backing::expand_owned_events(&mut reserve, &plan.reservations);
                        out.extend(reserve);
                    }
                }
            }
        }
        *events = out;
    };
    rewrite(&mut plan.entry);
    for row in &mut plan.steps {
        rewrite(&mut row.events);
    }
    for cancellation in &mut plan.cancellations {
        rewrite(&mut cancellation.events);
    }
    Ok(())
}
