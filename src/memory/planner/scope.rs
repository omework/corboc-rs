//! Scope-local reservation planning. The mark is symbolic until a concrete
//! activation runs. Values keep the full StoragePlace in the shared address
//! table. The inverse index here makes a reset check proportional to the
//! positions charged to the exiting frame rather than the whole body.
use super::*;

#[derive(Default)]
struct MemoryScopeState {
    reservations: Vec<ReservationId>,
    at_entry: Vec<ReservationId>,
}

pub(super) struct ScopeStack<'a> {
    reservations: &'a [Reservation],
    scopes: BTreeMap<ScopeInstance, MemoryScopeState>,
    members: Vec<Vec<AddressId>>,
    positions: HashMap<AddressId, ReservationId>,
    born: HashMap<usize, Vec<ReservationId>>,
    construction: HashMap<usize, Vec<ReservationId>>,
}

impl<'a> ScopeStack<'a> {
    pub(super) fn new(
        pass: &Pass<'_>,
        reservations: &'a [Reservation],
        addresses: &BTreeMap<AddressId, StoragePlace>,
    ) -> Self {
        let mut state = Self {
            reservations,
            scopes: BTreeMap::new(),
            members: vec![vec![]; reservations.len()],
            construction: HashMap::new(),
            positions: HashMap::new(),
            born: HashMap::new(),
        };
        for (&address, place) in addresses {
            if let Some(id) = reservation_base(place, addresses, &mut BTreeSet::new()) {
                state.members[id.0].push(address);
                state.positions.insert(address, id);
            }
        }
        let mut sites = BTreeMap::<SiteId, BTreeSet<usize>>::new();
        let mut invocations = HashMap::<_, BTreeSet<usize>>::new();
        for r in reservations {
            let b = &pass.births[&r.witness];
            sites.entry(r.site).or_default().insert(b.step);
            if let Some(frame) = b.call_frame {
                invocations
                    .entry((frame, &b.key, &b.calls))
                    .or_default()
                    .insert(b.step);
            }
        }
        for r in reservations {
            if r.place.base != StorageBase::Reservation(r.id) {
                continue;
            }
            if let Some(frame) = r.scope {
                let scope = state.scopes.entry(frame).or_default();
                scope.reservations.push(r.id);
                if matches!(r.point, ReservationPoint::ScopeEntry(_)) && r.owner.is_none() {
                    scope.at_entry.push(r.id);
                }
            }
            if r.owner.is_some() {
                continue;
            }
            let b = &pass.births[&r.witness];
            state.born.entry(b.step).or_default().push(r.id);
            match r.point {
                ReservationPoint::AtConstruction => {
                    if let Some(frame) = b.call_frame {
                        for &step in &invocations[&(frame, &b.key, &b.calls)] {
                            state.construction.entry(step).or_default().push(r.id);
                        }
                    } else {
                        state.construction.entry(b.step).or_default().push(r.id);
                    }
                }
                ReservationPoint::BeforeSite(site) => {
                    for &step in sites.get(&site).into_iter().flatten() {
                        state.construction.entry(step).or_default().push(r.id);
                    }
                }
                ReservationPoint::ScopeEntry(_) | ReservationPoint::CallerResult => {}
            }
        }
        state
    }

    pub(super) fn enter(&self, scope: ScopeInstance, events: &mut Vec<MemoryEvent>) {
        events.push(MemoryEvent::Enter(scope));
        if let Some(state) = self.scopes.get(&scope) {
            events.extend(state.at_entry.iter().copied().map(MemoryEvent::Reserve));
        }
    }

    pub(super) fn reserve_at(&self, step: usize, events: &mut Vec<MemoryEvent>) {
        if let Some(ids) = self.construction.get(&step) {
            events.extend(ids.iter().copied().map(MemoryEvent::Reserve));
        }
    }

    /// The same operation settles a normal edge, early return or cancellation.
    /// The activation chain is provided by the saved path, so no work performed
    /// on another outgoing branch can change the positions visible here.
    pub(super) fn settle(
        &self,
        pass: &Pass<'_>,
        before: StoragePointId,
        after: StoragePointId,
        created: Option<usize>,
        events: &mut Vec<MemoryEvent>,
    ) -> Result<(), MemoryErrorKind> {
        // Every newly dead root either had a live member at the start
        // of this edge or was created and ended within this instruction.
        let mut touched = pass
            .observations
            .touched(before, after)
            .filter_map(|a| self.positions.get(&a).copied())
            .collect::<BTreeSet<_>>();
        if let Some(ids) = created.and_then(|step| self.born.get(&step)) {
            touched.extend(ids);
        }
        for id in touched {
            let r = &self.reservations[id.0];
            if r.owner.is_some() || r.place.base != StorageBase::Reservation(r.id) {
                continue;
            }
            let positions = &self.members[r.id.0];
            if (created == Some(pass.births[&r.witness].step)
                || pass.any_live_at(before, positions))
                && !pass.any_live_at(after, positions)
            {
                events.push(MemoryEvent::Release(r.id));
            }
        }
        let remaining = pass.observations.frames(after);
        for scope in pass.observations.frames(before).into_iter().rev() {
            if remaining.contains(&scope) {
                continue;
            }
            let dead = self
                .scopes
                .get(&scope)
                .map(|s| s.reservations.clone())
                .unwrap_or_default();
            for id in &dead {
                if pass.any_live_at(after, &self.members[id.0]) {
                    return Err(MemoryErrorKind::UnresolvedEscape(
                        self.reservations[id.0].witness,
                    ));
                }
            }
            events.push(MemoryEvent::Reset { scope, dead });
        }
        Ok(())
    }
}
