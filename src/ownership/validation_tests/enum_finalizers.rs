use super::*;
use crate::symbol::SymbolKind;

fn enumeration(h: &mut Harness) -> (TypeId, LabelId) {
    let root = h.symbols.root_scope();
    let symbol = h
        .symbols
        .declare(root, "Choice", SymbolKind::Enum, NodeId::new(1))
        .unwrap();
    let scope = h.symbols.create_scope(root).unwrap();
    h.symbols.attach_member_scope(symbol, scope);
    let a = h
        .symbols
        .declare(scope, "A", SymbolKind::Variant, NodeId::new(2))
        .unwrap();
    let b = h
        .symbols
        .declare(scope, "B", SymbolKind::Variant, NodeId::new(3))
        .unwrap();
    let ty = h
        .types
        .intern(Type::Enum {
            symbol,
            arguments: vec![],
        })
        .unwrap();
    let label = h.label();
    h.apply(Operation::Create {
        destination: label,
        shape: ValueShape {
            ty,
            opaque: false,
            children: BTreeMap::from([
                (Component::Alternative(a, 0), ValueShape::leaf(h.scalar)),
                (Component::Alternative(b, 0), ValueShape::leaf(h.scalar)),
            ]),
        },
    })
    .unwrap();
    (ty, label)
}
fn finish(h: &mut Harness, label: LabelId) -> FlowResult {
    let mut state = FlowState::new(h.state.clone());
    state.bindings.insert(SlotId(0), label);
    let graph = FlowGraph {
        entry: BlockId(0),
        blocks: vec![FlowBlock {
            instructions: vec![LocatedInstruction {
                node: NodeId::new(4),
                instruction: FlowInstruction::Finalize(Place::whole(SlotId(0))),
            }],
            terminator: Terminator::Exit {
                unwind: 0,
                value: None,
            },
        }],
    };
    FlowRunner::new(Engine::new(&mut h.ids, &h.symbols, &h.types))
        .with_effects(&EffectTable::default())
        .run(&graph, state)
        .unwrap()
}

#[test]
fn unknown_sum_finalization_forks_and_destroys_only_one_guarded_payload() {
    let mut h = Harness::new();
    let (_, label) = enumeration(&mut h);
    let before = h.state.clone();
    let proof = finish(&mut h, label);
    assert_eq!(h.state, before);
    let endings: Vec<_> = proof
        .steps
        .iter()
        .filter(|s| s.calls.is_empty() && s.instruction == Some(0))
        .collect();
    assert_eq!(endings.len(), 2);
    let mut tags = std::collections::BTreeSet::new();
    for ending in endings {
        let payloads: Vec<_> = ending
            .actions
            .iter()
            .map(|(_, a)| a)
            .filter(|a| a.kind == ActionKind::Destroy && a.ty == h.scalar)
            .collect();
        assert_eq!(payloads.len(), 1);
        assert_eq!(payloads[0].guards.len(), 1);
        tags.insert(payloads[0].guards[0].1);
        assert!(
            ending
                .after
                .path
                .lookup(label)
                .unwrap()
                .owners
                .unwrap()
                .stack
                .active()
                .is_none()
        );
        assert!(ending.after.path.obligations().is_empty());
    }
    assert_eq!(tags.len(), 2);
}

#[test]
fn temporary_sum_finalization_restores_without_selecting_or_destroying_payloads() {
    let mut h = Harness::new();
    let (_, label) = enumeration(&mut h);
    let temporary = h.take(Region::whole(label), TEMP);
    let proof = finish(&mut h, temporary);
    assert_eq!(proof.exits.len(), 1);
    let exit = &proof.exits[0].state;
    assert!(exit.history.iter().any(|a| a.kind == ActionKind::Restore));
    assert!(
        !exit
            .history
            .iter()
            .any(|a| matches!(a.kind, ActionKind::Clean | ActionKind::Destroy))
    );
    let owner = exit
        .path
        .lookup(label)
        .unwrap()
        .owners
        .unwrap()
        .stack
        .active()
        .unwrap();
    assert_eq!(owner.label(), label);
    assert_eq!(owner.tree().availability(), Availability::Available);
    assert!(owner.tree().alternatives().is_none());
    assert!(exit.path.obligations().is_empty());
}
