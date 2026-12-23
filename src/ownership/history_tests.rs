use super::*;

#[test]
fn source_proofs_keep_ordered_evidence_outside_current_checkpoints() {
    let mut p = typed("fn write(x:i64){x+=1;}fn twice(x:i64){write(x);write(x);}fn main(){let x=0;twice(x);}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let info = p.ownership().unwrap();
    let mut checked = 0;
    for body in info.bodies() {
        let proof = &body.proof;
        let shared = proof.clone();
        assert!(std::sync::Arc::ptr_eq(proof, &shared));
        let mut indexed = std::collections::BTreeSet::new();
        for row in &proof.steps {
            assert!(proof.resources.points.iter().any(|point| point.id == row.before));
            for &index in &row.actions {
                assert!(indexed.insert(index), "one operation owns each ordered action witness");
                assert!(matches!(proof.events[index].witness, GuardedWitness::Action(_)));
                assert!(std::ptr::eq(&proof.events[index], &shared.events[index]));
            }
            checked += 1;
        }
        assert_eq!(indexed.len(), proof.events.iter().filter(|e| matches!(e.witness, GuardedWitness::Action(_))).count());
        assert!(indexed.iter().all(|&index| index < proof.events.len()));
    }
    assert!(checked > 10);
    let main = info.bodies().find(|b| b.effects.key.declaration == p.symbols().symbol(symbol(&p, "main")).unwrap().declaration).unwrap();
    let twice = info.bodies().find(|b| b.effects.key.declaration == p.symbols().symbol(symbol(&p, "twice")).unwrap().declaration).unwrap();
    let write = info.bodies().find(|b| b.effects.key.declaration == p.symbols().symbol(symbol(&p, "write")).unwrap().declaration).unwrap();
    let outer = info.call_bindings().filter(|b| b.call.caller == main.effects.key).collect::<Vec<_>>();
    assert_eq!(outer.len(), 1);
    assert_eq!(outer[0].call.callee, twice.effects.key);
    let inner = info.call_bindings().filter(|b| b.call.caller == twice.effects.key).collect::<Vec<_>>();
    assert_eq!(inner.len(), 2);
    assert!(inner.iter().all(|b| b.call.callee == write.effects.key));
    assert_ne!(inner[0].call.invocation, inner[1].call.invocation);
    assert_ne!(inner[0].call.source.node, inner[1].call.source.node);
}
