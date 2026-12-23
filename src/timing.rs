//! Opt-in wall-clock observations of the existing pipeline, never semantic state.
//! Records go to stderr only with CORBO_TIMINGS=1. IDs/parents let consumers
//! distinguish inclusive stage durations from self time without double counting.
pub(crate) mod addresses;
use std::{
    cell::RefCell,
    io::Write,
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

static ENABLED: OnceLock<bool> = OnceLock::new();
static ORIGIN: OnceLock<Instant> = OnceLock::new();
static NEXT: AtomicU64 = AtomicU64::new(1);
thread_local! {
    static STACK: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

pub(crate) struct Span(Option<(u64, Instant)>);
#[derive(Clone, Copy)]
pub(crate) struct ParentContext(Option<u64>);
pub(crate) fn parent_context() -> ParentContext {
    ParentContext(STACK.with(|stack| stack.borrow().last().copied()))
}
pub(crate) fn with_parent<T>(parent: ParentContext, run: impl FnOnce() -> T) -> T {
    struct Inherited(Option<u64>);
    impl Drop for Inherited {
        fn drop(&mut self) {
            if let Some(parent) = self.0 {
                STACK.with(|stack| assert_eq!(stack.borrow_mut().pop(), Some(parent)));
            }
        }
    }
    if let Some(parent) = parent.0 {
        STACK.with(|stack| {
            assert!(
                stack.borrow().is_empty(),
                "worker timing context must be isolated"
            );
            stack.borrow_mut().push(parent);
        });
    }
    let _inherited = Inherited(parent.0);
    run()
}
pub(crate) fn enabled() -> bool {
    *ENABLED.get_or_init(|| std::env::var_os("CORBO_TIMINGS").is_some_and(|s| s == "1"))
}
impl Span {
    pub(crate) fn new(stage: &str) -> Self {
        if !enabled() {
            return Self(None);
        }
        let origin = ORIGIN.get_or_init(Instant::now);
        let start = Instant::now();
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let parent = STACK.with(|stack| {
            let mut stack = stack.borrow_mut();
            let parent = stack.last().copied().unwrap_or(0);
            stack.push(id);
            parent
        });
        // A broken diagnostic stream must not turn a successful compilation into
        // a failure. The record begins before work, so a failed stage is visible.
        let _ = writeln!(
            std::io::stderr().lock(),
            "corboc-timing\tbegin\t{id}\t{parent}\t{stage}\t{}",
            start.duration_since(*origin).as_nanos()
        );
        Self(Some((id, start)))
    }
}
impl Drop for Span {
    fn drop(&mut self) {
        if let Some((id, start)) = self.0 {
            let elapsed = start.elapsed().as_nanos();
            STACK.with(|stack| {
                let popped = stack.borrow_mut().pop();
                debug_assert_eq!(popped, Some(id));
            });
            let _ = writeln!(
                std::io::stderr().lock(),
                "corboc-timing\tend\t{id}\t{elapsed}"
            );
        }
    }
}
pub(crate) fn measure<T>(stage: &str, action: impl FnOnce() -> T) -> T {
    let _span = Span::new(stage);
    action()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_parent_context_is_isolated_and_unwound_on_failure() {
        let parent = ParentContext(Some(73));
        std::thread::scope(|scope| {
            let handle = scope.spawn(move || {
                assert_eq!(parent_context().0, None);
                with_parent(parent, || assert_eq!(parent_context().0, Some(73)));
                assert_eq!(parent_context().0, None);
                let failed = std::panic::catch_unwind(|| {
                    with_parent(parent, || {
                        assert_eq!(parent_context().0, Some(73));
                        panic!("deliberate worker timing failure");
                    })
                });
                assert!(failed.is_err());
                assert_eq!(parent_context().0, None);
            });
            handle.join().unwrap();
        });
        with_parent(ParentContext(None), || assert_eq!(parent_context().0, None));
    }
}
