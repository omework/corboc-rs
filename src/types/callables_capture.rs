//! Selects the callable's own explicit and lexical generic environment. Unrelated
//! caller binders do not change callable identity; open binders remain open.
use crate::{
    ast,
    program::Program,
    types::{CallableType, Substitution},
};
use std::collections::HashSet;
pub(crate) fn capture(
    program: &Program,
    callable: &CallableType,
    environment: &Substitution,
) -> Substitution {
    let mut candidates = HashSet::new();
    let mut node = callable.declaration;
    loop {
        if let Some(signature) = program.signatures().function_at(node) {
            for &ty in &signature.generic_parameters {
                candidates.insert(program.types().get(ty).unwrap().symbol().unwrap());
            }
        }
        if program.node(node).is_some_and(|n| {
            n.as_any().is::<ast::StructDefinition>() || n.as_any().is::<ast::EnumDefinition>()
        }) {
            if let Some(&symbol) = program.declared_symbols(node).and_then(|v| v.first()) {
                candidates.extend(
                    program
                        .symbols()
                        .symbol(symbol)
                        .unwrap()
                        .generic_parameters
                        .iter()
                        .copied(),
                );
            }
        }
        let Some(parent) = program.parent(node) else {
            break;
        };
        node = parent;
    }
    let mut output = Substitution::default();
    for symbol in candidates {
        if callable.generic_parameters.contains(&symbol) {
            continue;
        }
        if let Some(ty) = environment
            .get(symbol)
            .or_else(|| program.type_of_symbol(symbol))
        {
            output.insert(symbol, ty);
        }
    }
    output
}
