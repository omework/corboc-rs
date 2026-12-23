//! Level barriers and callable proof dependencies. This worklist never enters
//! a body, executes a primitive, or stores an ownership environment. A drained
//! worklist is not a discharged contract/finalizer proof.
use super::*;
use crate::{Program, ast::NodeId, body_typer::BodyKey, types::TypeTable};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallableDependency {
    pub caller: BodyKey,
    /// Boundary effects may invoke cleanup from another declaration's saved
    /// coordinates while checking the caller. Keep that origin separately.
    pub origin: BodyKey,
    pub callee: BodyKey,
    /// Original call/cleanup invocation, not a replay or schedule ordinal.
    pub node: NodeId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LevelError {
    UnknownCallable(BodyKey),
    OutsideFrontier(BodyKey),
    AlreadyChecked(BodyKey),
    ForeignBodyProof { expected: BodyKey, actual: BodyKey },
    IncompleteFrontier(Vec<BodyKey>),
    ReachableFrontierPending,
    ExpandedBodyProof(BodyKey),
}

/// Scheduling control and dependency identities only. Current ownership belongs
/// to the shared kernel; completed immutable body proofs belong to the analyzer.
#[derive(Debug)]
pub struct CallableLevels {
    known: HashSet<BodyKey>,
    scheduled: HashSet<BodyKey>,
    checked: HashSet<BodyKey>,
    levels: HashMap<BodyKey, usize>,
    current: Vec<BodyKey>,
    next: Vec<BodyKey>,
    dependencies: Vec<CallableDependency>,
    level: usize,
}

fn sort(keys: &mut [BodyKey]) {
    keys.sort_by(|a, b| {
        a.declaration
            .cmp(&b.declaration)
            .then(a.arguments.cmp(&b.arguments))
    });
}

impl CallableLevels {
    pub fn new(
        known: impl IntoIterator<Item = BodyKey>,
        roots: impl IntoIterator<Item = BodyKey>,
    ) -> Result<Self, LevelError> {
        let known: HashSet<_> = known.into_iter().collect();
        let mut scheduled = HashSet::new();
        let mut current = vec![];
        for root in roots {
            if !known.contains(&root) {
                return Err(LevelError::UnknownCallable(root));
            }
            if scheduled.insert(root.clone()) {
                current.push(root);
            }
        }
        sort(&mut current);
        let levels = current.iter().cloned().map(|key| (key, 0)).collect();
        Ok(Self {
            known,
            scheduled,
            checked: HashSet::new(),
            levels,
            current,
            next: vec![],
            dependencies: vec![],
            level: 0,
        })
    }
    pub fn level(&self) -> usize {
        self.level
    }
    pub fn frontier(&self) -> &[BodyKey] {
        &self.current
    }
    pub fn body_level(&self, key: &BodyKey) -> Option<usize> {
        self.levels.get(key).copied()
    }
    pub fn dependencies(&self) -> &[CallableDependency] {
        &self.dependencies
    }

    /// Applying a contract only collects its body. The next frontier cannot be
    /// exposed for checking until every body in this frontier has completed.
    pub fn collect(&mut self, dependency: CallableDependency) -> Result<(), LevelError> {
        self.collect_state_callee(&dependency.caller, &dependency.callee)?;
        // Deduplicate body work, never the individual call proof obligations.
        self.dependencies.push(dependency);
        Ok(())
    }
    /// State-only scheduling retains work keys, not per-call proof records.
    pub(super) fn collect_state_callee(
        &mut self,
        caller: &BodyKey,
        callee: &BodyKey,
    ) -> Result<(), LevelError> {
        self.require_current(caller)?;
        if !self.known.contains(callee) {
            return Err(LevelError::UnknownCallable(callee.clone()));
        }
        if self.scheduled.insert(callee.clone()) {
            self.levels.insert(callee.clone(), self.level + 1);
            self.next.push(callee.clone());
        }
        Ok(())
    }
    pub(super) fn complete_state_body(
        &mut self,
        body: &StateBodyValidation,
    ) -> Result<(), LevelError> {
        self.require_current(&body.key)?;
        self.checked.insert(body.key.clone());
        Ok(())
    }
    fn require_current(&self, key: &BodyKey) -> Result<(), LevelError> {
        if !self.current.contains(key) {
            return Err(LevelError::OutsideFrontier(key.clone()));
        }
        if self.checked.contains(key) {
            return Err(LevelError::AlreadyChecked(key.clone()));
        }
        Ok(())
    }
    pub fn complete_body(
        &mut self,
        key: &BodyKey,
        proof: &GuardedBodyProof,
    ) -> Result<(), LevelError> {
        self.require_current(key)?;
        if proof.key != *key {
            return Err(LevelError::ForeignBodyProof {
                expected: key.clone(),
                actual: proof.key.clone(),
            });
        }
        if !proof.contract_frontier {
            return Err(LevelError::ExpandedBodyProof(key.clone()));
        }
        self.checked.insert(key.clone());
        Ok(())
    }
    /// No callable body is invoked here. Each ready frontier can be validated
    /// independently under its saved contract assumptions.
    pub fn advance(&mut self) -> Result<bool, LevelError> {
        let missing: Vec<_> = self
            .current
            .iter()
            .filter(|key| !self.checked.contains(*key))
            .cloned()
            .collect();
        if !missing.is_empty() {
            return Err(LevelError::IncompleteFrontier(missing));
        }
        if self.next.is_empty() {
            self.current.clear();
            return Ok(false);
        }
        self.level += 1;
        self.current = std::mem::take(&mut self.next);
        sort(&mut self.current);
        Ok(true)
    }
    /// Preserve the existing check of concrete declarations not reached from
    /// main. This is a separate root frontier after main's reachable work, not
    /// permission to schedule callees early or omit unused invalid bodies.
    pub fn seed_remaining(&mut self) -> Result<bool, LevelError> {
        if !self.current.is_empty() || !self.next.is_empty() {
            return Err(LevelError::ReachableFrontierPending);
        }
        let mut remaining: Vec<_> = self.known.difference(&self.scheduled).cloned().collect();
        if remaining.is_empty() {
            return Ok(false);
        }
        sort(&mut remaining);
        self.level += 1;
        for key in &remaining {
            self.scheduled.insert(key.clone());
            self.levels.insert(key.clone(), self.level);
        }
        self.current = remaining;
        Ok(true)
    }
    pub fn all_bodies_checked(&self) -> bool {
        self.checked.len() == self.known.len() && self.current.is_empty() && self.next.is_empty()
    }
    pub(super) fn error(error: LevelError) -> ValidationError {
        ValidationError::ImplementationGap(format!("callable level schedule: {error:?}"))
    }
}

/// A draft cannot stand in for OwnershipInfo. All called assumptions, recursive
/// equations and finalizers still have to discharge before public publication.
#[derive(Debug)]
pub(super) struct LevelDraft {
    pub schedule: CallableLevels,
    pub bodies: HashMap<BodyKey, BodyOwnership>,
    pub call_bindings: Vec<CallProofBinding>,
}
#[derive(Debug)]
pub(super) struct LevelFailure {
    pub level: usize,
    pub body: BodyKey,
    pub error: ValidationError,
}
impl LevelDraft {
    pub fn roots(program: &Program, keys: &[BodyKey]) -> Vec<BodyKey> {
        if let Some(symbol) = program
            .symbols()
            .lookup(
                program.entry_scope().unwrap_or(program.root_scope()),
                "main",
            )
            .and_then(|id| program.symbols().symbol(id))
        {
            if let Some(key) = keys
                .iter()
                .find(|key| key.declaration == symbol.declaration && key.arguments.is_empty())
            {
                return vec![key.clone()];
            }
        }
        // A library/check-only source still checks all its concrete declarations.
        keys.to_vec()
    }
    pub fn check(
        program: &Program,
        types: &mut TypeTable,
        shapes: &mut ShapeTable,
        identities: &mut OwnershipIdentities,
        effects: &mut EffectTable,
        keys: &[BodyKey],
    ) -> Result<Self, LevelFailure> {
        Self::check_with_workers(
            program,
            types,
            shapes,
            identities,
            effects,
            keys,
            std::thread::available_parallelism().map_or(1, |count| count.get()),
        )
    }

    pub fn check_with_workers(
        program: &Program,
        types: &mut TypeTable,
        shapes: &mut ShapeTable,
        identities: &mut OwnershipIdentities,
        effects: &mut EffectTable,
        keys: &[BodyKey],
        workers: usize,
    ) -> Result<Self, LevelFailure> {
        let roots = Self::roots(program, keys);
        let mut schedule = CallableLevels::new(keys.iter().cloned(), roots)
            .expect("roots selected from known saved callable identities");
        let mut bodies = HashMap::new();
        loop {
            let _level = crate::timing::Span::new(&format!("ownership.level.{}", schedule.level()));
            let assumptions = effects.clone();
            let frontier = schedule.frontier().to_vec();
            let mut codes = vec![];
            // Resolve all required schemas before workers borrow the immutable
            // semantic tables. Body execution itself never runs ShapeBuilder.
            for key in &frontier {
                let code = assumptions
                    .entries
                    .get(key)
                    .cloned()
                    .ok_or_else(|| LevelFailure {
                        level: schedule.level(),
                        body: key.clone(),
                        error: CallableLevels::error(LevelError::UnknownCallable(key.clone())),
                    })?;
                super::analysis::prepare_body_schemas(program, types, shapes, &code).map_err(
                    |error| LevelFailure {
                        level: schedule.level(),
                        body: key.clone(),
                        error,
                    },
                )?;
                codes.push(code);
            }
            let outcomes = super::level_workers::check_level(
                program.symbols(),
                types,
                shapes,
                &assumptions,
                codes,
                workers,
            )
            .map_err(|error| LevelFailure {
                level: schedule.level(),
                body: frontier[0].clone(),
                error,
            })?;
            let mut successful = vec![];
            // All workers have joined. Reject errors in stable BodyKey order;
            // none of this level's private identities/proofs has been imported.
            for (key, outcome) in frontier.iter().zip(outcomes) {
                let body = outcome.map_err(|error| LevelFailure {
                    level: schedule.level(),
                    body: key.clone(),
                    error,
                })?;
                successful.push(body);
            }
            for body in &successful {
                identities
                    .import_body(body.identities.clone())
                    .map_err(|error| LevelFailure {
                        level: schedule.level(),
                        body: body.code.key.clone(),
                        error: ValidationError::ImplementationGap(format!(
                            "invalid body identity publication: {error:?}"
                        )),
                    })?;
            }
            for body in successful {
                let key = body.code.key.clone();
                let code = body.code;
                let proof = body.proof;
                let result = (|| {
                    for dependency in &proof.collected {
                        schedule
                            .collect(dependency.clone())
                            .map_err(CallableLevels::error)?;
                    }
                    let contract = effects.contracts.get_mut(&key).ok_or_else(|| {
                        ValidationError::ImplementationGap(
                            "missing saved callable contract declaration".into(),
                        )
                    })?;
                    contract.return_proof =
                        super::return_contract::verify(&proof, &code, identities)?.map(Arc::new);
                    contract.body_validations += 1;
                    contract.absorb(&proof, identities, &code, types, &assumptions)?;
                    schedule
                        .complete_body(&key, &proof)
                        .map_err(CallableLevels::error)?;
                    bodies.insert(
                        key.clone(),
                        BodyOwnership {
                            effects: code,
                            proof,
                        },
                    );
                    Ok(())
                })();
                if let Err(error) = result {
                    return Err(LevelFailure {
                        level: schedule.level(),
                        body: key,
                        error,
                    });
                }
            }
            effects.generate_finalizers(shapes);
            if !schedule.advance().map_err(|error| LevelFailure {
                level: schedule.level(),
                body: keys.first().cloned().expect("nonempty scheduled frontier"),
                error: CallableLevels::error(error),
            })? && !schedule.seed_remaining().map_err(|error| LevelFailure {
                level: schedule.level(),
                body: keys.first().cloned().expect("nonempty scheduled frontier"),
                error: CallableLevels::error(error),
            })? {
                break;
            }
        }
        let mut ordered = bodies.keys().cloned().collect::<Vec<_>>();
        sort(&mut ordered);
        let mut call_bindings = vec![];
        for key in ordered {
            let body = &bodies[&key];
            for (index, call) in body.proof.calls.iter().enumerate() {
                let declaration = &effects.entries[&call.key];
                call_bindings.push(
                    CallProofBinding::record(&body.proof, index, declaration).map_err(|error| {
                        LevelFailure {
                            level: schedule.body_level(&key).unwrap(),
                            body: key.clone(),
                            error,
                        }
                    })?,
                );
            }
        }
        Ok(Self {
            schedule,
            bodies,
            call_bindings,
        })
    }

    pub fn discharge_call_bindings(
        &self,
        effects: &EffectTable,
        identities: &OwnershipIdentities,
    ) -> Result<Vec<ResolvedCallProofBinding>, ValidationError> {
        self.discharge_calls(effects)?;
        if self.call_bindings.len()
            != self
                .bodies
                .values()
                .map(|body| body.proof.calls.len())
                .sum::<usize>()
        {
            return Err(ValidationError::ImplementationGap(
                "missing per-invocation proof bindings".into(),
            ));
        }
        let mut seen = HashSet::new();
        for binding in &self.call_bindings {
            if !seen.insert((binding.caller.clone(), binding.invocation)) {
                return Err(ValidationError::ImplementationGap(
                    "duplicate per-invocation proof binding".into(),
                ));
            }
        }
        self.call_bindings
            .iter()
            .map(|binding| {
                let caller = self.bodies.get(&binding.caller).ok_or_else(|| {
                    ValidationError::ImplementationGap("missing caller body proof".into())
                })?;
                let callee = self.bodies.get(&binding.callee).ok_or_else(|| {
                    ValidationError::ImplementationGap("missing callee body proof".into())
                })?;
                let resolved =
                    binding.resolve(&caller.proof, &callee.proof, &callee.effects, identities)?;
                let contract = effects.contract(&binding.callee).ok_or_else(|| {
                    ValidationError::ImplementationGap("missing callee access requirements".into())
                })?;
                resolved.check_requirements(&caller.proof, contract, identities)?;
                Ok(resolved)
            })
            .collect()
    }
    pub fn discharge_calls(&self, effects: &EffectTable) -> Result<(), ValidationError> {
        if !self.schedule.all_bodies_checked() {
            return Err(ValidationError::ImplementationGap(
                "callable level draft has unchecked bodies".into(),
            ));
        }
        for body in self.bodies.values() {
            for call in &body.proof.calls {
                let assumed = call.state_function_assumption.as_ref().ok_or_else(|| {
                    ValidationError::ImplementationGap(
                        "level proof contains a call without a saved contract assumption".into(),
                    )
                })?;
                let proved = effects
                    .contract(&call.key)
                    .and_then(|contract| contract.state_function.as_ref())
                    .ok_or_else(|| {
                        ValidationError::ImplementationGap(format!(
                            "undischarged callable contract {:?} at {:?}",
                            call.key, call.source.node
                        ))
                    })?;
                if !std::ptr::eq(proved.function(), assumed.as_ref())
                    || self
                        .bodies
                        .get(&call.key)
                        .is_none_or(|callee| !Arc::ptr_eq(&callee.proof, proved.proof()))
                {
                    return Err(ValidationError::ImplementationGap(
                        "callable assumption has a foreign body proof".into(),
                    ));
                }
            }
        }
        for contract in effects
            .contracts
            .values()
            .filter(|contract| contract.recursive)
        {
            if !contract
                .fixed_point
                .as_ref()
                .is_some_and(|fixed| fixed.is_closed())
            {
                return Err(ValidationError::ImplementationGap(
                    "recursive level dependency lacks its discharged interface certificate".into(),
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(index: usize) -> BodyKey {
        BodyKey {
            declaration: NodeId::new(index),
            arguments: vec![],
        }
    }
    fn edge(a: usize, b: usize, at: usize) -> CallableDependency {
        CallableDependency {
            caller: key(a),
            origin: key(a),
            callee: key(b),
            node: NodeId::new(at),
        }
    }
    // Scheduler-only completion. Production completion requires a matching
    // successful local proof via complete_body; no fixture stands in for it.
    fn finish(queue: &mut CallableLevels, index: usize) {
        queue.checked.insert(key(index));
    }

    #[test]
    fn eight_callees_wait_until_the_entire_parent_level_finishes() {
        let mut queue = CallableLevels::new((0..10).map(key), [key(0)]).unwrap();
        for child in 1..=8 {
            queue.collect(edge(0, child, 100 + child)).unwrap();
        }
        assert_eq!(queue.frontier(), &[key(0)]);
        assert!(matches!(
            queue.advance(),
            Err(LevelError::IncompleteFrontier(_))
        ));
        finish(&mut queue, 0);
        assert!(queue.advance().unwrap());
        assert_eq!(queue.level(), 1);
        assert_eq!(queue.frontier(), &(1..=8).map(key).collect::<Vec<_>>());
        queue.collect(edge(1, 9, 200)).unwrap();
        finish(&mut queue, 1);
        assert!(matches!(
            queue.advance(),
            Err(LevelError::IncompleteFrontier(_))
        ));
        for child in 2..=8 {
            finish(&mut queue, child);
        }
        assert!(queue.advance().unwrap());
        assert_eq!(queue.frontier(), &[key(9)]);
        assert_eq!(queue.level(), 2);
    }
    #[test]
    fn diamonds_and_cycles_share_body_work_without_losing_call_obligations() {
        let mut queue = CallableLevels::new((0..4).map(key), [key(0)]).unwrap();
        queue.collect(edge(0, 1, 100)).unwrap();
        queue.collect(edge(0, 2, 101)).unwrap();
        finish(&mut queue, 0);
        queue.advance().unwrap();
        queue.collect(edge(1, 3, 102)).unwrap();
        queue.collect(edge(2, 3, 103)).unwrap();
        queue.collect(edge(2, 0, 104)).unwrap();
        finish(&mut queue, 1);
        finish(&mut queue, 2);
        queue.advance().unwrap();
        assert_eq!(queue.frontier(), &[key(3)]);
        queue.collect(edge(3, 3, 105)).unwrap();
        finish(&mut queue, 3);
        assert!(!queue.advance().unwrap());
        assert!(queue.all_bodies_checked());
        assert_eq!(queue.dependencies().len(), 6);
        assert_eq!(queue.body_level(&key(0)), Some(0));
    }
    #[test]
    fn unfinished_levels_unknown_callees_and_late_collection_cannot_advance() {
        let mut queue = CallableLevels::new((0..3).map(key), [key(0)]).unwrap();
        assert_eq!(
            queue.collect(edge(0, 99, 100)),
            Err(LevelError::UnknownCallable(key(99)))
        );
        assert!(queue.dependencies().is_empty());
        assert_eq!(
            queue.seed_remaining(),
            Err(LevelError::ReachableFrontierPending)
        );
        finish(&mut queue, 0);
        assert_eq!(
            queue.collect(edge(0, 1, 100)),
            Err(LevelError::AlreadyChecked(key(0)))
        );
        assert!(!queue.advance().unwrap());
        assert!(!queue.all_bodies_checked());
        assert!(queue.seed_remaining().unwrap());
        assert_eq!(queue.frontier(), &[key(1), key(2)]);
        assert_eq!(
            queue.collect(edge(0, 1, 101)),
            Err(LevelError::OutsideFrontier(key(0)))
        );
    }
}

#[cfg(test)]
#[path = "level_tests.rs"]
mod source_tests;
