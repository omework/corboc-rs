//! Optional drill-down inside memory.addresses. Millions of visits may share
//! one phase, so collect totals locally and write only once per compilation.
use std::{cell::Cell, io::Write, time::Instant};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Phase {
    Reservations,
    Values,
    Dependencies,
    Bounds,
    Coverage,
    Geometry,
    SlotScan,
    BindingIndex,
    BindingHits,
    Roots,
    Descendants,
    RepeatedRoots,
    ComponentStorage,
    Active,
    Initialized,
    Pieces,
    SequenceBounds,
    Holes,
    HoleAvailability,
    HoleMembership,
    Symbols,
    SymbolAvailability,
    SymbolStorage,
    Regions,
}
use Phase::*;
const PHASES: &[Phase] = &[
    Reservations,
    Values,
    Dependencies,
    Bounds,
    Coverage,
    Geometry,
    SlotScan,
    BindingIndex,
    BindingHits,
    Roots,
    Descendants,
    RepeatedRoots,
    ComponentStorage,
    Active,
    Initialized,
    Pieces,
    SequenceBounds,
    Holes,
    HoleAvailability,
    HoleMembership,
    Symbols,
    SymbolAvailability,
    SymbolStorage,
    Regions,
];

#[derive(Default, Clone, Copy)]
struct Total {
    calls: u64,
    inclusive: u128,
    own: u128,
}

#[derive(Default)]
pub(crate) struct AddressProfile {
    enabled: bool,
    totals: [Cell<Total>; PHASES.len()],
    accounted: Cell<u128>,
}

pub(crate) struct Sample<'a> {
    profile: &'a AddressProfile,
    phase: Phase,
    start: Instant,
    previous: u128,
}

impl AddressProfile {
    pub fn new() -> Self {
        Self {
            enabled: super::enabled()
                && std::env::var_os("CORBO_ADDRESS_TIMINGS").is_some_and(|s| s == "1"),
            ..Default::default()
        }
    }

    pub fn start(&self, phase: Phase) -> Option<Sample<'_>> {
        self.enabled.then(|| Sample {
            profile: self,
            phase,
            start: Instant::now(),
            previous: self.accounted.get(),
        })
    }

    pub fn measure<T>(&self, phase: Phase, run: impl FnOnce() -> T) -> T {
        let _sample = self.start(phase);
        run()
    }

    pub fn report(&self) {
        if !self.enabled {
            return;
        }
        let mut output = std::io::stderr().lock();
        for &phase in PHASES {
            let t = self.totals[phase as usize].get();
            let _ = writeln!(
                output,
                "corboc-address\t{phase:?}\t{}\t{}\t{}",
                t.calls, t.inclusive, t.own
            );
        }
    }
}

impl Drop for Sample<'_> {
    fn drop(&mut self) {
        // The builder is sequential. Between entry and exit, only nested
        // samples can add time. Each contributes its exclusive time once.
        let elapsed = self.start.elapsed().as_nanos();
        let children = self.profile.accounted.get() - self.previous;
        let record = &self.profile.totals[self.phase as usize];
        let mut total = record.get();
        total.calls += 1;
        total.inclusive += elapsed;
        total.own += elapsed - children;
        record.set(total);
        self.profile.accounted.set(self.previous + elapsed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_and_repeated_address_queries_are_charged_once() {
        let profile = AddressProfile {
            enabled: true,
            ..Default::default()
        };
        profile.measure(Coverage, || {
            for _ in 0..3 {
                profile.measure(Geometry, || profile.measure(Descendants, || {}));
            }
        });
        let root = profile.totals[Coverage as usize].get();
        let geometry = profile.totals[Geometry as usize].get();
        let descendants = profile.totals[Descendants as usize].get();
        assert_eq!((root.calls, geometry.calls, descendants.calls), (1, 3, 3));
        assert_eq!(root.inclusive, root.own + geometry.inclusive);
        assert_eq!(geometry.inclusive, geometry.own + descendants.inclusive);
        assert_eq!(profile.accounted.get(), root.inclusive);
        assert!(AddressProfile::default().start(Coverage).is_none());
    }
}
