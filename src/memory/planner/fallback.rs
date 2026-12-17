//! Stable linked storage when an inline destination cannot cover construction
//! and lifetime. Selection uses saved physical trajectories, never AST cases.
use super::*;

impl Pass<'_> {
    pub(super) fn plan_fallbacks(
        &self,
        sites: &[AllocationSite],
        reservations: &mut [Reservation],
        addresses: &mut BTreeMap<AddressId, StoragePlace>,
        baseline: &BTreeMap<AddressId, StoragePlace>,
        placements: &mut Vec<Placement>,
    ) -> Result<(), MemoryErrorKind> {
        if !self.optimize {
            return Ok(());
        }
        let mut done = BTreeSet::new();
        for id in 0..reservations.len() {
            self.fallback(
                ReservationId(id),
                sites,
                reservations,
                addresses,
                baseline,
                placements,
                &mut BTreeSet::new(),
                &mut done,
            )?;
        }
        Ok(())
    }
    fn fallback(
        &self,
        id: ReservationId,
        sites: &[AllocationSite],
        reservations: &mut [Reservation],
        addresses: &mut BTreeMap<AddressId, StoragePlace>,
        baseline: &BTreeMap<AddressId, StoragePlace>,
        placements: &mut Vec<Placement>,
        active: &mut BTreeSet<ReservationId>,
        done: &mut BTreeSet<ReservationId>,
    ) -> Result<(), MemoryErrorKind> {
        if done.contains(&id) {
            return Ok(());
        }
        if !active.insert(id) {
            return Err(MemoryErrorKind::IncompatiblePlacement(
                "cyclic linked storage requirement".into(),
            ));
        }
        let r = reservations[id.0].clone();
        let current = &addresses[&r.witness];
        if current.base != StorageBase::Reservation(id) || r.owner.is_some() {
            active.remove(&id);
            done.insert(id);
            return Ok(());
        }
        let birth = &self.births[&r.witness];
        let held = |s: &Snapshot, target, addresses: &BTreeMap<AddressId, StoragePlace>| {
            s.live.iter().any(|a| {
                addresses.get(a).is_some_and(|p| {
                    reservation_base(p, addresses, &mut BTreeSet::new()) == Some(target)
                })
            })
        };
        let mut common = birth.frames.clone();
        for s in &self.snapshots {
            if held(s, id, addresses) {
                let count = common
                    .iter()
                    .zip(&s.frames)
                    .take_while(|(a, b)| a == b)
                    .count();
                common.truncate(count);
            }
        }
        let safe_scope = common.last().is_some_and(|scope| {
            common.len() >= 2 && (r.scope == Some(*scope) || self.can_hoist(scope.scope, birth))
        });
        let persistent = self
            .body
            .proof
            .suspensions
            .iter()
            .any(|s| held(&self.physical_snapshot(&s.state), id, addresses));
        if safe_scope && !persistent {
            active.remove(&id);
            done.insert(id);
            return Ok(());
        }
        let Some((parent, component)) =
            common_parent(r.witness, &self.parents, &self.proof_aliases)
        else {
            active.remove(&id);
            done.insert(id);
            return Ok(());
        };
        // A repeated site cannot become one pre-reserved owner slot. Each visit
        // still needs a distinct runtime allocation; no finite bound is assumed.
        if sites[r.site.0].repeated {
            return Err(MemoryErrorKind::RepeatedEscape(r.witness));
        }
        let Some(parent_place) = addresses.get(&parent).cloned() else {
            active.remove(&id);
            done.insert(id);
            return Ok(());
        };
        let anchor = reservation_base(&parent_place, addresses, &mut BTreeSet::new());
        if let Some(owner) = anchor {
            if owner == id {
                return Err(MemoryErrorKind::UnresolvedEscape(r.witness));
            }
            self.fallback(
                owner,
                sites,
                reservations,
                addresses,
                baseline,
                placements,
                active,
                done,
            )?;
        }
        let parent_place = addresses[&parent].clone();
        let ty = self
            .info
            .identities()
            .address(parent)
            .ok_or_else(|| MemoryErrorKind::MissingEvidence("missing linked holder type".into()))?
            .ty;
        let Some(field) = self.layouts.get(ty).and_then(|l| l.fields.get(&component)) else {
            active.remove(&id);
            done.insert(id);
            return Ok(());
        };
        if field.ty != birth.key.ty {
            return Err(MemoryErrorKind::IncompatiblePlacement(
                "linked holder type mismatch".into(),
            ));
        }
        let mut holder = parent_place;
        holder.offset = holder
            .offset
            .checked_add(field.link_offset)
            .ok_or(MemoryErrorKind::Overflow)?;
        let anchor = reservation_base(&holder, addresses, &mut BTreeSet::new());
        let (place, scope, point) = if let Some(owner) = anchor {
            let owner_birth = &self.births[&reservations[owner.0].witness];
            // After its creation, the containing reservation must remain needed
            // everywhere this linked storage is live. Before creation, an early
            // virtual reservation can cover construction, without initialization.
            if self.snapshots.iter().enumerate().any(|(i, s)| {
                i >= owner_birth.step * 2 && held(s, id, addresses) && !held(s, owner, addresses)
            }) {
                return Err(MemoryErrorKind::UnresolvedEscape(r.witness));
            }
            let owner_record = &reservations[owner.0];
            // A local owner that is not yet reserved needs an independent
            // earlier-placement proof. Do not silently schedule its dependency
            // after the child's construction. Foreign construction is covered
            // by the containing caller's pre-invocation result reservation.
            if birth.local && birth.step < owner_birth.step {
                return Err(MemoryErrorKind::UnresolvedEscape(r.witness));
            }
            (
                StoragePlace {
                    base: StorageBase::Reservation(id),
                    offset: 0,
                },
                owner_record.scope,
                owner_record.point.clone(),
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
        let record = &mut reservations[id.0];
        record.owner = anchor;
        record.holder = Some(holder);
        record.scope = scope;
        record.point = point;
        record.place = place.clone();
        for (&value, mapped) in addresses.iter_mut() {
            if canonical_address(value, &self.proof_aliases) == r.witness {
                *mapped = place.clone();
            } else if mapped.base == StorageBase::Reservation(id) {
                // Inline descendants are views of these same bytes. Forward
                // their offsets when the containing requirement becomes external.
                mapped.base = place.base.clone();
                mapped.offset = place
                    .offset
                    .checked_add(mapped.offset)
                    .ok_or(MemoryErrorKind::Overflow)?;
            }
        }
        placements.push(Placement {
            address: r.witness,
            before: baseline[&r.witness].clone(),
            after: place,
            reason: PlacementReason::LinkedComponent { parent, component },
        });
        active.remove(&id);
        done.insert(id);
        Ok(())
    }
}
