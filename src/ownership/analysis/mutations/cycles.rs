//! Close recursive interfaces over immutable generations. Each generation
//! uses the same local mutation dispatcher and a frozen set of call receipts.
use super::*;
use crate::ownership::recursive_interface::ContractEquations;

pub(super) fn close(
    program: &Program,
    prepared: &mut PreparedOwnership,
    identities: &mut OwnershipIdentities,
    bodies: &mut HashMap<BodyKey, BodyOwnership>,
    recursive: &HashSet<BodyKey>,
    report: &Report<'_>,
) -> Result<(), Vec<OwnershipError>> {
    // A leaf that provably cannot return also cuts off its callers.
    // Only revalidate an edge that actually had a continuing receipt.
    // This includes acyclic loops and nested calls into a closed cycle.
    let mut dirty = true;
    let mut settled = HashSet::new();
    loop {
        if dirty && !recursive.is_empty() {
            solve(program, prepared, identities, bodies, recursive, report)?;
        }
        let stopped = bodies
            .iter()
            .filter(|(_, body)| body.proof.root_returns.is_empty())
            .map(|(key, _)| key.clone())
            .collect::<HashSet<_>>();
        let mut pending = vec![];
        for key in &prepared.keys {
            let proof = &bodies[key].proof;
            if stopped.contains(key) && !recursive.contains(key) {
                let contract = prepared.effects.contracts.entry(key.clone()).or_default();
                contract.guarded_model = Some(proof.clone());
                contract.body_validations = contract.body_validations.max(1);
            }
            if proof
                .calls
                .iter()
                .any(|call| stopped.contains(&call.key) && !call.returns.is_empty())
            {
                pending.push(key.clone());
            }
        }
        if pending.is_empty() {
            return Ok(());
        }
        if !settled.is_subset(&stopped) || stopped.len() == settled.len() {
            return Err(vec![report(
                None,
                None,
                lowering::gap("nonreturn dependencies did not converge"),
            )]);
        }
        settled = stopped;
        dirty = pending.iter().any(|key| recursive.contains(key));
        if dirty {
            for key in recursive {
                let contract = prepared.effects.contracts.get_mut(key).unwrap();
                contract.equation_model = None;
                contract.fixed_point = None;
                if !pending.contains(key) {
                    pending.push(key.clone());
                }
            }
        }
        for key in pending {
            recheck(program, prepared, identities, bodies, &key, report)?;
        }
    }
}

fn recheck(
    program: &Program,
    prepared: &mut PreparedOwnership,
    identities: &mut OwnershipIdentities,
    bodies: &mut HashMap<BodyKey, BodyOwnership>,
    key: &BodyKey,
    report: &Report<'_>,
) -> Result<(), Vec<OwnershipError>> {
    let (effects, local, proof) = local_proof(program, prepared, key, report)?;
    identities.import_body(Arc::new(local)).map_err(|error| {
        vec![report(
            Some(key.declaration),
            None,
            lowering::gap(&format!("invalid equation identity: {error:?}")),
        )]
    })?;
    let contract = prepared.effects.contracts.entry(key.clone()).or_default();
    contract.body_validations = contract.body_validations.max(1) + 1;
    bodies.insert(
        key.clone(),
        BodyOwnership {
            effects,
            proof: Arc::new(proof),
        },
    );
    Ok(())
}

fn solve(
    program: &Program,
    prepared: &mut PreparedOwnership,
    identities: &mut OwnershipIdentities,
    bodies: &mut HashMap<BodyKey, BodyOwnership>,
    recursive: &HashSet<BodyKey>,
    report: &Report<'_>,
) -> Result<(), Vec<OwnershipError>> {
    let keys = prepared
        .keys
        .iter()
        .filter(|key| recursive.contains(*key))
        .cloned()
        .collect::<Vec<_>>();
    let mut equations = ContractEquations::default();
    let mut previous = HashMap::new();
    let mut hypotheses = Arc::new(ContractModels::new());
    for generation in 1..=4096 {
        let mut next = ContractModels::new();
        let mut closed = true;
        for key in &keys {
            let fail = |error| vec![report(Some(key.declaration), Some(key.declaration), error)];
            let body = &bodies[key];
            let relation = equations.relation(&body.proof, identities).map_err(fail)?;
            let fixed = match previous.insert(key.clone(), relation) {
                Some(prior) => equations
                    .closure(&prior, &previous[key], generation)
                    .map_err(fail)?,
                None => None,
            };
            closed &= fixed.as_ref().is_some_and(ContractFixedPoint::is_closed);
            let model = Arc::new(GuardedContractModel {
                generation,
                proof: body.proof.clone(),
                program: body.effects.clone(),
                hypotheses: hypotheses.clone(),
            });
            let contract = prepared.effects.contracts.get_mut(key).unwrap();
            contract.body_validations = contract.body_validations.max(1);
            contract.fixed_point = fixed.map(Arc::new);
            contract.equation_model = Some(model.clone());
            next.insert(key.clone(), model);
        }
        hypotheses = Arc::new(next);
        if closed {
            return Ok(());
        }
        for key in &keys {
            recheck(program, prepared, identities, bodies, key, report)?;
        }
    }
    Err(vec![report(
        None,
        None,
        lowering::gap("recursive contract convergence limit exceeded"),
    )])
}
