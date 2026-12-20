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
        let parent = common_parent(r.witness, &self.parents, &self.proof_aliases);
        // A stored sequence item has a cell in separate backing, not a static
        // field of the descriptor. Keep its existing reservation through the
        // common retention proof instead of inventing a descriptor byte offset.
        let sequence_item = parent.is_some_and(|(parent, component)| {
            matches!(component, Component::Index(_) | Component::Element(_))
                && self.info.identities().address(parent).is_some_and(|a| {
                    matches!(
                        self.program.types().get(a.ty),
                        Some(crate::types::Type::Sequence(_))
                    )
                })
        });
        if parent.is_none() || sequence_item {
            // A transported interior value can keep its original reservation
            // alive after the old descriptor ends. Its outgoing owner retains
            // the whole physical allocation; no payload is relocated.
            if let Some(holder) = self.retention_holder(id, addresses, reservations) {
                if sites[r.site.0].repeated && self.reuse_proof(&birth.key).is_none() {
                    return Err(MemoryErrorKind::RepeatedEscape(r.witness));
                }
                let mut place = addresses[&holder].clone();
                let anchor = reservation_base(&place, addresses, &mut BTreeSet::new());
                if let Some(owner) = anchor {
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
                    place = addresses[&holder].clone();
                }
                let anchor = reservation_base(&place, addresses, &mut BTreeSet::new());
                let scope = anchor.and_then(|owner| reservations[owner.0].scope);
                let point = anchor
                    .map(|owner| reservations[owner.0].point.clone())
                    .unwrap_or(ReservationPoint::CallerResult);
                let record = &mut reservations[id.0];
                record.holder = Some(place.clone());
                record.retainer = Some(place);
                record.owner = anchor;
                record.scope = scope;
                record.point = point;
                record.place = StoragePlace {
                    base: if anchor.is_some() {
                        StorageBase::Reservation(id)
                    } else {
                        StorageBase::Attached(id)
                    },
                    offset: 0,
                };
                let after = record.place.clone();
                for mapped in addresses.values_mut() {
                    if mapped.base == StorageBase::Reservation(id) {
                        mapped.base = after.base.clone();
                    }
                }
                placements.push(Placement {
                    address: r.witness,
                    before: baseline[&r.witness].clone(),
                    after,
                    reason: PlacementReason::RetainedReservation { holder },
                });
            }
            active.remove(&id);
            done.insert(id);
            return Ok(());
        }
        let (parent, component) = parent.unwrap();
        // A repeated site needs an explicit finite reuse proof before it can
        // use one pre-reserved owner slot. No bound follows from syntax alone.
        if sites[r.site.0].repeated && self.reuse_proof(&birth.key).is_none() {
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
    /// Find a stored descendant transported into a different owner. Its source
    /// allocation stays intact and follows that owner's reservation lifetime.
    fn retention_holder(
        &self,
        id: ReservationId,
        addresses: &BTreeMap<AddressId, StoragePlace>,
        reservations: &[Reservation],
    ) -> Option<AddressId> {
        let uses = |a: &AddressId| {
            addresses
                .get(a)
                .is_some_and(|p| reservation_base(p, addresses, &mut BTreeSet::new()) == Some(id))
        };
        let candidates: BTreeSet<_> = self
            .parents
            .iter()
            .filter(|(child, _)| uses(child))
            .flat_map(|(_, parents)| parents.iter().map(|(parent, _)| *parent))
            .filter(|parent| !uses(parent))
            .collect();
        for parent in candidates {
            let Some(place) = addresses.get(&parent) else {
                continue;
            };
            if place.base == StorageBase::Result {
                // The retaining value may itself be inline inside the returned
                // aggregate. Retain the old allocation through the outgoing
                // root, not through an arbitrary interior byte offset.
                let mut holder = None;
                let all = self.body.proof.exits.iter().all(|exit| {
                    let live = self.physical_snapshot(&exit.state).live;
                    if !live.iter().any(uses) {
                        return true;
                    }
                    let Some(slot) = exit.value else {
                        return false;
                    };
                    let Some(label) = exit.state.bindings.get(&slot) else {
                        return false;
                    };
                    let Some(owner) = exit
                        .state
                        .path
                        .lookup(*label)
                        .and_then(|v| v.owners)
                        .and_then(|v| v.stack.active())
                    else {
                        return false;
                    };
                    let root = owner.tree().address();
                    if !owner.tree().nodes().any(|n| n.address() == parent)
                        || !owner.tree().nodes().any(|n| uses(&n.address()))
                    {
                        return false;
                    }
                    if !addresses
                        .get(&root)
                        .is_some_and(|p| p.base == StorageBase::Result && p.offset == 0)
                    {
                        return false;
                    }
                    holder = Some(root);
                    true
                });
                if all && holder.is_some() {
                    return holder;
                }
            }
            // Supplied inputs and persistent frames already have external
            // storage. Retain the same finite dependency when the saved holder
            // remains present throughout every live use of the dependent.
            if matches!(place.base, StorageBase::Input(_) | StorageBase::StateFrame)
                && self
                    .snapshots
                    .iter()
                    .all(|s| !s.live.iter().any(uses) || s.live.contains(&parent))
            {
                return Some(parent);
            }
            let Some(owner) = reservation_base(place, addresses, &mut BTreeSet::new()) else {
                continue;
            };
            let witness = reservations[owner.0].witness;
            let Some(birth) = self.births.get(&witness) else {
                continue;
            };
            if self.births[&reservations[id.0].witness].local
                && self.births[&reservations[id.0].witness].step < birth.step
            {
                continue;
            }
            if self.snapshots.iter().enumerate().all(|(index, s)| {
                index < birth.step * 2
                    || !s.live.iter().any(uses)
                    || s.live.iter().any(|a| {
                        addresses.get(a).is_some_and(|p| {
                            reservation_base(p, addresses, &mut BTreeSet::new()) == Some(owner)
                        })
                    })
            }) {
                return Some(parent);
            }
        }
        None
    }
}
