use super::*;
use crate::{ast::BuiltinTypeKind, symbol::SymbolId, types::Type};

fn key(node: usize) -> ErrorVariable {
    ErrorVariable {
        context: BodyKey {
            declaration: NodeId::new(node),
            arguments: vec![],
        },
        node_id: NodeId::new(node + 100),
    }
}
fn errors(types: &mut TypeTable) -> [TypeId; 3] {
    [0, 1, 2].map(|index| {
        types
            .intern(Type::Enum {
                symbol: SymbolId::new(index),
                arguments: vec![],
            })
            .unwrap()
    })
}
fn concrete(graph: &mut ErrorEquations, target: ErrorVariableId, ty: TypeId) {
    graph
        .add(
            target,
            ErrorTerm::Concrete {
                origin: NodeId::new(200 + target.index()),
                ty,
            },
        )
        .unwrap();
}
fn forward(graph: &mut ErrorEquations, target: ErrorVariableId, source: ErrorVariableId) {
    graph
        .add(
            target,
            ErrorTerm::Forward {
                origin: NodeId::new(300 + target.index()),
                source,
            },
        )
        .unwrap();
}
fn members(solution: &ErrorSets, variable: ErrorVariableId) -> BTreeSet<TypeId> {
    solution
        .types(solution.domain(variable).unwrap())
        .unwrap()
        .clone()
}

#[test]
fn cumulative_error_sets_normalize_types_without_merging_source_sites() {
    let mut types = TypeTable::new();
    let [file, parse, _] = errors(&mut types);
    let mut graph = ErrorEquations::default();
    let leaf = graph.variable(key(0));
    let caller = graph.variable(key(1));
    concrete(&mut graph, leaf, file);
    concrete(&mut graph, leaf, file);
    concrete(&mut graph, caller, parse);
    forward(&mut graph, caller, leaf);
    forward(&mut graph, caller, leaf);
    let before = graph.clone();
    let type_before = types.clone();
    let solution = graph.solve(&types).unwrap();
    assert_eq!(members(&solution, caller), [file, parse].into());
    assert_eq!(solution.equations(), &before);
    assert_eq!(
        solution.equations().equation(caller).unwrap().terms.len(),
        3
    );
    assert_eq!(graph, before);
    assert_eq!(types, type_before);
}

#[test]
fn cumulative_error_sets_resolve_indirect_recursion_to_the_least_fixed_point() {
    let mut types = TypeTable::new();
    let [io, network, _] = errors(&mut types);
    let mut graph = ErrorEquations::default();
    let a = graph.variable(key(0));
    let b = graph.variable(key(1));
    let c = graph.variable(key(2));
    concrete(&mut graph, a, io);
    concrete(&mut graph, b, network);
    forward(&mut graph, a, b);
    forward(&mut graph, b, c);
    forward(&mut graph, c, a);
    let solution = graph.solve(&types).unwrap();
    for variable in [a, b, c] {
        assert_eq!(members(&solution, variable), [io, network].into());
        assert_eq!(solution.domain(variable), solution.domain(a));
    }
}

#[test]
fn cumulative_error_sets_do_not_invent_errors_for_seedless_cycles() {
    let types = TypeTable::new();
    let mut graph = ErrorEquations::default();
    let a = graph.variable(key(0));
    let b = graph.variable(key(1));
    forward(&mut graph, a, b);
    forward(&mut graph, b, a);
    let solution = graph.solve(&types).unwrap();
    assert!(members(&solution, a).is_empty());
    assert_eq!(solution.domain(a), solution.domain(b));
}

#[test]
fn cumulative_error_sets_only_include_errors_connected_to_the_output() {
    let mut types = TypeTable::new();
    let [handled, escaping, _] = errors(&mut types);
    let mut graph = ErrorEquations::default();
    let local = graph.variable(key(0));
    let output = graph.variable(key(1));
    concrete(&mut graph, local, handled);
    concrete(&mut graph, output, escaping);
    let solution = graph.solve(&types).unwrap();
    assert_eq!(members(&solution, output), [escaping].into());
    assert_eq!(members(&solution, local), [handled].into());
}

#[test]
fn cumulative_error_sets_preserve_cause_edges_and_wait_for_source_errors() {
    let mut types = TypeTable::new();
    let [io, context, _] = errors(&mut types);
    let mut graph = ErrorEquations::default();
    // Deliberately register the consumer before its source.
    let output = graph.variable(key(0));
    let intermediate = graph.variable(key(1));
    let source = graph.variable(key(2));
    let absent = graph.variable(key(3));
    let impossible = graph.variable(key(4));
    let term = ErrorTerm::Context {
        origin: NodeId::new(400),
        reason: context,
        source: intermediate,
    };
    graph.add(output, term.clone()).unwrap();
    graph
        .add(
            impossible,
            ErrorTerm::Context {
                origin: NodeId::new(401),
                reason: context,
                source: absent,
            },
        )
        .unwrap();
    forward(&mut graph, intermediate, source);
    concrete(&mut graph, source, io);
    let solution = graph.solve(&types).unwrap();
    assert_eq!(members(&solution, output), [io, context].into());
    assert!(members(&solution, impossible).is_empty());
    assert_eq!(solution.equations().equation(output).unwrap().terms, [term]);
}

#[test]
fn cumulative_error_sets_keep_repeated_type_context_and_recursion_evidence() {
    let mut types = TypeTable::new();
    let [reason, _, _] = errors(&mut types);
    let mut graph = ErrorEquations::default();
    let output = graph.variable(key(0));
    concrete(&mut graph, output, reason);
    graph
        .add(
            output,
            ErrorTerm::Context {
                origin: NodeId::new(402),
                reason,
                source: output,
            },
        )
        .unwrap();
    let solution = graph.solve(&types).unwrap();
    assert_eq!(members(&solution, output), [reason].into());
    assert_eq!(
        solution.equations().equation(output).unwrap().terms.len(),
        2
    );
}

#[test]
fn cumulative_error_sets_keep_concrete_generic_contexts_and_nominal_identities() {
    let mut types = TypeTable::new();
    let u8 = types.intern(Type::Builtin(BuiltinTypeKind::U8)).unwrap();
    let u64 = types.intern(Type::Builtin(BuiltinTypeKind::U64)).unwrap();
    let symbol = SymbolId::new(5);
    let a = types
        .intern(Type::Enum {
            symbol,
            arguments: vec![u8],
        })
        .unwrap();
    let b = types
        .intern(Type::Enum {
            symbol,
            arguments: vec![u64],
        })
        .unwrap();
    let other_package = types
        .intern(Type::Enum {
            symbol: SymbolId::new(6),
            arguments: vec![u8],
        })
        .unwrap();
    let mut first = key(0);
    first.context.arguments = vec![(SymbolId::new(10), u8)];
    let mut second = first.clone();
    second.context.arguments[0].1 = u64;
    let mut graph = ErrorEquations::default();
    let first_id = graph.variable(first.clone());
    assert_eq!(graph.variable(first.clone()), first_id);
    let second_id = graph.variable(second);
    assert_ne!(first_id, second_id);
    concrete(&mut graph, first_id, a);
    concrete(&mut graph, first_id, other_package);
    concrete(&mut graph, second_id, b);
    let solution = graph.solve(&types).unwrap();
    assert_eq!(solution.equations().find(&first), Some(first_id));
    assert_eq!(members(&solution, first_id), [a, other_package].into());
    assert_eq!(members(&solution, second_id), [b].into());
}

#[test]
fn cumulative_error_sets_reject_invalid_facts_without_changing_inputs() {
    let mut graph = ErrorEquations::default();
    let target = graph.variable(key(0));
    let before = graph.clone();
    let bad = ErrorVariableId(usize::MAX);
    assert_eq!(
        graph.add(
            target,
            ErrorTerm::Forward {
                origin: NodeId::new(1),
                source: bad
            }
        ),
        Err(ErrorEquationError::UnknownVariable(bad))
    );
    assert_eq!(graph, before);
    concrete(&mut graph, target, TypeId::new(7));
    let before = graph.clone();
    assert!(
        matches!(graph.solve(&TypeTable::new()), Err(ErrorEquationError::InvalidType { ty, .. }) if ty == TypeId::new(7))
    );
    assert_eq!(graph, before);
}
