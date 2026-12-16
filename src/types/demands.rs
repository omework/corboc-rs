//! Bidirectional callable context from saved generic-body constraints. This only
//! contributes equations; the concrete body pass still validates the body.
use crate::{
    ast::{self, Identified, NodeId},
    symbol::SymbolId,
    types::inference::{InputKind, Session, Slot},
};
use std::collections::HashMap;
pub(crate) fn callbacks(
    s: &mut Session<'_>,
    declaration: NodeId,
    variables: &HashMap<SymbolId, Slot>,
) -> Result<(), (NodeId, String)> {
    let Some(plan) = s.program.expression_types().inference.as_deref() else {
        return Ok(());
    };
    let program = s.program;
    let mut memo = HashMap::new();
    let mut environment = HashMap::new();
    for (symbol, ty) in s.environment.iter() {
        environment.insert(symbol, s.graph.known(ty));
    }
    environment.extend(variables.iter().map(|(&s, &v)| (s, v)));
    let mut nodes: Vec<_> = plan
        .inputs
        .keys()
        .copied()
        .filter(|&n| within(program, n, declaration))
        .collect();
    nodes.sort();
    for &node in &nodes {
        let input = &plan.inputs[&node];
        if let InputKind::Literal(Some(kind)) = input.kind {
            let slot = s
                .graph
                .import(&plan.graph, input.slot, &environment, &s.types, &mut memo);
            s.demand_numeric.push((node, slot, kind));
        }
    }
    for node in nodes {
        let Some(call) = program
            .node(node)
            .unwrap()
            .as_any()
            .downcast_ref::<ast::CallExpression>()
        else {
            continue;
        };
        let callee = call.callee.node_id().unwrap();
        let slot = s.graph.import(
            &plan.graph,
            plan.inputs[&callee].slot,
            &environment,
            &s.types,
            &mut memo,
        );
        let Some((c, parameters, result)) = s.graph.callable_parts(slot, &s.types) else {
            continue;
        };
        if !c.generic_parameters.is_empty() {
            continue;
        }
        if parameters.len() != call.arguments.len() {
            return Err((
                node,
                "callback arity does not match its use in the generic body".into(),
            ));
        }
        for (&parameter, arg) in parameters.iter().zip(&call.arguments) {
            let argument = s.graph.import(
                &plan.graph,
                plan.inputs[&arg.value.node_id().unwrap()].slot,
                &environment,
                &s.types,
                &mut memo,
            );
            s.unify(parameter, argument, node);
        }
        let expected = s.graph.import(
            &plan.graph,
            plan.inputs[&node].slot,
            &environment,
            &s.types,
            &mut memo,
        );
        s.unify(result, expected, node);
    }
    Ok(())
}
fn within(program: &crate::program::Program, mut node: NodeId, root: NodeId) -> bool {
    loop {
        if node == root {
            return true;
        }
        if program
            .node(node)
            .unwrap()
            .as_any()
            .is::<ast::FunctionDefinition>()
            || program
                .node(node)
                .unwrap()
                .as_any()
                .is::<ast::MethodDefinition>()
            || program
                .node(node)
                .unwrap()
                .as_any()
                .is::<ast::ConstructorDefinition>()
        {
            return false;
        }
        let Some(parent) = program.parent(node) else {
            return false;
        };
        node = parent;
    }
}
