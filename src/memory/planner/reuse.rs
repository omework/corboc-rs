//! Finite repeated-call storage from saved CFG edge states. This does not run
//! ownership analysis or identify generations by a bounded execution sample.
use super::*;

impl Pass<'_> {
    pub(super) fn reuse_proof(&self, site: &SiteKey) -> Option<RepeatReuseProof> {
        if let Some(proof) = self.reuse_proofs.borrow().get(site) {
            return proof.clone();
        }
        let proof = prove(self.info, site);
        self.reuse_proofs
            .borrow_mut()
            .insert(site.clone(), proof.clone());
        proof
    }
}

impl Pass<'_> {
    pub(super) fn reuse_external_slots(
        &mut self,
        sites: &[AllocationSite],
        reservations: &[Reservation],
        addresses: &mut BTreeMap<AddressId, StoragePlace>,
        baseline: &BTreeMap<AddressId, StoragePlace>,
        placements: &mut Vec<Placement>,
    ) {
        for r in reservations {
            if r.owner.is_some()
                || !sites[r.site.0].repeated
                || !matches!(r.kind, ReservationKind::Value)
                || addresses[&r.witness]
                    != (StoragePlace {
                        base: StorageBase::Reservation(r.id),
                        offset: 0,
                    })
                || self.reuse_proof(&sites[r.site.0].key).is_none()
            {
                continue;
            }
            let target = reservations.iter().find(|other| {
                let place = &addresses[&other.witness];
                other.owner.is_none()
                    && matches!(other.kind, ReservationKind::Value)
                    && other.site == r.site
                    && other.calls == r.calls
                    && other.layout == r.layout
                    && other.size == r.size
                    && other.alignment == r.alignment
                    && other.forbidden_tail == r.forbidden_tail
                    && place.offset == 0
                    && matches!(place.base, StorageBase::Result | StorageBase::Attached(_))
                    && reservations
                        .iter()
                        .filter(|member| {
                            member.site == r.site
                                && member.calls == r.calls
                                && addresses[&member.witness] == *place
                        })
                        .all(|member| !self.co_live(r.witness, member.witness))
            });
            let Some(target) = target else { continue };
            let place = addresses[&target.witness].clone();
            for mapped in addresses.values_mut() {
                if mapped.base == StorageBase::Reservation(r.id) {
                    mapped.base = place.base.clone();
                }
            }
            for placement in placements.iter_mut() {
                if placement.after.base == StorageBase::Reservation(r.id) {
                    placement.after.base = place.base.clone();
                }
            }
            self.proof_aliases.insert(r.witness, target.witness);
            placements.push(Placement {
                address: r.witness,
                before: baseline[&r.witness].clone(),
                after: place,
                reason: PlacementReason::RepeatedCallSlot {
                    representative: target.witness,
                },
            });
        }
    }
}

pub(super) fn prove(info: &OwnershipInfo, site: &SiteKey) -> Option<RepeatReuseProof> {
    // Invocation outputs have an explicit construction boundary and selected
    // output binding. Other creation forms keep their existing conservative rule.
    if site.kind != AllocationKind::CallResult {
        return None;
    }
    prove_body(info.body(&site.body)?, info.identities(), site)
}

fn prove_body(
    body: &BodyOwnership,
    identities: &crate::ownership::OwnershipIdentities,
    site: &SiteKey,
) -> Option<RepeatReuseProof> {
    let point = site.point?;
    let instruction = &body
        .effects
        .graph
        .blocks
        .get(point.0.0)?
        .instructions
        .get(point.1)?
        .instruction;
    let FlowInstruction::Invoke { output, .. } = instruction else {
        return None;
    };
    if site.slot != Some(*output) {
        return None;
    }
    let local = |row: &crate::ownership::FlowStep| {
        row.calls.is_empty() && row.context.as_ref().is_none_or(|key| key == &site.body)
    };
    let mut storage = BTreeSet::new();
    let mut constructions = vec![];
    for (index, row) in body.proof.steps.iter().enumerate() {
        if !local(row) || (row.block, row.instruction) != (point.0, Some(point.1)) {
            continue;
        }
        let address = value_address(&row.after, *output)?;
        let before = dependencies(&row.before);
        if before.contains(&address) {
            continue;
        } // Returning an existing acquisition.
        if identities.address(address)?.ty != site.ty {
            return None;
        }
        let label = row.after.bindings.get(output)?;
        let owner = row.after.path.lookup(*label)?.owners?.stack.active()?;
        let after = dependencies(&row.after);
        // Include fresh stored descendants as well as the descriptor. A child
        // transported into another owner must prevent reuse of its old buffer.
        storage.extend(
            owner
                .tree()
                .nodes()
                .map(OwnershipTree::address)
                .filter(|a| after.contains(a) && !before.contains(a)),
        );
        constructions.push(index);
    }
    if storage.is_empty() || constructions.is_empty() {
        return None;
    }
    // Propagate allocation origins through the alpha-equivalences saved by
    // ownership. Otherwise a forward join can hide a retained prior generation.
    loop {
        let previous = storage.len();
        for convergence in &body.proof.convergences {
            for &(incoming, representative) in &convergence.aliases {
                if storage.contains(&incoming) {
                    storage.insert(representative);
                }
            }
        }
        if storage.len() == previous {
            break;
        }
    }
    if constructions
        .iter()
        .any(|&index| !dependencies(&body.proof.steps[index].before).is_disjoint(&storage))
    {
        return None;
    }
    let reaches = |from: crate::ownership::BlockId, target: crate::ownership::BlockId| {
        let mut pending = vec![from];
        let mut seen = BTreeSet::new();
        while let Some(block) = pending.pop() {
            if block == target {
                return true;
            }
            if seen.insert(block) {
                pending.extend(successors(&body.effects.graph.blocks[block.0].terminator));
            }
        }
        false
    };
    let convergences = (0..body.proof.convergences.len()).collect();
    let mut reentries = vec![];
    for (index, row) in body.proof.steps.iter().enumerate() {
        if !local(row) || row.instruction.is_some() {
            continue;
        }
        let next = successors(&body.effects.graph.blocks.get(row.block.0)?.terminator);
        if next.is_empty() {
            continue;
        } // Return/halt cannot re-enter this activation.
        // An absent edge is incomplete evidence, never evidence of a dead value.
        let successor = row.successor?;
        if !next.contains(&successor) {
            return None;
        }
        if successor == point.0 && reaches(point.0, row.block) {
            if !dependencies(&row.after).is_disjoint(&storage) {
                return None;
            }
            reentries.push(index);
        }
    }
    Some(RepeatReuseProof {
        site: site.clone(),
        storage,
        constructions,
        reentries,
        convergences,
    })
}

/// Live storage and retained bounds identities. Reading this mirror also covers
/// suspended owners, views, and acquisitions whose labels have changed.
fn dependencies(state: &FlowState) -> BTreeSet<AddressId> {
    fn visit(tree: &OwnershipTree, result: &mut BTreeSet<AddressId>) {
        if tree.initialization() == Initialization::Ended {
            return;
        }
        result.insert(tree.address());
        result.insert(tree.bounds().storage);
        for (&component, child) in tree.children() {
            if let Component::Alternative(tag, _) = component {
                if tree.alternatives().is_some_and(|tags| !tags.contains(&tag)) {
                    continue;
                }
            }
            visit(child, result);
        }
    }
    let mut result = BTreeSet::new();
    for tree in trees(state) {
        visit(tree, &mut result);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Program, ast};

    fn site(program: &Program) -> SiteKey {
        let body = program
            .ownership()
            .unwrap()
            .bodies()
            .find(|body| {
                program
                    .node(body.effects.key.declaration)
                    .unwrap()
                    .as_any()
                    .downcast_ref::<ast::FunctionDefinition>()
                    .is_some_and(|f| f.header.name.text == "repeat")
            })
            .unwrap();
        let (block, index, loc, callee, output) = body
            .effects
            .graph
            .blocks
            .iter()
            .enumerate()
            .flat_map(|(block, b)| {
                b.instructions
                    .iter()
                    .enumerate()
                    .filter_map(move |(index, loc)| {
                        if let FlowInstruction::Invoke { callee, output, .. } = &loc.instruction {
                            Some((block, index, loc, callee, output))
                        } else {
                            None
                        }
                    })
            })
            .next()
            .unwrap();
        SiteKey {
            body: body.effects.key.clone(),
            node: loc.node,
            origin: LabelOrigin::Temporary(loc.node),
            ty: program
                .ownership()
                .unwrap()
                .effects()
                .get(callee)
                .unwrap()
                .return_type,
            kind: AllocationKind::CallResult,
            slot: Some(*output),
            path: vec![],
            point: Some((crate::ownership::BlockId(block), index)),
        }
    }

    const RETRY: &str = concat!(
        "enum Outcome<T,E>{Ok(T),#(?)Err(E)}enum Code{Failed}",
        "fn leaf(n:i64)Outcome<i64,Code>{if n<0{return Outcome::Err(Code::Failed);}return Outcome::Ok(2);}",
        "fn repeat(n:i64)Outcome<(),Code>{loop{let v=leaf(n)?;if n==0{return Outcome::Ok(());}n-=1;}}"
    );

    #[test]
    fn retry_proof_covers_construction_reentry_and_convergence_without_revalidation() {
        let p = crate::memory::tests::typed(RETRY);
        let site = site(&p);
        let info = p.ownership().unwrap();
        let body = info.body(&site.body).unwrap();
        let proof = prove(info, &site).unwrap();
        assert!(!proof.storage.is_empty());
        assert!(!proof.constructions.is_empty());
        assert!(!proof.reentries.is_empty());
        assert!(!proof.convergences.is_empty());
        assert!(
            proof
                .reentries
                .iter()
                .all(|&row| body.proof.steps[row].successor.is_some())
        );
        assert!(
            body.proof
                .convergences
                .iter()
                .any(|c| !c.aliases.is_empty())
        );
        assert_eq!(prove(info, &site).unwrap(), proof);
    }

    #[test]
    fn missing_successor_or_construction_evidence_declines_reuse() {
        let p = crate::memory::tests::typed(RETRY);
        let site = site(&p);
        let info = p.ownership().unwrap();
        let mut body = info.body(&site.body).unwrap().clone();
        let row = body
            .proof
            .steps
            .iter_mut()
            .find(|r| r.calls.is_empty() && r.successor.is_some())
            .unwrap();
        row.successor = None;
        assert!(prove_body(&body, info.identities(), &site).is_none());
        let mut invalid = site.clone();
        invalid.slot = None;
        assert!(prove(info, &invalid).is_none());
    }

    #[test]
    fn forward_join_cannot_hide_a_retained_generation_at_the_next_construction() {
        let p = crate::memory::tests::typed(concat!(
            "struct Leaf{n:u64;new(){self.n=1;}}struct Holder{leaf:Leaf;}",
            "fn leaf()Leaf{return Leaf::new();}",
            "fn repeat(holder:Holder,n:i64){while n>0{if n>1{holder.leaf=leaf();}n-=1;}}"
        ));
        let site = site(&p);
        assert!(prove(p.ownership().unwrap(), &site).is_none());
        let mut p = p;
        assert!(
            MemoryPlanner::new()
                .plan(&mut p)
                .unwrap_err()
                .iter()
                .any(|e| matches!(e.kind, MemoryErrorKind::RepeatedEscape(_)))
        );
        assert!(p.memory().is_none());
    }
}
