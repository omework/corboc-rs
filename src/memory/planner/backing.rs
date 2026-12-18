use super::*;

impl Pass<'_> {
    pub(super) fn plan_regions(
        &self,
        sites: &[AllocationSite],
        reservations: &mut Vec<Reservation>,
        addresses: &BTreeMap<AddressId, StoragePlace>,
        entry: &mut Vec<MemoryEvent>,
        steps: &mut [StepPlan],
        cancellations: &mut [CancellationPlan],
    ) -> Result<Vec<BackingRegion>, MemoryErrorKind> {
        let values = reservations.clone();
        let mut regions: Vec<BackingRegion> = vec![];
        for r in &values {
            let Some(crate::types::Type::Sequence(element)) =
                self.program.types().get(sites[r.site.0].key.ty)
            else {
                continue;
            };
            if self
                .info
                .identities()
                .address(r.witness)
                .and_then(|a| a.parent)
                .is_some_and(|(parent, component)| {
                    matches!(component, Component::Interval(..) | Component::Selected(_))
                        && self
                            .info
                            .identities()
                            .address(parent)
                            .is_some_and(|p| p.ty == sites[r.site.0].key.ty)
                })
            {
                continue;
            }
            if let Some(region) = regions
                .iter_mut()
                .find(|region| region.descriptor == r.place)
            {
                if region
                    .descriptors
                    .iter()
                    .any(|&a| self.co_live(a, r.witness))
                {
                    return Err(MemoryErrorKind::ConflictingDestination(r.witness));
                }
                region.descriptors.push(r.witness);
                continue;
            }
            let element_cell = if matches!(
                self.program.types().get(*element),
                Some(crate::types::Type::Builtin(crate::ast::BuiltinTypeKind::U8))
            ) {
                self.layout(*element)?
            } else {
                regions::cell_layout(self.layout(*element)?, self.layouts.abi)?
            };
            let local = self.region_policies.get(&r.witness).copied();
            let (place, scope, owner, point, policy) = match r.place.base {
                StorageBase::Result | StorageBase::StateFrame | StorageBase::Attached(_) => {
                    let fallback = self
                        .policies
                        .global(self.program, self.body.effects.parameter_scope)
                        .and_then(|g| g.region_size);
                    (
                        StoragePlace {
                            base: StorageBase::Attached(ReservationId(reservations.len())),
                            offset: 0,
                        },
                        None,
                        None,
                        ReservationPoint::CallerResult,
                        local
                            .map(RegionCapacity::Fixed)
                            .unwrap_or(RegionCapacity::Inherited { fallback }),
                    )
                }
                _ => {
                    let anchor = reservation_base(&r.place, addresses, &mut BTreeSet::new())
                        .ok_or(MemoryErrorKind::UnresolvedEscape(r.witness))?;
                    let allocation = &values[anchor.0];
                    let node = sites[allocation.site.0].key.node;
                    let setting = local
                        .or_else(|| {
                            self.policies
                                .at(self.program, self.births[&r.witness].key.node)
                        })
                        .or_else(|| self.policies.at(self.program, node))
                        .ok_or(MemoryErrorKind::RegionCapacityRequired(node))?;
                    (
                        StoragePlace {
                            base: StorageBase::Reservation(ReservationId(reservations.len())),
                            offset: 0,
                        },
                        allocation.scope,
                        Some(anchor),
                        allocation.point.clone(),
                        RegionCapacity::Fixed(setting),
                    )
                }
            };
            let id = ReservationId(reservations.len());
            let size = AddressSize::Capacity(policy);
            let tail = element_cell.charge();
            let layout = guarded_layout(&size, element_cell.align, tail)?;
            reservations.push(Reservation {
                id,
                site: r.site,
                witness: r.witness,
                address: MemoryAddressId(id.0),
                calls: r.calls.clone(),
                kind: ReservationKind::Backing {
                    descriptor: r.witness,
                },
                layout,
                size,
                alignment: element_cell.align,
                forbidden_tail: tail,
                owner,
                holder: Some(r.place.clone()),
                scope,
                place,
                point,
                direct: false,
            });
            regions.push(BackingRegion {
                reservation: id,
                site: r.site,
                descriptors: vec![r.witness],
                descriptor: r.place.clone(),
                element: *element,
                element_cell,
            });
        }
        for region in &regions {
            let mut explicit = None;
            for address in &region.descriptors {
                if let Some(setting) = self.region_policies.get(address) {
                    if explicit.is_some_and(|p: CapacitySetting| p.bytes != setting.bytes) {
                        return Err(MemoryErrorKind::IncompatiblePlacement(
                            "one output destination has incompatible region capacities".into(),
                        ));
                    }
                    explicit = Some(*setting);
                }
            }
            if let Some(setting) = explicit {
                let allocation = &mut reservations[region.reservation.0];
                allocation.size = AddressSize::Capacity(RegionCapacity::Fixed(setting));
                allocation.layout = guarded_layout(
                    &allocation.size,
                    allocation.alignment,
                    allocation.forbidden_tail,
                )?;
            }
        }
        expand_owned_events(entry, reservations);
        for step in steps {
            expand_owned_events(&mut step.events, reservations);
        }
        for cancellation in cancellations {
            expand_owned_events(&mut cancellation.events, reservations);
        }
        Ok(regions)
    }
}

pub(super) fn guarded_layout(
    size: &AddressSize,
    align: u64,
    tail: u64,
) -> Result<Option<Layout>, MemoryErrorKind> {
    size.fixed()
        .map(|n| {
            Ok(Layout {
                size: Layout::align_up(
                    n.checked_add(tail).ok_or(MemoryErrorKind::Overflow)?,
                    align,
                )?,
                align,
            })
        })
        .transpose()
}

/// Shared owned-reservation dependency expansion; no region-specific events.
pub(super) fn expand_owned_events(events: &mut Vec<MemoryEvent>, reservations: &[Reservation]) {
    fn children(
        id: ReservationId,
        reservations: &[Reservation],
        reserve: bool,
        out: &mut Vec<MemoryEvent>,
    ) {
        let mut owned: Vec<_> = reservations
            .iter()
            .filter(|r| r.owner == Some(id))
            .collect();
        if !reserve {
            owned.reverse();
        }
        for r in owned {
            if reserve {
                out.push(MemoryEvent::Reserve(r.id));
            }
            children(r.id, reservations, reserve, out);
            if !reserve {
                out.push(MemoryEvent::Release(r.id));
            }
        }
    }
    let mut expanded = vec![];
    for event in events.drain(..) {
        match event {
            MemoryEvent::Reserve(id) => {
                expanded.push(MemoryEvent::Reserve(id));
                children(id, reservations, true, &mut expanded);
            }
            MemoryEvent::Release(id) => {
                children(id, reservations, false, &mut expanded);
                expanded.push(MemoryEvent::Release(id));
            }
            MemoryEvent::Reset { scope, mut dead } => {
                for r in reservations {
                    if r.scope == Some(scope) && r.owner.is_some() && !dead.contains(&r.id) {
                        dead.push(r.id);
                    }
                }
                expanded.push(MemoryEvent::Reset { scope, dead });
            }
            _ => expanded.push(event),
        }
    }
    *events = expanded;
}
