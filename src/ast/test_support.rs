//! Shared source fixtures for context-free AST mutation producers.
use super::*;
use crate::{Program, resolver::Resolver, type_analysis::TypeAnalyzer};

/// Prepare the actual saved stage prerequisites without manufacturing node IDs
/// or replaying a previous pass inside an AST mutation method.
pub(super) fn typed(source: &str) -> Program {
    let mut grammar = crate::grammar::Parser::new(include_str!("../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut input = crate::cst::consumer::Source::new(source);
    let cst = crate::cst::consumer::Parser::new(grammar.grammar, &mut input)
        .parse()
        .unwrap();
    let mut program = Program::new(Builder::new().source_file(&cst).unwrap());
    Resolver::new().resolve(&mut program).unwrap();
    TypeAnalyzer::new().resolve(&mut program).unwrap();
    program
}

/// Retrieve the existing declaration occurrence; the source-use ID must remain
/// distinct from this binding declaration's identity in a transfer descriptor.
pub(super) fn variable<'a>(program: &'a Program, name: &str) -> &'a VariableDeclaration {
    program
        .node_ids()
        .find_map(|id| {
            let variable = program
                .node(id)?
                .as_any()
                .downcast_ref::<VariableDeclaration>()?;
            matches!(&variable.binding, Binding::Name(binding) if binding.text == name)
                .then_some(variable)
        })
        .unwrap()
}
