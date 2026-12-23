//! Bounded execution of one complete ownership frontier. Each job owns its
//! identity arena, ledger, guard domain and proof publisher. No worker receives
//! Program/AST or a mutable semantic table; the level joins before publication.
use super::*;
use crate::{symbol::SymbolTable, types::TypeTable};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[derive(Debug)]
pub(super) struct IsolatedBodyProof {
    pub code: Arc<CallableEffects>,
    pub identities: Arc<OwnershipIdentities>,
    pub proof: Arc<GuardedBodyProof>,
}

/// Shared by the actual body executor and its overlap/failure tests. Results
/// retain input order independently of completion order. Join every worker,
/// including on panic, before reporting failure or exposing any results.
pub(super) fn run_batch<T: Sync, R: Send>(
    jobs: &[T],
    workers: usize,
    run: impl Fn(&T) -> R + Sync,
) -> Result<Vec<R>, ()> {
    if jobs.is_empty() {
        return Ok(vec![]);
    }
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let handles = (0..workers.max(1).min(jobs.len()))
            .map(|_| {
                let run = &run;
                let next = &next;
                scope.spawn(move || {
                    let mut outcomes = vec![];
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(job) = jobs.get(index) else {
                            break;
                        };
                        outcomes.push((index, run(job)));
                    }
                    outcomes
                })
            })
            .collect::<Vec<_>>();
        let mut results = (0..jobs.len()).map(|_| None).collect::<Vec<_>>();
        let mut failed = false;
        for handle in handles {
            match handle.join() {
                Ok(outcomes) => {
                    for (index, outcome) in outcomes {
                        assert!(results[index].replace(outcome).is_none());
                    }
                }
                Err(_) => failed = true,
            }
        }
        if failed {
            return Err(());
        }
        Ok(results
            .into_iter()
            .map(|result| result.expect("completed level job"))
            .collect())
    })
}

pub(super) fn check_level(
    symbols: &SymbolTable,
    types: &TypeTable,
    shapes: &ShapeTable,
    effects: &EffectTable,
    codes: Vec<Arc<CallableEffects>>,
    workers: usize,
) -> Result<Vec<Result<IsolatedBodyProof, ValidationError>>, ValidationError> {
    // Reserve namespaces in stable frontier order, not worker completion order.
    let jobs = codes
        .into_iter()
        .map(|code| (code, IdentityNamespace::fresh()))
        .collect::<Vec<_>>();
    let parent = crate::timing::parent_context();
    run_batch(&jobs, workers, |(code, namespace)| {
        crate::timing::with_parent(parent, || {
            let _span = crate::timing::Span::new(&format!(
                "ownership.level_body.{}",
                code.key.declaration.index()
            ));
            let mut identities = OwnershipIdentities::in_namespace(*namespace);
            let mut engine = Engine::new(&mut identities, symbols, types);
            let entry = engine.body_entry_parametric_evolving(code, shapes)?;
            let proof = GuardedBodyProof::run_contract_frontier(&mut engine, effects, code, entry)
                .map_err(|error| error.error)?;
            Ok(IsolatedBodyProof {
                code: code.clone(),
                identities: Arc::new(identities),
                proof: Arc::new(proof),
            })
        })
    })
    .map_err(|_| {
        ValidationError::ImplementationGap(
            "ownership level worker panicked; no level results published".into(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;

    #[test]
    fn bounded_level_workers_overlap_and_return_stable_order() {
        let entered = AtomicUsize::new(0);
        let peak = AtomicUsize::new(0);
        let barrier = Barrier::new(2);
        let outputs = run_batch(&[0, 1, 2, 3], 2, |&job| {
            let active = entered.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(active, Ordering::SeqCst);
            if job < 2 {
                barrier.wait();
            }
            entered.fetch_sub(1, Ordering::SeqCst);
            job * 10
        })
        .unwrap();
        assert_eq!(outputs, vec![0, 10, 20, 30]);
        assert_eq!(peak.load(Ordering::SeqCst), 2);
        assert_eq!(entered.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn failed_workers_are_joined_and_cannot_expose_a_partial_level() {
        let ended = AtomicUsize::new(0);
        let barrier = Barrier::new(2);
        let outcome = run_batch(&[0, 1], 2, |&job| {
            barrier.wait();
            if job == 0 {
                panic!("deliberate private worker failure");
            }
            ended.fetch_add(1, Ordering::SeqCst);
            job
        });
        assert!(outcome.is_err());
        assert_eq!(ended.load(Ordering::SeqCst), 1);
        assert_eq!(run_batch(&[1, 2], 1, |x| *x).unwrap(), vec![1, 2]);
        assert!(run_batch::<u8, u8>(&[], 0, |x| *x).unwrap().is_empty());
    }
}
