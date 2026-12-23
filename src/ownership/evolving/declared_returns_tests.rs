use super::*;
use crate::types::{ReturnContract, ReturnSource};
fn key() -> crate::body_typer::BodyKey {
    crate::body_typer::BodyKey {
        declaration: NodeId::new(700),
        arguments: vec![],
    }
}
fn owned(label: LabelId) -> ConditionalFact<Option<Operand>> {
    ConditionalFact::known(Some(Operand::Owned(Region::whole(label))))
}
fn choices(
    f: &mut Fixture,
    contract: &ReturnContract,
    inputs: &[ConditionalFact<Option<Operand>>],
) -> DeclaredReturnChoices {
    Engine::new(&mut f.ids, &f.symbols, &f.types)
        .declared_return_choices_evolving(&mut f.state, &key(), contract, inputs)
        .unwrap()
}
fn boolean(f: &mut Fixture, value: Option<bool>) -> LabelId {
    let ty = f
        .types
        .intern(Type::Builtin(BuiltinTypeKind::Bool))
        .unwrap();
    let label = f.label(0);
    f.birth(label, &ValueShape::leaf(ty));
    if let Some(value) = value {
        Engine::new(&mut f.ids, &f.symbols, &f.types)
            .set_boolean_evolving(&mut f.state, &Region::whole(label), value)
            .unwrap();
    }
    label
}
fn arguments(f: &mut Fixture, flag: LabelId) -> Vec<ConditionalFact<Option<Operand>>> {
    let a = f.label(1);
    f.birth(a, &ValueShape::leaf(f.scalar));
    let b = f.label(2);
    f.birth(b, &ValueShape::leaf(f.scalar));
    vec![owned(flag), owned(a), owned(b)]
}
fn contract() -> ReturnContract {
    ReturnContract {
        alternatives: (1..=2)
            .map(|parameter| vec![ReturnSource::input(parameter)])
            .collect(),
    }
}
#[test]
fn declared_return_choice_is_broad_even_with_a_known_boolean_input() {
    let mut f = Fixture::new();
    let flag = boolean(&mut f, Some(true));
    let a = f.label(1);
    let a_pos = f.birth(a, &ValueShape::leaf(f.scalar));
    let b = f.label(2);
    let b_pos = f.birth(b, &ValueShape::leaf(f.scalar));
    let result = choices(&mut f, &contract(), &[owned(flag), owned(a), owned(b)]);
    assert_eq!(result.carried.len(), 2);
    let output = f.label(3);
    for choice in &result.carried {
        f.state.set_reachable(choice.when).unwrap();
        f.acquire(
            Region::whole(if choice.alternative == 0 { a } else { b }),
            output,
            ACQUIRE,
        );
    }
    f.state.set_reachable(result.incoming).unwrap();
    for source in [&a_pos, &b_pos] {
        let available = f.available(source);
        assert!(!f.state.guards.implies(result.incoming, available).unwrap());
    }
    // Result ending removes precisely the selected top, not both owners.
    for choice in &result.carried {
        f.state.set_reachable(choice.when).unwrap();
        f.restore(Region::whole(output));
    }
    f.state.set_reachable(result.incoming).unwrap();
    assert_eq!(f.available(&a_pos), result.incoming);
    assert_eq!(f.available(&b_pos), result.incoming);
}
#[test]
fn declared_return_choices_partition_sources_and_preserve_an_independent_result() {
    let mut f = Fixture::new();
    let flag = boolean(&mut f, Some(true));
    let inputs = arguments(&mut f, flag);
    let before = f.state.value_predicates().len();
    let result = choices(&mut f, &contract(), &inputs);
    assert_eq!(result.carried.len(), 2);
    let mut covered = result.independent;
    for (index, choice) in result.carried.iter().enumerate() {
        assert_eq!(choice.alternative, index);
        assert!(!f.state.guards.is_false(choice.when).unwrap());
        let overlap = f.state.guards.and(covered, choice.when).unwrap();
        assert!(f.state.guards.is_false(overlap).unwrap());
        covered = f.state.guards.or(covered, choice.when).unwrap();
    }
    assert_eq!(covered, result.incoming);
    assert!(!f.state.guards.is_false(result.independent).unwrap());
    assert!(
        f.state
            .value_predicates()
            .iter()
            .skip(before)
            .all(|predicate| matches!(predicate.test, ValueTest::DeclaredReturnAlternative { .. }))
    );
}
#[test]
fn declared_return_group_is_one_joint_choice_even_with_a_false_boolean_input() {
    let mut f = Fixture::new();
    let flag = boolean(&mut f, Some(false));
    let inputs = arguments(&mut f, flag);
    let grouped = ReturnContract {
        alternatives: vec![vec![ReturnSource::input(1), ReturnSource::input(2)]],
    };
    let result = choices(&mut f, &grouped, &inputs);
    assert_eq!(result.carried.len(), 1);
    assert_eq!(result.carried[0].alternative, 0);
    assert!(!f.state.guards.is_false(result.independent).unwrap());
}
#[test]
fn declared_return_choices_do_not_enumerate_cross_call_worlds() {
    let mut f = Fixture::new();
    let flag = boolean(&mut f, None);
    let inputs = arguments(&mut f, flag);
    let start = f.state.guards.predicate_count();
    for _ in 0..12 {
        let result = choices(&mut f, &contract(), &inputs);
        assert_eq!(result.carried.len(), 2);
    }
    assert_eq!(f.state.guards.predicate_count() - start, 24);
    assert!(f.state.guards.node_count() < 150);
}

#[test]
fn declared_return_choice_failure_preserves_state_and_predicate_evidence() {
    let mut f = Fixture::new();
    let flag = boolean(&mut f, None);
    let mut inputs = arguments(&mut f, flag);
    let before = f.state.value_predicates().to_vec();
    let incoming = f.state.reachable();
    let invalid = ReturnContract {
        alternatives: vec![vec![ReturnSource::input(inputs.len())]],
    };
    let result = Engine::new(&mut f.ids, &f.symbols, &f.types).declared_return_choices_evolving(
        &mut f.state,
        &key(),
        &invalid,
        &inputs,
    );
    assert!(result.is_err());
    assert_eq!(f.state.reachable(), incoming);
    assert_eq!(f.state.value_predicates(), before);
    let empty_group = ReturnContract {
        alternatives: vec![vec![]],
    };
    assert!(
        Engine::new(&mut f.ids, &f.symbols, &f.types)
            .declared_return_choices_evolving(&mut f.state, &key(), &empty_group, &inputs)
            .is_err()
    );
    inputs[1] = ConditionalFact::known(None);
    assert!(
        Engine::new(&mut f.ids, &f.symbols, &f.types)
            .declared_return_choices_evolving(&mut f.state, &key(), &contract(), &inputs)
            .is_err()
    );
    assert_eq!(f.state.reachable(), incoming);
    assert_eq!(f.state.value_predicates(), before);
}
